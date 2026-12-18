//! Whole-set game-file transaction, applied-manifest verification, and guarded rollback.
//!
//! Port of `GameFileTransaction.kt` and `RecoveryFilePolicy.kt`. Requires no Python runtime,
//! codec, or translation engine revision.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde_json::{Map, Value, json};

use crate::android_stores::{
    MutationOperation, PatchPhase, SessionJournal, StoreError, durable_files,
    policy::{MAX_APK_BYTES, is_valid_sha256, sha256_file, validate_game_relative_path},
    receipts,
};

use super::worker::AndroidWorker;

const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_FILES: usize = 8192;

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

fn validate_watchdog_directory(relative: &str) -> Result<(), StoreError> {
    if relative == "Watchdog" {
        return Ok(());
    }
    let Some(rest) = relative.strip_prefix("Watchdog/") else {
        return Err(StoreError::Validation(format!(
            "Invalid Watchdog directory: {relative}"
        )));
    };
    if rest.is_empty()
        || rest.contains('\\')
        || rest.split('/').any(|seg| {
            seg.is_empty()
                || seg == "."
                || seg == ".."
                || !seg
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        })
    {
        return Err(StoreError::Validation(format!(
            "Invalid Watchdog directory: {relative}"
        )));
    }
    Ok(())
}

/// Bounded before/after/explicit-absence states (`RecoveryFilePolicy.kt`).
pub struct RecoveryFilePolicy;

impl RecoveryFilePolicy {
    pub fn validate(value: &Value) -> Result<&Map<String, Value>, StoreError> {
        let obj = value
            .as_object()
            .ok_or_else(|| StoreError::Validation("Recovery policy must be a JSON object".to_owned()))?;
        if obj.len() != 3
            || !obj.contains_key("schema")
            || !obj.contains_key("watchdog_absent")
            || !obj.contains_key("files")
        {
            return Err(StoreError::Validation(
                "Recovery policy has unexpected keys".to_owned(),
            ));
        }
        if obj.get("schema").and_then(Value::as_i64) != Some(1) {
            return Err(StoreError::Validation(
                "Unsupported recovery policy schema".to_owned(),
            ));
        }
        if obj.get("watchdog_absent").and_then(Value::as_bool).is_none() {
            return Err(StoreError::Validation(
                "Invalid recovery policy watchdog_absent".to_owned(),
            ));
        }
        let files = obj
            .get("files")
            .and_then(Value::as_object)
            .ok_or_else(|| StoreError::Validation("Recovery policy missing files".to_owned()))?;
        if files.is_empty() || files.len() > MAX_FILES {
            return Err(StoreError::Validation(
                "Unsupported recovery policy file count".to_owned(),
            ));
        }
        for (name, item_val) in files {
            validate_game_relative_path(name, false)?;
            let item = item_val.as_object().ok_or_else(|| {
                StoreError::Validation(format!("Invalid recovery policy item: {name}"))
            })?;
            if item.len() != 2 || !item.contains_key("absent") || !item.contains_key("states") {
                return Err(StoreError::Validation(format!(
                    "Invalid recovery policy keys: {name}"
                )));
            }
            let absent = item.get("absent").and_then(Value::as_bool).ok_or_else(|| {
                StoreError::Validation(format!("Invalid absent flag: {name}"))
            })?;
            let states = item
                .get("states")
                .and_then(Value::as_array)
                .ok_or_else(|| StoreError::Validation(format!("Invalid states: {name}")))?;
            if states.len() > 2 || (states.is_empty() && !absent) {
                return Err(StoreError::Validation(format!(
                    "Invalid state count for {name}"
                )));
            }
            for st in states {
                let st_obj = st.as_object().ok_or_else(|| {
                    StoreError::Validation(format!("Invalid state object: {name}"))
                })?;
                if st_obj.len() != 2
                    || !st_obj.contains_key("sha256")
                    || !st_obj.contains_key("bytes")
                {
                    return Err(StoreError::Validation(format!(
                        "Invalid state keys: {name}"
                    )));
                }
                let sha = st_obj
                    .get("sha256")
                    .and_then(Value::as_str)
                    .ok_or_else(|| StoreError::Validation(format!("Missing sha256: {name}")))?;
                if !is_valid_sha256(sha) {
                    return Err(StoreError::Validation(format!("Invalid sha256: {name}")));
                }
                let bytes = st_obj
                    .get("bytes")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| StoreError::Validation(format!("Invalid bytes: {name}")))?;
                if bytes > MAX_APK_BYTES {
                    return Err(StoreError::Validation(format!("Oversized bytes: {name}")));
                }
            }
        }
        Ok(files)
    }
}

