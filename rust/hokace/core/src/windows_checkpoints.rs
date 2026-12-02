//! Commit-last Windows checkpoints around the staging pipeline.

use std::{
    collections::{BTreeSet, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::{
    apk_tools,
    device_transaction::{durable_copy, publish},
    patch_session::{
        ApkJournal, OwnedRun, PACKAGE, RESOLVED, is_uuid, iso_has_timezone, session, validate,
    },
    pristine_delta, pyos,
    pyzip::ZipFile,
    run_artifacts::{self, Inputs},
    scan::PyError,
};

const KNOWLEDGE_NAMES: &[&str] = &[
    "delta.bin",
    "delta.pending.bin",
    "staged-hashes.json",
    "restore-refused.json",
    "redownload.json",
];
const LAYER: &str = "game/WXQ_Data/Package/builtin";

struct RetentionGroup {
    marker: PathBuf,
    run_id: Value,
    target: Value,
    resolved_at: String,
    members: BTreeSet<String>,
}

fn retention_group(directory: &Path) -> Result<RetentionGroup, PyError> {
    let marker = directory.join("session-retention.json");
    let record = run_artifacts::read_record(&marker)?;
    let references = record["references"]
        .as_array()
        .filter(|values| !values.is_empty());
    if !run_artifacts::keys_are(
        &record,
        &[
            "schema",
            "run_id",
            "target",
            "lifecycle",
            "references",
            "resolved_at",
        ],
    ) || record["schema"] != 1
        || !RESOLVED.contains(&record["lifecycle"].as_str().unwrap_or_default())
        || references.is_none()
    {
        return Err(artifact("Unknown retention record"));
    }
    let references = references.expect("validated references");
    if !is_uuid(&record["run_id"]) || references.iter().any(|value| !is_uuid(value)) {
        return Err(artifact("Unsafe retention reference"));
    }
    let members: BTreeSet<_> = references
        .iter()
        .map(|value| value.as_str().expect("validated UUID").to_owned())
        .collect();
    let Some(resolved_at) = record["resolved_at"].as_str().filter(|_| {
        directory
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| members.contains(name))
    }) else {
        return Err(artifact("Unbound retention group"));
    };
    let target = &record["target"];
    if !run_artifacts::keys_are(target, &["serial", "android_user", "package"])
        || !target["serial"]
            .as_str()
            .is_some_and(|serial| !serial.is_empty())
        || target["android_user"].as_i64() != Some(0)
        || target["package"] != PACKAGE
        || !iso_has_timezone(resolved_at).unwrap_or(false)
    {
        return Err(artifact("Unbound retention target/time"));
    }
    Ok(RetentionGroup {
        marker,
        run_id: record["run_id"].clone(),
        target: target.clone(),
        resolved_at: resolved_at.to_owned(),
        members,
    })
}

fn retention_unresolved(root: &Path, group: &RetentionGroup) -> Result<bool, PyError> {
    let mut unresolved = false;
    for name in &group.members {
        for filename in ["apk-journal.json", "file-transaction.json"] {
            let path = root.join(name).join(filename);
            if !pyos::exists(&path)? {
                continue;
            }
            let journal = run_artifacts::read_record(&path)?;
            if journal["run_id"] != group.run_id || journal["target"] != group.target {
                return Err(artifact("Retention journal binding differs"));
            }
            if filename == "file-transaction.json" {
                unresolved |=
                    !matches!(journal["phase"].as_str(), Some("finalized" | "rolled_back"));
            } else {
                let setup = &journal["setup"];
                unresolved |= !setup.is_null()
                    && !matches!(
                        setup["phase"].as_str(),
                        Some("ready" | "waiting_update" | "prepared")
                    );
                if let Some(installs) = journal.get("installs") {
                    let installs = installs
                        .as_object()
                        .ok_or_else(|| artifact("Invalid retention journal"))?;
                    unresolved |= installs
                        .values()
                        .any(|install| install["outcome"] != "verified");
                }
            }
        }
    }
    Ok(unresolved)
}

/// Remove old, resolved session caches while the run owns both locks.
pub fn prune_sessions(owner: &OwnedRun, keep: &Path) -> Result<Vec<PathBuf>, PyError> {
    if !owner.holds_locks() {
        return Err(session("error_run_state", "Cleanup requires ownership"));
    }
    let root = owner.root.join("sessions");
    let record = run_artifacts::read_record(&root.join("run-intent.json"))?;
    validate(&record, &owner.root)?;
    let mut pinned: HashSet<String> = keep
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned)
        .into_iter()
        .collect();
    if !RESOLVED.contains(&record["lifecycle"].as_str().unwrap_or_default()) {
        pinned.extend(
            record["children"]
                .as_object()
                .into_iter()
                .flat_map(|children| {
                    children
                        .values()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                }),
        );
    }
    let mut groups = Vec::new();
    let mut seen_members = HashSet::new();
    let listing =
        fs::read_dir(&root).map_err(|error| pyos::os_error(&error, pyos::Call::Win, &[&root]))?;
    for entry in listing {
        let directory = entry
            .map_err(|error| pyos::os_error(&error, pyos::Call::Win, &[&root]))?
            .path();
        if !pyos::is_dir(&directory)? {
            continue;
        }
        run_artifacts::safe_file(&directory, true)?;
        if !pyos::exists(&directory.join("session-retention.json"))? {
            continue;
        }
        let group = retention_group(&directory)?;
        for name in &group.members {
            if !seen_members.insert(name.clone()) {
                pinned.insert(name.clone());
            }
        }
        if retention_unresolved(&root, &group)? {
            pinned.extend(group.members.iter().cloned());
        }
        groups.push(group);
    }

    let canonical_root = resolve(&root)?;
    let mut newest = HashSet::new();
    let mut deleted = Vec::new();
    groups.sort_by(|left, right| right.resolved_at.cmp(&left.resolved_at));
    for group in groups {
        if newest.insert(run_artifacts::identity_key(&group.target)?)
            || group.members.iter().any(|name| pinned.contains(name))
        {
            continue;
        }
        let mut paths = Vec::new();
        for name in group.members {
            let path = root.join(name);
            if !pyos::exists(&path)? {
                continue;
            }
            if resolve(&path)?.parent() != Some(canonical_root.as_path()) {
                return Err(artifact("Cleanup escaped the owned sessions directory"));
            }
            run_artifacts::tree_manifest(&path, &[])?;
            paths.push(path);
        }
        publish(
            &group.marker.with_file_name("cache-invalidated.json"),
            &json!({"schema": 1, "reusable": false}),
        )?;
        // Keep the retention and invalidation records available until the other members are gone.
        for path in paths
            .iter()
            .filter(|path| Some(path.as_path()) != group.marker.parent())
        {
            pyos::rmtree(path)?;
        }
        pyos::rmtree(group.marker.parent().expect("retention directory"))?;
        deleted.extend(paths);
    }
    Ok(deleted)
}

