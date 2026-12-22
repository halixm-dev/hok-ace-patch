//! Publish the Windows translation payload from an owned build attempt.

use std::{
    fs,
    path::{Path, PathBuf},
};

use indexmap::IndexMap;
use serde_json::{Value, json};

use crate::{
    adb_device::patch_error,
    build_device_patch::{self, Options},
    catalog_supplement::Supplement,
    device_transaction::{DeviceTransaction, FileTransport, durable_copy, publish},
    game_data_pull::LAYER,
    languages,
    patch_session::{Operation, OwnedRun},
    patch_summary::{count_translated, count_untranslated_graphics, count_untranslated_text},
    pristine_delta::{self, DELTA_NAME, Delta},
    pristine_layer::{check_first_delta, restore_pristine},
    pyos, run_artifacts,
    scan::PyError,
    unity_package_installer::RuntimeStager,
    windows_checkpoints::{Checkpoints, owned_attempt},
};

pub const PENDING_DELTA: &str = "delta.pending.bin";

pub struct TranslationBuild {
    pub attempt: PathBuf,
    pub staged: Option<PathBuf>,
    pub summary: Value,
}

pub struct FreshBuild<'a> {
    pub session: &'a Path,
    pub resources: &'a Path,
    pub normal_apk: &'a Path,
    pub apks: &'a Value,
    pub producer: Option<&'a Value>,
    pub info: Value,
    pub available_space: u64,
}

/// Continue a verified snapshot through staging and file apply. The caller retains
/// the transaction for the normal-APK audit and finalization.
pub fn stage_and_apply<'a, T: FileTransport>(
    owner: &'a mut OwnedRun,
    transport: T,
    request: FreshBuild<'_>,
    host: &mut dyn BuildHost,
) -> Result<(Value, DeviceTransaction<'a, T>), PyError> {
    host.control_boundary()?;
    let session = request.session;
    let info = request.info.clone();
    let (summary, root) = stage_or_reuse(owner, request, host)?;
    host.control_boundary()?;
    let remove = owner
        .record
        .as_ref()
        .is_some_and(|record| record["action"] == "remove");
    let keep = owner.root.join("pristine");
    for phase in ["staged", "applying"] {
        if owner
            .record
            .as_ref()
            .is_some_and(|record| record["lifecycle"] != phase)
        {
            owner.update(&serde_json::Map::from_iter([(
                "lifecycle".into(),
                json!(phase),
            )]))?;
        }
    }
    Ok((
        summary,
        {
            host.apply_start();
            let transaction =
                apply_checkpoint(owner, transport, session, &root, &keep, remove, info)?;
            host.apply_done();
            transaction
        },
    ))
}

/// Verify a retained staging receipt before reuse, or stage again from recovery.
pub fn stage_or_reuse(
    owner: &mut OwnedRun,
    request: FreshBuild<'_>,
    host: &mut dyn BuildHost,
) -> Result<(Value, PathBuf), PyError> {
    if !owner.holds_locks() {
        return Err(patch_error(
            "error_run_state",
            &[("detail", "Build attempt is not owned")],
        ));
    }
    let checkpoints = Checkpoints::new(owner, request.session)?;
    if let Some(producer) = request.producer {
        let identity = checkpoints.identity(request.apks, producer, false)?;
        match checkpoints.verify_build(&identity) {
            Ok(retained) => {
                let key = run_artifacts::identity_key(&identity)?;
                owner.complete_observed(&format!("build_{key}"))?;
                return Ok(retained);
            }
            Err(error)
                if error.class == "ArtifactError"
                    || error.class == "OSError"
                    || matches!(
                        error.detail.as_deref(),
                        Some(crate::scan::PyErrorDetail::Os { .. })
                    ) =>
            {
                ()
            }
            Err(error) => return Err(error),
        }
    }
    stage_fresh(owner, request, host)
}