/// Opaque, single-consumer proof of verified snapshot originals; never serialized.
pub struct VerifiedOriginals {
    owner_id: usize,
    generation: u64,
    encoded: String,
    stamps: BTreeMap<String, String>,
}

impl VerifiedOriginals {
    pub fn files(&self) -> Result<Map<String, Value>, StoreError> {
        let parsed: Value = serde_json::from_str(&self.encoded)
            .map_err(|e| StoreError::Integrity(format!("Invalid verified originals: {e}")))?;
        parsed
            .get("files")
            .and_then(Value::as_object)
            .cloned()
            .ok_or_else(|| StoreError::Integrity("Originals manifest missing files".to_owned()))
    }

    fn manifest(
        &self,
        requester_id: usize,
        current_gen: u64,
        observed: &BTreeMap<String, String>,
    ) -> Result<Value, StoreError> {
        if self.owner_id != requester_id
            || self.generation != current_gen
            || &self.stamps != observed
        {
            return Err(StoreError::Integrity(
                "Originals proof expired; verify this transaction again".to_owned(),
            ));
        }
        serde_json::from_str(&self.encoded)
            .map_err(|e| StoreError::Integrity(format!("Invalid verified originals: {e}")))
    }
}

fn collect_stamps(snapshot: &Path) -> Result<BTreeMap<String, String>, StoreError> {
    let mut out = BTreeMap::new();
    fn visit(path: &Path, out: &mut BTreeMap<String, String>) -> Result<(), StoreError> {
        let meta = fs::symlink_metadata(path)?;
        if meta.file_type().is_symlink() {
            return Err(StoreError::Integrity("Snapshot contains a link".to_owned()));
        }
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let ctime = meta
            .created()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        out.insert(
            path.to_string_lossy().into_owned(),
            format!("{}:{}:{mtime}:{ctime}", meta.is_dir() as u8, meta.len()),
        );
        if meta.is_dir() {
            let mut entries: Vec<_> = fs::read_dir(path)?.collect::<Result<Vec<_>, _>>()?;
            entries.sort_by_key(|e| e.file_name());
            for entry in entries {
                visit(&entry.path(), out)?;
            }
        }
        Ok(())
    }
    visit(snapshot, &mut out)?;
    Ok(out)
}

/// Whole-set game-file transaction bound to a `SessionJournal` and `AndroidWorker`.
pub struct GameFileTransaction<'a> {
    journal: &'a mut SessionJournal,
    worker: &'a dyn AndroidWorker,
    snapshot: PathBuf,
    owner_id: usize,
    generation: u64,
    original_hash_passes: u64,
    rollback_policy: Option<Value>,
    rollback_paths: BTreeSet<String>,
}

impl<'a> GameFileTransaction<'a> {
    pub fn new(journal: &'a mut SessionJournal, worker: &'a dyn AndroidWorker) -> Self {
        let snapshot = journal.directory().join("snapshot");
        let owner_id = journal.directory().as_os_str().as_encoded_bytes().as_ptr() as usize;
        Self {
            journal,
            worker,
            snapshot,
            owner_id,
            generation: 0,
            original_hash_passes: 0,
            rollback_policy: None,
            rollback_paths: BTreeSet::new(),
        }
    }

    pub fn original_hash_passes(&self) -> u64 {
        self.original_hash_passes
    }

    fn original(&self, proof: &VerifiedOriginals) -> Result<Value, StoreError> {
        let stamps = collect_stamps(&self.snapshot)?;
        proof.manifest(self.owner_id, self.generation, &stamps)
    }

