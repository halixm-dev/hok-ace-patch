//! Retained journal and durable local writes for the Windows device transaction.

use std::{
    collections::BTreeSet,
    fs::{File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

use indexmap::IndexMap;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    patch_session::{ApkJournal, Env, OwnedRun, SystemEnv, is_uuid},
    pristine_delta,
    pyos::{self, Call},
    run_artifacts,
    scan::PyError,
    windows_checkpoints::{Checkpoints, active_delta_identity},
};

pub const MAX_FILES: usize = 8192;
const PHASES: &[&str] = &[
    "prepared",
    "applying",
    "rollback",
    "rolled_back",
    "payload_verified",
    "finalizing",
    "finalized",
];
const METADATA: &[&str] = &[
    "old-delta.bin",
    "old-pending.bin",
    "pending-delta.bin",
    "old-hashes.json",
    "new-hashes.json",
    "result-binding.json",
];

fn state(detail: &str) -> PyError {
    PyError::new("SessionError", format!("error_run_state: {detail}"))
}

pub(crate) fn path(name: &str) -> Result<(), PyError> {
    run_artifacts::relative_path(&json!(name))?;
    let tail = name.strip_prefix("Watchdog/").or_else(|| {
        let (package, tail) = name.strip_prefix("packages/")?.split_once('/')?;
        (!package.is_empty() && package.bytes().all(|byte| byte.is_ascii_digit())).then_some(tail)
    });
    if name.len() > 512
        || !tail.is_some_and(|tail| {
            !tail.is_empty()
                && tail
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_./-".contains(&byte))
        })
        || name.split('/').any(|part| part.starts_with(".hok-"))
    {
        return Err(state("Unsafe game path"));
    }
    Ok(())
}

fn keys(value: &Value, expected: &[&str]) -> bool {
    value.as_object().is_some_and(|map| {
        map.len() == expected.len() && expected.iter().all(|key| map.contains_key(*key))
    })
}

/// Check that a persisted journal belongs to the current run and binds every write.
pub fn validate_journal(
    record: &Value,
    run_id: &str,
    target: &Value,
    session: &str,
) -> Result<(), PyError> {
    if !keys(
        record,
        &[
            "schema",
            "run_id",
            "target",
            "session",
            "phase",
            "original",
            "directories",
            "expected",
            "sources",
            "intents",
            "metadata",
            "remove_delta",
            "cycle",
        ],
    ) || !matches!(record["schema"], Value::Bool(true)) && record["schema"].as_f64() != Some(1.0)
        || record["run_id"] != run_id
        || record["target"] != *target
        || record["session"] != session
        || !record["phase"]
            .as_str()
            .is_some_and(|phase| PHASES.contains(&phase))
        || !record["remove_delta"].is_boolean()
        || !record["cycle"].as_u64().is_some_and(|cycle| cycle <= 32)
    {
        return Err(state("Invalid file transaction"));
    }
    let original = &record["original"];
    let expected = &record["expected"];
    for manifest in [original, expected] {
        run_artifacts::validate_manifest(manifest)?;
        let entries = manifest.as_object().expect("validated manifest");
        if entries.len() > MAX_FILES {
            return Err(state("Too many transaction files"));
        }
        for name in entries.keys() {
            path(name)?;
        }
    }
    let (Some(sources), Some(intents), Some(directories)) = (
        record["sources"].as_object(),
        record["intents"].as_object(),
        record["directories"].as_array(),
    ) else {
        return Err(state("Invalid transaction file set"));
    };
    if directories.len() > MAX_FILES
        || intents
            .keys()
            .any(|name| original.get(name).is_none() && expected.get(name).is_none())
    {
        return Err(state("Invalid transaction file set"));
    }
    for (name, source) in sources {
        path(name)?;
        run_artifacts::relative_path(source)?;
        if expected.get(name).is_none() {
            return Err(state("Unbound staged source"));
        }
    }
    for directory in directories {
        let Some(name) = directory.as_str() else {
            let kind = pyos::type_name(directory);
            let message = if directory.is_object() || directory.is_array() {
                format!("unhashable type: '{kind}'")
            } else {
                format!("unsupported operand type(s) for +: '{kind}' and 'str'")
            };
            return Err(PyError::new("TypeError", message));
        };
        if !matches!(name, "packages" | "Watchdog") {
            path(&format!("{name}/placeholder"))?;
        }
    }
    for (name, intent) in intents {
        if !keys(intent, &["direction", "before", "after", "ack"])
            || !matches!(intent["direction"].as_str(), Some("apply" | "rollback"))
            || !intent["ack"].is_boolean()
        {
            return Err(state("Invalid write intent"));
        }
        let before = &intent["before"];
        let after = &intent["after"];
        for identity in [before, after] {
            if !identity.is_null() {
                run_artifacts::validate_manifest(&json!({"file": identity}))?;
            }
        }
        let allowed = [&original[name], &expected[name]];
        if !allowed.contains(&before) || !allowed.contains(&after) {
            return Err(state("Write intent exceeds transaction"));
        }
    }
    let metadata = &record["metadata"];
    run_artifacts::validate_manifest(metadata)?;
    if metadata
        .as_object()
        .expect("validated manifest")
        .keys()
        .any(|name| !METADATA.contains(&name.as_str()))
        || metadata.get("pending-delta.bin").is_none()
        || metadata.get("new-hashes.json").is_none()
    {
        return Err(state("Unexpected retained metadata"));
    }
    Ok(())
}

/// Re-read published bytes and check them against the retained pre-finalization evidence.
pub fn verify_final_metadata(record: &Value, keep: &Path) -> Result<(), PyError> {
    let metadata = &record["metadata"];
    if run_artifacts::file_identity(&keep.join("staged-hashes.json"))?
        != metadata["new-hashes.json"]
    {
        return Err(state("Staged-hash publication differs"));
    }
    if pyos::exists(&keep.join("delta.pending.bin"))? {
        return Err(state("Pending delta was not retired"));
    }
    let delta = keep.join("delta.bin");
    if pyos::truthy(&record["remove_delta"]) {
        if pyos::exists(&delta)? {
            return Err(state("Delta removal did not persist"));
        }
    } else if run_artifacts::file_identity(&delta)? != metadata["pending-delta.bin"] {
        return Err(state("Delta publication differs"));
    }
    Ok(())
}

fn files_changed(detail: impl std::fmt::Display) -> PyError {
    PyError::new("SessionError", format!("error_files_changed: {detail}"))
}

/// Classify a fresh inventory against a validated journal before any mutation.
pub fn reconcile_inventory(record: &Value, live: &Value) -> Result<Value, PyError> {
    let original = record["original"]
        .as_object()
        .ok_or_else(|| state("Invalid file transaction"))?;
    let expected = record["expected"]
        .as_object()
        .ok_or_else(|| state("Invalid file transaction"))?;
    let live = live
        .as_object()
        .ok_or_else(|| state("Invalid phone inventory"))?;
    let names: BTreeSet<_> = original.keys().chain(expected.keys()).collect();
    if live.keys().any(|name| !names.contains(name)) {
        return Err(files_changed("Unexpected phone files"));
    }
    let mut result = serde_json::Map::new();
    for name in names {
        let old = original.get(name);
        let new = expected.get(name);
        let actual = live.get(name);
        let result_state = if actual == old {
            "before"
        } else if actual == new {
            if record["intents"].get(name).is_none() {
                return Err(files_changed(format!("Unjournalled change: {name}")));
            }
            "after"
        } else {
            return Err(files_changed(format!("External change: {name}")));
        };
        result.insert(name.clone(), json!(result_state));
    }
    Ok(Value::Object(result))
}

/// The transport reads an inventory under the same device lock as the Android patcher.
pub trait FileTransport {
    fn bind_target(&mut self, _target: &Value) -> Result<(), PyError> {
        Ok(())
    }
    fn inventory(&mut self, session: &str) -> Result<Value, PyError>;
    fn write(
        &mut self,
        session: &str,
        name: &str,
        source: &Path,
        before: &Value,
        after: &Value,
    ) -> Result<(), PyError>;
    fn remove(&mut self, session: &str, name: &str, before: &Value) -> Result<(), PyError>;
    fn clear_temp(&mut self, session: &str, name: &str) -> Result<(), PyError>;
    fn directories(&mut self, session: &str, names: &[Value]) -> Result<(), PyError>;
}

/// Owned, locally validated recovery material and its device transport.
pub struct DeviceTransaction<'a, T> {
    owner: &'a mut OwnedRun,
    transport: T,
    pub session: String,
    pub directory: PathBuf,
    pub record: Option<Value>,
}