/// Verify a completed candidate before any output is copied into a new run.
fn completed_output(
    owner: &OwnedRun,
    directory: &Path,
    wanted: &str,
    delta: &Value,
    apks: &Value,
) -> Result<Option<(PathBuf, Value, Value)>, PyError> {
    use run_artifacts::{
        RECEIPT_NAME, file_identity, installed_state_key, read_record, verify_receipt,
    };
    if pyos::exists(&directory.join("cache-invalidated.json"))? {
        return Ok(None);
    }
    run_artifacts::safe_file(directory, true)?;
    let complete = read_record(&directory.join("completion-receipt.json"))?;
    let intent = owner.record.as_ref().expect("owned run");
    if complete["schema"] != 2
        || complete["outcome"] != "verified_complete"
        || complete["target"] != owner.target
        || complete["installed_key"] != wanted
        || complete["action"] != intent["action"]
        || complete["language"] != intent["language"]
    {
        return Ok(None);
    }
    let terminal = read_record(&directory.join("session-retention.json"))?;
    let run_id = complete["run_id"]
        .as_str()
        .ok_or_else(|| artifact("Missing completion owner"))?;
    if terminal["schema"] != 1
        || terminal["lifecycle"] != "finalized"
        || terminal["run_id"] != run_id
        || terminal["target"] != owner.target
    {
        return Ok(None);
    }
    let session = directory
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| artifact("Missing completion session"))?;
    let tx = read_record(&directory.join("file-transaction.json"))?;
    crate::device_transaction::validate_journal(&tx, run_id, &owner.target, session)?;
    if tx["phase"] != "finalized" || tx["expected"] != complete["files"] {
        return Err(artifact("Completion differs from finalized transaction"));
    }
    let meta = directory.join("transaction-meta");
    run_artifacts::verify_manifest(&meta, &tx["metadata"], &[])?;
    let binding = read_record(&meta.join("result-binding.json"))?;
    let root = directory.join(run_artifacts::relative_path(&binding["root"])?);
    let stage = verify_receipt(&root, None, None, Some("staged"))?;
    let deletions = read_record(&root.join("deletions.json"))?;
    if !deletions["paths"].as_array().is_some_and(Vec::is_empty) {
        return Ok(None);
    }
    let summary = root.join("device_patch_summary.json");
    if file_identity(&root.join(RECEIPT_NAME))? != binding["receipt"]
        || binding["receipt"] != complete["build_receipt"]
        || file_identity(&summary)? != binding["summary"]
        || stage["run_id"] != run_id
        || stage["identity"] != complete["identity"]
        || read_record(&root.join("expected-layer.json"))?
            != json!({"schema":1,"files":tx["expected"]})
        || read_record(&summary)? != complete["result"]
    {
        return Err(artifact("Completion provenance differs"));
    }
    if installed_state_key(
        &stage["identity"],
        &tx["expected"],
        &complete["normal"],
        delta,
    )? != wanted
        || stage["identity"]["apks"]["normal"] != apks["normal"]
    {
        return Ok(None);
    }
    if !crate::patch_session::is_uuid(&complete["apk_session"]) {
        return Err(artifact("Unsafe APK lineage"));
    }
    let apk_directory = owner
        .root
        .join("sessions")
        .join(complete["apk_session"].as_str().expect("validated UUID"));
    for role in ["source", "normal", "access"] {
        let path = apk_directory.join(format!("{role}.apk"));
        file_identity(&path)?;
        if apk_tools::apk_identity(&path)? != stage["identity"]["apks"][role] {
            return Err(artifact("Original APK provenance changed"));
        }
    }
    let mut before = prepared_apk_content(&apk_directory.join("source.apk"))?;
    let after = prepared_apk_content(&apk_directory.join("normal.apk"))?;
    before["AndroidManifest.xml"] = after["AndroidManifest.xml"].clone();
    if before != after {
        return Err(artifact("Original source relationship differs"));
    }
    crate::device_transaction::verify_final_metadata(&tx, &owner.root.join("pristine"))?;
    Ok(Some((root, stage, complete)))
}

