//! One-use consent store binding irreversible data loss and Scan-to-login to a verified preparation.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use super::durable_files::{self, now_ms};
use super::error::StoreError;
use super::first_setup_journal::FirstSetupJournal;
use super::policy::{
    ApkIdentity, GAME_SIGNER_CERTIFICATE_SHA256, is_valid_uuid, safe_path, sha256_file,
};
use super::receipts;

const MAX_REQUEST_BYTES: usize = 8_192;
const REQUEST_TTL_MS: u64 = 15 * 60 * 1_000;

/// Verified APK preparation material passed between `ApkPreparation`, `FirstSetupRequestStore`,
/// and `PatchRequestStore`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedPreparation {
    /// Preparation directory UUID.
    pub id: String,
    /// Path to `preparations/<id>`.
    pub directory: PathBuf,
    /// Lowercase SHA-256 hex digest of `receipt.json`.
    pub receipt_sha256: String,
    /// Source APK identity.
    pub source: ApkIdentity,
    /// Normal-signed APK identity.
    pub normal: ApkIdentity,
    /// Debuggable access APK identity.
    pub access: ApkIdentity,
    /// Engine build identifier (64-char hex).
    pub engine_id: String,
}

impl PreparedPreparation {
    /// Returns `true` when the source APK is not signed with the normal release key.
    pub fn requires_signature_conversion(&self) -> bool {
        self.source.certificate_sha256 != GAME_SIGNER_CERTIFICATE_SHA256
    }

    /// Path to `apks/access.apk` inside this preparation directory.
    pub fn access_file(&self) -> PathBuf {
        self.directory.join("apks").join("access.apk")
    }
}

/// One-use consent store under `<files_dir>/setup-requests/`.
#[derive(Debug, Clone)]
pub struct FirstSetupRequestStore {
    files_dir: PathBuf,
}

impl FirstSetupRequestStore {
    /// Creates a store rooted at `files_dir`.
    pub fn new(files_dir: PathBuf) -> Self {
        Self { files_dir }
    }

    fn root(&self) -> PathBuf {
        self.files_dir.join("setup-requests")
    }

    fn file(&self, id: &str) -> Result<PathBuf, StoreError> {
        if !is_valid_uuid(id) {
            return Err(StoreError::Validation("Invalid setup request id".into()));
        }
        Ok(self.root().join(format!("{id}.json")))
    }

    fn receipt(&self, preparation_id: &str) -> PathBuf {
        self.files_dir
            .join("preparations")
            .join(preparation_id)
            .join("receipt.json")
    }

    fn ready<F>(&self, check_no_pending_session: F) -> Result<(), StoreError>
    where
        F: FnOnce(&Path) -> Result<(), StoreError>,
    {
        if !FirstSetupJournal::pending(&self.files_dir)?.is_empty() {
            return Err(StoreError::Conflict(
                "Recover or finish the pending game setup first".into(),
            ));
        }
        check_no_pending_session(&self.files_dir.join("sessions"))
    }

    fn write(&self, id: &str, value: &Map<String, Value>) -> Result<(), StoreError> {
        let root = self.root();
        durable_files::create_directories(&root)?;
        let bytes = serde_json::to_vec(&Value::Object(value.clone()))
            .map_err(|err| StoreError::Integrity(err.to_string()))?;
        durable_files::write_atomic(&self.file(id)?, &bytes)
    }

    fn read_request(&self, id: &str) -> Result<Map<String, Value>, StoreError> {
        let bytes = durable_files::read_committed(&self.file(id)?)?;
        if bytes.len() > MAX_REQUEST_BYTES {
            return Err(StoreError::Validation(
                "Setup request record is oversized".into(),
            ));
        }
        let parsed = receipts::parse(&bytes)?;
        let obj = parsed
            .as_object()
            .ok_or_else(|| StoreError::Validation("Setup request must be an object".into()))?
            .clone();
        let schema = obj.get("schema").and_then(Value::as_u64);
        let saved_id = obj.get("id").and_then(Value::as_str);
        if schema != Some(1) || saved_id != Some(id) {
            return Err(StoreError::Validation(
                "Setup request header validation failed".into(),
            ));
        }
        Ok(obj)
    }

