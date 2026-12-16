//! Durable intent and verification record for emergency normal-APK reinstalls.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};

use super::durable_files;
use super::error::StoreError;
use super::policy::{is_valid_sha256, is_valid_uuid, safe_path};
use super::receipts;

static PROCESS_LOCK: Mutex<()> = Mutex::new(());

/// Verification state of an emergency normal-APK restore request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmergencyRestoreStatus {
    /// Installer was opened; installed APK has not yet been independently verified.
    VerificationPending,
    /// Installed normal APK was independently verified.
    ApkVerified,
}

impl EmergencyRestoreStatus {
    /// Wire string representation.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::VerificationPending => "verification_pending",
            Self::ApkVerified => "apk_verified",
        }
    }
}

impl FromStr for EmergencyRestoreStatus {
    type Err = StoreError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "verification_pending" => Ok(Self::VerificationPending),
            "apk_verified" => Ok(Self::ApkVerified),
            _ => Err(StoreError::Validation(format!(
                "Unknown emergency restore status: {s}"
            ))),
        }
    }
}

/// Persisted `emergency-restore.json` record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmergencyRestoreRecord {
    /// Schema version (always `1`).
    pub schema: u64,
    /// Unique request UUID.
    pub id: String,
    /// Expected normal APK SHA-256 hex digest.
    pub normal: String,
    /// Current verification status.
    pub status: EmergencyRestoreStatus,
    /// Creation timestamp in epoch milliseconds (`> 0`).
    pub created_ms: u64,
    /// Verification timestamp (`>= created_ms`), omitted when `VerificationPending`.
    pub verified_ms: Option<u64>,
}

impl EmergencyRestoreRecord {
    /// Serializes this record to JSON, omitting `verified_ms` when `VerificationPending`.
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("schema".into(), self.schema.into());
        map.insert("id".into(), Value::String(self.id.clone()));
        map.insert("normal".into(), Value::String(self.normal.clone()));
        map.insert(
            "status".into(),
            Value::String(self.status.as_str().to_owned()),
        );
        map.insert("created_ms".into(), self.created_ms.into());
        if self.status == EmergencyRestoreStatus::ApkVerified
            && let Some(verified_ms) = self.verified_ms
        {
            map.insert("verified_ms".into(), verified_ms.into());
        }
        Value::Object(map)
    }

    /// Parses and validates an `EmergencyRestoreRecord` from JSON.
    pub fn from_json(value: &Value) -> Result<Self, StoreError> {
        let obj = value.as_object().ok_or_else(|| {
            StoreError::Validation("emergency-restore.json must be an object".into())
        })?;
        let schema = obj
            .get("schema")
            .and_then(Value::as_u64)
            .filter(|&s| s == 1)
            .ok_or_else(|| StoreError::Validation("Unsupported emergency restore schema".into()))?;
        let id = obj
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| is_valid_uuid(s))
            .ok_or_else(|| StoreError::Validation("Invalid emergency restore id".into()))?
            .to_owned();
        let normal = obj
            .get("normal")
            .and_then(Value::as_str)
            .filter(|s| is_valid_sha256(s))
            .ok_or_else(|| {
                StoreError::Validation("Invalid emergency restore normal digest".into())
            })?
            .to_owned();
        let status_str = obj
            .get("status")
            .and_then(Value::as_str)
            .ok_or_else(|| StoreError::Validation("Missing emergency restore status".into()))?;
        let status = EmergencyRestoreStatus::from_str(status_str)?;
        let created_ms = obj
            .get("created_ms")
            .and_then(Value::as_u64)
            .filter(|&ms| ms > 0)
            .ok_or_else(|| {
                StoreError::Validation("Emergency restore created_ms must be > 0".into())
            })?;

        let verified_ms = match status {
            EmergencyRestoreStatus::ApkVerified => {
                let v = obj
                    .get("verified_ms")
                    .and_then(Value::as_u64)
                    .filter(|&ms| ms >= created_ms)
                    .ok_or_else(|| {
                        StoreError::Validation(
                            "apk_verified emergency restore requires verified_ms >= created_ms"
                                .into(),
                        )
                    })?;
                Some(v)
            }
            EmergencyRestoreStatus::VerificationPending => {
                if obj.contains_key("verified_ms") {
                    return Err(StoreError::Validation(
                        "verification_pending emergency restore must not contain verified_ms"
                            .into(),
                    ));
                }
                None
            }
        };

        Ok(Self {
            schema,
            id,
            normal,
            status,
            created_ms,
            verified_ms,
        })
    }
}

