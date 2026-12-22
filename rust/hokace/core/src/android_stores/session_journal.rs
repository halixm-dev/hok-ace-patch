//! Crash-safe per-session patch journal and retired snapshot reclamation rules.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

use super::durable_files::{self, is_symlink_or_reparse, suffix_path};
use super::error::StoreError;
use super::policy::{
    ApkIdentity, is_valid_sha256, is_valid_uuid, safe_path, validate_game_relative_path,
};
use super::receipts;

const INITIALIZING_PREFIX: &str = ".creating-";
const MAX_JOURNAL_BYTES: usize = 1024 * 1024;
const MAX_TRACKED_FILES: usize = 8192;
const MAX_UNCONFIRMED_HISTORY: usize = 64;
const MAX_ERROR_CHARS: usize = 4096;

/// Checkpoint keys that [`SessionJournal::record`] is permitted to update.
pub const RECORD_KEYS: [&str; 33] = [
    "snapshot_attempt",
    "snapshot_rename",
    "snapshot_ready",
    "build_attempt",
    "build_identity",
    "sealed_delta",
    "sealed_hashes",
    "finalization_plan",
    "finalized",
    "finalization_pending",
    "finalization_intent",
    "sealed_active",
    "sealed_record",
    "waiting_reason",
    "counts",
    "remove",
    "removed_count",
    "retired_snapshots",
    RetiredSnapshots::RELEASED,
    "inputs_invalidated",
    "stopped",
    "build_storage_estimate",
    "build_storage_check",
    "storage_wait",
    "language",
    "redownload_plan",
    "redownload_plan_sha256",
    "redownloaded",
    "redownload_kept",
    "recovery_original_hash_passes",
    "completion_reuse",
    "forced_redownload",
    "foreign_base",
];

const IDENTITY_KEYS: [&str; 9] = [
    "schema",
    "id",
    "recovery_id",
    "engine_id",
    "root_installed",
    "mutation_intent",
    "phase",
    "run_id",
    "authorization_key",
];

/// Lifecycle phase of a [`SessionJournal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchPhase {
    Prepared,
    WaitingForGameUpdate,
    SnapshotAccessInstalled,
    SnapshotReady,
    NormalRestoredForBuild,
    Building,
    Staged,
    ApplyAccessInstalled,
    Applying,
    Restoring,
    Complete,
    RecoveryRequired,
    Cancelled,
}

impl PatchPhase {
    /// Wire string representation.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Prepared => "PREPARED",
            Self::WaitingForGameUpdate => "WAITING_FOR_GAME_UPDATE",
            Self::SnapshotAccessInstalled => "SNAPSHOT_ACCESS_INSTALLED",
            Self::SnapshotReady => "SNAPSHOT_READY",
            Self::NormalRestoredForBuild => "NORMAL_RESTORED_FOR_BUILD",
            Self::Building => "BUILDING",
            Self::Staged => "STAGED",
            Self::ApplyAccessInstalled => "APPLY_ACCESS_INSTALLED",
            Self::Applying => "APPLYING",
            Self::Restoring => "RESTORING",
            Self::Complete => "COMPLETE",
            Self::RecoveryRequired => "RECOVERY_REQUIRED",
            Self::Cancelled => "CANCELLED",
        }
    }

    /// Whether this phase is terminal (`COMPLETE` or `CANCELLED`).
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Complete | Self::Cancelled)
    }
}

impl FromStr for PatchPhase {
    type Err = StoreError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "PREPARED" => Ok(Self::Prepared),
            "WAITING_FOR_GAME_UPDATE" => Ok(Self::WaitingForGameUpdate),
            "SNAPSHOT_ACCESS_INSTALLED" => Ok(Self::SnapshotAccessInstalled),
            "SNAPSHOT_READY" => Ok(Self::SnapshotReady),
            "NORMAL_RESTORED_FOR_BUILD" => Ok(Self::NormalRestoredForBuild),
            "BUILDING" => Ok(Self::Building),
            "STAGED" => Ok(Self::Staged),
            "APPLY_ACCESS_INSTALLED" => Ok(Self::ApplyAccessInstalled),
            "APPLYING" => Ok(Self::Applying),
            "RESTORING" => Ok(Self::Restoring),
            "COMPLETE" => Ok(Self::Complete),
            "RECOVERY_REQUIRED" => Ok(Self::RecoveryRequired),
            "CANCELLED" => Ok(Self::Cancelled),
            _ => Err(StoreError::Validation(format!("Unknown patch phase: {s}"))),
        }
    }
}

impl std::fmt::Display for PatchPhase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Durable mutation intent operation recorded before mutating device state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MutationOperation {
    InstallAccess,
    InstallNormal,
    FirstUninstall,
    FirstInstall,
    WriteFile,
    DeleteFile,
    ClearWatchdog,
    RollbackFile,
    RestoreWatchdog,
}

impl MutationOperation {
    /// Wire string representation.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InstallAccess => "install_access",
            Self::InstallNormal => "install_normal",
            Self::FirstUninstall => "first_uninstall",
            Self::FirstInstall => "first_install",
            Self::WriteFile => "write_file",
            Self::DeleteFile => "delete_file",
            Self::ClearWatchdog => "clear_watchdog",
            Self::RollbackFile => "rollback_file",
            Self::RestoreWatchdog => "restore_watchdog",
        }
    }
}

impl FromStr for MutationOperation {
    type Err = StoreError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "install_access" => Ok(Self::InstallAccess),
            "install_normal" => Ok(Self::InstallNormal),
            "first_uninstall" => Ok(Self::FirstUninstall),
            "first_install" => Ok(Self::FirstInstall),
            "write_file" => Ok(Self::WriteFile),
            "delete_file" => Ok(Self::DeleteFile),
            "clear_watchdog" => Ok(Self::ClearWatchdog),
            "rollback_file" => Ok(Self::RollbackFile),
            "restore_watchdog" => Ok(Self::RestoreWatchdog),
            _ => Err(StoreError::Validation("Unknown journal operation".into())),
        }
    }
}

impl std::fmt::Display for MutationOperation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

fn now_ms() -> Result<u64, StoreError> {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|err| StoreError::Io(format!("System clock before epoch: {err}")))?;
    u64::try_from(duration.as_millis())
        .map_err(|_| StoreError::Io("System timestamp overflow".into()))
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