    /// Hash-verify every file in `snapshot/` against `snapshot/manifest.json` and issue a
    /// single-consumer `VerifiedOriginals` proof.
    pub fn verify_originals(&mut self) -> Result<VerifiedOriginals, StoreError> {
        self.generation += 1;
        self.rollback_policy = None;
        self.rollback_paths.clear();

        let before = collect_stamps(&self.snapshot)?;
        if !self.snapshot.is_dir() || is_symlink(&self.snapshot) {
            return Err(StoreError::Integrity("Invalid snapshot root".to_owned()));
        }
        let manifest_path = self.snapshot.join("manifest.json");
        let manifest_len = fs::metadata(&manifest_path)?.len();
        if manifest_len == 0 || manifest_len > MAX_MANIFEST_BYTES {
            return Err(StoreError::Integrity(
                "Invalid original snapshot manifest".to_owned(),
            ));
        }
        let manifest = receipts::parse(&fs::read(&manifest_path)?)?;
        if manifest.get("schema").and_then(Value::as_i64) != Some(1) {
            return Err(StoreError::Integrity(
                "Unsupported snapshot manifest schema".to_owned(),
            ));
        }
        let files = manifest
            .get("files")
            .and_then(Value::as_object)
            .ok_or_else(|| StoreError::Integrity("Snapshot manifest missing files".to_owned()))?;
        if files.is_empty() || files.len() > MAX_FILES {
            return Err(StoreError::Integrity(
                "Unsupported snapshot file count".to_owned(),
            ));
        }

        let mut actual = BTreeSet::new();
        for sub in ["packages", "Watchdog"] {
            let root = self.snapshot.join(sub);
            if is_symlink(&root) {
                return Err(StoreError::Integrity("Snapshot root is a link".to_owned()));
            }
            if root.exists() {
                collect_regular_files(&self.snapshot, &root, &mut actual)?;
            }
        }
        let expected_keys: BTreeSet<String> = files.keys().cloned().collect();
        if actual != expected_keys {
            return Err(StoreError::Integrity(
                "Original snapshot file set changed".to_owned(),
            ));
        }

        for (relative, expected) in files {
            validate_game_relative_path(relative, false)?;
            let file = self.snapshot.join(relative);
            let exp_bytes = expected
                .get("bytes")
                .and_then(Value::as_u64)
                .ok_or_else(|| StoreError::Integrity(format!("Missing bytes: {relative}")))?;
            let exp_sha = expected
                .get("sha256")
                .and_then(Value::as_str)
                .ok_or_else(|| StoreError::Integrity(format!("Missing sha256: {relative}")))?;
            if fs::metadata(&file)?.len() != exp_bytes || sha256_file(&file)? != exp_sha {
                return Err(StoreError::Integrity(format!(
                    "Original snapshot changed: {relative}"
                )));
            }
        }

        if before != collect_stamps(&self.snapshot)? {
            return Err(StoreError::Integrity(
                "Snapshot changed while verifying".to_owned(),
            ));
        }
        self.original_hash_passes += 1;
        Ok(VerifiedOriginals {
            owner_id: self.owner_id,
            generation: self.generation,
            encoded: manifest.to_string(),
            stamps: before,
        })
    }

    /// Exact full staged hash/length comparison, only after independent current-layer verification.
    pub fn changed_writes(
        &self,
        hashes: &Map<String, Value>,
        proof: &VerifiedOriginals,
    ) -> Result<Vec<String>, StoreError> {
        let orig = self.original(proof)?;
        let files = orig
            .get("files")
            .and_then(Value::as_object)
            .ok_or_else(|| StoreError::Integrity("Missing files in originals".to_owned()))?;
        self.validate(&self.snapshot.join("manifest.json"))?;
        let result_root = self.journal.result_root()?;
        let mut names: Vec<&String> = hashes.keys().collect();
        names.sort();
        let mut changed = Vec::new();
        for name in names {
            let relative = format!("packages/{name}");
            validate_game_relative_path(&relative, true)?;
            let expected_hash = hashes
                .get(name)
                .and_then(Value::as_str)
                .ok_or_else(|| StoreError::Validation(format!("Invalid staged hash: {name}")))?;
            let source = result_root.join("out").join(name);
            if !source.is_file() || is_symlink(&source) || sha256_file(&source)? != expected_hash {
                return Err(StoreError::Integrity(format!(
                    "Retained staged file changed: {name}"
                )));
            }
            let src_len = fs::metadata(&source)?.len();
            let same = files.get(&relative).and_then(Value::as_object).is_some_and(|old| {
                old.get("bytes").and_then(Value::as_u64) == Some(src_len)
                    && old.get("sha256").and_then(Value::as_str) == Some(expected_hash)
            });
            if !same {
                changed.push(name.clone());
            }
        }
        Ok(changed)
    }

    fn guarded(
        &self,
        operation: &str,
        relative: &str,
        source: Option<(&Path, u64, &str)>,
    ) -> Result<(), StoreError> {
        let policy = self
            .rollback_policy
            .as_ref()
            .ok_or_else(|| StoreError::Validation("Rollback policy not prepared".to_owned()))?;
        let policy_path = self.journal.directory().join("recovery-policy.json");
        durable_files::write_atomic(&policy_path, policy.to_string().as_bytes())?;
        self.worker
            .reconcile_game_files(self.journal.id(), operation, relative, &policy_path, source)
            .map_err(|e| StoreError::Integrity(e.to_string()))?;
        Ok(())
    }

