//! Durable ordinary Start authority, run lifecycle, retry budgets, and file locking.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

use super::durable_files::{self, is_symlink_or_reparse, suffix_path};
use super::error::StoreError;
use super::policy::{
    ApkIdentity, GAME_PACKAGE, MAX_APK_BYTES, PATCH_LANGUAGES, is_valid_sha256, is_valid_uuid,
    safe_path,
};
use super::preferences::ShellProvider;
use super::receipts;
use super::redownload_consent::{self, ApprovalSource, RedownloadConsentRecord, RedownloadState};
use super::session_journal::{PatchPhase, SessionJournal};

/// Attempts key for a failure before any logical operation began (provider, worker start).
pub const START_OPERATION: &str = "start";

/// Logical operation name for scoped Re-download deletions.
pub const REDOWNLOAD_DELETE_OPERATION: &str = "redownload_delete";

const STORE_WAIT_MS: u64 = 3_000;
const MAX_RUNS: usize = 1024;
const MAX_ATTEMPTS: usize = 64;
const MAX_REDOWNLOADED_PACKAGES: usize = 1024;

const ACTIONS: [&str; 4] = ["translate", "remove", "first_setup", "redownload"];
const TERMINAL_LIFECYCLES: [&str; 2] = ["complete", "stopped"];
const LIFECYCLES: [&str; 5] = ["authorized", "prepared", "claimed", "complete", "stopped"];
const WAITING_REASONS: [&str; 3] = ["provider", "explicit_retry", "storage"];
const OPTIONAL_FIELDS: [&str; 6] = [
    "last_operation",
    "failure",
    "waiting",
    "redownload",
    "source_download",
    "redownloaded_packages",
];
const REQUIRED_FIELDS: [&str; 12] = [
    "schema",
    "id",
    "session_id",
    "authorization",
    "authorization_key",
    "continuation",
    "stop_requested",
    "lifecycle",
    "attempts",
    "preparation",
    "input_identity",
    "record_sha256",
];
const SAFETY_OPERATIONS: [&str; 4] = [
    "recovery_access_audit",
    "recovery_rollback_access",
    "recovery_normal_restore",
    "recovery_emergency_normal",
];
const NEVER_REARMED: [&str; 3] = ["uninstall", "first_setup", REDOWNLOAD_DELETE_OPERATION];

thread_local! {
    static COORDINATOR_OWNER: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    static STORE_OWNER: RefCell<HashSet<PathBuf>> = RefCell::new(HashSet::new());
}

static STORE_MUTEXES: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();

struct CoordinatorGuard {
    previous: Option<PathBuf>,
}

impl Drop for CoordinatorGuard {
    fn drop(&mut self) {
        COORDINATOR_OWNER.with(|cell| {
            *cell.borrow_mut() = self.previous.take();
        });
    }
}

struct StoreOwnerGuard {
    lock_path: PathBuf,
}

impl Drop for StoreOwnerGuard {
    fn drop(&mut self) {
        STORE_OWNER.with(|set| {
            set.borrow_mut().remove(&self.lock_path);
        });
    }
}

fn store_mutex_for(lock_path: &Path) -> Result<Arc<Mutex<()>>, StoreError> {
    let map = STORE_MUTEXES.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map
        .lock()
        .map_err(|_| StoreError::Io("Store mutex table poisoned".into()))?;
    Ok(guard
        .entry(lock_path.to_path_buf())
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone())
}

fn now_ms() -> Result<u64, StoreError> {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|err| StoreError::Io(format!("System clock before epoch: {err}")))?;
    u64::try_from(duration.as_millis())
        .map_err(|_| StoreError::Io("System timestamp overflow".into()))
}

fn is_valid_ident(value: &str, max_len: usize) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= max_len
        && bytes[0].is_ascii_lowercase()
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
}

fn is_valid_operation(value: &str) -> bool {
    is_valid_ident(value, 64)
}

fn is_valid_failure_class(value: &str) -> bool {
    is_valid_ident(value, 32)
}

fn is_valid_package_id(value: &str) -> bool {
    (1..=20).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit())
}

fn is_terminal(lifecycle: &str) -> bool {
    TERMINAL_LIFECYCLES.contains(&lifecycle)
}

fn check_exact_keys(obj: &Map<String, Value>, expected: &[&str]) -> Result<(), StoreError> {
    if obj.len() != expected.len() || !expected.iter().all(|k| obj.contains_key(*k)) {
        return Err(StoreError::Validation(
            "Unknown or missing run fields".into(),
        ));
    }
    Ok(())
}

fn require_str<'a>(obj: &'a Map<String, Value>, key: &str) -> Result<&'a str, StoreError> {
    obj.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| StoreError::Validation(format!("Expected string {key}")))
}

fn require_u64(obj: &Map<String, Value>, key: &str) -> Result<u64, StoreError> {
    obj.get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| StoreError::Validation(format!("Expected integer {key}")))
}

fn require_bool(obj: &Map<String, Value>, key: &str) -> Result<bool, StoreError> {
    obj.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| StoreError::Validation(format!("Expected Boolean {key}")))
}

fn validate_apk_record(value: &Value) -> Result<(), StoreError> {
    let obj = value
        .as_object()
        .ok_or_else(|| StoreError::Validation("APK identity must be an object".into()))?;
    check_exact_keys(
        obj,
        &[
            "bytes",
            "sha256",
            "package",
            "version_code",
            "version_name",
            "certificate_sha256",
            "debuggable",
        ],
    )?;
    let identity = ApkIdentity::from_json(value)?;
    if !(1..=MAX_APK_BYTES).contains(&identity.bytes)
        || !is_valid_sha256(&identity.sha256)
        || !is_valid_sha256(&identity.certificate_sha256)
        || identity.package != GAME_PACKAGE
    {
        return Err(StoreError::Validation("Invalid APK identity".into()));
    }
    Ok(())
}

struct RunHeader<'a> {
    session_id: &'a str,
    authorization_key: &'a str,
    lifecycle: &'a str,
    record_sha256: &'a str,
}

struct AuthContext<'a> {
    action: &'a str,
    language: &'a str,
    provider_key: &'a str,
    target: Target,
}

fn validate_envelope_and_keys<'a>(
    id: &str,
    value: &'a Value,
) -> Result<(&'a Map<String, Value>, RunHeader<'a>), StoreError> {
    let obj = value
        .as_object()
        .ok_or_else(|| StoreError::Validation("Run record must be an object".into()))?;

    let present_optional: Vec<&str> = obj
        .keys()
        .filter_map(|k| {
            OPTIONAL_FIELDS
                .iter()
                .copied()
                .find(|opt| *opt == k.as_str())
        })
        .collect();
    let expected_len = REQUIRED_FIELDS.len() + present_optional.len();
    if obj.len() != expected_len || !REQUIRED_FIELDS.iter().all(|k| obj.contains_key(*k)) {
        return Err(StoreError::Validation(
            "Unknown or missing run fields".into(),
        ));
    }

    let rec_id = require_str(obj, "id")?;
    let session_id = require_str(obj, "session_id")?;
    let authorization_key = require_str(obj, "authorization_key")?;
    let lifecycle = require_str(obj, "lifecycle")?;
    let record_sha256 = require_str(obj, "record_sha256")?;

    if require_u64(obj, "schema")? != 1 || rec_id != id || !is_valid_uuid(rec_id) {
        return Err(StoreError::Validation("Invalid run schema or id".into()));
    }

    Ok((
        obj,
        RunHeader {
            session_id,
            authorization_key,
            lifecycle,
            record_sha256,
        },
    ))
}