fn validate_session_directory(directory: &Path) -> Result<String, StoreError> {
    let dir_name = directory
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| StoreError::Validation("Invalid session directory".into()))?;
    if !is_valid_uuid(dir_name) {
        return Err(StoreError::Validation("Invalid patch session".into()));
    }
    let dir_meta = fs::symlink_metadata(directory).map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            StoreError::NotFound("Invalid session directory".into())
        } else {
            StoreError::from(err)
        }
    })?;
    if is_symlink_or_reparse(&dir_meta) || !dir_meta.is_dir() {
        return Err(StoreError::Validation("Invalid session directory".into()));
    }
    Ok(dir_name.to_owned())
}

fn read_journal_file(directory: &Path) -> Result<Value, StoreError> {
    let path = directory.join("journal.json");
    let bak_path = suffix_path(&path, ".bak");
    let mut found_candidate = false;
    for candidate in [&path, &bak_path] {
        match fs::symlink_metadata(candidate) {
            Ok(meta) => {
                found_candidate = true;
                if is_symlink_or_reparse(&meta)
                    || !meta.is_file()
                    || meta.len() == 0
                    || meta.len() > MAX_JOURNAL_BYTES as u64
                {
                    return Err(StoreError::Validation(
                        "Session journal is missing, linked or oversized".into(),
                    ));
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
    }
    if !found_candidate {
        return Err(StoreError::NotFound(
            "Session journal is missing, linked or oversized".into(),
        ));
    }

    let bytes = durable_files::read_committed(&path)?;
    if bytes.is_empty() || bytes.len() > MAX_JOURNAL_BYTES {
        return Err(StoreError::Validation(
            "Session journal is missing or oversized".into(),
        ));
    }
    let value = receipts::parse(&bytes)?;
    if !value.is_object() {
        return Err(StoreError::Validation("Unsupported session journal".into()));
    }
    Ok(value)
}

fn validate_journal_schema(obj: &Map<String, Value>, dir_name: &str) -> Result<(), StoreError> {
    let schema = obj
        .get("schema")
        .and_then(Value::as_u64)
        .filter(|s| matches!(s, 1 | 2))
        .ok_or_else(|| StoreError::Validation("Unsupported session journal".into()))?;
    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| StoreError::Validation("Unsupported session journal".into()))?;
    if id != dir_name {
        return Err(StoreError::Validation("Unsupported session journal".into()));
    }

    if schema == 2 {
        let run_id = obj
            .get("run_id")
            .and_then(Value::as_str)
            .ok_or_else(|| StoreError::Validation("Missing run_id".into()))?;
        let auth_key = obj
            .get("authorization_key")
            .and_then(Value::as_str)
            .ok_or_else(|| StoreError::Validation("Missing authorization_key".into()))?;
        if run_id != dir_name || !is_valid_sha256(auth_key) {
            return Err(StoreError::Validation("Invalid schema 2 authority".into()));
        }
        if obj
            .get("normal_verified")
            .and_then(Value::as_bool)
            .is_none()
            || obj.get("packages_dirty").and_then(Value::as_bool).is_none()
        {
            return Err(StoreError::Validation("Missing schema 2 flags".into()));
        }
        for key in ["created_ms", "updated_ms"] {
            if obj.get(key).and_then(Value::as_u64).is_none() {
                return Err(StoreError::Validation(format!("Invalid {key}")));
            }
        }
    } else if obj.contains_key("run_id") || obj.contains_key("authorization_key") {
        return Err(StoreError::Validation(
            "Legacy journal cannot carry authorization".into(),
        ));
    }

    Ok(())
}

fn validate_journal_identities(obj: &Map<String, Value>) -> Result<bool, StoreError> {
    let recovery_id = obj
        .get("recovery_id")
        .and_then(Value::as_str)
        .filter(|s| is_valid_sha256(s))
        .ok_or_else(|| StoreError::Validation("Invalid recovery identity".into()))?;
    let _engine_id = obj
        .get("engine_id")
        .and_then(Value::as_str)
        .filter(|s| is_valid_sha256(s))
        .ok_or_else(|| StoreError::Validation("Invalid engine identity".into()))?;

    let created_ms = obj.get("created_ms").and_then(Value::as_u64).unwrap_or(0);
    let updated_ms = obj.get("updated_ms").and_then(Value::as_u64).unwrap_or(0);
    if created_ms == 0 || updated_ms == 0 {
        return Err(StoreError::Validation("Invalid session timestamp".into()));
    }

    if !obj.contains_key("mutation_intent") {
        return Err(StoreError::Validation(
            "Session mutation state is missing".into(),
        ));
    }
    let normal_verified = obj
        .get("normal_verified")
        .and_then(Value::as_bool)
        .ok_or_else(|| StoreError::Validation("Missing normal_verified".into()))?;
    let _packages_dirty = obj
        .get("packages_dirty")
        .and_then(Value::as_bool)
        .ok_or_else(|| StoreError::Validation("Missing packages_dirty".into()))?;

    if let Some(root_val) = obj.get("root_installed") {
        let root_id = ApkIdentity::from_json(root_val)?;
        if root_id.sha256 != recovery_id {
            return Err(StoreError::Validation("Invalid root identity".into()));
        }
    }

    Ok(normal_verified)
}

fn validate_journal_lists(obj: &Map<String, Value>) -> Result<(), StoreError> {
    let committed = obj
        .get("committed_files")
        .and_then(Value::as_array)
        .ok_or_else(|| StoreError::Validation("Missing committed_files".into()))?;
    if committed.len() > MAX_TRACKED_FILES {
        return Err(StoreError::Validation("Too many committed files".into()));
    }
    for item in committed {
        let rel = item
            .as_str()
            .ok_or_else(|| StoreError::Validation("Invalid committed file".into()))?;
        validate_game_relative_path(rel, true)?;
    }

    if let Some(attempted_val) = obj.get("attempted_files") {
        let attempted = attempted_val
            .as_array()
            .ok_or_else(|| StoreError::Validation("attempted_files must be an array".into()))?;
        if attempted.len() > MAX_TRACKED_FILES {
            return Err(StoreError::Validation("Too many attempted files".into()));
        }
        for item in attempted {
            let rel = item
                .as_str()
                .ok_or_else(|| StoreError::Validation("Invalid attempted file".into()))?;
            validate_game_relative_path(rel, true)?;
        }
    }

    if let Some(wt) = obj.get("watchdog_touched")
        && !wt.is_boolean()
    {
        return Err(StoreError::Validation(
            "watchdog_touched must be a boolean".into(),
        ));
    }

    Ok(())
}

fn validate_create_inputs(
    recovery_id: &str,
    engine_id: &str,
    root_installed: Option<&ApkIdentity>,
    run_id: Option<&str>,
    authorization_key: Option<&str>,
) -> Result<(), StoreError> {
    if !is_valid_sha256(recovery_id) {
        return Err(StoreError::Validation("Invalid recovery identity".into()));
    }
    if let Some(root_id) = root_installed
        && root_id.sha256 != recovery_id
    {
        return Err(StoreError::Validation("Invalid root identity".into()));
    }
    if !is_valid_sha256(engine_id) {
        return Err(StoreError::Validation("Invalid engine identity".into()));
    }
    if run_id.is_some() != authorization_key.is_some() {
        return Err(StoreError::Validation(
            "run_id and authorization_key must both be present or absent".into(),
        ));
    }
    if let Some(rid) = run_id
        && !is_valid_uuid(rid)
    {
        return Err(StoreError::Validation("Invalid patch session".into()));
    }
    if let Some(auth_key) = authorization_key
        && !is_valid_sha256(auth_key)
    {
        return Err(StoreError::Validation("Invalid authorization_key".into()));
    }
    Ok(())
}

fn clear_session_draft(staging: &Path, run_id: Option<&str>) -> Result<(), StoreError> {
    match fs::symlink_metadata(staging) {
        Ok(meta) => {
            if run_id.is_none() || is_symlink_or_reparse(&meta) {
                return Err(StoreError::Validation("Unowned session draft".into()));
            }
            if meta.is_dir() {
                for entry in fs::read_dir(staging)? {
                    let entry = entry?;
                    let name = entry.file_name();
                    let name_str = name.to_string_lossy();
                    let entry_meta = fs::symlink_metadata(entry.path())?;
                    let allowed_name = matches!(
                        name_str.as_ref(),
                        "journal.json" | "journal.json.bak" | "journal.json.new"
                    );
                    if !allowed_name
                        || !entry_meta.is_file()
                        || is_symlink_or_reparse(&entry_meta)
                        || entry_meta.len() > MAX_JOURNAL_BYTES as u64
                    {
                        return Err(StoreError::Validation("Unowned session draft".into()));
                    }
                }
            }
            durable_files::delete_tree(staging)?;
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(err.into()),
    }
    Ok(())
}

fn build_journal_value(
    id: String,
    recovery_id: &str,
    engine_id: &str,
    root_installed: Option<&ApkIdentity>,
    run_id: Option<&str>,
    authorization_key: Option<&str>,
) -> Result<Value, StoreError> {
    let schema: u64 = if run_id.is_some() { 2 } else { 1 };
    let mut map = Map::new();
    map.insert("schema".into(), schema.into());
    map.insert("id".into(), Value::String(id));
    map.insert("recovery_id".into(), Value::String(recovery_id.to_owned()));
    map.insert("engine_id".into(), Value::String(engine_id.to_owned()));
    map.insert(
        "phase".into(),
        Value::String(PatchPhase::Prepared.as_str().to_owned()),
    );
    map.insert("created_ms".into(), now_ms()?.into());
    map.insert("normal_verified".into(), Value::Bool(false));
    map.insert("packages_dirty".into(), Value::Bool(false));
    map.insert("mutation_intent".into(), Value::Null);
    map.insert("committed_files".into(), Value::Array(Vec::new()));
    if let Some(root_id) = root_installed {
        map.insert("root_installed".into(), root_id.to_json());
    }
    if let (Some(rid), Some(auth_key)) = (run_id, authorization_key) {
        map.insert("run_id".into(), Value::String(rid.to_owned()));
        map.insert(
            "authorization_key".into(),
            Value::String(auth_key.to_owned()),
        );
    }
    Ok(Value::Object(map))
}

/// Durable per-session journal; intent is committed before each device mutation.
#[derive(Debug, Clone)]
pub struct SessionJournal {
    directory: PathBuf,
    value: Value,
}

impl SessionJournal {
    /// Creates and atomically publishes a new session journal under `parent`.
    ///
    /// Schema 1 (`run_id` and `authorization_key` both `None`) is legacy/safety-only;
    /// schema 2 (`run_id` and `authorization_key` both `Some`) links ordinary Start authority.
    pub fn create(
        parent: &Path,
        recovery_id: &str,
        engine_id: &str,
        root_installed: Option<&ApkIdentity>,
        run_id: Option<&str>,
        authorization_key: Option<&str>,
    ) -> Result<Self, StoreError> {
        validate_create_inputs(
            recovery_id,
            engine_id,
            root_installed,
            run_id,
            authorization_key,
        )?;

        let id = match run_id {
            Some(rid) => rid.to_owned(),
            None => durable_files::new_uuid_v4()?,
        };
        let directory = parent.join(&id);
        let staging = parent.join(format!("{INITIALIZING_PREFIX}{id}"));

        if fs::symlink_metadata(&directory).is_ok() {
            return Err(StoreError::Conflict("Session already exists".into()));
        }

        clear_session_draft(&staging, run_id)?;

        let value = build_journal_value(
            id,
            recovery_id,
            engine_id,
            root_installed,
            run_id,
            authorization_key,
        )?;

        let mut draft = Self {
            directory: staging.clone(),
            value,
        };
        draft.persist()?;
        fs::rename(&staging, &directory)
            .map_err(|err| StoreError::Io(format!("Cannot publish patch journal: {err}")))?;
        durable_files::sync_directory(parent)?;
        Self::load(&directory)
    }

    /// Loads and validates an existing session journal from `directory`.
    pub fn load(directory: &Path) -> Result<Self, StoreError> {
        let dir_name = validate_session_directory(directory)?;
        let value = read_journal_file(directory)?;
        let obj = value
            .as_object()
            .ok_or_else(|| StoreError::Validation("Unsupported session journal".into()))?;

        validate_journal_schema(obj, &dir_name)?;
        let normal_verified = validate_journal_identities(obj)?;
        validate_journal_lists(obj)?;

        let phase_str = obj
            .get("phase")
            .and_then(Value::as_str)
            .ok_or_else(|| StoreError::Validation("Missing phase".into()))?;
        let phase = PatchPhase::from_str(phase_str)?;

        let result = Self {
            directory: directory.to_path_buf(),
            value,
        };

        if result.has_mutation_intent() {
            let intent = result.obj()["mutation_intent"].as_object().ok_or_else(|| {
                StoreError::Validation("mutation_intent must be an object".into())
            })?;
            let op_str = intent
                .get("operation")
                .and_then(Value::as_str)
                .ok_or_else(|| StoreError::Validation("Unknown stored mutation".into()))?;
            let _ = MutationOperation::from_str(op_str)
                .map_err(|_| StoreError::Validation("Unknown stored mutation".into()))?;
            if !intent.get("detail").is_some_and(Value::is_object) {
                return Err(StoreError::Validation(
                    "mutation_intent.detail must be an object".into(),
                ));
            }
        }

        if phase.is_terminal()
            && (!normal_verified
                || result.dirty_packages()
                || result.has_mutation_intent()
                || result.has_recovery_normal_intent()
                || result.has_pending_forced_redownload())
        {
            return Err(StoreError::Validation(
                "Terminal session recovery is unresolved".into(),
            ));
        }

        Ok(result)
    }

    /// Lists all published session journals under `parent`, ignoring `.creating-*` drafts.
    pub fn history(parent: &Path) -> Result<Vec<Self>, StoreError> {
        let entries = match fs::read_dir(parent) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err.into()),
        };
        let mut sessions = Vec::new();
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            let meta = fs::symlink_metadata(&path)?;
            if !meta.is_dir() && !is_symlink_or_reparse(&meta) {
                continue;
            }
            let name_os = entry.file_name();
            let name = name_os
                .to_str()
                .ok_or_else(|| StoreError::Validation("Invalid patch session".into()))?;
            if let Some(draft_id) = name.strip_prefix(INITIALIZING_PREFIX) {
                if !is_valid_uuid(draft_id) {
                    return Err(StoreError::Validation("Invalid patch session".into()));
                }
                continue;
            }
            if !is_valid_uuid(name) {
                return Err(StoreError::Validation("Invalid patch session".into()));
            }
            sessions.push(Self::load(&path)?);
        }
        Ok(sessions)
    }

    /// Lists all non-terminal session journals under `parent`.
    pub fn pending(parent: &Path) -> Result<Vec<Self>, StoreError> {
        Ok(Self::history(parent)?
            .into_iter()
            .filter(|journal| !journal.phase().is_terminal())
            .collect())
    }

    fn obj(&self) -> &Map<String, Value> {
        self.value.as_object().expect("journal value is an object")
    }

    fn obj_mut(&mut self) -> &mut Map<String, Value> {
        self.value
            .as_object_mut()
            .expect("journal value is an object")
    }

    /// Directory containing this journal.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// Session UUID.
    pub fn id(&self) -> &str {
        self.obj()["id"].as_str().expect("validated id")
    }

    /// Linked run UUID for schema 2 journals, or `None` for schema 1.
    pub fn run_id(&self) -> Option<&str> {
        if self.obj()["schema"].as_u64() == Some(2) {
            self.obj().get("run_id").and_then(Value::as_str)
        } else {
            None
        }
    }

    /// Linked authorization key for schema 2 journals, or `None` for schema 1.
    pub fn authorization_key(&self) -> Option<&str> {
        if self.obj()["schema"].as_u64() == Some(2) {
            self.obj().get("authorization_key").and_then(Value::as_str)
        } else {
            None
        }
    }

    /// Current [`PatchPhase`].
    pub fn phase(&self) -> PatchPhase {
        PatchPhase::from_str(self.obj()["phase"].as_str().expect("validated phase"))
            .expect("validated phase")
    }

    /// Whether a device mutation intent is currently unresolved.
    pub fn has_mutation_intent(&self) -> bool {
        !self.obj()["mutation_intent"].is_null()
    }

    /// Whether an emergency normal APK restoration intent is currently unresolved.
    pub fn has_recovery_normal_intent(&self) -> bool {
        self.obj()
            .get("recovery_normal_intent")
            .is_some_and(|v| !v.is_null())
    }

    /// Whether game packages are mid-change.
    pub fn dirty_packages(&self) -> bool {
        self.obj()
            .get("packages_dirty")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    /// Expected normal APK SHA-256 (or installed APK SHA-256 on root).
    pub fn recovery_id(&self) -> &str {
        self.obj()["recovery_id"]
            .as_str()
            .expect("validated recovery_id")
    }

    /// Root-mode installed game APK identity, if any.
    pub fn root_installed(&self) -> Option<ApkIdentity> {
        self.obj()
            .get("root_installed")
            .filter(|v| !v.is_null())
            .and_then(|v| ApkIdentity::from_json(v).ok())
    }

    /// Whether this session runs in root mode.
    pub fn is_root(&self) -> bool {
        self.obj().contains_key("root_installed")
    }

    /// Whether the run wrote and verified its whole payload.
    pub fn payload_verified(&self) -> bool {
        self.obj()
            .get("patch_payload_verified")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    /// Whether the session closed with `layer_unconfirmed` set.
    pub fn layer_unconfirmed(&self) -> bool {
        self.phase() == PatchPhase::Cancelled
            && self
                .obj()
                .get("layer_unconfirmed")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
    }

    /// Terminal phase that recovery resolves to.
    pub fn recovery_completion_phase(&self) -> PatchPhase {
        if !self.dirty_packages() && self.payload_verified() {
            PatchPhase::Complete
        } else {
            PatchPhase::Cancelled
        }
    }

    /// Returns a cloned snapshot of the underlying JSON object.
    pub fn snapshot(&self) -> Value {
        self.value.clone()
    }

    /// Active result directory derived from `build_attempt`, `redownload_plan`, or the session root.
    pub fn result_root(&self) -> Result<PathBuf, StoreError> {
        if let Some(attempt) = self
            .obj()
            .get("build_attempt")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            if !is_valid_uuid(attempt) {
                return Err(StoreError::Validation("Invalid patch session".into()));
            }
            let result = self
                .directory
                .join("build-attempts")
                .join(attempt)
                .join("result");
            return safe_path(&self.directory, &result, true);
        }
        if let Some(plan_root) = self.redownload_plan_root()? {
            return Ok(plan_root);
        }
        Ok(self.directory.clone())
    }

    /// Pinned Re-download plan directory, if any.
    pub fn redownload_plan_root(&self) -> Result<Option<PathBuf>, StoreError> {
        let Some(plan_id) = self
            .obj()
            .get("redownload_plan")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            return Ok(None);
        };
        if !is_valid_uuid(plan_id) {
            return Err(StoreError::Validation("Invalid patch session".into()));
        }
        let plan = self.directory.join("redownload-plans").join(plan_id);
        let verified = safe_path(&self.directory, &plan, true)?;
        Ok(Some(verified))
    }

    /// Why this run waits for the user rather than continuing automatically, if any.
    pub fn waiting_reason(&self) -> Option<&str> {
        self.obj()
            .get("waiting_reason")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && *s != "null")
    }

    /// Durable forced-redownload marker persisted before deleting unmaterialized package files.
    pub fn forced_redownload(&self) -> Option<&Map<String, Value>> {
        self.obj()
            .get("forced_redownload")
            .and_then(Value::as_object)
    }

    /// Current stage (`"required"`, `"deleting"`, or `"deleted"`) of a persisted forced-redownload.
    pub fn forced_redownload_stage(&self) -> Option<&str> {
        self.forced_redownload()
            .and_then(|m| m.get("stage"))
            .and_then(Value::as_str)
    }

    /// Whether a forced-redownload deletion has been recorded but not yet completed and audited.
    pub fn has_pending_forced_redownload(&self) -> bool {
        matches!(
            self.forced_redownload_stage(),
            Some("required" | "deleting")
        )
    }

    /// Atomically persists or clears (`Value::Null`) the durable forced-redownload marker.
    pub fn set_forced_redownload(&mut self, value: Value) -> Result<(), StoreError> {
        self.obj_mut().insert("forced_redownload".into(), value);
        self.persist()
    }

    /// Persists non-mutation checkpoint updates in [`RECORD_KEYS`].
    pub fn record(&mut self, updates: &Map<String, Value>) -> Result<(), StoreError> {
        if self.run_id().is_none() {
            return Err(StoreError::Validation(
                "Legacy journals carry no continuation checkpoints".into(),
            ));
        }
        for key in updates.keys() {
            if !RECORD_KEYS.contains(&key.as_str()) {
                return Err(StoreError::Validation("Unknown checkpoint record".into()));
            }
        }
        for (key, val) in updates {
            self.obj_mut().insert(key.clone(), val.clone());
        }
        self.persist()
    }

    /// Re-enters a clean, correlated continuation at `PREPARED`.
    pub fn resume_consistent(&mut self) -> Result<(), StoreError> {
        self.ensure_continuable()?;
        self.archive_unconfirmed()?;
        self.reset_for_continuation()
    }

    fn ensure_continuable(&self) -> Result<(), StoreError> {
        if self.run_id().is_none()
            || self.dirty_packages()
            || self.has_mutation_intent()
            || self.has_recovery_normal_intent()
        {
            return Err(StoreError::Conflict(
                "Only a consistent linked run can continue".into(),
            ));
        }
        if !matches!(
            self.phase(),
            PatchPhase::Prepared
                | PatchPhase::SnapshotAccessInstalled
                | PatchPhase::SnapshotReady
                | PatchPhase::Building
                | PatchPhase::Staged
                | PatchPhase::Applying
                | PatchPhase::Cancelled
                | PatchPhase::Restoring
                | PatchPhase::RecoveryRequired
        ) {
            return Err(StoreError::Conflict(
                "Continuation needs a consistent run".into(),
            ));
        }
        if self
            .obj()
            .get("finalization_pending")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Err(StoreError::Conflict(
                "Finish pristine delta finalization first".into(),
            ));
        }
        if self
            .obj()
            .get("stopped")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Err(StoreError::Conflict("A stopped run never continues".into()));
        }
        if self.payload_verified() && !self.layer_unconfirmed() {
            return Err(StoreError::Conflict(
                "A verified payload finishes forward, not again".into(),
            ));
        }
        Ok(())
    }

    fn archive_unconfirmed(&mut self) -> Result<(), StoreError> {
        if self.layer_unconfirmed() {
            let reason = self.obj()["layer_unconfirmed"]
                .as_str()
                .expect("checked")
                .to_owned();
            let attempt = self
                .obj()
                .get("build_attempt")
                .cloned()
                .unwrap_or(Value::Null);
            let mut history = self
                .obj()
                .get("unconfirmed_history")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if history.len() >= MAX_UNCONFIRMED_HISTORY {
                return Err(StoreError::Validation(
                    "Too many unconfirmed results".into(),
                ));
            }
            history.push(json!({
                "reason": reason,
                "build_attempt": attempt,
            }));
            self.obj_mut()
                .insert("unconfirmed_history".into(), Value::Array(history));
            self.obj_mut().remove("layer_unconfirmed");
        }
        Ok(())
    }

    fn reset_for_continuation(&mut self) -> Result<(), StoreError> {
        let continuations = self
            .obj()
            .get("continuations")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            + 1;
        let map = self.obj_mut();
        map.insert("attempted_files".into(), Value::Array(Vec::new()));
        map.insert("committed_files".into(), Value::Array(Vec::new()));
        map.insert("watchdog_touched".into(), Value::Bool(false));
        map.insert("patch_payload_verified".into(), Value::Bool(false));
        map.insert("finalized".into(), Value::Bool(false));
        map.insert("final_normal_verified".into(), Value::Bool(false));
        map.insert("continuations".into(), continuations.into());
        map.insert(
            "phase".into(),
            Value::String(PatchPhase::Prepared.as_str().to_owned()),
        );
        self.persist()
    }

    /// Resolves an interrupted `install_access` or `install_normal` intent from `installed_sha256`.
    pub fn reconcile_install(&mut self, installed_sha256: Option<&str>) -> Result<(), StoreError> {
        if !self.has_mutation_intent() || self.dirty_packages() {
            return Err(StoreError::Conflict(
                "Install reconciliation requires a pending intent and clean packages".into(),
            ));
        }
        let intent = self.obj()["mutation_intent"]
            .as_object()
            .ok_or_else(|| StoreError::Validation("mutation_intent must be an object".into()))?;
        let operation = intent
            .get("operation")
            .and_then(Value::as_str)
            .ok_or_else(|| StoreError::Validation("Not an install intent".into()))?
            .to_owned();
        if !matches!(operation.as_str(), "install_access" | "install_normal") {
            return Err(StoreError::Validation("Not an install intent".into()));
        }
        let expected = intent
            .get("detail")
            .and_then(Value::as_object)
            .and_then(|d| d.get("sha256"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();

        let installed_val = match installed_sha256 {
            Some(sha) => Value::String(sha.to_owned()),
            None => Value::Null,
        };
        let audit = json!({
            "operation": operation,
            "expected": expected,
            "installed": installed_val,
        });
        let map = self.obj_mut();
        map.insert("install_audit".into(), audit);
        map.insert("mutation_intent".into(), Value::Null);
        if operation == "install_normal" {
            map.insert(
                "normal_verified".into(),
                Value::Bool(installed_sha256 == Some(expected.as_str())),
            );
        }
        self.persist()
    }

    /// Builds the terminal recovery result payload using retained counters.
    pub fn terminal_result(&self) -> Result<Value, StoreError> {
        let normal_verified = self
            .obj()
            .get("normal_verified")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !self.phase().is_terminal()
            || !normal_verified
            || self.dirty_packages()
            || self.has_mutation_intent()
            || self.has_recovery_normal_intent()
        {
            return Err(StoreError::Conflict(
                "Recovery result requires a resolved session and verified normal APK".into(),
            ));
        }
        let status = if self.phase() == PatchPhase::Complete {
            "complete"
        } else if self
            .obj()
            .get("stopped")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            "stopped_consistent"
        } else if self.layer_unconfirmed() {
            "recovered_unconfirmed"
        } else {
            "recovered"
        };

        let mut map = Map::new();
        map.insert("status".into(), Value::String(status.to_owned()));
        map.insert("action".into(), Value::String("recover".into()));
        map.insert("session".into(), Value::String(self.id().to_owned()));
        map.insert(
            "phase".into(),
            Value::String(self.phase().as_str().to_owned()),
        );
        if self.phase() == PatchPhase::Complete {
            map.insert(
                "counts".into(),
                self.obj().get("counts").cloned().unwrap_or(Value::Null),
            );
            if self.obj().get("foreign_base").and_then(Value::as_bool) == Some(true) {
                map.insert("foreign_base".into(), Value::Bool(true));
            }
            if let Some(removed) = self.obj().get("removed_count") {
                map.insert("removed".into(), removed.clone());
            }
        }
        if self.is_root() {
            map.insert("root".into(), Value::Bool(true));
        }
        Ok(Value::Object(map))
    }

    /// Records `recovery_normal_intent` during `RECOVERY_REQUIRED`.
    pub fn begin_recovery_normal(&mut self, identity: &ApkIdentity) -> Result<(), StoreError> {
        if self.phase() != PatchPhase::RecoveryRequired {
            return Err(StoreError::Conflict(
                "beginRecoveryNormal requires RECOVERY_REQUIRED".into(),
            ));
        }
        identity.require_recovery()?;
        if identity.sha256 != self.recovery_id() {
            return Err(StoreError::Validation(
                "Recovery APK digest differs from session".into(),
            ));
        }
        let map = self.obj_mut();
        map.insert("recovery_normal_intent".into(), identity.to_json());
        map.insert("normal_verified".into(), Value::Bool(false));
        self.persist()
    }

    /// Clears `recovery_normal_intent` and marks `normal_verified = true` during `RECOVERY_REQUIRED`.
    pub fn recovery_normal_verified(&mut self) -> Result<(), StoreError> {
        if self.phase() != PatchPhase::RecoveryRequired {
            return Err(StoreError::Conflict(
                "recoveryNormalVerified requires RECOVERY_REQUIRED".into(),
            ));
        }
        let map = self.obj_mut();
        map.insert("recovery_normal_intent".into(), Value::Null);
        map.insert("normal_verified".into(), Value::Bool(true));
        self.persist()
    }

    /// Commits a durable mutation intent before performing the mutation.
    pub fn intent(
        &mut self,
        operation: MutationOperation,
        detail: Value,
    ) -> Result<(), StoreError> {
        if self.has_mutation_intent() {
            return Err(StoreError::Conflict(
                "An earlier mutation is unresolved".into(),
            ));
        }
        let detail_obj = detail
            .as_object()
            .ok_or_else(|| StoreError::Validation("Intent detail must be an object".into()))?;
        if matches!(
            operation,
            MutationOperation::WriteFile
                | MutationOperation::DeleteFile
                | MutationOperation::RollbackFile
        ) {
            let path = detail_obj
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| StoreError::Validation("Intent missing path".into()))?;
            validate_game_relative_path(path, true)?;
            let mut attempted = self
                .obj()
                .get("attempted_files")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if !attempted.iter().any(|v| v.as_str() == Some(path)) {
                if attempted.len() >= MAX_TRACKED_FILES {
                    return Err(StoreError::Validation("Too many attempted files".into()));
                }
                attempted.push(Value::String(path.to_owned()));
            }
            self.obj_mut()
                .insert("attempted_files".into(), Value::Array(attempted));
        }
        if matches!(
            operation,
            MutationOperation::ClearWatchdog | MutationOperation::RestoreWatchdog
        ) {
            self.obj_mut()
                .insert("watchdog_touched".into(), Value::Bool(true));
        }
        let map = self.obj_mut();
        map.insert(
            "mutation_intent".into(),
            json!({
                "operation": operation.as_str(),
                "detail": detail,
            }),
        );
        if matches!(
            operation,
            MutationOperation::InstallAccess
                | MutationOperation::InstallNormal
                | MutationOperation::FirstUninstall
                | MutationOperation::FirstInstall
        ) {
            map.insert("normal_verified".into(), Value::Bool(false));
        }
        if matches!(
            operation,
            MutationOperation::WriteFile
                | MutationOperation::DeleteFile
                | MutationOperation::ClearWatchdog
        ) {
            map.insert("packages_dirty".into(), Value::Bool(true));
            map.insert("patch_payload_verified".into(), Value::Bool(false));
        }
        self.persist()
    }

    /// Transitions the journal to `next`, applying `updates` and clearing `mutation_intent`.
    pub fn outcome(
        &mut self,
        next: PatchPhase,
        updates: Option<&Map<String, Value>>,
    ) -> Result<(), StoreError> {
        if !transition_allowed(self.phase(), next) && next != PatchPhase::RecoveryRequired {
            return Err(StoreError::Validation(
                "Invalid patch state transition".into(),
            ));
        }

        self.validate_terminal_transition(next, updates)?;

        if let Some(upd) = updates {
            for name in upd.keys() {
                if IDENTITY_KEYS.contains(&name.as_str()) {
                    return Err(StoreError::Validation(
                        "Cannot replace a journal identity field".into(),
                    ));
                }
            }
            let has_normal_verified = upd.contains_key("normal_verified");
            for (name, val) in upd {
                self.obj_mut().insert(name.clone(), val.clone());
            }
            if has_normal_verified {
                self.obj_mut()
                    .insert("recovery_normal_intent".into(), Value::Null);
            }
        }

        let map = self.obj_mut();
        map.insert("phase".into(), Value::String(next.as_str().to_owned()));
        map.insert("mutation_intent".into(), Value::Null);
        self.persist()
    }

    fn validate_terminal_transition(
        &self,
        next: PatchPhase,
        updates: Option<&Map<String, Value>>,
    ) -> Result<(), StoreError> {
        if next == PatchPhase::Complete
            && self.run_id().is_some()
            && self.payload_verified()
            && !self
                .obj()
                .get("finalized")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        {
            return Err(StoreError::Conflict(
                "Pristine delta finalization is incomplete".into(),
            ));
        }

        if next.is_terminal() {
            let normal_verified = updates
                .and_then(|u| u.get("normal_verified"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !normal_verified {
                return Err(StoreError::Conflict(
                    "The normal game APK has not been verified".into(),
                ));
            }
            if self.has_mutation_intent() {
                let op = self.obj()["mutation_intent"]
                    .as_object()
                    .and_then(|m| m.get("operation"))
                    .and_then(Value::as_str);
                if op != Some(MutationOperation::InstallNormal.as_str()) {
                    return Err(StoreError::Conflict(
                        "A mutation outcome is unresolved".into(),
                    ));
                }
            }
            let dirty = updates
                .and_then(|u| u.get("packages_dirty"))
                .and_then(Value::as_bool)
                .unwrap_or_else(|| self.dirty_packages());
            if dirty {
                return Err(StoreError::Conflict(
                    "Package consistency is unresolved".into(),
                ));
            }
        }

        Ok(())
    }

    /// Closes an unfinished run with clean packages once the normal APK is verified.
    pub fn close_unconfirmed(&mut self, reason: &str) -> Result<(), StoreError> {
        let finalization_pending = self
            .obj()
            .get("finalization_pending")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let finalized = self
            .obj()
            .get("finalized")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if finalization_pending
            || (self.run_id().is_some() && self.payload_verified() && !finalized)
        {
            return Err(StoreError::Conflict(
                "Required pristine knowledge finalization remains unresolved".into(),
            ));
        }
        if self.phase().is_terminal() || self.dirty_packages() {
            return Err(StoreError::Conflict(
                "Only an unfinished run with no game file mid-change can close without recovery"
                    .into(),
            ));
        }
        self.outcome(PatchPhase::Restoring, None)?;
        let mut updates = Map::new();
        updates.insert("normal_verified".into(), Value::Bool(true));
        if self.payload_verified() {
            updates.insert(
                "layer_unconfirmed".into(),
                Value::String(truncate_chars(reason, MAX_ERROR_CHARS)),
            );
        }
        self.outcome(PatchPhase::Cancelled, Some(&updates))
    }

    /// Marks the session `RECOVERY_REQUIRED` while preserving pending intent and dirty flags.
    pub fn recovery_required(&mut self, message: &str) -> Result<(), StoreError> {
        let map = self.obj_mut();
        map.insert(
            "phase".into(),
            Value::String(PatchPhase::RecoveryRequired.as_str().to_owned()),
        );
        map.insert(
            "last_error".into(),
            Value::String(truncate_chars(message, MAX_ERROR_CHARS)),
        );
        self.persist()
    }

    /// Records a committed file write/delete and clears `mutation_intent`.
    pub fn file_committed(&mut self, relative: &str) -> Result<(), StoreError> {
        if !self.has_mutation_intent() {
            return Err(StoreError::Conflict(
                "File commit has no durable intent".into(),
            ));
        }
        let mut files = self
            .obj()
            .get("committed_files")
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(|| StoreError::Validation("Missing committed_files".into()))?;
        files.push(Value::String(relative.to_owned()));
        let map = self.obj_mut();
        map.insert("committed_files".into(), Value::Array(files));
        map.insert("mutation_intent".into(), Value::Null);
        map.insert(
            "phase".into(),
            Value::String(PatchPhase::Applying.as_str().to_owned()),
        );
        self.persist()
    }

    fn persist(&mut self) -> Result<(), StoreError> {
        let dir_meta = fs::symlink_metadata(&self.directory);
        if let Ok(meta) = dir_meta
            && is_symlink_or_reparse(&meta)
        {
            return Err(StoreError::Validation("Linked journal root".into()));
        }
        if let Some(parent) = self.directory.parent()
            && let Ok(meta) = fs::symlink_metadata(parent)
            && is_symlink_or_reparse(&meta)
        {
            return Err(StoreError::Validation("Linked journal root".into()));
        }
        durable_files::create_directories(&self.directory)?;
        self.obj_mut().insert("updated_ms".into(), now_ms()?.into());
        let bytes = serde_json::to_vec(&self.value)
            .map_err(|err| StoreError::Integrity(format!("Failed to encode journal: {err}")))?;
        durable_files::write_atomic_verified(&self.directory.join("journal.json"), &bytes)
    }
}

/// Pure selection rules for releasing retired snapshot bytes on measured storage shortage.
pub struct RetiredSnapshots;

impl RetiredSnapshots {
    /// Journal key listing retired snapshot attempt IDs whose bytes were already released.
    pub const RELEASED: &'static str = "retired_released";

    /// Returns retired snapshot IDs that may be released from a consistent saved journal.
    pub fn releasable(saved: &Value) -> Vec<String> {
        let Some(obj) = saved.as_object() else {
            return Vec::new();
        };
        let dirty = obj
            .get("packages_dirty")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let has_intent = obj.get("mutation_intent").is_some_and(|v| !v.is_null());
        let verified = obj
            .get("patch_payload_verified")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if dirty || has_intent || verified {
            return Vec::new();
        }
        let Some(history) = obj.get("retired_snapshots").and_then(Value::as_array) else {
            return Vec::new();
        };
        let released: HashSet<String> =
            Self::ids(obj.get(Self::RELEASED).and_then(Value::as_array))
                .into_iter()
                .collect();
        let current = obj
            .get("snapshot_attempt")
            .and_then(Value::as_str)
            .unwrap_or("");
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for id in Self::ids(Some(history)) {
            if !released.contains(&id)
                && id != current
                && is_valid_uuid(&id)
                && seen.insert(id.clone())
            {
                out.push(id);
            }
        }
        out
    }

    /// Returns the `retired_released` JSON array with `id` added at most once.
    pub fn record_released(saved: &Value, id: &str) -> Value {
        let mut list = saved
            .as_object()
            .and_then(|o| o.get(Self::RELEASED))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if !Self::ids(Some(&list)).iter().any(|existing| existing == id) {
            list.push(Value::String(id.to_owned()));
        }
        Value::Array(list)
    }

    fn ids(array: Option<&Vec<Value>>) -> Vec<String> {
        array
            .map(|items| {
                items
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// Whether a journal may move from `from` to `to` (ignoring the always-allowed RecoveryRequired target).
fn transition_allowed(from: PatchPhase, to: PatchPhase) -> bool {
    match from {
        PatchPhase::Prepared => matches!(
            to,
            PatchPhase::WaitingForGameUpdate
                | PatchPhase::SnapshotAccessInstalled
                | PatchPhase::Restoring
                | PatchPhase::Cancelled
        ),
        PatchPhase::WaitingForGameUpdate => matches!(
            to,
            PatchPhase::SnapshotAccessInstalled | PatchPhase::Restoring | PatchPhase::Cancelled
        ),
        PatchPhase::SnapshotAccessInstalled => {
            matches!(to, PatchPhase::SnapshotReady | PatchPhase::Restoring)
        }
        PatchPhase::SnapshotReady => matches!(
            to,
            PatchPhase::Building | PatchPhase::NormalRestoredForBuild | PatchPhase::Restoring
        ),
        PatchPhase::NormalRestoredForBuild => matches!(
            to,
            PatchPhase::Building | PatchPhase::Restoring | PatchPhase::Cancelled
        ),
        PatchPhase::Building => matches!(
            to,
            PatchPhase::Building
                | PatchPhase::Staged
                | PatchPhase::Restoring
                | PatchPhase::Cancelled
        ),
        PatchPhase::Staged => matches!(
            to,
            PatchPhase::Applying
                | PatchPhase::ApplyAccessInstalled
                | PatchPhase::Restoring
                | PatchPhase::Cancelled
        ),
        PatchPhase::ApplyAccessInstalled => {
            matches!(to, PatchPhase::Applying | PatchPhase::Restoring)
        }
        PatchPhase::Applying => {
            matches!(to, PatchPhase::Applying | PatchPhase::Restoring)
        }
        PatchPhase::Restoring => matches!(
            to,
            PatchPhase::Restoring
                | PatchPhase::NormalRestoredForBuild
                | PatchPhase::Complete
                | PatchPhase::Cancelled
                | PatchPhase::WaitingForGameUpdate
        ),
        PatchPhase::RecoveryRequired => to == PatchPhase::Restoring,
        PatchPhase::Complete | PatchPhase::Cancelled => false,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use serde_json::json;

    use super::*;

    const FIRST: &str = "11111111-1111-4111-8111-111111111111";
    const SECOND: &str = "22222222-2222-4222-8222-222222222222";
    const CURRENT: &str = "33333333-3333-4333-8333-333333333333";

    fn journal_fixture() -> Value {
        json!({
            "packages_dirty": false,
            "mutation_intent": null,
            "patch_payload_verified": false,
            "snapshot_attempt": CURRENT,
            "retired_snapshots": [FIRST, SECOND],
        })
    }

    fn temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("mkdir");
        dir.canonicalize().unwrap_or(dir)
    }

    // --- ShortageReclaimTest.kt (3 RetiredSnapshots tests) ---

    #[test]
    fn retired_snapshots_are_releasable_only_from_a_consistent_journal() {
        assert_eq!(
            RetiredSnapshots::releasable(&journal_fixture()),
            vec![FIRST.to_owned(), SECOND.to_owned()]
        );
        let mut dirty = journal_fixture();
        dirty["packages_dirty"] = json!(true);
        assert!(RetiredSnapshots::releasable(&dirty).is_empty());

        let mut with_intent = journal_fixture();
        with_intent["mutation_intent"] = json!({"operation": "write_file"});
        assert!(RetiredSnapshots::releasable(&with_intent).is_empty());

        let mut verified = journal_fixture();
        verified["patch_payload_verified"] = json!(true);
        assert!(RetiredSnapshots::releasable(&verified).is_empty());

        assert!(RetiredSnapshots::releasable(&json!({"mutation_intent": null})).is_empty());
    }

    #[test]
    fn current_attempt_released_and_malformed_ids_are_never_releasable() {
        let mut saved = journal_fixture();
        saved["retired_snapshots"] = json!([FIRST, CURRENT, "../snapshot", 7]);
        saved[RetiredSnapshots::RELEASED] = json!([SECOND]);
        assert_eq!(RetiredSnapshots::releasable(&saved), vec![FIRST.to_owned()]);

        saved[RetiredSnapshots::RELEASED] = json!([FIRST]);
        assert!(RetiredSnapshots::releasable(&saved).is_empty());
    }

    #[test]
    fn released_list_keeps_history_and_adds_each_id_once() {
        let mut saved = journal_fixture();
        let once = RetiredSnapshots::record_released(&saved, FIRST);
        saved[RetiredSnapshots::RELEASED] = once;
        assert_eq!(
            RetiredSnapshots::record_released(&saved, FIRST)
                .as_array()
                .expect("array")
                .len(),
            1
        );
        assert_eq!(
            saved["retired_snapshots"].as_array().expect("array").len(),
            2
        );
        assert_eq!(
            RetiredSnapshots::releasable(&saved),
            vec![SECOND.to_owned()]
        );
    }

    #[test]
    fn create_load_intent_outcome_and_record_round_trip() {
        let root = temp_dir("session-journal-rt");
        let sessions = root.join("sessions");
        durable_files::create_directories(&sessions).expect("mkdir");
        let sha_a = "a".repeat(64);
        let sha_b = "b".repeat(64);
        let auth_key = "c".repeat(64);
        let run_id = "00000000-0000-4000-8000-000000000010";

        let mut journal = SessionJournal::create(
            &sessions,
            &sha_a,
            &sha_b,
            None,
            Some(run_id),
            Some(&auth_key),
        )
        .expect("create");
        assert_eq!(journal.phase(), PatchPhase::Prepared);
        assert_eq!(journal.run_id(), Some(run_id));
        assert_eq!(
            SessionJournal::pending(&sessions).expect("pending").len(),
            1
        );

        journal
            .intent(
                MutationOperation::WriteFile,
                json!({"path": "packages/1/1.db"}),
            )
            .expect("intent");
        assert!(journal.has_mutation_intent());
        assert!(journal.dirty_packages());

        journal
            .file_committed("packages/1/1.db")
            .expect("file_committed");
        assert!(!journal.has_mutation_intent());
        assert_eq!(journal.phase(), PatchPhase::Applying);

        let mut record_updates = Map::new();
        record_updates.insert("language".into(), json!("en"));
        journal.record(&record_updates).expect("record");

        let mut close_updates = Map::new();
        close_updates.insert("normal_verified".into(), json!(true));
        close_updates.insert("packages_dirty".into(), json!(false));
        journal
            .outcome(PatchPhase::Restoring, None)
            .expect("to restoring");
        journal
            .outcome(PatchPhase::Complete, Some(&close_updates))
            .expect("to complete");
        assert!(
            SessionJournal::pending(&sessions)
                .expect("pending")
                .is_empty()
        );

        let loaded = SessionJournal::load(&sessions.join(run_id)).expect("load");
        assert_eq!(loaded.phase(), PatchPhase::Complete);
        assert_eq!(
            loaded.terminal_result().expect("terminal")["status"],
            "complete"
        );

        let _ = durable_files::delete_tree(&root);
    }
}