    pub fn write(
        &mut self,
        relative: &str,
        source: &Path,
        hash: &str,
        rollback: bool,
    ) -> Result<(), StoreError> {
        validate_game_relative_path(relative, true)?;
        if !source.is_file() || is_symlink(source) || sha256_file(source)? != hash {
            return Err(StoreError::Integrity(format!(
                "Retained file changed: {relative}"
            )));
        }
        let len = fs::metadata(source)?.len();
        let op = if rollback {
            MutationOperation::RollbackFile
        } else {
            MutationOperation::WriteFile
        };
        self.journal.intent(
            op,
            json!({"path": relative, "sha256": hash, "bytes": len}),
        )?;
        if rollback {
            self.guarded("write", relative, Some((source, len, hash)))?;
            self.journal.outcome(PatchPhase::Restoring, None)?;
        } else {
            self.worker
                .write_game_file(self.journal.id(), relative, source, len, hash)
                .map_err(|e| StoreError::Integrity(e.to_string()))?;
            self.journal.file_committed(relative)?;
        }
        Ok(())
    }

    /// Re-download: delete one package file still at its snapshot `hash`.
    pub fn delete(&mut self, relative: &str, hash: &str) -> Result<(), StoreError> {
        validate_game_relative_path(relative, true)?;
        self.journal.intent(
            MutationOperation::DeleteFile,
            json!({"path": relative, "sha256": hash}),
        )?;
        self.worker
            .delete_game_file(self.journal.id(), relative, hash)
            .map_err(|e| StoreError::Integrity(e.to_string()))?;
        self.journal.file_committed(relative)?;
        Ok(())
    }

    /// Re-download's last game-file step: clear Watchdog so the game downloads deleted packages.
    pub fn finish_deletion(&mut self) -> Result<(), StoreError> {
        self.journal.intent(MutationOperation::ClearWatchdog, json!({}))?;
        self.worker
            .clear_game_watchdog()
            .map_err(|e| StoreError::Integrity(e.to_string()))?;
        let mut updates = Map::new();
        updates.insert("packages_dirty".to_owned(), json!(false));
        updates.insert("patch_payload_verified".to_owned(), json!(false));
        self.journal.outcome(PatchPhase::Restoring, Some(&updates))?;
        Ok(())
    }

    pub fn validate(&self, manifest: &Path) -> Result<(), StoreError> {
        self.worker
            .validate_game_snapshot(manifest)
            .map_err(|e| StoreError::Integrity(e.to_string()))?;
        Ok(())
    }