pub fn reuse_completed(
    owner: &mut OwnedRun,
    session: &Path,
    identity: &Value,
    apks: &Value,
    available_space: u64,
) -> Result<bool, PyError> {
    if owner.record.as_ref().expect("owned run")["action"] != "translate"
        || Checkpoints::new(owner, session)?.build_root().is_some()
    {
        return Ok(false);
    }
    let started = std::time::Instant::now();
    let delta = active_delta_identity(&owner.root.join("pristine"))?;
    let wanted = run_artifacts::installed_state_key(
        identity,
        &identity["game"]["files"],
        &apks["normal"],
        &delta,
    )?;
    let sessions = owner.root.join("sessions");
    for entry in fs::read_dir(&sessions).map_err(|err| PyError::os(&err, &sessions))? {
        let directory = entry.map_err(|err| PyError::os(&err, &sessions))?.path();
        if directory == session || !directory.join("completion-receipt.json").is_file() {
            continue;
        }
        let Ok(Some((root, stage, complete))) =
            completed_output(owner, &directory, &wanted, &delta, apks)
        else {
            continue;
        };
        let artifacts = stage["artifacts"].as_object().expect("verified artifacts");
        let (copied, largest) = artifacts.values().fold((0u64, 0u64), |(sum, max), entry| {
            let size = entry["size"].as_u64().expect("verified size");
            (sum.saturating_add(size), max.max(size))
        });
        let reserve = copied
            .saturating_add(largest)
            .saturating_add(
                apks["normal"]["size"]
                    .as_u64()
                    .expect("normal size")
                    .saturating_mul(2),
            )
            .saturating_add(512 * 1024 * 1024);
        if available_space < reserve {
            return Ok(false);
        }
        let attempt = owned_attempt(owner, session, "build")?;
        let result = attempt.join("committed");
        pyos::mkdir(&result, false)?;
        for name in artifacts.keys() {
            if matches!(
                name.as_str(),
                "expected-output-manifest.json" | "attempt-owner.json" | "reuse-provenance.json"
            ) {
                continue;
            }
            let target = result.join(name);
            pyos::mkdir(target.parent().expect("artifact parent"), true)?;
            durable_copy(&root.join(name), &target)?;
            if run_artifacts::file_identity(&target)? != artifacts[name] {
                return Err(artifact("Copied completed output differs"));
            }
        }
        publish(
            &result.join("reuse-provenance.json"),
            &json!({
                "schema":1, "kind":"completed-install-output-copy", "run_id":complete["run_id"],
                "completion":run_artifacts::file_identity(&directory.join("completion-receipt.json"))?,
                "input_key":stage["input_key"], "result":artifacts["device_patch_summary.json"]
            }),
        )?;
        publish(
            &attempt.join("completion-reuse-metrics.json"),
            &json!({
                "schema":1, "copied_bytes":copied, "validation_and_copy_ms":u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                "pristine_reconstruction_calls":0, "translation_build_calls":0
            }),
        )?;
        Checkpoints::new(owner, session)?.publish_build(&result, identity, false)?;
        return Ok(true);
    }
    Ok(false)
}