fn validate_authorization<'a>(
    obj: &'a Map<String, Value>,
    expected_work_root: &str,
    authorization_key: &str,
) -> Result<AuthContext<'a>, StoreError> {
    let auth = obj
        .get("authorization")
        .and_then(Value::as_object)
        .ok_or_else(|| StoreError::Validation("authorization must be an object".into()))?;
    check_exact_keys(
        auth,
        &[
            "action",
            "language",
            "provider",
            "target",
            "work_root",
            "authorized_ms",
            "source",
        ],
    )?;
    let action = require_str(auth, "action")?;
    let language = require_str(auth, "language")?;
    let provider_key = require_str(auth, "provider")?;
    let work_root = require_str(auth, "work_root")?;
    let source = require_str(auth, "source")?;
    let authorized_ms = require_u64(auth, "authorized_ms")?;

    if !ACTIONS.contains(&action) || !PATCH_LANGUAGES.contains(&language) {
        return Err(StoreError::Validation("Unsupported saved action".into()));
    }
    if !ShellProvider::ALL.iter().any(|p| p.key() == provider_key) {
        return Err(StoreError::Validation("Unknown saved provider".into()));
    }

    let target_val = auth
        .get("target")
        .ok_or_else(|| StoreError::Validation("Missing target".into()))?;
    let target = Target::from_json(target_val)?;
    if !(1..=256).contains(&target.device.chars().count())
        || target.android_user != 0
        || target.package != GAME_PACKAGE
    {
        return Err(StoreError::Validation("Unsupported saved target".into()));
    }
    if work_root != expected_work_root || source != "explicit_start" || authorized_ms == 0 {
        return Err(StoreError::Validation(
            "Invalid authorization root, source, or timestamp".into(),
        ));
    }

    let expected_auth_key = receipts::identity_key(&obj["authorization"])?;
    if authorization_key != expected_auth_key {
        return Err(StoreError::Validation("Authorization changed".into()));
    }

    Ok(AuthContext {
        action,
        language,
        provider_key,
        target,
    })
}

fn validate_identity_flags(
    obj: &Map<String, Value>,
    id: &str,
    session_id: &str,
    lifecycle: &str,
) -> Result<(), StoreError> {
    if session_id != id {
        return Err(StoreError::Validation("session_id must equal id".into()));
    }
    if !LIFECYCLES.contains(&lifecycle) {
        return Err(StoreError::Validation("Unknown lifecycle".into()));
    }

    let continuation = require_bool(obj, "continuation")?;
    let stop_requested = require_bool(obj, "stop_requested")?;
    if continuation && stop_requested {
        return Err(StoreError::Validation(
            "continuation and stop_requested cannot both be true".into(),
        ));
    }
    Ok(())
}

fn validate_attempts(obj: &Map<String, Value>) -> Result<(), StoreError> {
    let attempts = obj
        .get("attempts")
        .and_then(Value::as_object)
        .ok_or_else(|| StoreError::Validation("attempts must be an object".into()))?;
    if attempts.len() > MAX_ATTEMPTS {
        return Err(StoreError::Validation("Too many attempts".into()));
    }
    for (operation, count_val) in attempts {
        if !is_valid_operation(operation) {
            return Err(StoreError::Validation("Invalid operation name".into()));
        }
        let count = count_val
            .as_u64()
            .ok_or_else(|| StoreError::Validation("Attempt count must be integer".into()))?;
        if !(1..=2).contains(&count) {
            return Err(StoreError::Validation("Attempt count out of range".into()));
        }
    }

    if let Some(last_op_val) = obj.get("last_operation") {
        let last_op = last_op_val
            .as_str()
            .ok_or_else(|| StoreError::Validation("last_operation must be a string".into()))?;
        if !is_valid_operation(last_op) {
            return Err(StoreError::Validation("Invalid last_operation".into()));
        }
    }

    if let Some(failure_val) = obj.get("failure") {
        let failure = failure_val
            .as_object()
            .ok_or_else(|| StoreError::Validation("failure must be an object".into()))?;
        check_exact_keys(failure, &["operation", "class"])?;
        let op = require_str(failure, "operation")?;
        let class = require_str(failure, "class")?;
        if !is_valid_operation(op) || !is_valid_failure_class(class) {
            return Err(StoreError::Validation("Invalid failure record".into()));
        }
        if !attempts.contains_key(op) {
            return Err(StoreError::Validation(
                "Failure of an operation that never began".into(),
            ));
        }
    }
    Ok(())
}

fn validate_optional_sections(obj: &Map<String, Value>) -> Result<(), StoreError> {
    if let Some(waiting_val) = obj.get("waiting") {
        let waiting = waiting_val
            .as_str()
            .ok_or_else(|| StoreError::Validation("waiting must be a string".into()))?;
        if !WAITING_REASONS.contains(&waiting) {
            return Err(StoreError::Validation("Unknown waiting reason".into()));
        }
    }

    if let Some(sd_val) = obj.get("source_download") {
        let sd = sd_val
            .as_object()
            .ok_or_else(|| StoreError::Validation("source_download must be an object".into()))?;
        check_exact_keys(sd, &["snapshot_sha256", "state"])?;
        let sha = require_str(sd, "snapshot_sha256")?;
        let state = require_str(sd, "state")?;
        if !is_valid_sha256(sha) || !matches!(state, "required" | "confirmed") {
            return Err(StoreError::Validation("Invalid source_download".into()));
        }
    }

    if let Some(redownload_val) = obj.get("redownload") {
        if !redownload_val.is_object() {
            return Err(StoreError::Validation(
                "redownload must be an object".into(),
            ));
        }
        redownload_consent::validate(redownload_val)?;
    }

    if let Some(pkgs_val) = obj.get("redownloaded_packages") {
        let pkgs = pkgs_val.as_array().ok_or_else(|| {
            StoreError::Validation("redownloaded_packages must be an array".into())
        })?;
        if pkgs.is_empty() || pkgs.len() > MAX_REDOWNLOADED_PACKAGES {
            return Err(StoreError::Validation(
                "redownloaded_packages length out of bounds".into(),
            ));
        }
        let mut seen = HashSet::with_capacity(pkgs.len());
        for item in pkgs {
            let name = item
                .as_str()
                .filter(|s| is_valid_package_id(s))
                .ok_or_else(|| StoreError::Validation("Invalid re-downloaded package".into()))?;
            if !seen.insert(name) {
                return Err(StoreError::Validation(
                    "Duplicate re-downloaded package".into(),
                ));
            }
        }
    }
    Ok(())
}

fn validate_preparation(obj: &Map<String, Value>, provider_key: &str) -> Result<(), StoreError> {
    let prep_val = &obj["preparation"];
    if !prep_val.is_null() {
        let prep = prep_val
            .as_object()
            .ok_or_else(|| StoreError::Validation("preparation must be an object".into()))?;
        let is_root = require_bool(prep, "root")?;
        if is_root {
            check_exact_keys(prep, &["id", "receipt_sha256", "root", "source"])?;
        } else {
            check_exact_keys(
                prep,
                &["id", "receipt_sha256", "root", "source", "normal", "access"],
            )?;
        }
        let prep_id = require_str(prep, "id")?;
        let receipt_sha = require_str(prep, "receipt_sha256")?;
        if !is_valid_uuid(prep_id) || !is_valid_sha256(receipt_sha) {
            return Err(StoreError::Validation(
                "Invalid preparation identity".into(),
            ));
        }
        if is_root != (provider_key == ShellProvider::Root.key()) {
            return Err(StoreError::Validation(
                "preparation.root mismatches provider".into(),
            ));
        }
        validate_apk_record(&prep["source"])?;
        if !is_root {
            validate_apk_record(&prep["normal"])?;
            validate_apk_record(&prep["access"])?;
        }
    }
    Ok(())
}