    fn expected_applied(
        &mut self,
        hashes: &Map<String, Value>,
        verified: Option<&VerifiedOriginals>,
    ) -> Result<Value, StoreError> {
        if hashes.len() > MAX_FILES {
            return Err(StoreError::Validation(
                "Unsupported staged file count".to_owned(),
            ));
        }
        let mut expected = match verified {
            Some(proof) => self.original(proof)?,
            None => {
                let fresh = self.verify_originals()?;
                self.original(&fresh)?
            }
        };
        let result_root = self.journal.result_root()?;
        let files = expected
            .get_mut("files")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| StoreError::Integrity("Originals manifest missing files".to_owned()))?;
        let watchdog_keys: Vec<String> = files
            .keys()
            .filter(|k| k.starts_with("Watchdog/"))
            .cloned()
            .collect();
        for key in watchdog_keys {
            files.remove(&key);
        }
        for (name, hash_val) in hashes {
            let relative = format!("packages/{name}");
            validate_game_relative_path(&relative, true)?;
            let expected_hash = hash_val
                .as_str()
                .ok_or_else(|| StoreError::Validation(format!("Invalid staged hash: {name}")))?;
            let source = result_root.join("out").join(name);
            if !source.is_file() || is_symlink(&source) || sha256_file(&source)? != expected_hash {
                return Err(StoreError::Integrity(format!(
                    "Retained staged file changed: {name}"
                )));
            }
            let len = fs::metadata(&source)?.len();
            files.insert(
                relative,
                json!({"sha256": expected_hash, "bytes": len}),
            );
        }
        Ok(expected)
    }

    /// Reconstruct the retained expected layer before granting forward recovery completion.
    pub fn verify_applied_manifest(&mut self) -> Result<PathBuf, StoreError> {
        let staged_path = self.journal.result_root()?.join("staged-hashes.json");
        let staged_len = fs::metadata(&staged_path)?.len();
        if staged_len == 0 || staged_len > MAX_MANIFEST_BYTES {
            return Err(StoreError::Integrity(
                "Invalid retained stage manifest".to_owned(),
            ));
        }
        let staged_val: Value = serde_json::from_slice(&fs::read(&staged_path)?)
            .map_err(|e| StoreError::Integrity(format!("Invalid staged-hashes.json: {e}")))?;
        let hashes = staged_val
            .as_object()
            .ok_or_else(|| StoreError::Integrity("staged-hashes.json must be an object".to_owned()))?;
        let expected = self.expected_applied(hashes, None)?;

        let manifest_path = self.journal.directory().join("applied-manifest.json");
        if is_symlink(&manifest_path) {
            return Err(StoreError::Integrity("Applied manifest is a link".to_owned()));
        }
        let bytes = durable_files::read_committed(&manifest_path)?;
        if bytes.is_empty() || bytes.len() as u64 > MAX_MANIFEST_BYTES {
            return Err(StoreError::Integrity("Invalid applied manifest".to_owned()));
        }
        let actual: Value = serde_json::from_slice(&bytes)
            .map_err(|e| StoreError::Integrity(format!("Invalid applied manifest: {e}")))?;
        if actual.get("schema").and_then(Value::as_i64) != Some(1) {
            return Err(StoreError::Integrity(
                "Retained applied manifest schema differs".to_owned(),
            ));
        }
        let actual_files = actual
            .get("files")
            .and_then(Value::as_object)
            .ok_or_else(|| StoreError::Integrity("Applied manifest missing files".to_owned()))?;
        let wanted_files = expected
            .get("files")
            .and_then(Value::as_object)
            .ok_or_else(|| StoreError::Integrity("Expected manifest missing files".to_owned()))?;
        let actual_keys: BTreeSet<&String> = actual_files.keys().collect();
        let wanted_keys: BTreeSet<&String> = wanted_files.keys().collect();
        if actual_keys != wanted_keys {
            return Err(StoreError::Integrity(
                "Retained applied manifest file set differs".to_owned(),
            ));
        }
        for (name, wanted) in wanted_files {
            let entry = &actual_files[name];
            if entry.get("bytes") != wanted.get("bytes")
                || entry.get("sha256") != wanted.get("sha256")
            {
                return Err(StoreError::Integrity(format!(
                    "Retained applied manifest differs: {name}"
                )));
            }
        }
        Ok(manifest_path)
    }

    /// Clear Watchdog, write + verify `applied-manifest.json`, validate live layer, and mark
    /// `patch_payload_verified = true` in the journal.
    pub fn finish_apply(
        &mut self,
        hashes: &Map<String, Value>,
        originals: Option<&VerifiedOriginals>,
    ) -> Result<(), StoreError> {
        let expected = self.expected_applied(hashes, originals)?;
        self.journal.intent(MutationOperation::ClearWatchdog, json!({}))?;
        self.worker
            .clear_game_watchdog()
            .map_err(|e| StoreError::Integrity(e.to_string()))?;
        let manifest_path = self.journal.directory().join("applied-manifest.json");
        let bytes = expected.to_string().into_bytes();
        durable_files::write_atomic_verified(&manifest_path, &bytes)?;
        self.validate(&manifest_path)?;
        let mut updates = Map::new();
        updates.insert("packages_dirty".to_owned(), json!(false));
        updates.insert("patch_payload_verified".to_owned(), json!(true));
        self.journal.outcome(PatchPhase::Restoring, Some(&updates))?;
        self.generation += 1;
        Ok(())
    }

    /// Capture rollback policy from the journal before recovery installs/outcomes can clear intent.
    pub fn prepare_rollback(&mut self, proof: &VerifiedOriginals) -> Result<(), StoreError> {
        let original = self.original(proof)?;
        let files = original
            .get("files")
            .and_then(Value::as_object)
            .ok_or_else(|| StoreError::Integrity("Originals manifest missing files".to_owned()))?;
        let saved = self.journal.snapshot();
        let mut touched = BTreeSet::new();
        for key in ["attempted_files", "committed_files"] {
            if let Some(arr) = saved.get(key).and_then(Value::as_array) {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        touched.insert(s.to_owned());
                    }
                }
            }
        }
        if let Some(intent) = saved.get("mutation_intent").and_then(Value::as_object) {
            let op = intent.get("operation").and_then(Value::as_str).unwrap_or("");
            if matches!(op, "write_file" | "delete_file" | "rollback_file")
                && let Some(path) = intent
                    .get("detail")
                    .and_then(Value::as_object)
                    .and_then(|d| d.get("path"))
                    .and_then(Value::as_str)
            {
                touched.insert(path.to_owned());
            }
        }

        let staged_path = self.journal.result_root()?.join("staged-hashes.json");
        let staged_len = fs::metadata(&staged_path)?.len();
        if staged_len == 0 || staged_len > MAX_MANIFEST_BYTES {
            return Err(StoreError::Integrity(
                "Invalid retained stage manifest".to_owned(),
            ));
        }
        let hashes_val = receipts::parse(&fs::read(&staged_path)?)?;
        let hashes = hashes_val
            .as_object()
            .ok_or_else(|| StoreError::Integrity("Invalid staged hashes object".to_owned()))?;
        if hashes.len() > MAX_FILES {
            return Err(StoreError::Integrity(
                "Unsupported staged file count".to_owned(),
            ));
        }
        let staged_paths: BTreeSet<String> = hashes.keys().map(|k| format!("packages/{k}")).collect();
        for t in touched.iter().filter(|p| p.starts_with("packages/")) {
            if !staged_paths.contains(t) {
                return Err(StoreError::Integrity(
                    "Touched path is outside staged plan".to_owned(),
                ));
            }
        }
        self.rollback_paths = touched
            .iter()
            .filter(|p| p.starts_with("packages/"))
            .cloned()
            .collect();

        let watchdog_touched = saved
            .get("watchdog_touched")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut policy = Map::new();
        for (name, orig_entry) in files {
            policy.insert(
                name.clone(),
                json!({
                    "absent": name.starts_with("Watchdog/") && watchdog_touched,
                    "states": [orig_entry.clone()],
                }),
            );
        }

        let deletion = self.journal.redownload_plan_root()?.is_some()
            && saved
                .get("build_attempt")
                .and_then(Value::as_str)
                .unwrap_or("")
                .is_empty();
        let result_root = self.journal.result_root()?;
        for (name, hash_val) in hashes {
            let relative = format!("packages/{name}");
            validate_game_relative_path(&relative, true)?;
            if !touched.contains(&relative) {
                continue;
            }
            let expected_hash = hash_val
                .as_str()
                .ok_or_else(|| StoreError::Validation(format!("Invalid staged hash: {name}")))?;
            let item = policy
                .entry(relative.clone())
                .or_insert_with(|| json!({"absent": true, "states": []}));
            let item_obj = item.as_object_mut().expect("object");
            if deletion {
                let orig_sha = files
                    .get(&relative)
                    .and_then(|e| e.get("sha256"))
                    .and_then(Value::as_str);
                if orig_sha != Some(expected_hash) {
                    return Err(StoreError::Integrity(format!(
                        "Deletion target hash mismatch: {relative}"
                    )));
                }
                item_obj.insert("absent".to_owned(), json!(true));
            } else {
                let out = result_root.join("out").join(name);
                if !out.is_file() || is_symlink(&out) || sha256_file(&out)? != expected_hash {
                    return Err(StoreError::Integrity(format!(
                        "Retained staged file changed: {name}"
                    )));
                }
                let out_len = fs::metadata(&out)?.len();
                let states = item_obj
                    .get_mut("states")
                    .and_then(Value::as_array_mut)
                    .expect("states array");
                let already = states
                    .iter()
                    .any(|s| s.get("sha256").and_then(Value::as_str) == Some(expected_hash));
                if !already {
                    states.push(json!({"sha256": expected_hash, "bytes": out_len}));
                }
            }
        }

        let full_policy = json!({
            "schema": 1,
            "watchdog_absent": watchdog_touched,
            "files": Value::Object(policy),
        });
        RecoveryFilePolicy::validate(&full_policy)?;
        self.rollback_policy = Some(full_policy);
        Ok(())
    }

    /// The journal this transaction writes, for records between its file changes.
    pub fn journal_mut(&mut self) -> &mut SessionJournal {
        self.journal
    }

    /// Execute guarded rollback of touched package files and Watchdog back to `snapshot/`.
    /// `before_write` runs before each file and stops the rollback when it fails.
    pub fn rollback(
        &mut self,
        proof: Option<&VerifiedOriginals>,
        before_write: &mut dyn FnMut(&mut SessionJournal, &Path) -> Result<(), StoreError>,
    ) -> Result<(), StoreError> {
        let owned_proof;
        let active_proof = match proof {
            Some(p) => p,
            None => {
                owned_proof = self.verify_originals()?;
                &owned_proof
            }
        };
        let original = self.original(active_proof)?;
        if self.rollback_policy.is_none() {
            self.prepare_rollback(active_proof)?;
        }
        let files = original
            .get("files")
            .and_then(Value::as_object)
            .ok_or_else(|| StoreError::Integrity("Originals manifest missing files".to_owned()))?;
        let rollback_paths: Vec<String> = self.rollback_paths.iter().cloned().collect();

        for name in &rollback_paths {
            self.worker
                .clear_session_temp(self.journal.id(), name)
                .map_err(|e| StoreError::Integrity(e.to_string()))?;
        }
        if self
            .journal
            .snapshot()
            .get("watchdog_touched")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            for name in files.keys().filter(|k| k.starts_with("Watchdog/")) {
                self.worker
                    .clear_session_temp(self.journal.id(), name)
                    .map_err(|e| StoreError::Integrity(e.to_string()))?;
            }
        }
        self.guarded("audit", "", None)?;
        self.generation += 1;

        for relative in &rollback_paths {
            if let Some(old) = files.get(relative).and_then(Value::as_object) {
                let source = self.snapshot.join(relative);
                before_write(self.journal, &source)?;
                let sha = old
                    .get("sha256")
                    .and_then(Value::as_str)
                    .ok_or_else(|| StoreError::Integrity(format!("Missing sha256: {relative}")))?;
                self.write(relative, &source, sha, true)?;
            } else {
                self.journal
                    .intent(MutationOperation::DeleteFile, json!({"path": relative}))?;
                self.guarded("delete", relative, None)?;
                self.journal.outcome(PatchPhase::Restoring, None)?;
            }
        }

        self.journal
            .intent(MutationOperation::RestoreWatchdog, json!({}))?;
        self.guarded("clear_watchdog", "", None)?;
        if let Some(policy_files) = self
            .rollback_policy
            .as_mut()
            .and_then(|p| p.get_mut("files"))
            .and_then(Value::as_object_mut)
        {
            for (name, entry) in policy_files.iter_mut() {
                if name.starts_with("Watchdog/")
                    && let Some(obj) = entry.as_object_mut()
                {
                    obj.insert("absent".to_owned(), json!(true));
                }
            }
        }
        self.worker
            .restore_watchdog_directory("Watchdog")
            .map_err(|e| StoreError::Integrity(e.to_string()))?;

        let mut directories = BTreeSet::new();
        for relative in files.keys().filter(|k| k.starts_with("Watchdog/")) {
            let mut cur = relative.as_str();
            while let Some((parent, _)) = cur.rsplit_once('/') {
                if parent == "Watchdog" {
                    break;
                }
                directories.insert(parent.to_owned());
                cur = parent;
            }
        }
        if let Some(orig_dirs) = original.get("directories").and_then(Value::as_array) {
            for item in orig_dirs {
                if let Some(rel) = item.as_str()
                    && rel.starts_with("Watchdog/")
                {
                    directories.insert(rel.to_owned());
                }
            }
        }
        for relative in directories {
            validate_watchdog_directory(&relative)?;
            self.worker
                .restore_watchdog_directory(&relative)
                .map_err(|e| StoreError::Integrity(e.to_string()))?;
        }
        self.journal.outcome(PatchPhase::Restoring, None)?;

        let mut watchdog_files: Vec<&String> = files
            .keys()
            .filter(|k| k.starts_with("Watchdog/"))
            .collect();
        watchdog_files.sort();
        for relative in watchdog_files {
            self.worker
                .clear_session_temp(self.journal.id(), relative)
                .map_err(|e| StoreError::Integrity(e.to_string()))?;
            let source = self.snapshot.join(relative);
            before_write(self.journal, &source)?;
            let sha = files[relative]
                .get("sha256")
                .and_then(Value::as_str)
                .ok_or_else(|| StoreError::Integrity(format!("Missing sha256: {relative}")))?;
            self.write(relative, &source, sha, true)?;
        }

        self.validate(&self.snapshot.join("manifest.json"))?;
        self.generation += 1;
        self.rollback_policy = None;
        let mut updates = Map::new();
        updates.insert("packages_dirty".to_owned(), json!(false));
        updates.insert("patch_payload_verified".to_owned(), json!(false));
        self.journal.outcome(PatchPhase::Restoring, Some(&updates))?;
        Ok(())
    }
}