fn now_ms() -> Result<u64, StoreError> {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|err| StoreError::Io(format!("System clock error: {err}")))?;
    let ms = u64::try_from(duration.as_millis())
        .map_err(|_| StoreError::Io("System clock milliseconds overflow".into()))?;
    Ok(ms.max(1))
}

fn acquire_coordinator_lock(base: &Path, lock_path: &Path) -> Result<File, StoreError> {
    if fs::symlink_metadata(lock_path).is_ok() {
        safe_path(base, lock_path, false)?;
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(StoreError::LockBusy(
            "Wait for the active patch or recovery to stop before opening the emergency installer"
                .into(),
        )),
        Err(TryLockError::Error(err)) => Err(err.into()),
    }
}

/// Opening an installer records intent; only an independent installed-APK check resolves it.
#[derive(Debug, Clone)]
pub struct EmergencyRestoreStore {
    directory: PathBuf,
}

impl EmergencyRestoreStore {
    /// Creates a store rooted at `files_dir`.
    pub fn new(files_dir: PathBuf) -> Self {
        Self {
            directory: files_dir,
        }
    }

    fn storage_path(&self) -> PathBuf {
        self.directory.join("emergency-restore.json")
    }

    fn snapshot_unlocked(&self) -> Result<Option<EmergencyRestoreRecord>, StoreError> {
        let storage = self.storage_path();
        let bytes = match durable_files::read_committed(&storage) {
            Ok(bytes) => bytes,
            Err(StoreError::NotFound(_)) => return Ok(None),
            Err(err) => return Err(err),
        };
        let parsed = receipts::parse(&bytes)?;
        Ok(Some(EmergencyRestoreRecord::from_json(&parsed)?))
    }

    fn persist_unlocked(&self, record: &EmergencyRestoreRecord) -> Result<(), StoreError> {
        durable_files::create_directories(&self.directory)?;
        let bytes = serde_json::to_vec(&record.to_json())
            .map_err(|err| StoreError::Integrity(err.to_string()))?;
        durable_files::write_atomic(&self.storage_path(), &bytes)
    }

    /// Returns the current emergency restore record, or `None` if no file exists.
    pub fn snapshot(&self) -> Result<Option<EmergencyRestoreRecord>, StoreError> {
        let _guard = PROCESS_LOCK
            .lock()
            .map_err(|_| StoreError::Io("Emergency restore mutex poisoned".into()))?;
        self.snapshot_unlocked()
    }

    /// Called after cache verification and before launching the external installer.
    pub fn begin(&self, normal: &str) -> Result<EmergencyRestoreRecord, StoreError> {
        let sessions = self.directory.join("sessions");
        durable_files::create_directories(&sessions)?;
        safe_path(&self.directory, &sessions, true)?;
        let _coord_lock =
            acquire_coordinator_lock(&self.directory, &sessions.join("coordinator.lock"))?;

        let _guard = PROCESS_LOCK
            .lock()
            .map_err(|_| StoreError::Io("Emergency restore mutex poisoned".into()))?;
        if !is_valid_sha256(normal) {
            return Err(StoreError::Validation(
                "Invalid emergency restore normal digest".into(),
            ));
        }
        if let Some(existing) = self.snapshot_unlocked()?
            && existing.status == EmergencyRestoreStatus::VerificationPending
        {
            if existing.normal != normal {
                return Err(StoreError::Conflict(
                    "Verify the previous emergency restore before choosing another APK".into(),
                ));
            }
            return Ok(existing);
        }

        let record = EmergencyRestoreRecord {
            schema: 1,
            id: durable_files::new_uuid_v4()?,
            normal: normal.to_owned(),
            status: EmergencyRestoreStatus::VerificationPending,
            created_ms: now_ms()?,
            verified_ms: None,
        };
        self.persist_unlocked(&record)?;
        Ok(record)
    }

    /// Runs `installed_verifier` and marks the matching `verification_pending` request as `apk_verified`.
    pub fn verify<F>(
        &self,
        id: &str,
        normal: &str,
        installed_verifier: F,
    ) -> Result<EmergencyRestoreRecord, StoreError>
    where
        F: FnOnce(&str) -> Result<(), StoreError>,
    {
        let expected_check =
            |rec: Option<EmergencyRestoreRecord>| -> Result<EmergencyRestoreRecord, StoreError> {
                let rec = rec.ok_or_else(|| {
                    StoreError::Conflict("Emergency restore request changed".into())
                })?;
                if rec.id != id
                    || rec.normal != normal
                    || rec.status != EmergencyRestoreStatus::VerificationPending
                {
                    return Err(StoreError::Conflict(
                        "Emergency restore request changed".into(),
                    ));
                }
                Ok(rec)
            };

        {
            let _guard = PROCESS_LOCK
                .lock()
                .map_err(|_| StoreError::Io("Emergency restore mutex poisoned".into()))?;
            let _ = expected_check(self.snapshot_unlocked()?)?;
        }

        installed_verifier(normal)?;

        let _guard = PROCESS_LOCK
            .lock()
            .map_err(|_| StoreError::Io("Emergency restore mutex poisoned".into()))?;
        let mut record = expected_check(self.snapshot_unlocked()?)?;
        record.status = EmergencyRestoreStatus::ApkVerified;
        record.verified_ms = Some(now_ms()?.max(record.created_ms));
        self.persist_unlocked(&record)?;
        Ok(record)
    }