fn validate_input_identity(
    obj: &Map<String, Value>,
    target: &Target,
    provider_key: &str,
    action: &str,
    language: &str,
) -> Result<(), StoreError> {
    let input_val = &obj["input_identity"];
    if !input_val.is_null() {
        let input_obj = input_val
            .as_object()
            .ok_or_else(|| StoreError::Validation("input_identity must be an object".into()))?;
        let in_target = input_obj
            .get("target")
            .and_then(Value::as_object)
            .ok_or_else(|| StoreError::Validation("input_identity.target missing".into()))?;
        let in_request = input_obj
            .get("request")
            .and_then(Value::as_object)
            .ok_or_else(|| StoreError::Validation("input_identity.request missing".into()))?;
        if in_target.get("device").and_then(Value::as_str) != Some(target.device.as_str())
            || in_target.get("android_user").and_then(Value::as_u64) != Some(target.android_user)
            || in_target.get("package").and_then(Value::as_str) != Some(target.package.as_str())
            || in_target.get("provider").and_then(Value::as_str) != Some(provider_key)
            || in_request.get("action").and_then(Value::as_str) != Some(action)
            || in_request.get("language").and_then(Value::as_str) != Some(language)
        {
            return Err(StoreError::Validation(
                "input_identity mismatches authorization".into(),
            ));
        }
        let _ = receipts::identity_key(input_val)?;
    }
    Ok(())
}

fn verify_record_checksum(obj: &Map<String, Value>, record_sha256: &str) -> Result<(), StoreError> {
    let mut copy = obj.clone();
    copy.remove("record_sha256");
    let expected_checksum = receipts::identity_key(&Value::Object(copy))?;
    if record_sha256 != expected_checksum {
        return Err(StoreError::Integrity("Run record changed".into()));
    }
    Ok(())
}

/// Device, Android user, and target game package bound to a [`Run`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Device identifier (`Settings.Secure.ANDROID_ID`).
    pub device: String,
    /// Android user ID (must be `0`).
    pub android_user: u64,
    /// Target game package name.
    pub package: String,
}

impl Target {
    /// Serializes this target to its canonical JSON object.
    pub fn to_json(&self) -> Value {
        json!({
            "device": self.device,
            "android_user": self.android_user,
            "package": self.package,
        })
    }

    /// Parses a [`Target`] from JSON.
    pub fn from_json(value: &Value) -> Result<Self, StoreError> {
        let obj = value
            .as_object()
            .ok_or_else(|| StoreError::Validation("target must be an object".into()))?;
        check_exact_keys(obj, &["device", "android_user", "package"])?;
        let device = require_str(obj, "device")?.to_owned();
        let android_user = require_u64(obj, "android_user")?;
        let package = require_str(obj, "package")?.to_owned();
        Ok(Self {
            device,
            android_user,
            package,
        })
    }
}

/// Decoded persisted run record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub id: String,
    pub action: String,
    pub language: String,
    pub provider: ShellProvider,
    pub target: Target,
    pub session_id: String,
    pub continuation: bool,
    pub stop_requested: bool,
    pub lifecycle: String,
    pub preparation: Option<Value>,
    pub attempts: Map<String, Value>,
    pub authorization_key: String,
    pub input_identity: Option<Value>,
    pub last_operation: Option<String>,
    pub failure: Option<Value>,
    pub waiting: Option<String>,
    pub redownload: Option<RedownloadConsentRecord>,
    pub source_downloads: Option<String>,
    pub redownloaded_packages: Vec<String>,
}

impl Run {
    /// Whether this run is still allowed to make forward progress.
    pub fn may_continue(&self) -> bool {
        self.continuation && !self.stop_requested && !is_terminal(&self.lifecycle)
    }

    /// Logical operation name of the last recorded failure, if any.
    pub fn failed_operation(&self) -> Option<&str> {
        self.failure
            .as_ref()
            .and_then(Value::as_object)
            .and_then(|f| f.get("operation"))
            .and_then(Value::as_str)
    }

    /// Failure class of the last recorded failure, if any.
    pub fn failure_class(&self) -> Option<&str> {
        self.failure
            .as_ref()
            .and_then(Value::as_object)
            .and_then(|f| f.get("class"))
            .and_then(Value::as_str)
    }

    /// Whether the last failed operation has exhausted its automatic retry budget (count >= 2).
    pub fn retry_exhausted(&self) -> bool {
        self.failed_operation()
            .and_then(|op| self.attempts.get(op))
            .and_then(Value::as_u64)
            .is_some_and(|count| count >= 2)
    }
}

/// Durable store for ordinary Start authorizations (`runs/<id>.json`).
#[derive(Debug, Clone)]
pub struct RunStore {
    base: PathBuf,
    root: PathBuf,
    work_root: String,
}

impl RunStore {
    /// Opens a [`RunStore`] under `files_dir`, using its canonical path as `work_root`.
    pub fn new(files_dir: impl AsRef<Path>) -> Result<Self, StoreError> {
        let base = fs::canonicalize(files_dir.as_ref())?;
        let work_root = base.to_string_lossy().into_owned();
        Ok(Self {
            root: base.join("runs"),
            base,
            work_root,
        })
    }

    /// Opens a [`RunStore`] under `files_dir` with an explicit expected `work_root` string.
    ///
    /// Useful when validating Android fixtures (whose `work_root` is
    /// `/data/user/0/dev.halixm.hokacepatcher/files`) on another host.
    pub fn with_work_root(
        files_dir: impl AsRef<Path>,
        work_root: impl Into<String>,
    ) -> Result<Self, StoreError> {
        let base = fs::canonicalize(files_dir.as_ref())?;
        Ok(Self {
            root: base.join("runs"),
            base,
            work_root: work_root.into(),
        })
    }

    /// Canonical private files root.
    pub fn base(&self) -> &Path {
        &self.base
    }

    /// `runs/` directory.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Expected `authorization.work_root` string.
    pub fn work_root(&self) -> &str {
        &self.work_root
    }