/// Stage a fresh Install or Remove after the caller audits the APK and snapshot.
pub fn stage_fresh(
    owner: &mut OwnedRun,
    request: FreshBuild<'_>,
    host: &mut dyn BuildHost,
) -> Result<(Value, PathBuf), PyError> {
    if !owner.holds_locks() {
        return Err(patch_error(
            "error_run_state",
            &[("detail", "Build attempt is not owned")],
        ));
    }
    let checkpoints = Checkpoints::new(owner, request.session)?;
    let snapshot = checkpoints.snapshot()?;
    let source_bytes = snapshot["files"]
        .as_object()
        .expect("verified snapshot")
        .values()
        .fold(0_u64, |sum, file| {
            sum.saturating_add(file["size"].as_u64().expect("verified size"))
        });
    let apk_bytes = run_artifacts::file_identity(request.normal_apk)?["size"]
        .as_u64()
        .expect("file size");
    let needed = source_bytes
        .saturating_mul(3)
        .saturating_add(apk_bytes.saturating_mul(2))
        .saturating_add(512 * 1024 * 1024);
    if request.available_space < needed {
        return Err(patch_error(
            "error_work_dir_full",
            &[
                ("path", &owner.root.to_string_lossy()),
                (
                    "free",
                    &format!("{:.1}", request.available_space as f64 / 1024_f64.powi(3)),
                ),
            ],
        ));
    }
    let keep = owner.root.join("pristine");
    checkpoints.reset_pristine_input()?;
    let restored = restore_pristine(owner, request.session, &keep, &request.info, &mut |line| {
        host.log(&line)
    })?;
    let identity = request
        .producer
        .map(|producer| checkpoints.identity(request.apks, producer, false))
        .transpose()?;
    let record = owner.record.as_ref().expect("authorized restore");
    let remove = record["action"] == "remove";
    let key = run_artifacts::identity_key(&identity.clone().unwrap_or_else(|| {
        json!({"snapshot":snapshot,
        "producer":null, "action":record["action"], "language":record["language"]})
    }))?;
    if record["lifecycle"] != "building" {
        owner.update(&serde_json::Map::from_iter([(
            "lifecycle".into(),
            json!("building"),
        )]))?;
    }
    owner.attempt(
        &Operation {
            key: format!("build_{key}"),
            safety: false,
            destructive: false,
        },
        true,
        None,
        |owner, _| {
            let mut foreign_reason = None;
            let mut built = if remove {
                let restored = restored
                    .rebuilt
                    .as_ref()
                    .ok_or_else(|| patch_error("error_no_record_to_remove", &[]))?;
                TranslationBuild {
                    attempt: owned_attempt(owner, request.session, "build")?,
                    staged: None,
                    summary: json!({"packages":[], "removed":restored}),
                }
            } else {
                let built = build_translation(
                    owner,
                    request.session,
                    request.resources,
                    Some(request.normal_apk),
                    host,
                )?;
                if restored.rebuilt.is_none() || !restored.replaced.is_empty() {
                    foreign_reason = check_first_delta(&built.summary, &restored.replaced, &mut |line| {
                        host.log(&line)
                    })?;
                }
                built
            };
            if remove {
                if restored.foreign_base {
                    built.summary["foreign_base"] = json!(true);
                }
            } else if let Some(reason) = foreign_reason {
                built.summary["foreign_base"] = json!(true);
                built.summary["foreign_reason"] = json!(reason);
            } else if restored.foreign_base {
                built.summary["foreign_base"] = json!(true);
            }
            let mut info = request.info;
            if !remove && built.summary.get("foreign_base").and_then(Value::as_bool) == Some(true) {
                info["foreign_base"] = json!(true);
                if let Some(reason) = built.summary.get("foreign_reason") {
                    info["foreign_reason"] = reason.clone();
                }
            }
            let root = Payload {
                owner,
                session: request.session,
                attempt: &built.attempt,
                keep: &keep,
                info,
                remove,
            }
            .publish(
                &built.summary,
                built.staged.as_deref(),
                restored.rebuilt.as_deref().unwrap_or_default(),
                identity.as_ref(),
                &mut |line| host.log(&line),
            )?;
            Ok((built.summary, root))
        },
    )
}