fn linked(info: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        info.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    info.is_symlink()
}

fn refuse_link(path: &Path, message: &str) -> Result<(), PyError> {
    match fs::symlink_metadata(path) {
        Ok(info) if linked(&info) => Err(PyError::new("ArtifactError", message)),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(pyos::os_error(&error, pyos::Call::Win, &[path])),
    }
}

/// Validate the retained delta and hash the current pristine knowledge.
pub fn active_delta_identity(keep: &Path) -> Result<Value, PyError> {
    let mut current = keep;
    while !pyos::exists(current)? {
        refuse_link(current, "Linked absent delta path")?;
        current = match current.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
    }
    run_artifacts::safe_file(current, true)?;
    for name in KNOWLEDGE_NAMES {
        let path = keep.join(name);
        refuse_link(&path, "Linked pristine knowledge")?;
        if pyos::exists(&path)? {
            run_artifacts::file_identity(&path)?;
        }
    }
    let delta = keep.join(pristine_delta::DELTA_NAME);
    if pyos::exists(&delta)? {
        pristine_delta::read(&delta)?;
    }
    pristine_delta::knowledge_identity(keep, KNOWLEDGE_NAMES)
}

fn artifact(message: &str) -> PyError {
    PyError::new("ArtifactError", message)
}

fn field<'a>(record: &'a Value, key: &str) -> Result<&'a Value, PyError> {
    record.get(key).ok_or_else(|| PyError::key(key))
}

fn resolve(path: &Path) -> Result<PathBuf, PyError> {
    fs::canonicalize(path).map_err(|error| pyos::os_error(&error, pyos::Call::Win, &[path]))
}