/// APK operations use the transaction's bound device, including during recovery.
pub trait FinalizationApks<T> {
    fn installed_identity(&mut self, transport: &mut T) -> Result<Option<Value>, PyError>;
    fn ensure_access(
        &mut self,
        owner: &mut OwnedRun,
        transport: &mut T,
        operation: &str,
    ) -> Result<(), PyError>;
    fn ensure_normal(
        &mut self,
        owner: &mut OwnedRun,
        transport: &mut T,
        operation: &str,
    ) -> Result<(), PyError>;
}

#[derive(Debug, PartialEq, Eq)]
pub enum Finalization {
    Committed,
    RolledBack,
}

impl<'a, T: FileTransport> DeviceTransaction<'a, T> {
    /// Publish terminal evidence after file and APK verification. The caller holds
    /// its control saver lock and drains queued controls through `persist_control`.
    pub fn publish_completion(
        &mut self,
        result: &Value,
        mut persist_control: impl FnMut(&mut OwnedRun) -> Result<(), PyError>,
    ) -> Result<Value, PyError> {
        let apks = ApkJournal::new(self.owner, false)?;
        let normal = &apks.record["apks"]["normal"];
        let record = self.journal()?;
        let retained = run_artifacts::read_record(&self.directory.join("file-transaction.json"))?;
        validate_journal(
            &retained,
            &self.owner.run_id,
            &self.owner.target,
            &self.session,
        )?;
        if retained != *record {
            return Err(state("File transaction changed before completion"));
        }
        let owner_record = self
            .owner
            .record
            .as_ref()
            .ok_or_else(|| state("Missing run"))?;
        if !self.owner.holds_locks()
            || record["phase"] != "finalized"
            || owner_record["lifecycle"] != "normal_verified"
            || normal["debuggable"] != false
            || normal["package"] != self.owner.target["package"]
            || !is_uuid(&owner_record["children"]["apk_session"])
        {
            return Err(state("Completion lacks transaction or APK proof"));
        }
        let build_root = Checkpoints::new(self.owner, &self.directory)?
            .build_root()
            .ok_or_else(|| state("Completion lacks build attempt"))?;
        let build_receipt = build_root.join(run_artifacts::RECEIPT_NAME);
        let (identity, build_receipt) = if pyos::exists(&build_receipt)? {
            let proof = run_artifacts::verify_receipt(&build_root, None, None, Some("staged"))?;
            if proof["run_id"] != self.owner.run_id {
                return Err(state("Build owner changed"));
            }
            (
                proof["identity"].clone(),
                run_artifacts::file_identity(&build_receipt)?,
            )
        } else {
            (Value::Null, Value::Null)
        };
        let keep = self.owner.root.join("pristine");
        verify_final_metadata(record, &keep)?;
        let delta = active_delta_identity(&keep)?;
        let installed_key = if identity.is_null() {
            None
        } else {
            Some(run_artifacts::installed_state_key(
                &identity,
                &record["expected"],
                normal,
                &delta,
            )?)
        };
        let mut receipt = json!({"schema":2, "run_id":self.owner.run_id, "target":self.owner.target,
            "action":owner_record["action"], "language":owner_record["language"], "outcome":null,
            "files":record["expected"], "normal":normal, "metadata":record["metadata"], "result":result,
            "identity":identity, "delta":delta, "apk_session":owner_record["children"]["apk_session"],
            "installed_key":installed_key, "build_receipt":build_receipt});
        let marker = self.directory.join("completion-receipt.json");
        let stopped = OwnedRun::winding_down;
        persist_control(self.owner)?;
        let first_stop = stopped(self.owner);
        receipt["outcome"] = json!(if first_stop {
            "stopped_consistent"
        } else {
            "verified_complete"
        });
        publish(&marker, &receipt)?;
        persist_control(self.owner)?;
        let final_stop = first_stop || stopped(self.owner);
        if final_stop && !first_stop {
            receipt["outcome"] = json!("stopped_consistent");
            publish(&marker, &receipt)?;
        }
        self.owner.update(
            json!({"lifecycle":if final_stop { "cancelled" } else { "finalized" }})
                .as_object()
                .expect("phase object"),
        )?;
        publish_retention(self.owner, &self.directory)?;
        Ok(receipt)
    }