    /// Records a one-use consent for `prepared` and returns the new request UUID.
    pub fn confirm<S, P>(
        &self,
        prepared: &PreparedPreparation,
        data_loss_confirmed: bool,
        scan_login_confirmed: bool,
        parent_run: Option<&str>,
        check_no_pending_session: S,
        validate_parent_run: P,
    ) -> Result<String, StoreError>
    where
        S: FnOnce(&Path) -> Result<(), StoreError>,
        P: FnOnce(&str) -> Result<(), StoreError>,
    {
        self.confirm_preconditions(
            prepared,
            data_loss_confirmed,
            scan_login_confirmed,
            parent_run,
            check_no_pending_session,
            validate_parent_run,
        )?;
        let receipt_path = self.verify_preparation_receipt(prepared)?;
        let id = durable_files::new_uuid_v4()?;
        let receipt_digest = sha256_file(&receipt_path)?;
        let map = Self::build_confirm_value(id.clone(), prepared, receipt_digest, parent_run)?;
        self.write(&id, &map)?;
        Ok(id)
    }

    fn confirm_preconditions<S, P>(
        &self,
        prepared: &PreparedPreparation,
        data_loss_confirmed: bool,
        scan_login_confirmed: bool,
        parent_run: Option<&str>,
        check_no_pending_session: S,
        validate_parent_run: P,
    ) -> Result<(), StoreError>
    where
        S: FnOnce(&Path) -> Result<(), StoreError>,
        P: FnOnce(&str) -> Result<(), StoreError>,
    {
        if !data_loss_confirmed || !scan_login_confirmed {
            return Err(StoreError::Validation(
                "Confirm local data loss and Scan-to-login first".into(),
            ));
        }
        self.ready(check_no_pending_session)?;
        if let Some(run_id) = parent_run {
            validate_parent_run(run_id)?;
        }
        if !prepared.requires_signature_conversion() {
            return Err(StoreError::Validation(
                "This game is already converted; use the update checkpoint".into(),
            ));
        }

        let preparation = &prepared.id;
        if !is_valid_uuid(preparation) {
            return Err(StoreError::Validation("Invalid preparation session".into()));
        }
        let expected_dir = self.files_dir.join("preparations").join(preparation);
        if fs::canonicalize(&prepared.directory)? != fs::canonicalize(&expected_dir)? {
            return Err(StoreError::Validation("Wrong preparation root".into()));
        }
        Ok(())
    }

    fn verify_preparation_receipt(
        &self,
        prepared: &PreparedPreparation,
    ) -> Result<PathBuf, StoreError> {
        let receipt_path = self.receipt(&prepared.id);
        let receipt_bytes = durable_files::read_committed(&receipt_path)?;
        let metadata = receipts::parse(&receipt_bytes)?;
        let meta_obj = metadata.as_object().ok_or_else(|| {
            StoreError::Validation("Preparation receipt must be an object".into())
        })?;
        let receipt_source = ApkIdentity::from_json(
            meta_obj
                .get("source")
                .ok_or_else(|| StoreError::Validation("Receipt missing source".into()))?,
        )?;
        let receipt_normal = ApkIdentity::from_json(
            meta_obj
                .get("normal")
                .ok_or_else(|| StoreError::Validation("Receipt missing normal".into()))?,
        )?;
        let receipt_access = ApkIdentity::from_json(
            meta_obj
                .get("access")
                .ok_or_else(|| StoreError::Validation("Receipt missing access".into()))?,
        )?;
        if receipt_source != prepared.source
            || receipt_normal != prepared.normal
            || receipt_access != prepared.access
        {
            return Err(StoreError::Conflict(
                "Prepared files changed before consent".into(),
            ));
        }
        Ok(receipt_path)
    }

    fn build_confirm_value(
        id: String,
        prepared: &PreparedPreparation,
        receipt_digest: String,
        parent_run: Option<&str>,
    ) -> Result<Map<String, Value>, StoreError> {
        let mut map = Map::new();
        map.insert("schema".into(), 1_u64.into());
        map.insert("id".into(), Value::String(id));
        map.insert("preparation".into(), Value::String(prepared.id.clone()));
        map.insert("receipt_sha256".into(), Value::String(receipt_digest));
        map.insert(
            "source".into(),
            Value::String(prepared.source.sha256.clone()),
        );
        map.insert(
            "normal".into(),
            Value::String(prepared.normal.sha256.clone()),
        );
        map.insert(
            "access".into(),
            Value::String(prepared.access.sha256.clone()),
        );
        map.insert("data_loss_confirmed".into(), Value::Bool(true));
        map.insert("scan_login_confirmed".into(), Value::Bool(true));
        map.insert("confirmed_ms".into(), now_ms()?.into());
        map.insert("consumed".into(), Value::Bool(false));
        if let Some(run_id) = parent_run {
            map.insert("parent_run".into(), Value::String(run_id.to_owned()));
        }
        Ok(map)
    }