fn byte_identity(size: u64, digest: &[u8]) -> Value {
    let sha256: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    json!({"size": size, "sha256": sha256})
}

struct HashWriter(Sha256);

impl io::Write for HashWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Hash every APK entry except v1 signature records.
pub fn prepared_apk_content(path: &Path) -> Result<Value, PyError> {
    run_artifacts::file_identity(path)?;
    let mut archive = ZipFile::open(path)?;
    if archive.members.len() > run_artifacts::MAX_FILES {
        return Err(artifact("APK inventory exceeds preparation limit"));
    }
    let mut seen = HashSet::new();
    let mut entries = Map::new();
    for member in std::mem::take(&mut archive.members) {
        if !seen.insert(member.filename.clone()) {
            return Err(artifact("Duplicate APK entry"));
        }
        let upper = member.filename.to_uppercase();
        if upper.starts_with("META-INF/")
            && apk_tools::SIGNATURE_SUFFIXES
                .iter()
                .any(|suffix| upper.ends_with(suffix))
        {
            continue;
        }
        let mut hash = HashWriter(Sha256::new());
        archive.copy_member(&member, &mut hash)?;
        entries.insert(
            member.filename,
            byte_identity(member.file_size, &hash.0.finalize()),
        );
    }
    Ok(Value::Object(entries))
}

/// Manifest-only preparation proofs scoped to one owned APK journal.
pub struct PreparedApks<'a> {
    pub owner: &'a OwnedRun,
    pub journal: &'a mut ApkJournal,
    pub producer: Option<&'a Value>,
    pub bundle: &'a Path,
}