    /// Complete the file and APK proof. Terminal session publication follows separately.
    pub fn finish(
        &mut self,
        access: &Value,
        normal: &Value,
        apks: &mut dyn FinalizationApks<T>,
    ) -> Result<Finalization, PyError> {
        let record = self.journal()?;
        let phase = record["phase"].as_str().unwrap_or_default().to_owned();
        if !matches!(
            phase.as_str(),
            "payload_verified" | "finalizing" | "finalized"
        ) {
            return Err(state("Payload is not verified"));
        }
        if access["debuggable"] != true
            || normal["debuggable"] != false
            || access["package"] != normal["package"]
        {
            return Err(state("Invalid finalization APK identities"));
        }
        let cycle = record["cycle"].as_u64().expect("validated cycle");
        if apks.installed_identity(&mut self.transport)?.as_ref() != Some(access) {
            apks.ensure_access(self.owner, &mut self.transport, "final_audit")?;
            if apks.installed_identity(&mut self.transport)?.as_ref() != Some(access) {
                return Err(state("Access APK identity differs"));
            }
        }
        let stopped = OwnedRun::winding_down;
        let phase_update = |owner: &mut OwnedRun, phase: &str| {
            if owner
                .record
                .as_ref()
                .is_some_and(|record| record["lifecycle"] != phase)
            {
                owner.update(
                    json!({"lifecycle":phase})
                        .as_object()
                        .expect("phase object"),
                )?;
            }
            Ok::<(), PyError>(())
        };
        if self
            .owner
            .record
            .as_ref()
            .is_some_and(|record| record["lifecycle"] != "normal_verified")
        {
            phase_update(self.owner, "payload_verified")?;
        }
        let mut verify_normal = |owner: &mut OwnedRun, transport: &mut T, key: &str| {
            apks.ensure_normal(owner, transport, key)?;
            if apks.installed_identity(transport)?.as_ref() != Some(normal) {
                return Err(state("Normal APK identity differs"));
            }
            phase_update(owner, "normal_verified")
        };
        if phase == "payload_verified" && stopped(self.owner) {
            // The first access proof above is already bound to this transaction.
            self.rollback()?;
            verify_normal(
                self.owner,
                &mut self.transport,
                &format!("stop_normal_{cycle}"),
            )?;
            return Ok(Finalization::RolledBack);
        }
        let keep = self.owner.root.join("pristine");
        self.finalize_with_transport(&keep, |owner, transport| {
            verify_normal(owner, transport, &format!("final_normal_{cycle}"))
        })?;
        Ok(Finalization::Committed)
    }