    /// Returns the saved Start run ID a consent request belongs to, or `None`.
    pub fn parent(&self, id: &str) -> Result<Option<String>, StoreError> {
        let saved = self.read_request(id)?;
        let Some(run_val) = saved.get("parent_run") else {
            return Ok(None);
        };
        let run_id = run_val
            .as_str()
            .ok_or_else(|| StoreError::Validation("parent_run must be a string".into()))?;
        if !is_valid_uuid(run_id) {
            return Err(StoreError::Validation("Invalid parent_run session".into()));
        }
        Ok(Some(run_id.to_owned()))
    }

    /// Atomically claims a one-use setup consent request if unexpired and matching the receipt.
    pub fn claim<S, L>(
        &self,
        id: &str,
        check_no_pending_session: S,
        load_prepared: L,
    ) -> Result<PreparedPreparation, StoreError>
    where
        S: FnOnce(&Path) -> Result<(), StoreError>,
        L: FnOnce(&str) -> Result<PreparedPreparation, StoreError>,
    {
        self.claim_at(id, now_ms()?, check_no_pending_session, load_prepared)
    }

    /// Deterministic-clock variant of `claim` for testing TTL expiry.
    pub fn claim_at<S, L>(
        &self,
        id: &str,
        current_ms: u64,
        check_no_pending_session: S,
        load_prepared: L,
    ) -> Result<PreparedPreparation, StoreError>
    where
        S: FnOnce(&Path) -> Result<(), StoreError>,
        L: FnOnce(&str) -> Result<PreparedPreparation, StoreError>,
    {
        let root = self.root();
        durable_files::create_directories(&root)?;
        safe_path(&self.files_dir, &root, true)?;
        let _lock = durable_files::acquire_lock(
            &self.files_dir,
            &root.join("claim.lock"),
            "Another setup confirmation is being checked",
        )?;

        let mut saved = self.read_request(id)?;
        Self::validate_claimable_request(&saved, current_ms)?;
        self.ready(check_no_pending_session)?;
        let prepared = self.resolve_claimed_preparation(&saved, load_prepared)?;

        saved.insert("consumed".into(), Value::Bool(true));
        saved.insert("claimed_ms".into(), current_ms.into());
        self.write(id, &saved)?;
        Ok(prepared)
    }

    fn validate_claimable_request(
        saved: &Map<String, Value>,
        current_ms: u64,
    ) -> Result<(), StoreError> {
        let data_loss = saved
            .get("data_loss_confirmed")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let scan_login = saved
            .get("scan_login_confirmed")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !data_loss || !scan_login {
            return Err(StoreError::Validation(
                "Setup consent missing required confirmations".into(),
            ));
        }
        if saved
            .get("consumed")
            .and_then(Value::as_bool)
            .unwrap_or(true)
        {
            return Err(StoreError::Conflict(
                "Setup consent was already used; confirm again".into(),
            ));
        }

        let confirmed_ms = saved
            .get("confirmed_ms")
            .and_then(Value::as_u64)
            .ok_or_else(|| StoreError::Validation("Missing confirmed_ms".into()))?;
        if current_ms < confirmed_ms || current_ms - confirmed_ms > REQUEST_TTL_MS {
            return Err(StoreError::Expired(
                "Setup consent expired; confirm again".into(),
            ));
        }
        Ok(())
    }