pub trait BuildHost {
    fn control_boundary(&mut self) -> Result<(), PyError>;
    fn start(&mut self, detail: &str);
    fn progress(&mut self, line: &str) -> Result<(), PyError>;
    fn log(&mut self, line: &str);
    fn done(&mut self, detail: &str);

    fn apply_start(&mut self) {}
    fn apply_done(&mut self) {}
}

pub fn build_translation(
    owner: &mut OwnedRun,
    session: &Path,
    resources: &Path,
    normal_apk: Option<&Path>,
    host: &mut dyn BuildHost,
) -> Result<TranslationBuild, PyError> {
    Checkpoints::new(owner, session)?;
    let language = owner
        .record
        .as_ref()
        .and_then(|record| record["language"].as_str())
        .ok_or_else(|| PyError::value("Missing run language"))?;
    let catalog = languages::catalog_dir(resources, language).map_err(PyError::value)?;
    let supplement =
        Supplement::load(&resources.join("catalog_supplement")).map_err(PyError::value)?;
    host.start("1-3 minutes");
    let attempt = owned_attempt(owner, session, "build")?;
    let staged = attempt.join("payload");
    let builder = resources.join("qtsvfs");
    let builder_dir = (builder.join("QtsVFS.dll").is_file()
        && builder.join("QtskDB.dll").is_file())
    .then_some(builder);
    let options = Options {
        apk: normal_apk.map(Path::to_owned),
        builder_dir,
        ..Options::default()
    };
    let mut stopped = None;
    let result = build_device_patch::build_patch(
        &session.join("game"),
        &catalog,
        &attempt.join("scratch"),
        &staged,
        &options,
        &supplement,
        &mut RuntimeStager,
        &mut |line| {
            if stopped.is_none() {
                stopped = host.progress(&line).err();
            }
        },
    );
    if let Some(error) = stopped {
        return Err(error);
    }
    let summary = result?.summary;
    let has_packages = summary["packages"]
        .as_array()
        .is_some_and(|packages| !packages.is_empty());
    if !has_packages {
        host.log("Nothing new to translate (the game is probably already patched).");
    }
    host.done(&build_detail(&summary)?);
    Ok(TranslationBuild {
        attempt,
        staged: has_packages.then_some(staged),
        summary,
    })
}

fn build_detail(summary: &Value) -> Result<String, PyError> {
    let (text, images) = count_translated(summary)?;
    let dropped = count_untranslated_text(summary);
    let skipped = count_untranslated_graphics(summary);
    if [text, images, dropped, skipped] == [0; 4] {
        return Ok("already installed".into());
    }
    let mut detail = format!("{text} text tables, {images} images");
    let mut untranslated = Vec::new();
    for (count, name) in [(dropped, "text table"), (skipped, "image")] {
        if count != 0 {
            untranslated.push(format!(
                "{count} {name}{}",
                if count == 1 { "" } else { "s" }
            ));
        }
    }
    if !untranslated.is_empty() {
        detail.push_str(&format!(", {} left in Chinese", untranslated.join(" and ")));
    }
    Ok(detail)
}

pub struct Payload<'a> {
    pub owner: &'a OwnedRun,
    pub session: &'a Path,
    pub attempt: &'a Path,
    pub keep: &'a Path,
    pub info: Value,
    pub remove: bool,
}

fn create_dir(path: &Path) -> Result<(), PyError> {
    fs::create_dir(path).map_err(|error| pyos::os_error(&error, pyos::Call::Win, &[path]))
}

pub fn read_delta(keep: &Path, name: &str) -> Result<Option<Delta>, PyError> {
    let path = keep.join(name);
    if !path.is_file() {
        return Ok(None);
    }
    pristine_delta::read(&path).map(Some).map_err(|error| {
        if error.class == "DeltaError" {
            patch_error("error_delta_damaged", &[("error", &error.message)])
        } else {
            error
        }
    })
}