    pub fn prepare(
        &mut self,
        outputs: &IndexMap<String, Option<PathBuf>>,
        metadata: &IndexMap<String, PathBuf>,
        remove_delta: bool,
        initial_cycle: u64,
    ) -> Result<(), PyError> {
        if self.record.is_some() {
            return Err(state("Transaction already prepared"));
        }
        if initial_cycle > 32 {
            return Err(state("Invalid retained operation cycle"));
        }
        let (Some(delta), Some(hashes)) = (
            metadata.get("pending-delta.bin"),
            metadata.get("new-hashes.json"),
        ) else {
            return Err(state("Missing finalization material"));
        };
        let pending = pristine_delta::read(delta).map_err(|error| match error.class {
            "DeltaError" | "ValueError" | "FileNotFoundError" | "PermissionError" | "OSError"
            | "IsADirectoryError" | "NotADirectoryError" => state("Invalid pending delta"),
            _ => error,
        })?;
        if pending.files.is_empty() != remove_delta {
            return Err(state("Delta operation differs from payload"));
        }
        let hashes = run_artifacts::read_record(hashes)?;
        let values = hashes["sha256"].as_array().filter(|values| {
            values.iter().all(|value| {
                value.as_str().is_some_and(|hash| {
                    hash.len() == 64
                        && hash
                            .bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                })
            })
        });
        if !keys(&hashes, &["schema", "sha256"])
            || hashes["schema"] != pristine_delta::SCHEMA && hashes["schema"] != true
            || !values.is_some_and(|values| {
                pending
                    .staged_hashes()
                    .iter()
                    .all(|hash| values.iter().any(|value| value == hash))
            })
        {
            return Err(state("Invalid staged-hash record"));
        }
        let keep = self.owner.root.join("pristine");
        for (name, role) in [
            ("delta.bin", "old-delta.bin"),
            ("delta.pending.bin", "old-pending.bin"),
            ("staged-hashes.json", "old-hashes.json"),
        ] {
            let live = keep.join(name);
            let exists = pyos::exists(&live)?;
            if exists != metadata.contains_key(role)
                || exists
                    && run_artifacts::file_identity(&live)?
                        != run_artifacts::file_identity(&metadata[role])?
            {
                return Err(state("Old delta metadata differs"));
            }
        }
        let snapshot = run_artifacts::read_record(&self.directory.join("recovery-manifest.json"))?;
        if !keys(&snapshot, &["files", "directories", "target"])
            || snapshot["target"] != self.owner.target
        {
            return Err(state("Unbound recovery material"));
        }
        run_artifacts::verify_manifest(&self.directory.join("recovery"), &snapshot["files"], &[])?;
        if self.transport.inventory(&self.session)?
            != json!({"files": snapshot["files"], "directories": snapshot["directories"]})
        {
            return Err(files_changed("Phone changed after snapshot"));
        }
        let original = snapshot["files"].as_object().expect("verified manifest");
        let mut expected = original.clone();
        let mut sources = serde_json::Map::new();
        for (name, source) in outputs {
            let name = format!("packages/{name}");
            path(&name)?;
            let Some(source) = source else {
                if expected.shift_remove(&name).is_none() {
                    return Err(state("Deletion lacks pre-action bytes"));
                }
                continue;
            };
            let relative = source.strip_prefix(&self.directory).map_err(|_| {
                PyError::value(format!(
                    "{} is outside the transaction directory",
                    source.display()
                ))
            })?;
            sources.insert(
                name.clone(),
                json!(relative.to_string_lossy().replace('\\', "/")),
            );
            expected.insert(name, run_artifacts::file_identity(source)?);
        }
        if expected != *original {
            expected.retain(|name, _| !name.starts_with("Watchdog/"));
        }
        for entry in &pending.files {
            if expected.get(&format!("packages/{}", entry.path))
                != Some(&json!({
                    "size": entry.staged_size, "sha256": entry.staged_sha256,
                }))
            {
                return Err(state("Pending delta differs from expected output"));
            }
        }
        let retained = self.directory.join("transaction-meta");
        pyos::mkdir(&retained, true)?;
        for (name, source) in metadata {
            run_artifacts::relative_path(&json!(name))?;
            durable_copy(source, &retained.join(name))?;
        }
        self.record = Some(json!({
            "schema": 1, "run_id": self.owner.run_id, "target": self.owner.target,
            "session": self.session, "phase": "prepared", "original": original,
            "directories": snapshot["directories"], "expected": expected, "sources": sources,
            "intents": {}, "metadata": run_artifacts::tree_manifest(&retained, &[])?,
            "remove_delta": remove_delta, "cycle": initial_cycle,
        }));
        self.save(json!({}))?;
        self.reserve_retry_slots()
    }
    fn journal(&self) -> Result<&Value, PyError> {
        self.record
            .as_ref()
            .ok_or_else(|| state("Invalid file transaction"))
    }