    fn resolve_claimed_preparation<L>(
        &self,
        saved: &Map<String, Value>,
        load_prepared: L,
    ) -> Result<PreparedPreparation, StoreError>
    where
        L: FnOnce(&str) -> Result<PreparedPreparation, StoreError>,
    {
        let preparation = saved
            .get("preparation")
            .and_then(Value::as_str)
            .ok_or_else(|| StoreError::Validation("Missing preparation".into()))?
            .to_owned();
        if !is_valid_uuid(&preparation) {
            return Err(StoreError::Validation("Invalid preparation session".into()));
        }

        let expected_digest = saved
            .get("receipt_sha256")
            .and_then(Value::as_str)
            .ok_or_else(|| StoreError::Validation("Missing receipt_sha256".into()))?;
        if sha256_file(&self.receipt(&preparation))? != expected_digest {
            return Err(StoreError::Conflict(
                "Prepared files changed; prepare and confirm again".into(),
            ));
        }

        let prepared = load_prepared(&preparation)?;
        let source_sha = saved.get("source").and_then(Value::as_str);
        let normal_sha = saved.get("normal").and_then(Value::as_str);
        let access_sha = saved.get("access").and_then(Value::as_str);
        if !prepared.requires_signature_conversion()
            || source_sha != Some(prepared.source.sha256.as_str())
            || normal_sha != Some(prepared.normal.sha256.as_str())
            || access_sha != Some(prepared.access.sha256.as_str())
        {
            return Err(StoreError::Conflict(
                "Prepared identities changed before claim".into(),
            ));
        }
        Ok(prepared)
    }

    /// Binds the journal's mutation attempt to the consumed consent; a second attempt needs new consent.
    pub fn begin(&self, id: &str, prepared: &PreparedPreparation) -> Result<(), StoreError> {
        self.begin_at(id, prepared, now_ms()?)
    }

    /// Deterministic-clock variant of `begin` for testing TTL expiry.
    pub fn begin_at(
        &self,
        id: &str,
        prepared: &PreparedPreparation,
        current_ms: u64,
    ) -> Result<(), StoreError> {
        let root = self.root();
        durable_files::create_directories(&root)?;
        safe_path(&self.files_dir, &root, true)?;
        let _lock = durable_files::acquire_lock(
            &self.files_dir,
            &root.join("claim.lock"),
            "Another setup confirmation is being checked",
        )?;

        let mut saved = self.read_request(id)?;
        Self::validate_beginable_request(&saved, current_ms)?;
        self.verify_begin_preparation(&saved, prepared)?;

        saved.insert("started".into(), Value::Bool(true));
        saved.insert("started_ms".into(), current_ms.into());
        self.write(id, &saved)
    }

    fn validate_beginable_request(
        saved: &Map<String, Value>,
        current_ms: u64,
    ) -> Result<(), StoreError> {
        let consumed = saved
            .get("consumed")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let data_loss = saved
            .get("data_loss_confirmed")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let scan_login = saved
            .get("scan_login_confirmed")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !consumed || !data_loss || !scan_login {
            return Err(StoreError::Validation(
                "Setup consent must be consumed and confirmed before begin".into(),
            ));
        }
        if saved
            .get("started")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Err(StoreError::Conflict(
                "Setup consent already started a mutation attempt".into(),
            ));
        }