    /// Acquires `sessions/coordinator.lock` for this store's root, allowing same-thread re-entry.
    pub fn coordinator<T>(
        &self,
        action: impl FnOnce() -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let current = COORDINATOR_OWNER.with(|cell| cell.borrow().clone());
        if let Some(ref held_base) = current {
            if held_base == &self.base {
                return action();
            }
            return Err(StoreError::Conflict(
                "Cannot nest coordinators for different roots".into(),
            ));
        }

        let sessions = self.base.join("sessions");
        durable_files::create_directories(&sessions)?;
        safe_path(&self.base, &sessions, true)?;

        let lock_file = sessions.join("coordinator.lock");
        if fs::symlink_metadata(&lock_file).is_ok() {
            safe_path(&self.base, &lock_file, false)?;
        }
        let handle = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_file)?;
        match handle.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err(StoreError::LockBusy(
                    "Another patch, setup or recovery is running".into(),
                ));
            }
            Err(TryLockError::Error(err)) => return Err(err.into()),
        }

        let _guard = CoordinatorGuard { previous: current };
        COORDINATOR_OWNER.with(|cell| {
            *cell.borrow_mut() = Some(self.base.clone());
        });
        action()
    }

    /// Returns `true` if the current thread holds the coordinator lock for this store's root.
    pub fn owns_coordinator(&self) -> bool {
        COORDINATOR_OWNER.with(|cell| cell.borrow().as_ref() == Some(&self.base))
    }

    /// Enforces that the current thread holds the coordinator lock for this store's root.
    pub fn require_coordinator(&self) -> Result<(), StoreError> {
        if !self.owns_coordinator() {
            return Err(StoreError::Conflict(
                "Coordinator ownership required".into(),
            ));
        }
        Ok(())
    }

    fn store_locked<T>(
        &self,
        action: impl FnOnce() -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        durable_files::create_directories(&self.root)?;
        safe_path(&self.base, &self.root, true)?;
        let lock_path = self.root.join("store.lock");
        if fs::symlink_metadata(&lock_path).is_ok() {
            safe_path(&self.base, &lock_path, false)?;
        }

        if STORE_OWNER.with(|set| set.borrow().contains(&lock_path)) {
            return action();
        }

        let mutex = store_mutex_for(&lock_path)?;
        let deadline = Instant::now() + Duration::from_millis(STORE_WAIT_MS);
        let _mutex_guard = loop {
            match mutex.try_lock() {
                Ok(guard) => break guard,
                Err(std::sync::TryLockError::WouldBlock) => {
                    if Instant::now() >= deadline {
                        return Err(StoreError::LockBusy(
                            "Another run update is in progress".into(),
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(std::sync::TryLockError::Poisoned(_)) => {
                    return Err(StoreError::Io("Run store mutex poisoned".into()));
                }
            }
        };

        let handle = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)?;
        loop {
            match handle.try_lock() {
                Ok(()) => break,
                Err(TryLockError::WouldBlock) => {
                    if Instant::now() >= deadline {
                        return Err(StoreError::LockBusy(
                            "Another run update is in progress".into(),
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(TryLockError::Error(err)) => return Err(err.into()),
            }
        }

        let _owner_guard = StoreOwnerGuard {
            lock_path: lock_path.clone(),
        };
        STORE_OWNER.with(|set| {
            set.borrow_mut().insert(lock_path);
        });
        action()
    }

    fn locked<T>(&self, action: impl FnOnce() -> Result<T, StoreError>) -> Result<T, StoreError> {
        self.coordinator(|| self.store_locked(action))
    }

    fn file(&self, id: &str) -> Result<PathBuf, StoreError> {
        if !is_valid_uuid(id) {
            return Err(StoreError::Validation("Invalid patch session".into()));
        }
        Ok(self.root.join(format!("{id}.json")))
    }

    fn check_record_siblings(&self, path: &Path, allow_empty_new: bool) -> Result<(), StoreError> {
        let bak = suffix_path(path, ".bak");
        let new = suffix_path(path, ".new");
        for (candidate, is_new) in [(path, false), (&bak, false), (&new, true)] {
            match fs::symlink_metadata(candidate) {
                Ok(meta) => {
                    if is_symlink_or_reparse(&meta) {
                        return Err(StoreError::Validation(format!(
                            "Linked private record: {}",
                            candidate.display()
                        )));
                    }
                    safe_path(&self.base, candidate, false)?;
                    let min_len = if is_new && allow_empty_new { 0 } else { 1 };
                    if meta.len() < min_len || meta.len() > receipts::MAX_JSON as u64 {
                        return Err(StoreError::Validation("Run record oversized".into()));
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(err.into()),
            }
        }
        Ok(())
    }

    fn read_raw(&self, id: &str) -> Result<Value, StoreError> {
        let path = self.file(id)?;
        self.check_record_siblings(&path, true)?;
        let bytes = durable_files::read_committed(&path)?;
        if bytes.is_empty() || bytes.len() > receipts::MAX_JSON {
            return Err(StoreError::Validation(
                "Run record empty or oversized".into(),
            ));
        }
        let value = receipts::parse(&bytes)?;
        self.validate(id, &value)?;
        Ok(value)
    }

    /// Validates a parsed run JSON record against the full RunStore schema.
    pub fn validate(&self, id: &str, value: &Value) -> Result<(), StoreError> {
        let (obj, header) = validate_envelope_and_keys(id, value)?;
        let auth = validate_authorization(obj, &self.work_root, header.authorization_key)?;
        validate_identity_flags(obj, id, header.session_id, header.lifecycle)?;
        validate_attempts(obj)?;
        validate_optional_sections(obj)?;
        validate_preparation(obj, auth.provider_key)?;
        validate_input_identity(
            obj,
            &auth.target,
            auth.provider_key,
            auth.action,
            auth.language,
        )?;
        verify_record_checksum(obj, header.record_sha256)?;
        Ok(())
    }

    fn write_raw(&self, value: &mut Value) -> Result<(), StoreError> {
        let obj = value
            .as_object_mut()
            .ok_or_else(|| StoreError::Validation("Run record must be an object".into()))?;
        obj.remove("record_sha256");
        let checksum = receipts::identity_key(&Value::Object(obj.clone()))?;
        obj.insert("record_sha256".into(), Value::String(checksum));

        let id = obj["id"]
            .as_str()
            .ok_or_else(|| StoreError::Validation("Missing run id".into()))?
            .to_owned();
        self.validate(&id, value)?;
        let path = self.file(&id)?;
        self.check_record_siblings(&path, false)?;

        let bytes = receipts::canonical_bytes(value)?;
        if bytes.len() > receipts::MAX_JSON {
            return Err(StoreError::Validation("Run record oversized".into()));
        }
        durable_files::write_atomic_verified(&path, &bytes)?;
        let read_back = self.read_raw(&id)?;
        if receipts::canonical_bytes(&read_back)? != bytes {
            return Err(StoreError::Integrity("Run read-back differs".into()));
        }
        Ok(())
    }

    fn decode_model(&self, value: &Value) -> Result<Run, StoreError> {
        let obj = value
            .as_object()
            .ok_or_else(|| StoreError::Validation("Run record must be an object".into()))?;
        let auth = obj["authorization"]
            .as_object()
            .ok_or_else(|| StoreError::Validation("authorization missing".into()))?;
        let target = Target::from_json(&auth["target"])?;
        let provider_key = require_str(auth, "provider")?;
        let provider = ShellProvider::ALL
            .into_iter()
            .find(|p| p.key() == provider_key)
            .ok_or_else(|| StoreError::Validation("Unknown saved provider".into()))?;

        let preparation = if obj["preparation"].is_null() {
            None
        } else {
            Some(obj["preparation"].clone())
        };
        let input_identity = if obj["input_identity"].is_null() {
            None
        } else {
            Some(obj["input_identity"].clone())
        };
        let redownload = match obj.get("redownload") {
            Some(v) => Some(redownload_consent::decode(v)?),
            None => None,
        };
        let source_downloads = obj
            .get("source_download")
            .and_then(Value::as_object)
            .and_then(|s| s.get("state"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let redownloaded_packages = obj
            .get("redownloaded_packages")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();

        Ok(Run {
            id: require_str(obj, "id")?.to_owned(),
            action: require_str(auth, "action")?.to_owned(),
            language: require_str(auth, "language")?.to_owned(),
            provider,
            target,
            session_id: require_str(obj, "session_id")?.to_owned(),
            continuation: require_bool(obj, "continuation")?,
            stop_requested: require_bool(obj, "stop_requested")?,
            lifecycle: require_str(obj, "lifecycle")?.to_owned(),
            preparation,
            attempts: obj["attempts"]
                .as_object()
                .cloned()
                .ok_or_else(|| StoreError::Validation("attempts missing".into()))?,
            authorization_key: require_str(obj, "authorization_key")?.to_owned(),
            input_identity,
            last_operation: obj
                .get("last_operation")
                .and_then(Value::as_str)
                .map(str::to_owned),
            failure: obj.get("failure").cloned(),
            waiting: obj
                .get("waiting")
                .and_then(Value::as_str)
                .map(str::to_owned),
            redownload,
            source_downloads,
            redownloaded_packages,
        })
    }

    fn records(&self) -> Result<Vec<Value>, StoreError> {
        let entries = match fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err.into()),
        };
        let mut ids = Vec::new();
        let mut seen = HashSet::new();
        for entry in entries {
            let entry = entry?;
            let name_os = entry.file_name();
            let name = name_os
                .to_str()
                .ok_or_else(|| StoreError::Validation("Unknown run material".into()))?;
            if name == "store.lock" {
                continue;
            }
            let stem = if let Some(s) = name.strip_suffix(".json.bak") {
                s
            } else if let Some(s) = name.strip_suffix(".json.new") {
                s
            } else if let Some(s) = name.strip_suffix(".json") {
                s
            } else {
                return Err(StoreError::Validation("Unknown run material".into()));
            };
            if seen.insert(stem.to_owned()) {
                ids.push(stem.to_owned());
            }
        }
        if ids.len() > MAX_RUNS {
            return Err(StoreError::Validation("Too many run records".into()));
        }
        ids.sort();
        ids.into_iter().map(|id| self.read_raw(&id)).collect()
    }

    /// Loads and validates a single run by `id`.
    pub fn load(&self, id: &str) -> Result<Run, StoreError> {
        self.store_locked(|| {
            let val = self.read_raw(id)?;
            self.decode_model(&val)
        })
    }

    /// Lists all non-terminal runs.
    pub fn pending(&self) -> Result<Vec<Run>, StoreError> {
        self.store_locked(|| {
            let mut out = Vec::new();
            for val in self.records()? {
                let run = self.decode_model(&val)?;
                if !is_terminal(&run.lifecycle) {
                    out.push(run);
                }
            }
            Ok(out)
        })
    }

    /// Creates a new durable Start authorization under the coordinator and store locks.
    pub fn start(
        &self,
        action: &str,
        language: &str,
        provider: ShellProvider,
        target: &Target,
        local_target: &Target,
        first_setup_pending: bool,
    ) -> Result<Run, StoreError> {
        self.locked(|| {
            if !ACTIONS.contains(&action) || !PATCH_LANGUAGES.contains(&language) {
                return Err(StoreError::Validation("Unsupported start action".into()));
            }
            if target != local_target {
                return Err(StoreError::Validation(
                    "Start target is not this device and Android user".into(),
                ));
            }
            for rec in self.records()? {
                let lc = rec["lifecycle"].as_str().unwrap_or("");
                if !is_terminal(lc) {
                    return Err(StoreError::Conflict(
                        "Stop or finish the pending action first".into(),
                    ));
                }
            }
            if first_setup_pending
                || !SessionJournal::pending(&self.base.join("sessions"))?.is_empty()
            {
                return Err(StoreError::Conflict(
                    "Resolve existing recovery before Start".into(),
                ));
            }

            let id = durable_files::new_uuid_v4()?;
            let auth = json!({
                "action": action,
                "language": language,
                "provider": provider.key(),
                "target": target.to_json(),
                "work_root": self.work_root,
                "authorized_ms": now_ms()?,
                "source": "explicit_start",
            });
            let auth_key = receipts::identity_key(&auth)?;
            let mut value = json!({
                "schema": 1,
                "id": id,
                "session_id": id,
                "authorization": auth,
                "authorization_key": auth_key,
                "continuation": true,
                "stop_requested": false,
                "lifecycle": "authorized",
                "attempts": {},
                "preparation": null,
                "input_identity": null,
            });
            self.write_raw(&mut value)?;
            self.decode_model(&value)
        })
    }

    /// Verifies `run` belongs to `local_target`.
    pub fn require_target(run: &Run, local_target: &Target) -> Result<(), StoreError> {
        if &run.target != local_target {
            return Err(StoreError::Validation(
                "Saved action belongs to another device or Android user".into(),
            ));
        }
        Ok(())
    }

    fn update<F>(&self, id: &str, local_target: &Target, change: F) -> Result<Run, StoreError>
    where
        F: FnOnce(&mut Map<String, Value>, &Run) -> Result<(), StoreError>,
    {
        self.store_locked(|| {
            let mut value = self.read_raw(id)?;
            let run = self.decode_model(&value)?;
            Self::require_target(&run, local_target)?;
            let obj = value
                .as_object_mut()
                .ok_or_else(|| StoreError::Validation("Run record must be an object".into()))?;
            change(obj, &run)?;
            self.write_raw(&mut value)?;
            self.decode_model(&value)
        })
    }

    /// Marks `stop_requested = true` and `continuation = false` if non-terminal.
    pub fn stop(&self, id: &str, local_target: &Target) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            if !is_terminal(&run.lifecycle) {
                obj.insert("continuation".into(), Value::Bool(false));
                obj.insert("stop_requested".into(), Value::Bool(true));
            }
            Ok(())
        })
    }

    /// Short completion linearization under coordinator + store lock.
    pub fn finish_verified(
        &self,
        id: &str,
        local_target: &Target,
        journal: &mut SessionJournal,
        publish: impl FnOnce(bool) -> Result<(), StoreError>,
    ) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            self.require_coordinator()?;
            let snap = journal.snapshot();
            let normal_verified = snap
                .get("normal_verified")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let finalized = snap
                .get("finalized")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if run.lifecycle != "claimed"
                || journal.run_id() != Some(run.id.as_str())
                || journal.id() != run.session_id
                || journal.authorization_key() != Some(run.authorization_key.as_str())
                || !journal.payload_verified()
                || journal.dirty_packages()
                || journal.has_mutation_intent()
                || journal.has_recovery_normal_intent()
                || !normal_verified
                || !finalized
            {
                return Err(StoreError::Conflict(
                    "Session is not ready for verified completion".into(),
                ));
            }
            publish(run.stop_requested)?;
            let mut updates = Map::new();
            updates.insert("normal_verified".into(), Value::Bool(true));
            updates.insert("stopped".into(), Value::Bool(run.stop_requested));
            let next_phase = if run.stop_requested {
                PatchPhase::Cancelled
            } else {
                PatchPhase::Complete
            };
            journal.outcome(next_phase, Some(&updates))?;
            obj.insert(
                "lifecycle".into(),
                Value::String(
                    if run.stop_requested {
                        "stopped"
                    } else {
                        "complete"
                    }
                    .to_owned(),
                ),
            );
            obj.insert("continuation".into(), Value::Bool(false));
            Ok(())
        })
    }

    /// Persists an attempt of `operation` before it is sent (initial + 1 automatic retry).
    pub fn begin_attempt(
        &self,
        id: &str,
        local_target: &Target,
        operation: &str,
    ) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            if !run.may_continue() {
                return Err(StoreError::Conflict("Run is stopped or resolved".into()));
            }
            if !is_valid_operation(operation) {
                return Err(StoreError::Validation("Invalid operation name".into()));
            }
            let attempts = obj
                .get_mut("attempts")
                .and_then(Value::as_object_mut)
                .ok_or_else(|| StoreError::Validation("attempts missing".into()))?;
            let count = attempts.get(operation).and_then(Value::as_u64).unwrap_or(0);
            if count >= 2 {
                return Err(StoreError::Conflict(
                    "Automatic attempt budget exhausted".into(),
                ));
            }
            attempts.insert(operation.to_owned(), (count + 1).into());
            obj.insert("last_operation".into(), Value::String(operation.to_owned()));
            obj.remove("waiting");
            Ok(())
        })
    }

    /// Charges a failure to `operation`, spending the retry if `recorded == Some(operation)`.
    pub fn charge_failure(
        attempts: &mut Map<String, Value>,
        recorded: Option<&str>,
        operation: &str,
    ) -> bool {
        if recorded == Some(operation) {
            attempts.insert(operation.to_owned(), 2u64.into());
        }
        attempts.get(operation).and_then(Value::as_u64).unwrap_or(0) < 2
    }

    /// Records a failure charged to the last begun operation (or `start`), returning whether
    /// an automatic retry remains.
    pub fn record_failure(
        &self,
        id: &str,
        local_target: &Target,
        failure_class: &str,
    ) -> Result<bool, StoreError> {
        if !is_valid_failure_class(failure_class) {
            return Err(StoreError::Validation("Invalid failure class".into()));
        }
        let mut retry = false;
        self.update(id, local_target, |obj, run| {
            if !run.may_continue() {
                return Err(StoreError::Conflict("Run is stopped or resolved".into()));
            }
            let recorded = obj
                .get("failure")
                .and_then(Value::as_object)
                .and_then(|f| f.get("operation"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            let operation = match &run.last_operation {
                Some(op) => op.clone(),
                None => {
                    let attempts = obj
                        .get_mut("attempts")
                        .and_then(Value::as_object_mut)
                        .ok_or_else(|| StoreError::Validation("attempts missing".into()))?;
                    let cur = attempts
                        .get(START_OPERATION)
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    attempts.insert(START_OPERATION.to_owned(), (cur + 1).min(2).into());
                    obj.insert(
                        "last_operation".into(),
                        Value::String(START_OPERATION.to_owned()),
                    );
                    START_OPERATION.to_owned()
                }
            };
            let attempts = obj
                .get_mut("attempts")
                .and_then(Value::as_object_mut)
                .ok_or_else(|| StoreError::Validation("attempts missing".into()))?;
            retry = Self::charge_failure(attempts, recorded.as_deref(), &operation);
            obj.insert(
                "failure".into(),
                json!({
                    "operation": operation,
                    "class": failure_class,
                }),
            );
            if retry {
                obj.remove("waiting");
            } else {
                obj.insert("waiting".into(), Value::String("explicit_retry".into()));
            }
            Ok(())
        })?;
        Ok(retry)
    }

    /// Bounded read-back recovery access cycle; Stop never revokes mandatory safety repair.
    pub fn begin_safety_attempt(
        &self,
        id: &str,
        local_target: &Target,
        operation: &str,
    ) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            if !SAFETY_OPERATIONS.contains(&operation) {
                return Err(StoreError::Validation("Not a safety operation".into()));
            }
            if is_terminal(&run.lifecycle) {
                return Err(StoreError::Conflict("Run is already terminal".into()));
            }
            let attempts = obj
                .get_mut("attempts")
                .and_then(Value::as_object_mut)
                .ok_or_else(|| StoreError::Validation("attempts missing".into()))?;
            let count = attempts.get(operation).and_then(Value::as_u64).unwrap_or(0);
            if count >= 2 {
                return Err(StoreError::Conflict(
                    "Automatic recovery audit budget exhausted; Retry is required".into(),
                ));
            }
            attempts.insert(operation.to_owned(), (count + 1).into());
            obj.insert("last_operation".into(), Value::String(operation.to_owned()));
            Ok(())
        })
    }

    /// Restores `last_operation` after safety recovery so ordinary failures charge the right stage.
    pub fn restore_operation(
        &self,
        id: &str,
        local_target: &Target,
        operation: Option<&str>,
    ) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            self.require_coordinator()?;
            if let Some(op) = operation
                && !is_valid_operation(op)
            {
                return Err(StoreError::Validation("Invalid operation name".into()));
            }
            if !is_terminal(&run.lifecycle) {
                match operation {
                    Some(op) => {
                        obj.insert("last_operation".into(), Value::String(op.to_owned()));
                    }
                    None => {
                        obj.remove("last_operation");
                    }
                }
            }
            Ok(())
        })
    }

    /// Explicit Retry only: restores safety budgets without revoking Stop or granting continuation.
    pub fn rearm_safety(&self, id: &str, local_target: &Target) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            if is_terminal(&run.lifecycle) {
                return Err(StoreError::Conflict("Run is already terminal".into()));
            }
            let attempts = obj
                .get_mut("attempts")
                .and_then(Value::as_object_mut)
                .ok_or_else(|| StoreError::Validation("attempts missing".into()))?;
            for op in SAFETY_OPERATIONS {
                attempts.remove(op);
            }
            if run
                .failed_operation()
                .is_some_and(|op| SAFETY_OPERATIONS.contains(&op))
            {
                obj.remove("failure");
                obj.remove("waiting");
            }
            Ok(())
        })
    }

    /// Explicit user Retry: re-arms safe, reconciled operations without clearing Stop or destructive budgets.
    pub fn rearm(&self, id: &str, local_target: &Target) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            if !run.may_continue() {
                return Err(StoreError::Conflict("Run is stopped or resolved".into()));
            }
            let attempts = obj
                .get_mut("attempts")
                .and_then(Value::as_object_mut)
                .ok_or_else(|| StoreError::Validation("attempts missing".into()))?;
            let keys: Vec<String> = attempts
                .keys()
                .filter(|k| !NEVER_REARMED.contains(&k.as_str()))
                .cloned()
                .collect();
            for key in keys {
                attempts.remove(&key);
            }
            obj.remove("last_operation");
            obj.remove("failure");
            obj.remove("waiting");
            Ok(())
        })
    }

    /// Marks that a new APK or changed snapshot requires checking the game's downloads.
    pub fn require_source_downloads(
        &self,
        id: &str,
        local_target: &Target,
        snapshot_sha256: &str,
    ) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            if !run.may_continue() || !is_valid_sha256(snapshot_sha256) {
                return Err(StoreError::Validation(
                    "Cannot require source downloads".into(),
                ));
            }
            let same_snapshot = obj
                .get("source_download")
                .and_then(Value::as_object)
                .and_then(|s| s.get("snapshot_sha256"))
                .and_then(Value::as_str)
                == Some(snapshot_sha256);
            if !same_snapshot {
                obj.insert(
                    "source_download".into(),
                    json!({
                        "snapshot_sha256": snapshot_sha256,
                        "state": "required",
                    }),
                );
            }
            Ok(())
        })
    }

    /// Confirms that the user verified the game's downloads finished.
    pub fn confirm_source_downloads(
        &self,
        id: &str,
        local_target: &Target,
    ) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            if !run.may_continue() || run.source_downloads.as_deref() != Some("required") {
                return Err(StoreError::Conflict(
                    "No source download confirmation is pending".into(),
                ));
            }
            let sd = obj
                .get_mut("source_download")
                .and_then(Value::as_object_mut)
                .ok_or_else(|| StoreError::Validation("source_download missing".into()))?;
            sd.insert("state".into(), Value::String("confirmed".into()));
            Ok(())
        })
    }

    /// Returns whether `source_download` is confirmed for `snapshot_sha256`.
    pub fn source_downloads_confirmed(
        &self,
        id: &str,
        snapshot_sha256: &str,
    ) -> Result<bool, StoreError> {
        self.store_locked(|| {
            let val = self.read_raw(id)?;
            let Some(sd) = val.get("source_download").and_then(Value::as_object) else {
                return Ok(false);
            };
            Ok(
                sd.get("snapshot_sha256").and_then(Value::as_str) == Some(snapshot_sha256)
                    && sd.get("state").and_then(Value::as_str) == Some("confirmed"),
            )
        })
    }

    /// Consumes a confirmed `source_download` gate once the snapshot is retaken.
    pub fn consume_source_downloads(
        &self,
        id: &str,
        local_target: &Target,
    ) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            if !run.may_continue() || run.source_downloads.as_deref() != Some("confirmed") {
                return Err(StoreError::Conflict(
                    "Source download is not confirmed".into(),
                ));
            }
            obj.remove("source_download");
            Ok(())
        })
    }

    /// Coordinator only: binds a confirmed Re-download download as the source-download answer
    /// for `snapshot_sha256`.
    pub fn confirm_source_downloads_after_redownload(
        &self,
        id: &str,
        local_target: &Target,
        snapshot_sha256: &str,
        deleted_plan_sha256: Option<&str>,
    ) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            self.require_coordinator()?;
            if !is_valid_sha256(snapshot_sha256) {
                return Err(StoreError::Validation("Invalid snapshot_sha256".into()));
            }
            if !redownload_consent::answers_source_download(
                run.may_continue(),
                run.redownload.as_ref(),
                deleted_plan_sha256,
            ) {
                return Err(StoreError::Conflict(
                    "No confirmed Re-download download answers this change".into(),
                ));
            }
            obj.insert(
                "source_download".into(),
                json!({
                    "snapshot_sha256": snapshot_sha256,
                    "state": "confirmed",
                }),
            );
            Ok(())
        })
    }

    /// Records why a continuing saved action waits (`provider`, `explicit_retry`, `storage`), or `None`.
    pub fn wait_for(
        &self,
        id: &str,
        local_target: &Target,
        reason: Option<&str>,
    ) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            if let Some(r) = reason {
                if !WAITING_REASONS.contains(&r) {
                    return Err(StoreError::Validation("Unknown waiting reason".into()));
                }
                if !run.may_continue() {
                    return Err(StoreError::Conflict("Run is stopped or resolved".into()));
                }
                obj.insert("waiting".into(), Value::String(r.to_owned()));
            } else {
                obj.remove("waiting");
            }
            Ok(())
        })
    }

    fn apply_redownload_approval(
        obj: &mut Map<String, Value>,
        plan: &RedownloadConsentRecord,
        source: ApprovalSource,
        previous_state: Option<RedownloadState>,
    ) -> Result<(), StoreError> {
        let approval_id = durable_files::new_uuid_v4()?;
        let approved = redownload_consent::approve(plan, source, &approval_id, now_ms()?);
        obj.insert("redownload".into(), redownload_consent::encode(&approved)?);

        let keep_delete = redownload_consent::keeps_delete_attempts(source, previous_state);
        let attempts = obj
            .get_mut("attempts")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| StoreError::Validation("attempts missing".into()))?;
        let to_remove: Vec<String> = attempts
            .keys()
            .filter(|k| {
                let is_kept = matches!(k.as_str(), "uninstall" | "first_setup")
                    || (keep_delete && k.as_str() == REDOWNLOAD_DELETE_OPERATION);
                !is_kept
            })
            .cloned()
            .collect();
        for key in to_remove {
            attempts.remove(&key);
        }
        obj.remove("last_operation");
        obj.remove("failure");
        obj.remove("waiting");
        Ok(())
    }

    /// Coordinator only: proposes a Re-download plan, automatically approving it when the loop guard permits.
    #[allow(clippy::too_many_arguments)]
    pub fn propose_redownload(
        &self,
        id: &str,
        local_target: &Target,
        plan_id: &str,
        plan_sha256: &str,
        files: u64,
        packages: Vec<String>,
        bytes: u64,
        automatic: bool,
    ) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            self.require_coordinator()?;
            if !run.may_continue() || run.lifecycle != "claimed" {
                return Err(StoreError::Conflict("Run is stopped or resolved".into()));
            }
            let proposed = redownload_consent::propose(
                run.redownload.as_ref(),
                plan_id,
                plan_sha256,
                files,
                packages,
                bytes,
            );
            let delete_attempts = obj
                .get("attempts")
                .and_then(Value::as_object)
                .and_then(|a| a.get(REDOWNLOAD_DELETE_OPERATION))
                .and_then(Value::as_u64)
                .unwrap_or(0) as u32;
            if automatic
                && redownload_consent::automatic_allowed(
                    Some(proposed.state),
                    delete_attempts,
                    &run.redownloaded_packages,
                    &proposed.packages,
                )
            {
                Self::apply_redownload_approval(
                    obj,
                    &proposed,
                    ApprovalSource::Automatic,
                    run.redownload.as_ref().map(|r| r.state),
                )?;
            } else {
                obj.insert("redownload".into(), redownload_consent::encode(&proposed)?);
            }
            Ok(())
        })
    }

    /// User's explicit approval of the exact plan `plan_sha256`.
    pub fn approve_redownload(
        &self,
        id: &str,
        local_target: &Target,
        plan_sha256: &str,
    ) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            if !run.may_continue() || run.lifecycle != "claimed" {
                return Err(StoreError::Conflict("Run is stopped or resolved".into()));
            }
            let answerable =
                redownload_consent::answerable(run.redownload.as_ref(), plan_sha256)?.clone();
            Self::apply_redownload_approval(obj, &answerable, ApprovalSource::User, None)
        })
    }

    /// User declined the exact plan `plan_sha256`.
    pub fn decline_redownload(
        &self,
        id: &str,
        local_target: &Target,
        plan_sha256: &str,
    ) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            let declined = redownload_consent::decline(run.redownload.as_ref(), plan_sha256)?;
            obj.insert("redownload".into(), redownload_consent::encode(&declined)?);
            Ok(())
        })
    }

    /// Coordinator only: advances an approved Re-download plan to `Deleting` or `Deleted`.
    pub fn redownload_progress(
        &self,
        id: &str,
        local_target: &Target,
        plan_sha256: &str,
        state: RedownloadState,
    ) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            self.require_coordinator()?;
            let plan = redownload_consent::mark_progress(
                run.redownload.as_ref(),
                plan_sha256,
                state,
                run.may_continue(),
            )?;
            obj.insert("redownload".into(), redownload_consent::encode(&plan)?);
            if state == RedownloadState::Deleted {
                let mut deleted = run.redownloaded_packages.clone();
                for pkg in &plan.packages {
                    if !deleted.contains(pkg) {
                        deleted.push(pkg.clone());
                    }
                }
                if deleted.len() > MAX_REDOWNLOADED_PACKAGES {
                    return Err(StoreError::Validation(
                        "Too many re-downloaded packages".into(),
                    ));
                }
                obj.insert(
                    "redownloaded_packages".into(),
                    Value::Array(deleted.into_iter().map(Value::String).collect()),
                );
            }
            Ok(())
        })
    }

    /// Coordinator only: resets an approved plan whose deletion budget is spent back to `AwaitingConsent`.
    pub fn require_fresh_redownload_consent(
        &self,
        id: &str,
        local_target: &Target,
        plan_sha256: &str,
    ) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            self.require_coordinator()?;
            let fresh =
                redownload_consent::require_fresh_consent(run.redownload.as_ref(), plan_sha256)?;
            obj.insert("redownload".into(), redownload_consent::encode(&fresh)?);
            Ok(())
        })
    }

    /// Records that the user confirmed the game finished downloading the deleted files.
    pub fn confirm_redownload_downloads(
        &self,
        id: &str,
        local_target: &Target,
    ) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            if !run.may_continue() {
                return Err(StoreError::Conflict("Run is stopped or resolved".into()));
            }
            let confirmed = redownload_consent::confirm_downloads(run.redownload.as_ref())?;
            obj.insert("redownload".into(), redownload_consent::encode(&confirmed)?);
            Ok(())
        })
    }

    /// Binds the preparation result to the run and advances lifecycle to `"prepared"`.
    pub fn bind(&self, id: &str, local_target: &Target, binding: Value) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            if !run.may_continue()
                || !matches!(
                    run.lifecycle.as_str(),
                    "authorized" | "prepared" | "claimed"
                )
            {
                return Err(StoreError::Conflict("Run is stopped or resolved".into()));
            }
            if let Some(existing) = &run.preparation
                && receipts::canonical_bytes(existing)? != receipts::canonical_bytes(&binding)?
            {
                return Err(StoreError::Conflict(
                    "Cannot retarget prepared input".into(),
                ));
            }
            obj.insert("preparation".into(), binding);
            obj.insert("lifecycle".into(), Value::String("prepared".into()));
            Ok(())
        })
    }

    /// Binds the complete measured snapshot/build `input_identity` (immutable until `invalidate_inputs`).
    pub fn bind_inputs(
        &self,
        id: &str,
        local_target: &Target,
        identity: &Value,
    ) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            if !run.may_continue()
                || !matches!(
                    run.lifecycle.as_str(),
                    "authorized" | "prepared" | "claimed"
                )
            {
                return Err(StoreError::Conflict("Run is stopped or resolved".into()));
            }
            if run.lifecycle == "claimed" {
                self.require_coordinator()?;
            }
            let id_obj = identity
                .as_object()
                .ok_or_else(|| StoreError::Validation("input_identity must be an object".into()))?;
            let in_target = id_obj
                .get("target")
                .and_then(Value::as_object)
                .ok_or_else(|| StoreError::Validation("input_identity.target missing".into()))?;
            let in_request = id_obj
                .get("request")
                .and_then(Value::as_object)
                .ok_or_else(|| StoreError::Validation("input_identity.request missing".into()))?;

            if in_target.get("device").and_then(Value::as_str) != Some(run.target.device.as_str())
                || in_target.get("android_user").and_then(Value::as_u64)
                    != Some(run.target.android_user)
                || in_target.get("package").and_then(Value::as_str)
                    != Some(run.target.package.as_str())
                || in_target.get("provider").and_then(Value::as_str) != Some(run.provider.key())
                || in_request.get("action").and_then(Value::as_str) != Some(run.action.as_str())
                || in_request.get("language").and_then(Value::as_str) != Some(run.language.as_str())
            {
                return Err(StoreError::Validation(
                    "input_identity mismatches saved run".into(),
                ));
            }
            if !obj["input_identity"].is_null()
                && receipts::identity_key(&obj["input_identity"])?
                    != receipts::identity_key(identity)?
            {
                return Err(StoreError::Conflict(
                    "input_identity is already bound to a different identity".into(),
                ));
            }
            let canonical_bytes = receipts::canonical_bytes(identity)?;
            obj.insert("input_identity".into(), receipts::parse(&canonical_bytes)?);
            Ok(())
        })
    }

    /// Coordinator only: clears `input_identity` once session consistency is established.
    pub fn invalidate_inputs(&self, id: &str, local_target: &Target) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            self.require_coordinator()?;
            let journal = SessionJournal::load(&self.base.join("sessions").join(&run.session_id))?;
            if journal.run_id() != Some(id)
                || journal.authorization_key() != Some(run.authorization_key.as_str())
                || journal.dirty_packages()
                || journal.has_mutation_intent()
                || journal.has_recovery_normal_intent()
                || journal.payload_verified()
            {
                return Err(StoreError::Conflict(
                    "Recover consistency before invalidation".into(),
                ));
            }
            if !run.may_continue() || run.lifecycle != "claimed" {
                return Err(StoreError::Conflict("Run is stopped or resolved".into()));
            }
            obj.insert("input_identity".into(), Value::Null);
            Ok(())
        })
    }

    /// Coordinator only: claims a prepared run for execution.
    pub fn claim(
        &self,
        id: &str,
        local_target: &Target,
        action: &str,
        provider: ShellProvider,
    ) -> Result<Run, StoreError> {
        self.update(id, local_target, |obj, run| {
            self.require_coordinator()?;
            if !run.may_continue()
                || run.action != action
                || run.provider != provider
                || run.preparation.is_none()
            {
                return Err(StoreError::Conflict(
                    "Dispatch differs from saved Start".into(),
                ));
            }
            if !matches!(run.lifecycle.as_str(), "prepared" | "claimed") {
                return Err(StoreError::Conflict("Run cannot be claimed".into()));
            }
            obj.insert("lifecycle".into(), Value::String("claimed".into()));
            Ok(())
        })
    }

    /// Checks whether all recovery prerequisites (`first-setups/`, `emergency-restore.json`,
    /// `sessions/`) are resolved before resolving a run.
    pub fn check_resolve_ready(
        &self,
        first_setup_pending: bool,
        emergency_restore_resolved: bool,
    ) -> Result<(), StoreError> {
        if first_setup_pending {
            return Err(StoreError::Conflict(
                "Setup recovery still owns this action".into(),
            ));
        }
        if !emergency_restore_resolved {
            return Err(StoreError::Conflict(
                "Emergency restore remains unresolved".into(),
            ));
        }
        if !SessionJournal::pending(&self.base.join("sessions"))?.is_empty() {
            return Err(StoreError::Conflict(
                "Patch recovery remains unresolved".into(),
            ));
        }
        Ok(())
    }

    /// Resolves a run once all safety recovery prerequisites are satisfied.
    pub fn resolve(
        &self,
        id: &str,
        local_target: &Target,
        first_setup_pending: bool,
        emergency_restore_resolved: bool,
    ) -> Result<Run, StoreError> {
        self.coordinator(|| {
            self.update(id, local_target, |obj, run| {
                self.check_resolve_ready(first_setup_pending, emergency_restore_resolved)?;
                let child = self.base.join("sessions").join(&run.session_id);
                if child.exists() {
                    let journal = SessionJournal::load(&child)?;
                    if journal.run_id() != Some(id)
                        || journal.authorization_key() != Some(run.authorization_key.as_str())
                        || !journal.phase().is_terminal()
                    {
                        return Err(StoreError::Conflict(
                            "Session journal is not terminal for this run".into(),
                        ));
                    }
                    if journal.phase() != PatchPhase::Complete && !run.stop_requested {
                        return Err(StoreError::Conflict(
                            "Recovery does not finish ordinary authorization".into(),
                        ));
                    }
                    if journal.phase() == PatchPhase::Complete && run.lifecycle != "complete" {
                        return Err(StoreError::Conflict(
                            "Split completion requires current live audit and finishVerified, not saved terminal flags".into(),
                        ));
                    }
                } else if !(run.stop_requested
                    && matches!(run.lifecycle.as_str(), "authorized" | "prepared" | "claimed"))
                {
                    // Claim happens before the journal directory is created and before any APK or game
                    // file is changed, so a Stop saved between those two points has nothing to recover.
                    return Err(StoreError::Conflict(
                        "Missing claimed journal needs recovery attention".into(),
                    ));
                }
                obj.insert(
                    "lifecycle".into(),
                    Value::String(
                        if run.stop_requested {
                            "stopped"
                        } else {
                            "complete"
                        }
                        .to_owned(),
                    ),
                );
                obj.insert("continuation".into(), Value::Bool(false));
                Ok(())
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::ErrorKind;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use serde_json::{Map, json};

    use super::*;
    use crate::android_stores::policy::safe_shared_path;

    fn temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("mkdir");
        dir.canonicalize().unwrap_or(dir)
    }

    fn create_apk(root: &Path, rel: &str, read_only: bool) -> PathBuf {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(&path, b"apk").expect("write apk");
        if read_only {
            let mut perms = fs::metadata(&path).expect("meta").permissions();
            perms.set_readonly(true);
            fs::set_permissions(&path, perms).expect("set_readonly");
        }
        path
    }

    fn create_symlink(link: &Path, target: &Path) -> bool {
        #[cfg(unix)]
        let res = std::os::unix::fs::symlink(target, link);
        #[cfg(windows)]
        let res = std::os::windows::fs::symlink_file(target, link);
        match res {
            Ok(()) => true,
            Err(err) if cfg!(windows) && err.kind() == ErrorKind::PermissionDenied => {
                eprintln!(
                    "Skipping Windows symlink test: Developer Mode / symlink privilege unavailable ({err})"
                );
                false
            }
            Err(err) => panic!("failed to create symlink: {err}"),
        }
    }

    // --- SharedApkClaimTest.kt (4 tests) ---

    #[test]
    fn accepts_a_link_to_a_read_only_private_copy() {
        let base = temp_dir("shared-apk-accepts");
        let kept = create_apk(&base, "preparations/old/apks/access.apk", true);
        let shared = base.join("preparations/new/apks/access.apk");
        fs::create_dir_all(shared.parent().expect("parent")).expect("mkdir");
        if create_symlink(&shared, &kept) {
            safe_shared_path(&base, &shared).expect("shared link accepted");
            safe_shared_path(&base, &kept).expect("kept copy accepted");
        }
        let _ = durable_files::delete_tree(&base);
    }

    #[test]
    fn refuses_a_link_to_a_writable_or_outside_file() {
        let root = temp_dir("shared-apk-refuses");
        let base = root.join("files");
        fs::create_dir_all(&base).expect("mkdir");
        let writable = create_apk(&base, "preparations/old/apks/access.apk", false);
        let outside = create_apk(&root, "outside.apk", true);
        for (name, target) in [("a", writable), ("b", outside)] {
            let link = base.join(format!("preparations/{name}/apks/access.apk"));
            fs::create_dir_all(link.parent().expect("parent")).expect("mkdir");
            if create_symlink(&link, &target) {
                assert!(safe_shared_path(&base, &link).is_err());
            }
        }
        let _ = durable_files::delete_tree(&root);
    }

    #[test]
    fn a_repeated_failure_before_any_new_attempt_spends_the_retry() {
        let mut attempts = Map::new();
        attempts.insert("preparation".into(), json!(1));
        assert!(RunStore::charge_failure(&mut attempts, None, "preparation"));
        assert!(!RunStore::charge_failure(
            &mut attempts,
            Some("preparation"),
            "preparation"
        ));
        assert_eq!(attempts["preparation"], json!(2));
    }

    #[test]
    fn a_failure_after_another_operation_keeps_its_own_retry() {
        let mut attempts = Map::new();
        attempts.insert("preparation".into(), json!(1));
        attempts.insert("snapshot".into(), json!(1));
        assert!(RunStore::charge_failure(
            &mut attempts,
            Some("preparation"),
            "snapshot"
        ));
        let mut exhausted = Map::new();
        exhausted.insert("snapshot".into(), json!(2));
        assert!(!RunStore::charge_failure(
            &mut exhausted,
            Some("preparation"),
            "snapshot"
        ));
    }
}