pub fn apply_checkpoint<'a, T: FileTransport>(
    owner: &'a mut OwnedRun,
    transport: T,
    session: &Path,
    root: &Path,
    keep: &Path,
    remove: bool,
    info: Value,
) -> Result<DeviceTransaction<'a, T>, PyError> {
    let state = |detail| patch_error("error_run_state", &[("detail", detail)]);
    let checkpoints = Checkpoints::new(owner, session)?;
    if !owner.holds_locks() || checkpoints.build_root().as_deref() != Some(root) {
        return Err(state("Build attempt is not owned"));
    }
    let payload = root.join("payload");
    let manifest = run_artifacts::tree_manifest(&payload, &[])?;
    let mut files: IndexMap<String, Option<PathBuf>> = manifest
        .as_object()
        .expect("payload manifest")
        .keys()
        .map(|name| (name.clone(), Some(payload.join(name))))
        .collect();
    let deletions = run_artifacts::read_record(&root.join("deletions.json"))?;
    let paths = deletions
        .get("paths")
        .and_then(Value::as_array)
        .filter(|_| {
            deletions
                .as_object()
                .is_some_and(|object| object.len() == 2)
                && deletions["schema"] == 1
        })
        .ok_or_else(|| state("Malformed deletion plan"))?;
    for path in paths {
        let name = run_artifacts::relative_path(path)?;
        match files.get(name) {
            Some(Some(_)) => return Err(state("Contradictory output plan")),
            Some(None) => return Err(state("Malformed deletion plan")),
            None => {
                files.insert(name.into(), None);
            }
        }
    }
    let expected = run_artifacts::read_record(&root.join("expected-layer.json"))?;
    let material = session.join("delta-material");
    pyos::mkdir(&material, true)?;
    run_artifacts::safe_file(&material, true)?;
    let pending = if remove {
        let pending = material.join(PENDING_DELTA);
        pristine_delta::write(
            &Delta {
                files: Vec::new(),
                info,
                assets: None,
                bodies: None,
            },
            &pending,
        )?;
        pending
    } else {
        root.join(PENDING_DELTA)
    };
    let delta = pristine_delta::read(&pending)?;
    let record = material.join(pristine_delta::STAGED_HASHES_NAME);
    let old_record = keep.join(pristine_delta::STAGED_HASHES_NAME);
    if old_record.exists() {
        durable_copy(&old_record, &record)?;
    }
    pristine_delta::record_staged_hashes(&record, delta.staged_hashes())?;
    let result_binding = material.join("result-binding.json");
    let receipt = root.join(run_artifacts::RECEIPT_NAME);
    let receipt = receipt
        .exists()
        .then(|| run_artifacts::file_identity(&receipt))
        .transpose()?;
    let relative = root
        .strip_prefix(session)
        .map_err(|_| state("Build attempt is not owned"))?;
    let relative = relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/");
    publish(
        &result_binding,
        &json!({"schema":1, "summary":run_artifacts::file_identity(&root.join("device_patch_summary.json"))?, "receipt":receipt, "root":relative}),
    )?;
    let mut metadata = IndexMap::from([
        ("pending-delta.bin".into(), pending),
        ("new-hashes.json".into(), record),
        ("result-binding.json".into(), result_binding),
    ]);
    for (name, role) in [
        (DELTA_NAME, "old-delta.bin"),
        (PENDING_DELTA, "old-pending.bin"),
        (pristine_delta::STAGED_HASHES_NAME, "old-hashes.json"),
    ] {
        let path = keep.join(name);
        if path.exists() {
            metadata.insert(role.into(), path);
        }
    }
    let mut initial_cycle = 0;
    if let Some(children) = owner
        .record
        .as_ref()
        .and_then(|record| record["children"].as_object())
    {
        for (_, child) in children
            .iter()
            .filter(|(key, _)| key.starts_with("retired_"))
        {
            if !crate::patch_session::is_uuid(child) {
                return Err(state("Retired file action is unresolved"));
            }
            let old = owner
                .root
                .join("sessions")
                .join(child.as_str().unwrap())
                .join("file-transaction.json");
            if !old.exists() {
                continue;
            }
            let saved = run_artifacts::read_record(&old)?;
            let cycle = saved["cycle"]
                .as_u64()
                .and_then(|cycle| cycle.checked_add(1))
                .filter(|_| saved["run_id"] == owner.run_id && saved["phase"] == "rolled_back")
                .ok_or_else(|| state("Retired file action is unresolved"))?;
            initial_cycle = initial_cycle.max(cycle);
        }
    }
    let mut tx = DeviceTransaction::new(owner, transport)?;
    tx.prepare(&files, &metadata, delta.files.is_empty(), initial_cycle)?;
    if expected
        != json!({"schema":1, "files":tx.record.as_ref().expect("prepared transaction")["expected"]})
    {
        return Err(state("Complete output manifest differs"));
    }
    tx.apply()?;
    Ok(tx)
}

