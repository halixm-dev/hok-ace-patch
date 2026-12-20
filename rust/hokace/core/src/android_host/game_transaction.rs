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

/// Unmaterialized target packages/files detected before applying writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnmaterializedTargets {
    pub packages: Vec<String>,
    pub changed_files: Vec<String>,
}

/// Outcome of comparing staged outputs against verified snapshot originals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangedWrites {
    Ready(Vec<String>),
    Unmaterialized(UnmaterializedTargets),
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
    forced_redownload: Option<Value>,
    cached_originals: Option<(u64, Value)>,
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
            forced_redownload: None,
            cached_originals: None,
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
        self.cached_originals = None;
        self.generation += 1;
        self.rollback_policy = None;
        self.forced_redownload = None;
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
        let stored = crate::mobile_snapshot::stored_paths(&manifest)
            .map_err(|e| StoreError::Integrity(e.message))?;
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
        if actual != stored {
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
            if stored.contains(relative) {
                if fs::metadata(&file)?.len() != exp_bytes || sha256_file(&file)? != exp_sha {
                    return Err(StoreError::Integrity(format!(
                        "Original snapshot changed: {relative}"
                    )));
                }
            }
        }

        if before != collect_stamps(&self.snapshot)? {
            return Err(StoreError::Integrity(
                "Snapshot changed while verifying".to_owned(),
            ));
        }
        self.original_hash_passes += 1;
        self.cached_originals = Some((self.generation, manifest.clone()));
        Ok(VerifiedOriginals {
            owner_id: self.owner_id,
            generation: self.generation,
            encoded: manifest.to_string(),
            stamps: before,
        })
    }

    /// Compare staged outputs against verified originals after one live-layer validation, and
    /// check whether every changed target package is materialized in `stored`.
    pub fn plan_changed_writes(
        &self,
        hashes: &Map<String, Value>,
        proof: &VerifiedOriginals,
    ) -> Result<ChangedWrites, StoreError> {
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
        if let Some(targets) = find_unmaterialized_targets(&orig, &changed)? {
            return Ok(ChangedWrites::Unmaterialized(targets));
        }
        Ok(ChangedWrites::Ready(changed))
    }

    /// Persist a durable forced-redownload marker BEFORE deleting any live file, and prepare the
    /// guarded recovery policy covering all files of the affected unmaterialized packages.
    pub fn begin_forced_redownload(
        &mut self,
        proof: &VerifiedOriginals,
        targets: &UnmaterializedTargets,
        reason: &str,
    ) -> Result<Value, StoreError> {
        let orig = self.original(proof)?;
        let files = orig
            .get("files")
            .and_then(Value::as_object)
            .ok_or_else(|| StoreError::Integrity("Originals manifest missing files".to_owned()))?;
        let manifest_sha = sha256_file(&self.snapshot.join("manifest.json"))?;
        let packages: BTreeSet<String> = targets.packages.iter().cloned().collect();
        let changed_set: BTreeSet<&str> = targets.changed_files.iter().map(String::as_str).collect();
        let mut forced_files = Map::new();
        for (rel, orig_entry) in files {
            let in_pkg = crate::mobile_snapshot::package_of_path(rel)
                .is_some_and(|p| packages.contains(p));
            if in_pkg || changed_set.contains(rel.as_str()) {
                forced_files.insert(
                    rel.clone(),
                    json!({"absent": true, "states": [orig_entry.clone()]}),
                );
            }
        }
        if forced_files.is_empty() {
            return Err(StoreError::Integrity(
                "Forced redownload has no affected files".to_owned(),
            ));
        }
        let marker = json!({
            "schema": 1,
            "stage": "required",
            "reason": reason,
            "manifest_sha256": manifest_sha,
            "packages": packages.into_iter().collect::<Vec<_>>(),
            "files": Value::Object(forced_files.clone()),
        });
        // Durable persistence BEFORE deleting any live file.
        self.journal.set_forced_redownload(marker.clone())?;

        let mut policy = Map::new();
        for (name, orig_entry) in files {
            if let Some(forced_entry) = forced_files.get(name) {
                policy.insert(name.clone(), forced_entry.clone());
            } else {
                policy.insert(
                    name.clone(),
                    json!({
                        "absent": name.starts_with("Watchdog/"),
                        "states": [orig_entry.clone()],
                    }),
                );
            }
        }
        let full_policy = json!({
            "schema": 1,
            "watchdog_absent": true,
            "files": Value::Object(policy),
        });
        RecoveryFilePolicy::validate(&full_policy)?;
        self.rollback_paths.clear();
        self.rollback_policy = Some(full_policy);
        self.forced_redownload = Some(marker.clone());
        Ok(marker)
    }

    /// Execute idempotent, guarded deletion for a prepared pre-write forced-redownload.
    pub fn execute_forced_redownload(
        &mut self,
        proof: &VerifiedOriginals,
    ) -> Result<Value, StoreError> {
        let orig = self.original(proof)?;
        let files = orig
            .get("files")
            .and_then(Value::as_object)
            .ok_or_else(|| StoreError::Integrity("Originals manifest missing files".to_owned()))?;
        let mut marker = self
            .forced_redownload
            .clone()
            .ok_or_else(|| StoreError::Validation("Forced redownload not prepared".to_owned()))?;
        let forced_names: Vec<String> = marker["files"]
            .as_object()
            .ok_or_else(|| StoreError::Integrity("Forced redownload missing files".to_owned()))?
            .keys()
            .cloned()
            .collect();

        for name in &forced_names {
            self.worker
                .clear_session_temp(self.journal.id(), name)
                .map_err(|e| StoreError::Integrity(e.to_string()))?;
        }
        for name in files.keys().filter(|k| k.starts_with("Watchdog/")) {
            self.worker
                .clear_session_temp(self.journal.id(), name)
                .map_err(|e| StoreError::Integrity(e.to_string()))?;
        }

        // Fail closed on unexpected live bytes or extra files BEFORE deleting anything.
        self.guarded("audit", "", None)?;
        self.generation += 1;

        marker["stage"] = json!("deleting");
        self.journal.set_forced_redownload(marker.clone())?;
        if self.journal.has_mutation_intent() {
            self.journal.outcome(PatchPhase::Restoring, None)?;
        }

        for relative in &forced_names {
            self.journal
                .intent(MutationOperation::DeleteFile, json!({"path": relative}))?;
            self.guarded("delete", relative, None)?;
            self.journal.outcome(PatchPhase::Restoring, None)?;
        }

        let post_policy = build_post_forced_policy(files, &forced_names)?;
        self.rollback_policy = Some(post_policy);
        self.journal
            .intent(MutationOperation::ClearWatchdog, json!({}))?;
        self.guarded("clear_watchdog", "", None)?;
        self.journal.outcome(PatchPhase::Restoring, None)?;
        self.generation += 1;
        self.rollback_policy = None;
        self.forced_redownload = None;

        marker["stage"] = json!("deleted");
        let mut updates = Map::new();
        updates.insert("forced_redownload".to_owned(), marker.clone());
        updates.insert(
            "waiting_reason".to_owned(),
            json!(super::worker_status::SOURCE_DOWNLOADS),
        );
        updates.insert("packages_dirty".to_owned(), json!(false));
        updates.insert("patch_payload_verified".to_owned(), json!(false));
        self.journal.outcome(PatchPhase::Restoring, Some(&updates))?;
        Ok(marker)
    }

    /// Extracts attempted, committed, and in-flight mutation paths from the saved journal.
    fn touched_paths(saved: &Value) -> BTreeSet<String> {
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
        touched
    }

    /// Classifies touched package paths into unmaterialized packages and loose files.
    fn classify_touched(
        files: &Map<String, Value>,
        listed_packages: &BTreeSet<&str>,
        materialized: &BTreeSet<String>,
        stored: &BTreeSet<String>,
        touched: &BTreeSet<String>,
        mut forced_packages: BTreeSet<String>,
    ) -> (BTreeSet<String>, BTreeSet<String>) {
        let mut unmat_loose = BTreeSet::new();
        for rel in touched.iter().filter(|p| p.starts_with("packages/")) {
            if let Some(pkg) = crate::mobile_snapshot::package_of_path(rel) {
                if listed_packages.contains(pkg) && !materialized.contains(pkg) {
                    forced_packages.insert(pkg.to_owned());
                } else if files.contains_key(rel) && !stored.contains(rel) {
                    unmat_loose.insert(rel.clone());
                }
            } else if files.contains_key(rel) && !stored.contains(rel) {
                unmat_loose.insert(rel.clone());
            }
        }
        (forced_packages, unmat_loose)
    }

    /// Loads and validates `staged-hashes.json` from the session result root if present.
    fn load_staged_hashes(&self) -> Result<Map<String, Value>, StoreError> {
        let staged_path = self.journal.result_root()?.join("staged-hashes.json");
        if !staged_path.is_file() {
            return Ok(Map::new());
        }
        let staged_len = fs::metadata(&staged_path)?.len();
        if staged_len == 0 || staged_len > MAX_MANIFEST_BYTES {
            return Err(StoreError::Integrity(
                "Invalid retained stage manifest".to_owned(),
            ));
        }
        let hashes_val = receipts::parse(&fs::read(&staged_path)?)?;
        let obj = hashes_val
            .as_object()
            .ok_or_else(|| StoreError::Integrity("Invalid staged hashes object".to_owned()))?
            .clone();
        if obj.len() > MAX_FILES {
            return Err(StoreError::Integrity(
                "Unsupported staged file count".to_owned(),
            ));
        }
        Ok(obj)
    }

    /// Populates `forced_files` with all original entries for forced packages and loose files.
    fn populate_forced_files(
        files: &Map<String, Value>,
        forced_packages: &BTreeSet<String>,
        unmat_loose: &BTreeSet<String>,
        forced_files: &mut Map<String, Value>,
    ) -> Result<(), StoreError> {
        for (rel, orig_entry) in files {
            let in_pkg = crate::mobile_snapshot::package_of_path(rel)
                .is_some_and(|p| forced_packages.contains(p));
            if in_pkg || unmat_loose.contains(rel) {
                let entry = forced_files
                    .entry(rel.clone())
                    .or_insert_with(|| json!({"absent": true, "states": []}));
                let obj = entry.as_object_mut().ok_or_else(|| {
                    StoreError::Integrity(format!("Invalid forced file entry: {rel}"))
                })?;
                obj.insert("absent".to_owned(), json!(true));
                let states = obj
                    .get_mut("states")
                    .and_then(Value::as_array_mut)
                    .ok_or_else(|| StoreError::Integrity(format!("Invalid forced states: {rel}")))?;
                let orig_sha = orig_entry.get("sha256").and_then(Value::as_str);
                if !states
                    .iter()
                    .any(|s| s.get("sha256").and_then(Value::as_str) == orig_sha)
                {
                    states.push(orig_entry.clone());
                }
            }
        }
        Ok(())
    }

    /// Builds the full recovery policy and merges retained staged states for touched files.
    fn build_recovery_policy(
        files: &Map<String, Value>,
        forced_files: &mut Map<String, Value>,
        hashes: &Map<String, Value>,
        touched: &BTreeSet<String>,
        deletion: bool,
        result_root: &Path,
    ) -> Result<Map<String, Value>, StoreError> {
        let mut policy = Map::new();
        for (name, orig_entry) in files {
            if let Some(forced_entry) = forced_files.get(name) {
                policy.insert(name.clone(), forced_entry.clone());
            } else {
                policy.insert(
                    name.clone(),
                    json!({
                        "absent": name.starts_with("Watchdog/"),
                        "states": [orig_entry.clone()],
                    }),
                );
            }
        }
        for (name, forced_entry) in forced_files.iter() {
            policy
                .entry(name.clone())
                .or_insert_with(|| forced_entry.clone());
        }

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
                if let Some(forced_item) = forced_files.get_mut(&relative)
                    && let Some(fstates) = forced_item.get_mut("states").and_then(Value::as_array_mut)
                    && !fstates
                        .iter()
                        .any(|s| s.get("sha256").and_then(Value::as_str) == Some(expected_hash))
                {
                    fstates.push(json!({"sha256": expected_hash, "bytes": out_len}));
                }
            }
        }
        Ok(policy)
    }

    fn try_prepare_forced_rollback(&mut self, proof: &VerifiedOriginals) -> Result<bool, StoreError> {
        let original = self.original(proof)?;
        let files = original
            .get("files")
            .and_then(Value::as_object)
            .ok_or_else(|| StoreError::Integrity("Originals manifest missing files".to_owned()))?;
        let saved = self.journal.snapshot();
        let existing_forced = saved
            .get("forced_redownload")
            .and_then(Value::as_object)
            .filter(|m| matches!(m.get("stage").and_then(Value::as_str), Some("required" | "deleting")))
            .cloned();

        let touched = Self::touched_paths(&saved);
        let stored = crate::mobile_snapshot::stored_paths(&original)
            .map_err(|e| StoreError::Integrity(e.message))?;
        let materialized = crate::mobile_snapshot::materialized_packages(&original)
            .map_err(|e| StoreError::Integrity(e.message))?;
        let listed_packages: BTreeSet<&str> = files
            .keys()
            .filter_map(|p| crate::mobile_snapshot::package_of_path(p))
            .collect();

        let existing_packages: BTreeSet<String> = existing_forced
            .as_ref()
            .and_then(|m| m.get("packages"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        let mut forced_files: Map<String, Value> = existing_forced
            .as_ref()
            .and_then(|m| m.get("files"))
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();

        let (forced_packages, unmat_loose) = Self::classify_touched(
            files,
            &listed_packages,
            &materialized,
            &stored,
            &touched,
            existing_packages,
        );

        if existing_forced.is_none() && forced_packages.is_empty() && unmat_loose.is_empty() {
            return Ok(false);
        }

        for relative in files.keys().filter(|k| k.starts_with("Watchdog/")) {
            if !stored.contains(relative) {
                return Err(StoreError::Integrity(format!(
                    "Original snapshot is missing Watchdog rollback file: {relative}"
                )));
            }
        }

        let hashes = self.load_staged_hashes()?;
        let staged_paths: BTreeSet<String> = hashes.keys().map(|k| format!("packages/{k}")).collect();

        Self::populate_forced_files(files, &forced_packages, &unmat_loose, &mut forced_files)?;

        for t in touched.iter().filter(|p| p.starts_with("packages/")) {
            let in_forced_pkg = crate::mobile_snapshot::package_of_path(t)
                .is_some_and(|p| forced_packages.contains(p));
            if !staged_paths.contains(t) && !forced_files.contains_key(t) && !in_forced_pkg {
                return Err(StoreError::Integrity(
                    "Touched path is outside staged plan".to_owned(),
                ));
            }
        }

        let deletion = self.journal.redownload_plan_root()?.is_some()
            && saved
                .get("build_attempt")
                .and_then(Value::as_str)
                .unwrap_or("")
                .is_empty();
        let result_root = self.journal.result_root()?;

        let mut materialized_rollback = BTreeSet::new();
        for t in touched.iter().filter(|p| p.starts_with("packages/")) {
            let is_forced = forced_files.contains_key(t)
                || crate::mobile_snapshot::package_of_path(t)
                    .is_some_and(|p| forced_packages.contains(p));
            if is_forced {
                forced_files
                    .entry(t.clone())
                    .or_insert_with(|| json!({"absent": true, "states": []}));
            } else {
                if files.contains_key(t) && !stored.contains(t) {
                    return Err(StoreError::Integrity(format!(
                        "Original snapshot is missing rollback file: {t}"
                    )));
                }
                materialized_rollback.insert(t.clone());
            }
        }

        let policy = Self::build_recovery_policy(
            files,
            &mut forced_files,
            &hashes,
            &touched,
            deletion,
            &result_root,
        )?;

        let manifest_sha = existing_forced
            .as_ref()
            .and_then(|m| m.get("manifest_sha256"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or(sha256_file(&self.snapshot.join("manifest.json"))?);
        let stage = existing_forced
            .as_ref()
            .and_then(|m| m.get("stage"))
            .and_then(Value::as_str)
            .unwrap_or("required");
        let reason = existing_forced
            .as_ref()
            .and_then(|m| m.get("reason"))
            .and_then(Value::as_str)
            .unwrap_or("unmaterialized_rollback");
        let marker = json!({
            "schema": 1,
            "stage": stage,
            "reason": reason,
            "manifest_sha256": manifest_sha,
            "packages": forced_packages.into_iter().collect::<Vec<_>>(),
            "files": Value::Object(forced_files),
        });
        let full_policy = json!({
            "schema": 1,
            "watchdog_absent": true,
            "files": Value::Object(policy),
        });
        RecoveryFilePolicy::validate(&full_policy)?;
        // Persist durable forced-redownload marker BEFORE any live deletion.
        self.journal.set_forced_redownload(marker.clone())?;
        self.rollback_paths = materialized_rollback;
        self.rollback_policy = Some(full_policy);
        self.forced_redownload = Some(marker);
        Ok(true)
    }

    fn execute_mixed_rollback(
        &mut self,
        proof: &VerifiedOriginals,
        before_write: &mut dyn FnMut(&mut SessionJournal, &Path) -> Result<(), StoreError>,
    ) -> Result<(), StoreError> {
        let original = self.original(proof)?;
        let files = original
            .get("files")
            .and_then(Value::as_object)
            .ok_or_else(|| StoreError::Integrity("Originals manifest missing files".to_owned()))?;
        let mut marker = self
            .forced_redownload
            .clone()
            .ok_or_else(|| StoreError::Validation("Forced redownload not prepared".to_owned()))?;
        let mat_paths: Vec<String> = self.rollback_paths.iter().cloned().collect();
        let forced_names: Vec<String> = marker["files"]
            .as_object()
            .ok_or_else(|| StoreError::Integrity("Forced redownload missing files".to_owned()))?
            .keys()
            .cloned()
            .collect();

        for name in mat_paths.iter().chain(forced_names.iter()) {
            self.worker
                .clear_session_temp(self.journal.id(), name)
                .map_err(|e| StoreError::Integrity(e.to_string()))?;
        }
        for name in files.keys().filter(|k| k.starts_with("Watchdog/")) {
            self.worker
                .clear_session_temp(self.journal.id(), name)
                .map_err(|e| StoreError::Integrity(e.to_string()))?;
        }

        // Fail closed on unexpected live bytes or extra files BEFORE modifying or deleting anything.
        self.guarded("audit", "", None)?;
        self.generation += 1;

        marker["stage"] = json!("deleting");
        self.journal.set_forced_redownload(marker.clone())?;
        if self.journal.has_mutation_intent() {
            self.journal.outcome(PatchPhase::Restoring, None)?;
        }

        // 1. Exact rollback for materialized touched paths.
        for relative in &mat_paths {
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

        // 2. Guarded idempotent delete for unmaterialized package files.
        for relative in &forced_names {
            self.journal
                .intent(MutationOperation::DeleteFile, json!({"path": relative}))?;
            self.guarded("delete", relative, None)?;
            self.journal.outcome(PatchPhase::Restoring, None)?;
        }

        // 3. Idempotent clear Watchdog: the locked command audits the post-deletion policy over all
        //    paths, then recreates and verifies an empty Watchdog directory (never old full snapshot).
        let post_policy = build_post_forced_policy(files, &forced_names)?;
        self.rollback_policy = Some(post_policy);
        self.journal
            .intent(MutationOperation::ClearWatchdog, json!({}))?;
        self.guarded("clear_watchdog", "", None)?;
        self.journal.outcome(PatchPhase::Restoring, None)?;
        self.generation += 1;
        self.rollback_policy = None;
        self.forced_redownload = None;

        marker["stage"] = json!("deleted");
        let mut updates = Map::new();
        updates.insert("forced_redownload".to_owned(), marker);
        updates.insert(
            "waiting_reason".to_owned(),
            json!(super::worker_status::SOURCE_DOWNLOADS),
        );
        updates.insert("packages_dirty".to_owned(), json!(false));
        updates.insert("patch_payload_verified".to_owned(), json!(false));
        self.journal.outcome(PatchPhase::Restoring, Some(&updates))?;
        Ok(())
    }

    /// Exact full staged hash/length comparison, only after independent current-layer verification.
    pub fn changed_writes(
        &self,
        hashes: &Map<String, Value>,
        proof: &VerifiedOriginals,
    ) -> Result<Vec<String>, StoreError> {
        match self.plan_changed_writes(hashes, proof)? {
            ChangedWrites::Ready(changed) => Ok(changed),
            ChangedWrites::Unmaterialized(targets) => Err(StoreError::Integrity(format!(
                "Snapshot is missing required package files for write: {}",
                if targets.packages.is_empty() {
                    targets.changed_files.join(", ")
                } else {
                    targets.packages.join(", ")
                }
            ))),
        }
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
        if !rollback {
            let manifest_path = self.snapshot.join("manifest.json");
            let manifest = match &self.cached_originals {
                Some((cached_gen, cached)) if *cached_gen == self.generation => cached.clone(),
                _ => {
                    if !manifest_path.is_file() {
                        return Err(StoreError::Integrity(
                            "Missing snapshot manifest before write".to_owned(),
                        ));
                    }
                    receipts::parse(&fs::read(&manifest_path)?)?
                }
            };
            if is_unmaterialized_target(&manifest, relative)? {
                return Err(StoreError::Integrity(format!(
                    "Cannot write unmaterialized target: {relative}"
                )));
            }
        }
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
        if let Some(obj) = expected.as_object_mut() {
            obj.insert("schema".to_owned(), json!(1));
            obj.remove("stored");
        }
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
    pub fn finish_apply(&mut self, hashes: &Map<String, Value>, originals: Option<&VerifiedOriginals>) -> Result<Value, StoreError> {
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
        Ok(expected)
    }

    /// Capture rollback policy from the journal before recovery installs/outcomes can clear intent.
    pub fn prepare_rollback(&mut self, proof: &VerifiedOriginals) -> Result<(), StoreError> {
        if self.try_prepare_forced_rollback(proof)? {
            return Ok(());
        }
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

        let stored = crate::mobile_snapshot::stored_paths(&original)
            .map_err(|e| StoreError::Integrity(e.message))?;
        for relative in &self.rollback_paths {
            if files.contains_key(relative) && !stored.contains(relative) {
                return Err(StoreError::Integrity(format!(
                    "Original snapshot is missing rollback file: {relative}"
                )));
            }
        }
        for relative in files.keys().filter(|k| k.starts_with("Watchdog/")) {
            if !stored.contains(relative) {
                return Err(StoreError::Integrity(format!(
                    "Original snapshot is missing Watchdog rollback file: {relative}"
                )));
            }
        }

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
        if self.forced_redownload.is_some() {
            return self.execute_mixed_rollback(active_proof, before_write);
        }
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
        self.forced_redownload = None;
        let mut updates = Map::new();
        updates.insert("packages_dirty".to_owned(), json!(false));
        updates.insert("patch_payload_verified".to_owned(), json!(false));
        self.journal.outcome(PatchPhase::Restoring, Some(&updates))?;
        Ok(())
    }
}

fn is_unmaterialized_target(manifest: &Value, relative: &str) -> Result<bool, StoreError> {
    let files = manifest
        .get("files")
        .and_then(Value::as_object)
        .ok_or_else(|| StoreError::Integrity("Originals manifest missing files".to_owned()))?;
    let stored = crate::mobile_snapshot::stored_paths(manifest)
        .map_err(|e| StoreError::Integrity(e.message))?;
    if files.contains_key(relative) && !stored.contains(relative) {
        return Ok(true);
    }
    if let Some(pkg) = crate::mobile_snapshot::package_of_path(relative) {
        let listed = files
            .keys()
            .any(|p| crate::mobile_snapshot::package_of_path(p) == Some(pkg));
        if listed {
            let materialized = crate::mobile_snapshot::materialized_packages(manifest)
                .map_err(|e| StoreError::Integrity(e.message))?;
            if !materialized.contains(pkg) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn find_unmaterialized_targets(
    manifest: &Value,
    changed: &[String],
) -> Result<Option<UnmaterializedTargets>, StoreError> {
    let files = manifest
        .get("files")
        .and_then(Value::as_object)
        .ok_or_else(|| StoreError::Integrity("Missing files in originals".to_owned()))?;
    let stored = crate::mobile_snapshot::stored_paths(manifest)
        .map_err(|e| StoreError::Integrity(e.message))?;
    let materialized = crate::mobile_snapshot::materialized_packages(manifest)
        .map_err(|e| StoreError::Integrity(e.message))?;
    let listed_packages: BTreeSet<&str> = files
        .keys()
        .filter_map(|p| crate::mobile_snapshot::package_of_path(p))
        .collect();
    let mut packages = BTreeSet::new();
    let mut changed_files = Vec::new();
    for name in changed {
        let relative = format!("packages/{name}");
        let mut unmat = files.contains_key(&relative) && !stored.contains(&relative);
        if let Some(pkg) = crate::mobile_snapshot::package_of_path(&relative)
            && listed_packages.contains(pkg)
            && !materialized.contains(pkg)
        {
            unmat = true;
            packages.insert(pkg.to_owned());
        }
        if unmat {
            changed_files.push(relative);
        }
    }
    if packages.is_empty() && changed_files.is_empty() {
        Ok(None)
    } else {
        Ok(Some(UnmaterializedTargets {
            packages: packages.into_iter().collect(),
            changed_files,
        }))
    }
}

fn build_post_forced_policy(
    orig_files: &Map<String, Value>,
    forced_names: &[String],
) -> Result<Value, StoreError> {
    let forced_set: BTreeSet<&str> = forced_names.iter().map(String::as_str).collect();
    let mut policy = Map::new();
    for (name, orig_entry) in orig_files {
        if forced_set.contains(name.as_str()) {
            policy.insert(name.clone(), json!({"absent": true, "states": []}));
        } else if name.starts_with("Watchdog/") {
            // `clear_watchdog` audits before removing Watchdog, so original or already-absent
            // Watchdog files are both valid; the locked command then recreates an empty directory.
            policy.insert(
                name.clone(),
                json!({"absent": true, "states": [orig_entry.clone()]}),
            );
        } else {
            policy.insert(
                name.clone(),
                json!({"absent": false, "states": [orig_entry.clone()]}),
            );
        }
    }
    for name in forced_names {
        policy
            .entry(name.clone())
            .or_insert_with(|| json!({"absent": true, "states": []}));
    }
    let post = json!({
        "schema": 1,
        "watchdog_absent": true,
        "files": Value::Object(policy),
    });
    RecoveryFilePolicy::validate(&post)?;
    Ok(post)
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
        assert!(root.join("game/Watchdog").is_dir());
        assert_eq!(
            fs::read_dir(root.join("game/Watchdog")).unwrap().count(),
            0
        );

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

    #[test]
    fn changed_writes_validates_live_layer_when_invoked_directly() {
        let root = temp_dir("tx_cw_direct_validate");
        let game = root.join("game");
        let sessions = root.join("sessions");
        fs::create_dir_all(game.join("packages/1")).unwrap();
        fs::write(game.join("packages/1/1.db"), b"orig-1").unwrap();
        let sha1 = sha256_file(&game.join("packages/1/1.db")).unwrap();

        let worker = FakeAndroidWorker::new(game.clone());
        let mut journal = SessionJournal::create(
            &sessions,
            &"a".repeat(64),
            &"b".repeat(64),
            None,
            None,
            None,
        )
        .unwrap();
        let sess = journal.directory().to_path_buf();
        let snap = sess.join("snapshot");
        fs::create_dir_all(snap.join("packages/1")).unwrap();
        fs::write(snap.join("packages/1/1.db"), b"orig-1").unwrap();
        let manifest = json!({
            "schema": 2,
            "files": {"packages/1/1.db": {"bytes": 6, "sha256": sha1}},
            "stored": ["packages/1/1.db"],
            "directories": ["packages", "packages/1"],
            "bytes": 6,
            "game_info": {"version": "1.0"}
        });
        fs::write(snap.join("manifest.json"), manifest.to_string()).unwrap();
        fs::create_dir_all(sess.join("out/1")).unwrap();
        fs::write(sess.join("out/1/1.db"), b"patched-1").unwrap();
        let patched_sha = sha256_file(&sess.join("out/1/1.db")).unwrap();
        let mut hashes = Map::new();
        hashes.insert("1/1.db".to_owned(), json!(patched_sha));

        let mut tx = GameFileTransaction::new(&mut journal, &worker);
        let proof = tx.verify_originals().unwrap();
        let changed = tx.changed_writes(&hashes, &proof).unwrap();
        assert_eq!(changed, vec!["1/1.db".to_owned()]);
        let validations = worker
            .calls()
            .into_iter()
            .filter(|c| c.starts_with("validate_game_snapshot:"))
            .count();
        assert_eq!(validations, 1);

        fs::write(game.join("packages/1/1.db"), b"drifted").unwrap();
        assert!(tx.changed_writes(&hashes, &proof).is_err());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn mixed_rollback_restores_materialized_deletes_unmaterialized_and_resumes_each_crash() {
        for crash_stage in ["after_marker", "mid_delete", "after_watchdog"] {
            let root = temp_dir(&format!("tx_mixed_rb_{crash_stage}"));
            let game = root.join("game");
            let sessions = root.join("sessions");
            fs::create_dir_all(game.join("packages/1")).unwrap();
            fs::create_dir_all(game.join("packages/2")).unwrap();
            fs::create_dir_all(game.join("Watchdog")).unwrap();
            fs::write(game.join("packages/1/1.db"), b"orig-1").unwrap();
            fs::write(game.join("packages/2/2.db"), b"orig-2a").unwrap();
            fs::write(game.join("packages/2/2_0.db"), b"orig-2b").unwrap();
            fs::write(game.join("Watchdog/BrokenList.db"), b"wd-orig").unwrap();

            let sha1 = sha256_file(&game.join("packages/1/1.db")).unwrap();
            let sha2a = sha256_file(&game.join("packages/2/2.db")).unwrap();
            let sha2b = sha256_file(&game.join("packages/2/2_0.db")).unwrap();
            let sha_wd = sha256_file(&game.join("Watchdog/BrokenList.db")).unwrap();

            let worker = FakeAndroidWorker::new(game.clone());
            let mut journal = SessionJournal::create(
                &sessions,
                &"a".repeat(64),
                &"b".repeat(64),
                None,
                None,
                None,
            )
            .unwrap();
            let sess = journal.directory().to_path_buf();
            let snap = sess.join("snapshot");
            fs::create_dir_all(snap.join("packages/1")).unwrap();
            fs::create_dir_all(snap.join("Watchdog")).unwrap();
            fs::write(snap.join("packages/1/1.db"), b"orig-1").unwrap();
            fs::write(snap.join("Watchdog/BrokenList.db"), b"wd-orig").unwrap();
            let manifest = json!({
                "schema": 2,
                "files": {
                    "packages/1/1.db": {"bytes": 6, "sha256": sha1},
                    "packages/2/2.db": {"bytes": 7, "sha256": sha2a},
                    "packages/2/2_0.db": {"bytes": 7, "sha256": sha2b},
                    "Watchdog/BrokenList.db": {"bytes": 7, "sha256": sha_wd},
                },
                "stored": ["Watchdog/BrokenList.db", "packages/1/1.db"],
                "directories": ["Watchdog", "packages", "packages/1", "packages/2"],
                "bytes": 27,
                "game_info": {"version": "1.0"}
            });
            fs::write(snap.join("manifest.json"), manifest.to_string()).unwrap();

            fs::create_dir_all(sess.join("out/1")).unwrap();
            fs::create_dir_all(sess.join("out/2")).unwrap();
            fs::write(sess.join("out/1/1.db"), b"patched-1").unwrap();
            fs::write(sess.join("out/2/2.db"), b"patched-2a").unwrap();
            let p1_sha = sha256_file(&sess.join("out/1/1.db")).unwrap();
            let p2_sha = sha256_file(&sess.join("out/2/2.db")).unwrap();
            let hashes = json!({"1/1.db": p1_sha, "2/2.db": p2_sha});
            fs::write(sess.join("staged-hashes.json"), hashes.to_string()).unwrap();

            journal
                .intent(
                    MutationOperation::WriteFile,
                    json!({"path": "packages/1/1.db", "sha256": p1_sha, "bytes": 9}),
                )
                .unwrap();
            fs::write(game.join("packages/1/1.db"), b"patched-1").unwrap();
            journal.file_committed("packages/1/1.db").unwrap();
            journal
                .intent(
                    MutationOperation::WriteFile,
                    json!({"path": "packages/2/2.db", "sha256": p2_sha, "bytes": 10}),
                )
                .unwrap();
            fs::write(game.join("packages/2/2.db"), b"patched-2a").unwrap();
            journal.file_committed("packages/2/2.db").unwrap();

            let fail_op = match crash_stage {
                "after_marker" => format!("reconcile:{}:delete:packages/2/2.db", journal.id()),
                "mid_delete" => format!("reconcile:{}:delete:packages/2/2_0.db", journal.id()),
                "after_watchdog" => format!("reconcile:{}:clear_watchdog:", journal.id()),
                _ => unreachable!(),
            };
            worker.state.lock().unwrap().fail_next = Some((
                fail_op,
                super::super::worker::WorkerError::Remote("simulated cut".to_owned()),
            ));
            {
                let mut tx = GameFileTransaction::new(&mut journal, &worker);
                assert!(tx.rollback(None, &mut |_, _| Ok(())).is_err());
            }
            let mut resumed = SessionJournal::load(&sess).unwrap();
            assert!(resumed.has_pending_forced_redownload());
            if crash_stage == "after_watchdog" {
                let _ = fs::remove_dir_all(game.join("Watchdog"));
            }
            {
                let mut tx = GameFileTransaction::new(&mut resumed, &worker);
                tx.rollback(None, &mut |_, _| Ok(()))
                    .expect("resumed mixed rollback");
            }
            assert_eq!(fs::read(game.join("packages/1/1.db")).unwrap(), b"orig-1");
            assert!(!game.join("packages/2/2.db").exists());
            assert!(!game.join("packages/2/2_0.db").exists());
            assert!(game.join("Watchdog").is_dir());
            assert_eq!(fs::read_dir(game.join("Watchdog")).unwrap().count(), 0);
            assert_eq!(resumed.forced_redownload_stage(), Some("deleted"));
            assert!(!resumed.dirty_packages());
            let _ = fs::remove_dir_all(&root);
        }
    }

    #[test]
    fn forced_redownload_fails_closed_on_unexpected_bytes_or_extra_file() {
        for mode in ["unexpected_bytes", "extra_file"] {
            let root = temp_dir(&format!("tx_forced_fail_closed_{mode}"));
            let game = root.join("game");
            let sessions = root.join("sessions");
            fs::create_dir_all(game.join("packages/1")).unwrap();
            fs::create_dir_all(game.join("packages/2")).unwrap();
            fs::write(game.join("packages/1/1.db"), b"orig-1").unwrap();
            fs::write(game.join("packages/2/2.db"), b"orig-2").unwrap();
            let sha1 = sha256_file(&game.join("packages/1/1.db")).unwrap();
            let sha2 = sha256_file(&game.join("packages/2/2.db")).unwrap();

            let worker = FakeAndroidWorker::new(game.clone());
            let mut journal = SessionJournal::create(
                &sessions,
                &"a".repeat(64),
                &"b".repeat(64),
                None,
                None,
                None,
            )
            .unwrap();
            let sess = journal.directory().to_path_buf();
            let snap = sess.join("snapshot");
            fs::create_dir_all(snap.join("packages/1")).unwrap();
            fs::write(snap.join("packages/1/1.db"), b"orig-1").unwrap();
            let manifest = json!({
                "schema": 2,
                "files": {
                    "packages/1/1.db": {"bytes": 6, "sha256": sha1},
                    "packages/2/2.db": {"bytes": 6, "sha256": sha2},
                },
                "stored": ["packages/1/1.db"],
                "directories": ["packages", "packages/1", "packages/2"],
                "bytes": 12,
                "game_info": {"version": "1.0"}
            });
            fs::write(snap.join("manifest.json"), manifest.to_string()).unwrap();

            let targets = UnmaterializedTargets {
                packages: vec!["2".to_owned()],
                changed_files: vec!["packages/2/2.db".to_owned()],
            };
            let mut tx = GameFileTransaction::new(&mut journal, &worker);
            let proof = tx.verify_originals().unwrap();
            tx.begin_forced_redownload(&proof, &targets, "unmaterialized_target")
                .unwrap();

            if mode == "unexpected_bytes" {
                fs::write(game.join("packages/2/2.db"), b"UNKNOWN-USER-DATA").unwrap();
            } else {
                fs::write(game.join("packages/2/unknown.extra"), b"KEEP-ME").unwrap();
            }

            assert!(tx.execute_forced_redownload(&proof).is_err());
            if mode == "unexpected_bytes" {
                assert_eq!(
                    fs::read(game.join("packages/2/2.db")).unwrap(),
                    b"UNKNOWN-USER-DATA"
                );
            } else {
                assert_eq!(
                    fs::read(game.join("packages/2/unknown.extra")).unwrap(),
                    b"KEEP-ME"
                );
                assert_eq!(fs::read(game.join("packages/2/2.db")).unwrap(), b"orig-2");
            }
            let _ = fs::remove_dir_all(&root);
        }
    }

    #[test]
    fn schema2_stored_subset_apply_and_rollback_succeed_and_missing_rollback_fails_closed() {
        let root = temp_dir("tx_schema2");
        let game = root.join("game");
        let sessions = root.join("sessions");
        fs::create_dir_all(game.join("packages/1")).unwrap();
        fs::create_dir_all(game.join("packages/2")).unwrap();
        fs::create_dir_all(game.join("Watchdog")).unwrap();
        fs::write(game.join("packages/1/1.db"), b"orig-1").unwrap();
        fs::write(game.join("packages/2/2.db"), b"orig-2-untouched").unwrap();
        fs::write(game.join("Watchdog/BrokenList.db"), b"wd-1").unwrap();

        let worker = FakeAndroidWorker::new(game.clone());
        let mut journal = SessionJournal::create(
            &sessions,
            &"a".repeat(64),
            &"b".repeat(64),
            None,
            None,
            None,
        )
        .expect("journal");
        let session_root = journal.directory().to_path_buf();
        let snapshot = session_root.join("snapshot");
        fs::create_dir_all(snapshot.join("packages/1")).unwrap();
        fs::create_dir_all(snapshot.join("Watchdog")).unwrap();
        fs::write(snapshot.join("packages/1/1.db"), b"orig-1").unwrap();
        fs::write(snapshot.join("Watchdog/BrokenList.db"), b"wd-1").unwrap();

        let sha1 = sha256_file(&game.join("packages/1/1.db")).unwrap();
        let sha2 = sha256_file(&game.join("packages/2/2.db")).unwrap();
        let shawd = sha256_file(&game.join("Watchdog/BrokenList.db")).unwrap();
        let manifest = json!({
            "schema": 2,
            "files": {
                "packages/1/1.db": {"bytes": 6, "sha256": sha1},
                "packages/2/2.db": {"bytes": 16, "sha256": sha2},
                "Watchdog/BrokenList.db": {"bytes": 4, "sha256": shawd},
            },
            "stored": [
                "Watchdog/BrokenList.db",
                "packages/1/1.db"
            ],
            "directories": ["Watchdog", "packages", "packages/1", "packages/2"],
            "bytes": 26,
            "game_info": {"version": "1.0"}
        });
        fs::write(
            snapshot.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();

        let out_dir = session_root.join("out/1");
        fs::create_dir_all(&out_dir).unwrap();
        let staged_file = out_dir.join("1.db");
        fs::write(&staged_file, b"patched-1").unwrap();
        let patched_sha = sha256_file(&staged_file).unwrap();
        let mut hashes = Map::new();
        hashes.insert("1/1.db".to_owned(), json!(patched_sha));
        fs::write(
            session_root.join("staged-hashes.json"),
            Value::Object(hashes.clone()).to_string(),
        )
        .unwrap();

        {
            let mut tx = GameFileTransaction::new(&mut journal, &worker);
            let proof = tx.verify_originals().expect("verify schema 2 originals");
            tx.write("packages/1/1.db", &staged_file, &patched_sha, false)
                .expect("write");
            tx.finish_apply(&hashes, Some(&proof)).expect("finish_apply");
            let applied_path = tx.verify_applied_manifest().expect("verify applied");
            let applied: Value = serde_json::from_slice(&fs::read(&applied_path).unwrap()).unwrap();
            assert_eq!(applied["schema"], 1);
            assert!(applied.get("stored").is_none());
            assert!(
                applied["files"]
                    .as_object()
                    .unwrap()
                    .contains_key("packages/2/2.db")
            );
        }
        assert_eq!(fs::read(game.join("packages/1/1.db")).unwrap(), b"patched-1");
        assert_eq!(
            fs::read(game.join("packages/2/2.db")).unwrap(),
            b"orig-2-untouched"
        );

        // Rollback succeeds using stored originals (packages/1/1.db + Watchdog).
        {
            let mut tx = GameFileTransaction::new(&mut journal, &worker);
            tx.rollback(None, &mut |_, _| Ok(())).expect("rollback");
        }
        assert_eq!(fs::read(game.join("packages/1/1.db")).unwrap(), b"orig-1");
        assert_eq!(fs::read(game.join("Watchdog/BrokenList.db")).unwrap(), b"wd-1");

        // Now verify prepare_rollback fails closed if a touched file is NOT in stored.
        let root2 = temp_dir("tx_schema2_missing_rb");
        let game2 = root2.join("game");
        let sessions2 = root2.join("sessions");
        fs::create_dir_all(game2.join("packages/1")).unwrap();
        fs::create_dir_all(game2.join("packages/2")).unwrap();
        fs::write(game2.join("packages/1/1.db"), b"orig-1").unwrap();
        fs::write(game2.join("packages/2/2.db"), b"orig-2").unwrap();
        let worker2 = FakeAndroidWorker::new(game2.clone());
        let mut journal2 = SessionJournal::create(
            &sessions2,
            &"c".repeat(64),
            &"d".repeat(64),
            None,
            None,
            None,
        )
        .expect("journal2");
        let sess2 = journal2.directory().to_path_buf();
        let snap2 = sess2.join("snapshot");
        fs::create_dir_all(snap2.join("packages/1")).unwrap();
        fs::write(snap2.join("packages/1/1.db"), b"orig-1").unwrap();
        let manifest2 = json!({
            "schema": 2,
            "files": {
                "packages/1/1.db": {"bytes": 6, "sha256": sha1},
                "packages/2/2.db": {"bytes": 6, "sha256": sha256_file(&game2.join("packages/2/2.db")).unwrap()},
            },
            "stored": ["packages/1/1.db"],
            "directories": ["packages", "packages/1", "packages/2"],
            "bytes": 12,
            "game_info": {"version": "1.0"}
        });
        fs::write(
            snap2.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest2).unwrap(),
        )
        .unwrap();
        fs::create_dir_all(sess2.join("out/2")).unwrap();
        let staged2 = sess2.join("out/2/2.db");
        fs::write(&staged2, b"patched-2").unwrap();
        let sha_p2 = sha256_file(&staged2).unwrap();
        let mut hashes2 = Map::new();
        hashes2.insert("2/2.db".to_owned(), json!(sha_p2));
        fs::write(
            sess2.join("staged-hashes.json"),
            Value::Object(hashes2.clone()).to_string(),
        )
        .unwrap();
        {
            let mut tx = GameFileTransaction::new(&mut journal2, &worker2);
            let proof = tx.verify_originals().expect("verify originals 2");
            let write_err = tx.write("packages/2/2.db", &staged2, &sha_p2, false)
                .unwrap_err();
            assert!(matches!(write_err, StoreError::Integrity(_)));
            let cw_err = tx.changed_writes(&hashes2, &proof).unwrap_err();
            assert!(matches!(cw_err, StoreError::Integrity(_)));
            let orig2_sha = sha256_file(&game2.join("packages/2/2.db")).unwrap();
            tx.journal_mut()
                .intent(
                    MutationOperation::WriteFile,
                    json!({"path": "packages/2/2.db", "sha256": sha_p2, "bytes": 9}),
                )
                .unwrap();
            fs::write(game2.join("packages/2/2.db"), b"patched-2").unwrap();
            tx.journal_mut()
                .file_committed("packages/2/2.db")
                .unwrap();
            tx.prepare_rollback(&proof).expect("prepare forced rollback");
            let marker = tx
                .journal_mut()
                .forced_redownload()
                .expect("durable marker persisted before deletion")
                .clone();
            assert_eq!(marker["stage"], "required");
            assert_eq!(marker["packages"], json!(["2"]));
            assert!(
                marker["files"]["packages/2/2.db"]["states"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|s| s["sha256"] == orig2_sha)
            );
            tx.rollback(Some(&proof), &mut |_, _| Ok(()))
                .expect("forced rollback");
            assert!(!game2.join("packages/2/2.db").exists());
            assert_eq!(fs::read(game2.join("packages/1/1.db")).unwrap(), b"orig-1");
            assert_eq!(tx.journal_mut().forced_redownload_stage(), Some("deleted"));
        }

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&root2);
    }
}