impl PreparedApks<'_> {
    pub fn identity(&mut self, role: &str, manifest: &[u8]) -> Result<Value, PyError> {
        let source_role = match role {
            "normal" => "source",
            "access" => "normal",
            _ => return Err(artifact("Unknown preparation role")),
        };
        self.journal.record = self.journal.load(self.owner)?;
        let observed = apk_tools::apk_identity(&self.journal.apk(source_role)?)?;
        if self.journal.record["apks"].get(source_role) != Some(&observed) {
            return Err(artifact("Preparation source differs from pinned journal"));
        }
        let record = self.owner.record.as_ref().unwrap();
        let target = &self.owner.target;
        run_artifacts::make_input_identity(Inputs {
            target: json!({
                "device": field(target, "serial")?, "android_user": field(target, "android_user")?,
                "package": field(target, "package")?, "provider": "adb",
            }),
            request: json!({
                "action": field(record, "action")?, "language": field(record, "language")?,
                "options": {
                    "role": role, "manifest": byte_identity(manifest.len() as u64, &Sha256::digest(manifest)),
                    "signing_key": run_artifacts::file_identity(&self.bundle.join("key/key.pk8"))?,
                    "certificate": run_artifacts::file_identity(&self.bundle.join("key/cert.der"))?,
                },
            }),
            game: json!({"files": {}, "readiness": "preparation-only"}),
            apks: Value::Object(Map::from_iter([(source_role.into(), observed)])),
            delta: Value::Null,
            translation: json!({"scope": "manifest-only-preparation"}),
            producer: self.producer.cloned().unwrap_or(Value::Null),
        })
    }

    fn receipt_path(&self, role: &str) -> PathBuf {
        self.journal
            .directory
            .join(format!("{role}-preparation-receipt.json"))
    }

    fn expected_content(&self, source: &Path, manifest: &[u8]) -> Result<Value, PyError> {
        let mut before = prepared_apk_content(source)?;
        before["AndroidManifest.xml"] =
            byte_identity(manifest.len() as u64, &Sha256::digest(manifest));
        Ok(before)
    }

    pub fn publish(&mut self, role: &str, manifest: &[u8]) -> Result<(), PyError> {
        if self.producer.is_none() {
            return Ok(());
        }
        let source = self
            .journal
            .apk(if role == "normal" { "source" } else { "normal" })?;
        let target = self.journal.apk(role)?;
        let identity = self.identity(role, manifest)?;
        let before = self.expected_content(&source, manifest)?;
        let after = prepared_apk_content(&target)?;
        if before != after {
            return Err(artifact("Prepared APK changed more than its manifest"));
        }
        let output = apk_tools::apk_identity(&target)?;
        if self.journal.record["apks"].get(role) != Some(&output) {
            return Err(artifact("Prepared output differs from pinned journal"));
        }
        let path = self.receipt_path(role);
        if pyos::exists(&path)? {
            return Err(artifact("Preparation receipt is immutable"));
        }
        publish(
            &path,
            &json!({
                "schema": 1, "committed": true, "run_id": self.owner.run_id,
                "input_key": run_artifacts::identity_key(&identity)?, "identity": identity,
                "output": output, "content_key": run_artifacts::identity_key(&after)?,
            }),
        )?;
        self.verify(role, manifest)?;
        Ok(())
    }

    pub fn verify(&mut self, role: &str, manifest: &[u8]) -> Result<PathBuf, PyError> {
        self.verify_inner(role, manifest).map_err(|error| {
            if matches!(
                error.class,
                "ArtifactError"
                    | "SessionError"
                    | "ValueError"
                    | "KeyError"
                    | "IndexError"
                    | "TypeError"
                    | "BadZipFile"
                    | "OSError"
                    | "PermissionError"
                    | "FileNotFoundError"
                    | "NotADirectoryError"
                    | "IsADirectoryError"
                    | "FileExistsError"
            ) {
                artifact("Prepared APK proof is unreadable")
            } else {
                error
            }
        })
    }

    fn verify_inner(&mut self, role: &str, manifest: &[u8]) -> Result<PathBuf, PyError> {
        let record = run_artifacts::read_record(&self.receipt_path(role))?;
        let identity = self.identity(role, manifest)?;
        let target = self.journal.apk(role)?;
        let source = self
            .journal
            .apk(if role == "normal" { "source" } else { "normal" })?;
        let before = self.expected_content(&source, manifest)?;
        let after = prepared_apk_content(&target)?;
        if !record.as_object().is_some_and(|map| map.len() == 7)
            || record["schema"].as_u64() != Some(1)
            || record["committed"] != true
            || record["run_id"] != self.owner.run_id
            || record["identity"] != identity
            || record["input_key"] != run_artifacts::identity_key(&identity)?
            || record.get("output") != self.journal.record["apks"].get(role)
            || apk_tools::apk_identity(&target)? != record["output"]
            || before != after
            || record["content_key"] != run_artifacts::identity_key(&after)?
        {
            return Err(artifact("Prepared APK receipt changed or is incomplete"));
        }
        Ok(target)
    }
}

/// Persist the attempt UUID before creating its local directory.
pub fn owned_attempt(owner: &mut OwnedRun, session: &Path, kind: &str) -> Result<PathBuf, PyError> {
    if !matches!(kind, "prepared" | "snapshot" | "build") {
        return Err(artifact("Unknown attempt stage"));
    }
    run_artifacts::safe_file(session, true)?;
    if !resolve(session)?.starts_with(resolve(&owner.root.join("sessions"))?) {
        return Err(artifact("Attempt escaped owned sessions"));
    }
    let token = owner.store.uuid4();
    let Some(mut children) = owner
        .record
        .as_ref()
        .and_then(|value| value["children"].as_object())
        .cloned()
    else {
        return Err(PyError::new(
            "SessionError",
            "error_run_state: ownership/authorization required",
        ));
    };
    children.insert(format!("{kind}_attempt"), json!(token));
    owner.update(&Map::from_iter([(
        "children".into(),
        Value::Object(children),
    )]))?;
    let parent = session.join(format!("{kind}-attempts"));
    pyos::mkdir(&parent, true)?;
    let root = parent.join(token);
    fs::create_dir(&root).map_err(|error| pyos::os_error(&error, pyos::Call::Win, &[&root]))?;
    publish(
        &root.join("attempt-owner.json"),
        &json!({"schema": 1, "run_id": owner.run_id, "stage": kind}),
    )?;
    Ok(root)
}