impl Payload<'_> {
    pub fn publish(
        self,
        summary: &Value,
        staged: Option<&Path>,
        restored: &[String],
        identity: Option<&Value>,
        log: &mut dyn FnMut(String),
    ) -> Result<PathBuf, PyError> {
        let checkpoints = Checkpoints::new(self.owner, self.session)?;
        let token = self
            .owner
            .record
            .as_ref()
            .map(|record| &record["children"]["build_attempt"])
            .filter(|token| crate::patch_session::is_uuid(token))
            .and_then(Value::as_str);
        if !self.owner.holds_locks()
            || !token.is_some_and(|token| {
                self.attempt == self.session.join("build-attempts").join(token)
            })
        {
            return Err(patch_error(
                "error_run_state",
                &[("detail", "Build attempt is not owned")],
            ));
        }
        run_artifacts::safe_file(self.attempt, true)?;
        let root = self.attempt.join("committed");
        create_dir(&root)?;
        let outputs = root.join("payload");
        create_dir(&outputs)?;
        let mut names = Vec::new();
        if let Some(staged) = staged {
            if staged != self.attempt.join("payload") {
                return Err(patch_error(
                    "error_run_state",
                    &[("detail", "Staged payload is not owned")],
                ));
            }
            names = pristine_delta::package_files(staged)?;
            for name in &names {
                run_artifacts::relative_path(&json!(name))?;
                let source = staged.join(name);
                run_artifacts::safe_file(&source, false)?;
                let target = outputs.join(name);
                pyos::mkdir(target.parent().expect("output parent"), true)?;
                run_artifacts::replace_file(&source, &target)?;
            }
        }
        let layer = self.session.join(LAYER);
        let delta = if names.is_empty() {
            Delta {
                files: Vec::new(),
                info: self.info,
                assets: None,
                bodies: None,
            }
        } else {
            pristine_delta::make(&layer, &outputs, Some(self.info), true)?
        };
        if !self.remove {
            pristine_delta::write(&delta, &root.join(PENDING_DELTA))?;
        }
        let mut deletions = Vec::new();
        for name in restored {
            run_artifacts::relative_path(&json!(name))?;
            if names.contains(name) {
                continue;
            }
            let source = layer.join(name);
            if source.exists() {
                let target = outputs.join(name);
                pyos::mkdir(target.parent().expect("restore parent"), true)?;
                durable_copy(&source, &target)?;
                continue;
            }
            let original =
                run_artifacts::file_identity(&self.session.join("recovery/packages").join(name))?;
            let candidates = [
                read_delta(self.keep, DELTA_NAME)?,
                read_delta(self.keep, PENDING_DELTA)?,
            ];
            if !candidates.iter().flatten().any(|saved| {
                saved.entry(name).is_some_and(|entry| {
                    entry.created()
                        && original
                            == json!({"size":entry.staged_size, "sha256":entry.staged_sha256})
                })
            }) {
                log(format!(
                    "  {name}: removing it is not proven by a saved delta"
                ));
                return Err(patch_error("error_files_changed", &[]));
            }
            deletions.push(name);
        }
        let snapshot = checkpoints.snapshot()?;
        let original = snapshot["files"].as_object().expect("verified snapshot");
        let mut expected = original.clone();
        let manifest = run_artifacts::tree_manifest(&outputs, &[])?;
        for (name, item) in manifest.as_object().expect("payload manifest") {
            expected.insert(format!("packages/{name}"), item.clone());
        }
        for name in &deletions {
            expected.shift_remove(&format!("packages/{name}"));
        }
        if expected != *original {
            expected.retain(|name, _| !name.starts_with("Watchdog/"));
        }
        deletions.sort_unstable();
        publish(
            &root.join("deletions.json"),
            &json!({"schema":1, "paths":deletions}),
        )?;
        publish(
            &root.join("expected-layer.json"),
            &json!({"schema":1, "files":expected}),
        )?;
        publish(&root.join("device_patch_summary.json"), summary)?;
        if let Some(identity) = identity.filter(|_| self.remove || !delta.files.is_empty()) {
            checkpoints.publish_build(&root, identity, self.remove)?;
        } else {
            publish(
                &root.join("fresh-only.json"),
                &json!({"schema":1, "reusable":false}),
            )?;
        }
        Ok(root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        patch_session::{Env, PACKAGE, RunStore, SystemEnv},
        windows_checkpoints::owned_attempt,
    };
    use std::sync::Arc;

    struct FixturePhone(PathBuf, std::cell::Cell<bool>);

    impl FileTransport for &FixturePhone {
        fn inventory(&mut self, _: &str) -> Result<Value, PyError> {
            if self.1.get() {
                return Err(PyError::new("TimeoutExpired", "fixture disconnected"));
            }
            Ok(json!({"files": run_artifacts::tree_manifest(&self.0, &[])?,
                "directories": ["Watchdog", "packages", "packages/1"]}))
        }

        fn write(
            &mut self,
            _: &str,
            name: &str,
            source: &Path,
            before: &Value,
            after: &Value,
        ) -> Result<(), PyError> {
            assert_eq!(&self.inventory("")?["files"][name], before);
            fs::copy(source, self.0.join(name)).unwrap();
            assert_eq!(&self.inventory("")?["files"][name], after);
            if source.ends_with("recovery/packages/1/1.info") {
                self.1.set(true);
                return Err(PyError::new("TimeoutExpired", "fixture disconnected"));
            }
            Ok(())
        }

        fn remove(&mut self, _: &str, name: &str, before: &Value) -> Result<(), PyError> {
            assert_eq!(&self.inventory("")?["files"][name], before);
            fs::remove_file(self.0.join(name)).unwrap();
            Ok(())
        }

        fn clear_temp(&mut self, _: &str, _: &str) -> Result<(), PyError> {
            Ok(())
        }

        fn directories(&mut self, _: &str, names: &[Value]) -> Result<(), PyError> {
            for name in names {
                fs::create_dir_all(self.0.join(name.as_str().unwrap())).unwrap();
            }
            Ok(())
        }
    }

    #[test]
    fn dropped_assets_are_reported_even_when_nothing_is_staged() {
        assert_eq!(
            build_detail(&json!({"packages":[]})).unwrap(),
            "already installed"
        );
        let summary = json!({"packages":[], "text_skipped":[{"dropped_count":1}], "graphics_skipped":[{"skipped_count":2}]});
        assert_eq!(
            build_detail(&summary).unwrap(),
            "0 text tables, 0 images, 1 text table and 2 images left in Chinese"
        );
    }

    #[test]
    fn restored_file_is_published_without_creating_a_translation_delta() {
        assert_restored_file_rolls_back(true);
    }

    #[test]
    fn withdrawn_continuation_rolls_back_verified_payload_before_finalization() {
        assert_restored_file_rolls_back(false);
    }

    fn assert_restored_file_rolls_back(stop_requested: bool) {
        let work = std::env::temp_dir().join(format!("hokace-payload-{}", SystemEnv.uuid4()));
        fs::create_dir(&work).unwrap();
        let store = Arc::new(RunStore::new(&work.join("state"), Arc::new(SystemEnv)).unwrap());
        let target = json!({"serial":"fixture", "android_user":0, "package":PACKAGE});
        let mut owner = OwnedRun::new(&store, &work, &target, None).unwrap();
        owner.authorize("translate", "en").unwrap();
        let child = SystemEnv.uuid4();
        owner
            .update(
                json!({"children":{"data_session":child}})
                    .as_object()
                    .unwrap(),
            )
            .unwrap();
        let session = owner.root.join("sessions").join(child);
        let recovery = session.join("recovery");
        let layer = session.join(LAYER);
        for dir in [
            &recovery.join("Watchdog"),
            &recovery.join("packages/1"),
            &layer.join("1"),
        ] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(recovery.join("Watchdog/state"), b"old watchdog").unwrap();
        fs::write(recovery.join("packages/1/1.info"), b"translated").unwrap();
        fs::write(layer.join("1/1.info"), b"original").unwrap();
        let snapshot = json!({"target":target, "directories":["Watchdog", "packages", "packages/1"],
            "files":run_artifacts::tree_manifest(&recovery, &[]).unwrap()});
        publish(&session.join("recovery-manifest.json"), &snapshot).unwrap();
        let attempt = owned_attempt(&mut owner, &session, "build").unwrap();
        let root = Payload {
            owner: &owner,
            session: &session,
            attempt: &attempt,
            keep: &work,
            info: json!({}),
            remove: false,
        }
        .publish(
            &json!({"packages":{}}),
            None,
            &["1/1.info".into()],
            None,
            &mut |_| (),
        )
        .unwrap();
        let expected = run_artifacts::read_record(&root.join("expected-layer.json")).unwrap();
        assert_eq!(expected["files"].as_object().unwrap().len(), 1);
        assert_eq!(
            expected["files"]["packages/1/1.info"],
            run_artifacts::file_identity(&layer.join("1/1.info")).unwrap()
        );
        assert_eq!(
            fs::read(root.join("payload/1/1.info")).unwrap(),
            b"original"
        );
        assert!(root.join("fresh-only.json").is_file());
        assert!(
            pristine_delta::read(&root.join(PENDING_DELTA))
                .unwrap()
                .files
                .is_empty()
        );
        let phone = FixturePhone(work.join("phone"), std::cell::Cell::new(false));
        for name in ["Watchdog/state", "packages/1/1.info"] {
            let path = phone.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::copy(recovery.join(name), path).unwrap();
        }
        let hashes = session.join("fixture-hashes.json");
        publish(&hashes, &json!({"schema":1, "sha256":[]})).unwrap();
        let mut tx = DeviceTransaction::new(&mut owner, &phone).unwrap();
        tx.prepare(
            &IndexMap::from([("1/1.info".into(), Some(root.join("payload/1/1.info")))]),
            &IndexMap::from([
                ("pending-delta.bin".into(), root.join(PENDING_DELTA)),
                ("new-hashes.json".into(), hashes),
            ]),
            true,
            0,
        )
        .unwrap();
        tx.apply().unwrap();
        assert_eq!(
            fs::read(phone.0.join("packages/1/1.info")).unwrap(),
            b"original"
        );
        assert!(!phone.0.join("Watchdog/state").exists());
        drop(tx);
        owner
            .update(
                json!({"continuation":false, "stop_requested":stop_requested})
                    .as_object()
                    .unwrap(),
            )
            .unwrap();
        let mut tx = DeviceTransaction::new(&mut owner, &phone).unwrap();
        let error = tx
            .finalize(&work.join("pristine"), |_| {
                panic!("normal install before rollback")
            })
            .unwrap_err();
        assert!(
            error.message.contains("rollback before finalization"),
            "{error:?}"
        );
        assert_eq!(tx.rollback().unwrap_err().class, "TimeoutExpired");
        assert_eq!(tx.record.as_ref().unwrap()["phase"], "rollback");
        assert_eq!(
            tx.record.as_ref().unwrap()["intents"]["packages/1/1.info"]["ack"],
            false
        );
        assert_eq!(
            fs::read(phone.0.join("packages/1/1.info")).unwrap(),
            b"translated"
        );
        drop(tx);
        phone.1.set(false);
        let mut tx = DeviceTransaction::new(&mut owner, &phone).unwrap();
        tx.rollback().unwrap();
        assert_eq!(tx.record.as_ref().unwrap()["phase"], "rolled_back");
        assert_eq!(
            run_artifacts::tree_manifest(&phone.0, &[]).unwrap(),
            snapshot["files"]
        );
        drop(tx);
        drop(owner);
        fs::remove_dir_all(work).unwrap();
    }
}