        let confirmed_ms = saved
            .get("confirmed_ms")
            .and_then(Value::as_u64)
            .ok_or_else(|| StoreError::Validation("Missing confirmed_ms".into()))?;
        if current_ms < confirmed_ms || current_ms - confirmed_ms > REQUEST_TTL_MS {
            return Err(StoreError::Expired(
                "Setup consent expired; confirm again".into(),
            ));
        }
        Ok(())
    }

    fn verify_begin_preparation(
        &self,
        saved: &Map<String, Value>,
        prepared: &PreparedPreparation,
    ) -> Result<(), StoreError> {
        let dir_name = prepared
            .directory
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| StoreError::Validation("Invalid preparation directory".into()))?;
        if saved.get("preparation").and_then(Value::as_str) != Some(dir_name)
            || saved.get("source").and_then(Value::as_str) != Some(prepared.source.sha256.as_str())
            || saved.get("normal").and_then(Value::as_str) != Some(prepared.normal.sha256.as_str())
            || saved.get("access").and_then(Value::as_str) != Some(prepared.access.sha256.as_str())
            || saved.get("receipt_sha256").and_then(Value::as_str)
                != Some(sha256_file(&self.receipt(dir_name))?.as_str())
        {
            return Err(StoreError::Conflict(
                "Prepared files changed before setup".into(),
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

    use serde_json::json;

    use super::*;
    use crate::android_stores::durable_files::delete_tree;
    use crate::android_stores::policy::GAME_PACKAGE;

    const PREP_ID: &str = "00000000-0000-4000-8000-000000000011";
    const RUN_ID: &str = "00000000-0000-4000-8000-000000000022";

    fn temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    fn source_apk() -> ApkIdentity {
        ApkIdentity {
            bytes: 1_000_000,
            sha256: "1".repeat(64),
            package: GAME_PACKAGE.into(),
            version_code: 100,
            version_name: "1.0.0".into(),
            certificate_sha256: "2".repeat(64),
            debuggable: false,
        }
    }

    fn normal_apk() -> ApkIdentity {
        ApkIdentity {
            bytes: 1_000_100,
            sha256: "3".repeat(64),
            package: GAME_PACKAGE.into(),
            version_code: 100,
            version_name: "1.0.0".into(),
            certificate_sha256: GAME_SIGNER_CERTIFICATE_SHA256.into(),
            debuggable: false,
        }
    }

    fn access_apk() -> ApkIdentity {
        ApkIdentity {
            bytes: 1_000_200,
            sha256: "4".repeat(64),
            package: GAME_PACKAGE.into(),
            version_code: 100,
            version_name: "1.0.0".into(),
            certificate_sha256: GAME_SIGNER_CERTIFICATE_SHA256.into(),
            debuggable: true,
        }
    }

    fn stage_prepared(files_dir: &Path) -> PreparedPreparation {
        let prep_dir = files_dir.join("preparations").join(PREP_ID);
        fs::create_dir_all(&prep_dir).expect("mkdir prep");
        let receipt = json!({
            "schema": 1,
            "source": source_apk().to_json(),
            "normal": normal_apk().to_json(),
            "access": access_apk().to_json(),
            "engine_id": "e".repeat(64),
        });
        let receipt_path = prep_dir.join("receipt.json");
        fs::write(
            &receipt_path,
            receipts::canonical_bytes(&receipt).expect("canonical"),
        )
        .expect("write receipt");
        let receipt_sha256 = sha256_file(&receipt_path).expect("sha256");
        PreparedPreparation {
            id: PREP_ID.into(),
            directory: prep_dir,
            receipt_sha256,
            source: source_apk(),
            normal: normal_apk(),
            access: access_apk(),
            engine_id: "e".repeat(64),
        }
    }

    #[test]
    fn confirm_parent_claim_and_begin_lifecycle() {
        let root = temp_dir("setup-req-lifecycle");
        let prepared = stage_prepared(&root);
        let store = FirstSetupRequestStore::new(root.clone());

        let id = store
            .confirm(&prepared, true, true, Some(RUN_ID), |_| Ok(()), |_| Ok(()))
            .expect("confirm");
        assert_eq!(store.parent(&id).expect("parent").as_deref(), Some(RUN_ID));

        let claimed = store
            .claim(&id, |_| Ok(()), |_| Ok(prepared.clone()))
            .expect("claim");
        assert_eq!(claimed, prepared);

        // One-use: second claim fails.
        let err = store
            .claim(&id, |_| Ok(()), |_| Ok(prepared.clone()))
            .expect_err("second claim must fail");
        assert!(matches!(err, StoreError::Conflict(_)));

        // begin succeeds once, fails on second call.
        store.begin(&id, &prepared).expect("begin");
        let err2 = store
            .begin(&id, &prepared)
            .expect_err("second begin must fail");
        assert!(matches!(err2, StoreError::Conflict(_)));

        let _ = delete_tree(&root);
    }

    #[test]
    fn claim_and_begin_reject_expired_consent() {
        let root = temp_dir("setup-req-expired");
        let prepared = stage_prepared(&root);
        let store = FirstSetupRequestStore::new(root.clone());

        let id = store
            .confirm(&prepared, true, true, None, |_| Ok(()), |_| Ok(()))
            .expect("confirm");
        assert_eq!(store.parent(&id).expect("parent"), None);

        let saved = store.read_request(&id).expect("read");
        let confirmed_ms = saved["confirmed_ms"].as_u64().expect("confirmed_ms");

        let err = store
            .claim_at(
                &id,
                confirmed_ms + REQUEST_TTL_MS + 1,
                |_| Ok(()),
                |_| Ok(prepared.clone()),
            )
            .expect_err("expired claim must fail");
        assert!(matches!(err, StoreError::Expired(_)));

        // Claim within TTL, then try begin after TTL.
        store
            .claim_at(
                &id,
                confirmed_ms + 1_000,
                |_| Ok(()),
                |_| Ok(prepared.clone()),
            )
            .expect("claim within ttl");
        let err_begin = store
            .begin_at(&id, &prepared, confirmed_ms + REQUEST_TTL_MS + 1)
            .expect_err("expired begin must fail");
        assert!(matches!(err_begin, StoreError::Expired(_)));

        let _ = delete_tree(&root);
    }
}