pub fn publish_snapshot(
    owner: &mut OwnedRun,
    session: &Path,
    apks: &Value,
    producer: Option<&Value>,
) -> Result<(), PyError> {
    Checkpoints::new(owner, session)?;
    let Some(producer) = producer else {
        return Ok(());
    };
    let root = owned_attempt(owner, session, "snapshot")?;
    durable_copy(
        &session.join("recovery-manifest.json"),
        &root.join("source-manifest.json"),
    )?;
    durable_copy(&session.join("pull.json"), &root.join("pull.json"))?;
    let identity = Checkpoints::new(owner, session)?.identity(apks, producer, true)?;
    run_artifacts::publish_receipt(
        &root,
        &identity,
        &owner.run_id,
        "snapshot",
        None,
        None,
        None,
    )?;
    Ok(())
}

/// Verify retained snapshot and build evidence for an authorized data session.
pub struct Checkpoints<'a> {
    owner: &'a OwnedRun,
    session: &'a Path,
}

impl<'a> Checkpoints<'a> {
    pub fn new(owner: &'a OwnedRun, session: &'a Path) -> Result<Self, PyError> {
        let child = owner
            .record
            .as_ref()
            .and_then(|record| record["children"]["data_session"].as_str())
            .unwrap_or_default();
        if session != owner.root.join("sessions").join(child) {
            return Err(PyError::new(
                "SessionError",
                "error_run_state: Checkpoint session is not owned",
            ));
        }
        Ok(Self { owner, session })
    }

    pub fn snapshot(&self) -> Result<Value, PyError> {
        let record = run_artifacts::read_record(&self.session.join("recovery-manifest.json"))?;
        if !record.as_object().is_some_and(|map| {
            map.len() == 3 && map.contains_key("files") && map.contains_key("directories")
        }) || record.get("target") != Some(&self.owner.target)
        {
            return Err(artifact("Snapshot target changed"));
        }
        run_artifacts::verify_manifest(&self.session.join("recovery"), &record["files"], &[])?;
        Ok(record)
    }

    pub fn identity(
        &self,
        apks: &Value,
        producer: &Value,
        snapshot_only: bool,
    ) -> Result<Value, PyError> {
        let snapshot = self.snapshot()?;
        let keep = self.owner.root.join("pristine");
        let mut delta = Map::new();
        for name in ["delta.bin", "delta.pending.bin", "staged-hashes.json"] {
            let path = keep.join(name);
            if pyos::exists(&path)? {
                delta.insert(name.into(), run_artifacts::file_identity(&path)?);
            }
        }
        let record = self.owner.record.as_ref().unwrap();
        let target = &self.owner.target;
        let pull = run_artifacts::read_record(&self.session.join("pull.json"))?;
        run_artifacts::make_input_identity(Inputs {
            target: json!({
                "device": field(target, "serial")?, "android_user": field(target, "android_user")?,
                "package": field(target, "package")?, "provider": "adb",
            }),
            request: json!({
                "action": field(record, "action")?, "language": field(record, "language")?,
                "options": {"fit_only": false, "cycle_assets": [], "normal_manifest": "saved-intent"},
            }),
            game: json!({
                "files": snapshot["files"], "readiness": field(&pull, "data_version")?,
                "directories": snapshot["directories"],
            }),
            apks: apks.clone(),
            delta: if snapshot_only || delta.is_empty() {
                Value::Null
            } else {
                Value::Object(delta)
            },
            translation: json!({"scope": if snapshot_only { "snapshot" } else { "complete-producer" }}),
            producer: producer.clone(),
        })
    }

    fn attempt(&self, kind: &str) -> Option<PathBuf> {
        let record = self.owner.record.as_ref()?;
        let child = record["children"][format!("{kind}_attempt")].as_str()?;
        Some(self.session.join(format!("{kind}-attempts")).join(child))
    }