fn collect_regular_files(
    snapshot: &Path,
    dir: &Path,
    out: &mut BTreeSet<String>,
) -> Result<(), StoreError> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            return Err(StoreError::Integrity("Snapshot contains a link".to_owned()));
        }
        if meta.is_dir() {
            collect_regular_files(snapshot, &path, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(snapshot)
                .map_err(|e| StoreError::Integrity(e.to_string()))?
                .to_string_lossy()
                .replace('\\', "/");
            out.insert(rel);
            if out.len() > MAX_FILES {
                return Err(StoreError::Integrity(
                    "Snapshot contains too many files".to_owned(),
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use crate::android_host::worker::FakeAndroidWorker;
    use crate::android_stores::policy::sha256_hex;

    use super::*;

    fn temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    fn setup_transaction_fixture(root: &Path) -> (SessionJournal, FakeAndroidWorker, Map<String, Value>) {
        let sessions = root.join("sessions");
        let game = root.join("game");
        fs::create_dir_all(game.join("packages/1")).unwrap();
        fs::create_dir_all(game.join("Watchdog")).unwrap();

        let orig_pkg = b"original-package-1-bytes";
        let orig_wd = b"watchdog-broken-list";
        fs::write(game.join("packages/1/1.db"), orig_pkg).unwrap();
        fs::write(game.join("Watchdog/BrokenList.db"), orig_wd).unwrap();

        let recovery_id = "a".repeat(64);
        let engine_id = "b".repeat(64);
        let journal =
            SessionJournal::create(&sessions, &recovery_id, &engine_id, None, None, None).unwrap();

        // Populate snapshot/ matching live game files.
        let snap = journal.directory().join("snapshot");
        fs::create_dir_all(snap.join("packages/1")).unwrap();
        fs::create_dir_all(snap.join("Watchdog")).unwrap();
        fs::write(snap.join("packages/1/1.db"), orig_pkg).unwrap();
        fs::write(snap.join("Watchdog/BrokenList.db"), orig_wd).unwrap();
        let manifest = json!({
            "schema": 1,
            "directories": ["packages", "packages/1", "Watchdog"],
            "files": {
                "packages/1/1.db": {"sha256": sha256_hex(orig_pkg), "bytes": orig_pkg.len()},
                "Watchdog/BrokenList.db": {"sha256": sha256_hex(orig_wd), "bytes": orig_wd.len()},
            }
        });
        fs::write(snap.join("manifest.json"), manifest.to_string()).unwrap();

        // Populate staged output in result_root (legacy out/ + staged-hashes.json).
        let patched_pkg = b"patched-package-1-translated-bytes";
        let out_dir = journal.directory().join("out/1");
        fs::create_dir_all(&out_dir).unwrap();
        fs::write(out_dir.join("1.db"), patched_pkg).unwrap();
        let mut hashes = Map::new();
        hashes.insert("1/1.db".to_owned(), json!(sha256_hex(patched_pkg)));
        fs::write(
            journal.directory().join("staged-hashes.json"),
            Value::Object(hashes.clone()).to_string(),
        )
        .unwrap();

        let worker = FakeAndroidWorker::new(game);
        (journal, worker, hashes)
    }

    #[test]
    fn apply_verify_and_rollback_round_trip_on_fake_worker() {
        let root = temp_dir("game-tx-apply-rollback");
        let (journal, worker, hashes) = setup_transaction_fixture(&root);
        let mut journal = journal;
        let patched_sha = hashes["1/1.db"].as_str().unwrap().to_owned();
        let staged_file = journal.directory().join("out/1/1.db");

        {
            let mut tx = GameFileTransaction::new(&mut journal, &worker);
            let proof = tx.verify_originals().expect("verify originals");
            assert_eq!(tx.original_hash_passes(), 1);
            let changed = tx.changed_writes(&hashes, &proof).expect("changed writes");
            assert_eq!(changed, vec!["1/1.db"]);

            // Write patched file to fake device, then finish_apply.
            tx.write("packages/1/1.db", &staged_file, &patched_sha, false)
                .expect("write");
            tx.finish_apply(&hashes, Some(&proof)).expect("finish_apply");
            let applied = tx.verify_applied_manifest().expect("verify applied");
            assert!(applied.is_file());
        }

        assert!(journal.payload_verified());
        assert!(!journal.dirty_packages());
        assert_eq!(
            fs::read(root.join("game/packages/1/1.db")).unwrap(),
            b"patched-package-1-translated-bytes"
        );
        assert!(!root.join("game/Watchdog").exists());

        // Now roll back to verified originals.
        {
            let mut tx = GameFileTransaction::new(&mut journal, &worker);
            let mut writes = 0;
            tx.rollback(None, &mut |_, _| {
                writes += 1;
                Ok(())
            })
            .expect("rollback");
            assert_eq!(writes, 2); // 1 package + 1 watchdog file
        }

        assert!(!journal.payload_verified());
        assert!(!journal.dirty_packages());
        assert_eq!(
            fs::read(root.join("game/packages/1/1.db")).unwrap(),
            b"original-package-1-bytes"
        );
        assert_eq!(
            fs::read(root.join("game/Watchdog/BrokenList.db")).unwrap(),
            b"watchdog-broken-list"
        );

        let _ = fs::remove_dir_all(&root);
    }
}