    /// Returns a human-readable status summary, or an empty string if no record exists.
    pub fn describe(&self) -> Result<String, StoreError> {
        let Some(rec) = self.snapshot()? else {
            return Ok(String::new());
        };
        Ok(match rec.status {
            EmergencyRestoreStatus::VerificationPending => {
                "Emergency restore is unverified. Finish or cancel the installer, then press Verify installed normal APK. Keep the game closed until unfinished game-data changes are recovered.".into()
            }
            EmergencyRestoreStatus::ApkVerified => {
                "Emergency APK restore verified. Unfinished game-data changes still require recovery.".into()
            }
        })
    }

    /// Refuses to proceed if an emergency restore is still `verification_pending`.
    pub fn require_resolved(&self) -> Result<(), StoreError> {
        if let Some(rec) = self.snapshot()?
            && rec.status == EmergencyRestoreStatus::VerificationPending
        {
            return Err(StoreError::Conflict(
                "Verify the pending emergency APK restore before starting another patch or first setup"
                    .into(),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;
    use crate::android_stores::durable_files::delete_tree;

    fn temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    fn sha_a() -> String {
        "a".repeat(64)
    }

    fn sha_b() -> String {
        "b".repeat(64)
    }

    #[test]
    fn begin_idempotency_conflict_and_verified_ms_presence() {
        let root = temp_dir("emergency-restore");
        let store = EmergencyRestoreStore::new(root.clone());

        assert!(store.snapshot().expect("empty snapshot").is_none());
        assert_eq!(store.describe().expect("describe empty"), "");
        store.require_resolved().expect("resolved when empty");

        let first = store.begin(&sha_a()).expect("begin");
        assert_eq!(first.status, EmergencyRestoreStatus::VerificationPending);
        assert!(first.verified_ms.is_none());

        // Raw JSON on disk must omit `verified_ms` while verification_pending.
        let raw_bytes = fs::read(root.join("emergency-restore.json")).expect("read raw");
        let raw_json: Value = serde_json::from_slice(&raw_bytes).expect("parse raw");
        assert!(
            !raw_json
                .as_object()
                .expect("obj")
                .contains_key("verified_ms")
        );

        // Same normal digest is idempotent and returns the existing pending request.
        let second = store.begin(&sha_a()).expect("begin idempotent");
        assert_eq!(second, first);

        // Different normal digest conflicts while verification_pending.
        let conflict = store
            .begin(&sha_b())
            .expect_err("different normal while pending must conflict");
        assert!(matches!(conflict, StoreError::Conflict(_)));

        // require_resolved blocks while verification_pending.
        let unresolved = store
            .require_resolved()
            .expect_err("pending must block require_resolved");
        assert!(matches!(unresolved, StoreError::Conflict(_)));

        // verify transitions to apk_verified and writes verified_ms >= created_ms.
        let verified = store
            .verify(&first.id, &sha_a(), |_| Ok(()))
            .expect("verify");
        assert_eq!(verified.status, EmergencyRestoreStatus::ApkVerified);
        let verified_ms = verified.verified_ms.expect("verified_ms present");
        assert!(verified_ms >= verified.created_ms);

        let raw_verified_bytes = fs::read(root.join("emergency-restore.json")).expect("read raw");
        let raw_verified_json: Value =
            serde_json::from_slice(&raw_verified_bytes).expect("parse raw");
        assert!(
            raw_verified_json
                .as_object()
                .expect("obj")
                .contains_key("verified_ms")
        );

        store.require_resolved().expect("resolved after verify");
        assert!(
            store
                .describe()
                .expect("describe")
                .contains("Emergency APK restore verified")
        );

        // After apk_verified, a new begin with a different normal digest succeeds.
        let next = store.begin(&sha_b()).expect("begin after verified");
        assert_ne!(next.id, first.id);
        assert_eq!(next.normal, sha_b());

        let _ = delete_tree(&root);
    }
}