    fn require_cache(&self) -> Result<(), PyError> {
        if pyos::exists(&self.session.join("cache-invalidated.json"))? {
            return Err(artifact("Resolved cache was invalidated"));
        }
        Ok(())
    }

    pub fn verify_snapshot(&self, apks: &Value, live: &Value) -> Result<Value, PyError> {
        self.require_cache()?;
        let root = self
            .attempt("snapshot")
            .ok_or_else(|| artifact("No committed snapshot receipt"))?;
        let receipt = run_artifacts::verify_receipt(&root, None, None, Some("snapshot"))?;
        if receipt["run_id"] != self.owner.run_id {
            return Err(artifact("Snapshot owner changed"));
        }
        let identity = self.identity(apks, &receipt["identity"]["producer"], true)?;
        if receipt["input_key"] != run_artifacts::identity_key(&identity)? {
            return Err(artifact("Snapshot inputs changed"));
        }
        let saved = self.snapshot()?;
        if run_artifacts::read_record(&root.join("source-manifest.json"))? != saved
            || run_artifacts::read_record(&root.join("pull.json"))?
                != run_artifacts::read_record(&self.session.join("pull.json"))?
            || *live != json!({"files": saved["files"], "directories": saved["directories"]})
        {
            return Err(artifact("Live snapshot source changed"));
        }
        Ok(receipt)
    }

    pub fn build_root(&self) -> Option<PathBuf> {
        self.attempt("build").map(|path| path.join("committed"))
    }

    /// Recreate the mutable build input from retained originals.
    pub fn reset_pristine_input(&self) -> Result<(), PyError> {
        let target = self.session.join(LAYER);
        if pyos::exists(&target)? {
            let resolved = resolve(&target)?;
            let session = resolve(self.session)?;
            if resolved == session || !resolved.starts_with(&session) {
                return Err(artifact("Pristine input escaped its owned session"));
            }
            run_artifacts::tree_manifest(&target, &[])?;
            fs::remove_dir_all(&target)
                .map_err(|error| pyos::os_error(&error, pyos::Call::Win, &[&target]))?;
        }
        pyos::copytree(
            &self.session.join("recovery").join("packages"),
            &target,
            false,
        )
    }

    pub fn publish_build(
        &self,
        root: &Path,
        identity: &Value,
        remove: bool,
    ) -> Result<Value, PyError> {
        let summary = "device_patch_summary.json";
        let manifest = "expected-output-manifest.json";
        let delta = if remove {
            None
        } else {
            Some("delta.pending.bin")
        };
        let refs = json!({"summary": summary, "delta": delta, "manifest": manifest});
        let artifacts =
            run_artifacts::tree_manifest(root, &[run_artifacts::RECEIPT_NAME, manifest])?;
        let mut files = artifacts
            .as_object()
            .expect("tree_manifest returns an object")
            .clone();
        files.shift_remove(summary);
        files.shift_remove("attempt-owner.json");
        if let Some(delta) = delta {
            files.shift_remove(delta);
        }
        publish(&root.join(manifest), &json!({"schema": 1, "files": files}))?;
        run_artifacts::publish_receipt(
            root,
            identity,
            &self.owner.run_id,
            "staged",
            Some(&refs),
            None,
            None,
        )
    }

    pub fn verify_build(&self, identity: &Value) -> Result<(Value, PathBuf), PyError> {
        self.require_cache()?;
        let root = self
            .build_root()
            .ok_or_else(|| artifact("No completed build"))?;
        let receipt = run_artifacts::verify_receipt(&root, Some(identity), None, Some("staged"))?;
        if receipt["run_id"] != self.owner.run_id {
            return Err(artifact("Build owner changed"));
        }
        Ok((
            run_artifacts::read_record(&root.join("device_patch_summary.json"))?,
            root,
        ))
    }
}