    fn save(&mut self, changes: Value) -> Result<(), PyError> {
        let record = self
            .record
            .as_mut()
            .and_then(Value::as_object_mut)
            .ok_or_else(|| state("Invalid file transaction"))?;
        record.extend(changes.as_object().expect("journal changes").clone());
        let record = self.journal()?;
        validate_journal(
            record,
            &self.owner.run_id,
            &self.owner.target,
            &self.session,
        )?;
        publish(&self.directory.join("file-transaction.json"), record)
    }

    fn names(&self) -> Result<Vec<String>, PyError> {
        let record = self.journal()?;
        let mut names: Vec<_> = ["original", "expected"]
            .iter()
            .flat_map(|field| {
                record[*field]
                    .as_object()
                    .expect("validated journal")
                    .keys()
                    .cloned()
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        names.sort_by(|a, b| {
            a.starts_with("Watchdog/")
                .cmp(&b.starts_with("Watchdog/"))
                .then(a.cmp(b))
        });
        Ok(names)
    }

    fn retry_key(&self, name: &str, direction: &str) -> Result<String, PyError> {
        let digest = Sha256::digest(name.as_bytes());
        let prefix: String = digest[..12]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        Ok(format!(
            "files_{}_{direction}_{prefix}",
            self.journal()?["cycle"]
        ))
    }

    fn reserve_retry_slots(&self) -> Result<(), PyError> {
        let record = self.journal()?;
        let mut keys = BTreeSet::from(["files_apply".to_owned()]);
        if let Some(retry) = self
            .owner
            .record
            .as_ref()
            .and_then(|record| record["retry"].as_object())
        {
            keys.extend(retry.keys().cloned());
        }
        for name in self.names()? {
            if record["original"][&name] != record["expected"][&name] {
                for direction in ["apply", "rollback"] {
                    keys.insert(self.retry_key(&name, direction)?);
                }
            }
        }
        if keys.len() > 256 {
            return Err(state("Too many writes for retained retry journal"));
        }
        Ok(())
    }

    fn set_intent(&mut self, name: &str, value: Value) -> Result<(), PyError> {
        let mut intents = self.journal()?["intents"].clone();
        intents[name] = value;
        self.save(json!({"intents": intents}))
    }

    fn live_file(&mut self, name: &str) -> Result<Value, PyError> {
        Ok(self.transport.inventory(&self.session)?["files"][name].clone())
    }

    fn change(
        &mut self,
        name: &str,
        desired: &Value,
        source: &Path,
        direction: &str,
    ) -> Result<(), PyError> {
        let actual = self.live_file(name)?;
        if actual == *desired {
            let mut intent = self.journal()?["intents"][name].clone();
            if intent["direction"] == direction
                && intent["after"] == *desired
                && intent["ack"] == false
            {
                self.owner
                    .complete_observed(&self.retry_key(name, direction)?)?;
                intent["ack"] = true.into();
                self.set_intent(name, intent)?;
            }
            return Ok(());
        }
        let key = self.retry_key(name, direction)?;
        let mut intent =
            json!({"direction": direction, "before": actual, "after": desired, "ack": false});
        self.set_intent(name, intent.clone())?;
        self.owner
            .begin_attempt(&key, false, direction == "rollback")?;
        let operation = self
            .transport
            .clear_temp(&self.session, name)
            .and_then(|()| {
                if desired.is_null() {
                    self.transport.remove(&self.session, name, &actual)
                } else {
                    self.transport
                        .write(&self.session, name, source, &actual, desired)
                }
            });
        if let Err(error) = operation
            && self.live_file(name)? != *desired
        {
            self.owner
                .record_failure(&key, "file operation interrupted")?;
            return Err(error);
        }
        if self.live_file(name)? != *desired {
            return Err(files_changed("Live read-back differs"));
        }
        self.owner.complete_attempt(&key, true)?;
        intent["ack"] = true.into();
        self.set_intent(name, intent)
    }

    pub fn audit(&mut self) -> Result<(), PyError> {
        self.verify_material(true)?;
        if self.transport.inventory(&self.session)?["files"] != self.journal()?["expected"] {
            return Err(files_changed("Complete applied layer differs"));
        }
        Ok(())
    }

    pub fn apply(&mut self) -> Result<(), PyError> {
        if !matches!(
            self.journal()?["phase"].as_str(),
            Some("prepared" | "payload_verified")
        ) {
            return Err(state("Cannot apply transaction phase"));
        }
        self.reconcile()?;
        self.verify_material(true)?;
        self.reserve_retry_slots()?;
        if self.journal()?["phase"] == "payload_verified" {
            return self.audit();
        }
        self.owner.begin_attempt("files_apply", false, false)?;
        self.save(json!({"phase": "applying"}))?;
        for name in self.names()? {
            if self.owner.winding_down() {
                return Err(state("Stop requested; rollback required"));
            }
            self.reconcile()?;
            let record = self.journal()?;
            let desired = record["expected"][&name].clone();
            let source = match record["sources"][&name].as_str() {
                Some(source) => self.directory.join(source),
                None => self.directory.join("recovery").join(&name),
            };
            self.change(&name, &desired, &source, "apply")?;
            self.transport.clear_temp(&self.session, &name)?;
        }
        self.audit()?;
        self.save(json!({"phase": "payload_verified"}))
    }

    pub fn rollback(&mut self) -> Result<(), PyError> {
        if matches!(
            self.journal()?["phase"].as_str(),
            Some("finalizing" | "finalized")
        ) {
            return Err(state("Finalization must reconcile forward"));
        }
        self.reconcile()?;
        self.save(json!({"phase": "rollback"}))?;
        let directories = self.journal()?["directories"]
            .as_array()
            .expect("validated journal")
            .clone();
        self.transport.directories(&self.session, &directories)?;
        for name in self.names()? {
            self.reconcile()?;
            let desired = self.journal()?["original"][&name].clone();
            let source = self.directory.join("recovery").join(&name);
            self.change(&name, &desired, &source, "rollback")?;
            self.transport.clear_temp(&self.session, &name)?;
        }
        let live = self.transport.inventory(&self.session)?;
        if live["files"] != self.journal()?["original"]
            || !directories.iter().all(|name| {
                live["directories"]
                    .as_array()
                    .is_some_and(|actual| actual.contains(name))
            })
        {
            return Err(files_changed("Rollback layer differs"));
        }
        self.save(json!({"phase": "rolled_back"}))
    }

    pub fn reapply(&mut self) -> Result<(), PyError> {
        if self.journal()?["phase"] != "rolled_back" || self.owner.winding_down() {
            return Err(state("Reapply requires verified rollback and continuation"));
        }
        self.reconcile()?;
        if self.transport.inventory(&self.session)?["files"] != self.journal()?["original"] {
            return Err(files_changed("Reapply source differs"));
        }
        let retry = &self.owner.record.as_ref().expect("owned run")["retry"]["files_apply"];
        if retry["attempts"].as_u64().unwrap_or_default() >= 2 || pyos::truthy(&retry["completed"])
        {
            return Err(PyError::new("SessionError", "error_run_retry: files_apply"));
        }
        let cycle = self.journal()?["cycle"].as_u64().expect("validated cycle") + 1;
        self.save(json!({"phase": "prepared", "cycle": cycle, "intents": {}}))?;
        self.apply()
    }

    /// Audit while access is available, verify normal, then publish delta metadata.
    pub fn finalize(
        &mut self,
        keep: &Path,
        verify_normal: impl FnOnce(&mut OwnedRun) -> Result<(), PyError>,
    ) -> Result<(), PyError> {
        self.finalize_with_transport(keep, |owner, _| verify_normal(owner))
    }

    /// The Windows caller can use the same bound transport for the APK audit and reinstall.
    pub fn finalize_with_transport(
        &mut self,
        keep: &Path,
        verify_normal: impl FnOnce(&mut OwnedRun, &mut T) -> Result<(), PyError>,
    ) -> Result<(), PyError> {
        let phase = self.journal()?["phase"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        if !matches!(
            phase.as_str(),
            "payload_verified" | "finalizing" | "finalized"
        ) {
            return Err(state("Payload is not verified"));
        }
        let stopped = |owner: &OwnedRun| phase == "payload_verified" && owner.winding_down();
        if stopped(self.owner) {
            return Err(state("Stop requires rollback before finalization"));
        }
        self.audit()?;
        verify_normal(self.owner, &mut self.transport)?;
        if stopped(self.owner) {
            return Err(state("Stop during normal install requires rollback"));
        }
        if keep != self.owner.root.join("pristine") {
            return Err(state("Wrong delta destination"));
        }
        run_artifacts::safe_file(&self.owner.root, true)?;
        if pyos::exists(keep)? {
            run_artifacts::safe_file(keep, true)?;
        } else {
            std::fs::create_dir(keep)
                .map_err(|error| pyos::os_error(&error, Call::Win, &[keep]))?;
        }
        let record = self.journal()?;
        let remove = record["remove_delta"] == true;
        let metadata = &record["metadata"];
        for (name, old_role, new_role) in [
            ("delta.bin", "old-delta.bin", "pending-delta.bin"),
            ("staged-hashes.json", "old-hashes.json", "new-hashes.json"),
            ("delta.pending.bin", "old-pending.bin", "old-pending.bin"),
        ] {
            let path = keep.join(name);
            let actual = if pyos::exists(&path)? {
                run_artifacts::file_identity(&path)?
            } else {
                Value::Null
            };
            let old = &metadata[old_role];
            let new = if name == "delta.bin" && remove {
                &Value::Null
            } else {
                &metadata[new_role]
            };
            let matches_recovery = phase != "payload_verified"
                && (actual == *new || name == "delta.pending.bin" && actual.is_null());
            if actual != *old && !matches_recovery {
                return Err(files_changed("Delta metadata changed externally"));
            }
        }
        if phase == "finalized" {
            verify_final_metadata(record, keep)?;
            let retry = &self.owner.record.as_ref().expect("owned run")["retry"]["files_apply"];
            if !pyos::truthy(
                retry
                    .get("completed")
                    .ok_or_else(|| PyError::key("completed"))?,
            ) {
                self.owner.complete_attempt("files_apply", true)?;
            }
            return Ok(());
        }
        self.save(json!({"phase": "finalizing"}))?;
        let retained = self.directory.join("transaction-meta");
        let delta = keep.join("delta.bin");
        if remove {
            if pyos::exists(&delta)? {
                run_artifacts::replace_file(&delta, &self.directory.join("removed-delta.bin"))?;
            }
        } else {
            durable_copy(&retained.join("pending-delta.bin"), &delta)?;
        }
        durable_copy(
            &retained.join("new-hashes.json"),
            &keep.join("staged-hashes.json"),
        )?;
        let pending = keep.join("delta.pending.bin");
        if pyos::exists(&pending)? {
            run_artifacts::replace_file(&pending, &self.directory.join("retired-pending.bin"))?;
        }
        run_artifacts::sync_directory(keep)?;
        verify_final_metadata(self.journal()?, keep)?;
        self.save(json!({"phase": "finalized"}))?;
        self.owner.complete_attempt("files_apply", true)
    }
    pub fn new(owner: &'a mut OwnedRun, mut transport: T) -> Result<Self, PyError> {
        transport.bind_target(&owner.target)?;
        let session = owner
            .record
            .as_ref()
            .and_then(|record| record["children"]["data_session"].as_str())
            .ok_or_else(|| state("Missing data session authority"))?
            .to_owned();
        let directory = owner.root.join("sessions").join(&session);
        let path = directory.join("file-transaction.json");
        let record = if pyos::exists(&path)? {
            let record = run_artifacts::read_record(&path)?;
            validate_journal(&record, &owner.run_id, &owner.target, &session)?;
            Some(record)
        } else {
            None
        };
        Ok(Self {
            owner,
            transport,
            session,
            directory,
            record,
        })
    }

    pub fn verify_material(&self, outputs: bool) -> Result<(), PyError> {
        let record = self
            .record
            .as_ref()
            .ok_or_else(|| state("Invalid file transaction"))?;
        validate_journal(
            record,
            &self.owner.run_id,
            &self.owner.target,
            &self.session,
        )?;
        run_artifacts::verify_manifest(&self.directory.join("recovery"), &record["original"], &[])?;
        run_artifacts::verify_manifest(
            &self.directory.join("transaction-meta"),
            &record["metadata"],
            &[],
        )?;
        if outputs {
            for (name, source) in record["sources"].as_object().expect("validated journal") {
                let file = self
                    .directory
                    .join(source.as_str().expect("validated source"));
                if run_artifacts::file_identity(&file)? != record["expected"][name] {
                    return Err(state("Staged output changed"));
                }
            }
        }
        Ok(())
    }

    pub fn reconcile(&mut self) -> Result<Value, PyError> {
        self.verify_material(false)?;
        let inventory = self.transport.inventory(&self.session)?;
        reconcile_inventory(
            self.record.as_ref().expect("verified journal"),
            &inventory["files"],
        )
    }
}

fn temporary_sibling(target: &Path) -> Result<(PathBuf, File), PyError> {
    let parent = target
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    pyos::mkdir(parent, true)?;
    run_artifacts::safe_file(parent, true)?;
    if pyos::exists(target)? {
        run_artifacts::safe_file(target, false)?;
    }
    let mut name = target
        .file_name()
        .ok_or_else(|| PyError::value("Empty target filename"))?
        .to_os_string();
    name.push(format!(".{}.tmp", SystemEnv.uuid4()));
    let path = parent.join(name);
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|error| pyos::os_error(&error, Call::Crt, &[&path]))?;
    Ok((path, file))
}

pub(crate) fn publish(path: &Path, value: &Value) -> Result<(), PyError> {
    let (temporary, mut file) = temporary_sibling(path)?;
    file.write_all(&run_artifacts::canonical_bytes(value)?)
        .and_then(|()| file.sync_all())
        .map_err(|error| pyos::os_error(&error, Call::Crt, &[&temporary]))?;
    drop(file);
    run_artifacts::replace_file(&temporary, path)?;
    if run_artifacts::read_record(path)? != *value {
        return Err(PyError::new(
            "SessionError",
            "error_run_state: Transaction journal read-back",
        ));
    }
    Ok(())
}

pub(crate) fn publish_retention(owner: &OwnedRun, directory: &Path) -> Result<(), PyError> {
    let record = owner.record.as_ref().ok_or_else(|| state("Missing run"))?;
    let children = record["children"]
        .as_object()
        .ok_or_else(|| state("Missing run children"))?;
    let references: BTreeSet<&str> = ["apk_session", "data_session"]
        .into_iter()
        .filter_map(|name| children.get(name).and_then(Value::as_str))
        .collect();
    publish(
        &directory.join("session-retention.json"),
        &json!({"schema":1, "run_id":owner.run_id,
        "target":owner.target, "lifecycle":record["lifecycle"], "references":references,
        "resolved_at":owner.store.env.now()}),
    )?;
    for (_, child) in children
        .iter()
        .filter(|(key, _)| key.starts_with("retired_"))
    {
        if !is_uuid(child) {
            return Err(state("Invalid retired session"));
        }
        let path = owner
            .root
            .join("sessions")
            .join(child.as_str().expect("UUID string"));
        if path.is_dir() {
            run_artifacts::safe_file(&path, true)?;
            publish(
                &path.join("session-retention.json"),
                &json!({"schema":1, "run_id":owner.run_id,
                "target":owner.target, "lifecycle":"cancelled", "references":[child], "resolved_at":record["authorized_at"]}),
            )?;
        }
    }
    Ok(())
}

pub(crate) fn durable_copy(source: &Path, target: &Path) -> Result<(), PyError> {
    let expected = run_artifacts::file_identity(source)?;
    let (temporary, mut output) = temporary_sibling(target)?;
    let mut input =
        File::open(source).map_err(|error| pyos::os_error(&error, Call::Crt, &[source]))?;
    io::copy(&mut input, &mut output)
        .and_then(|_| output.sync_all())
        .map_err(|error| pyos::os_error(&error, Call::Crt, &[&temporary]))?;
    drop(output);
    if run_artifacts::file_identity(&temporary)? != expected {
        return Err(PyError::new(
            "SessionError",
            "error_run_state: Retained copy differs",
        ));
    }
    run_artifacts::replace_file(&temporary, target)
}
