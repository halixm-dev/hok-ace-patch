//! Start-bound prepared input verification for shell and root patch runs.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use super::durable_files;
use super::error::StoreError;
use super::first_setup_request_store::PreparedPreparation;
use super::policy::{ApkIdentity, is_valid_uuid, safe_path, safe_shared_path, sha256_file};
use super::preferences::ShellProvider;
use super::receipts;

const MAX_RECEIPT_BYTES: usize = 65_536;

/// Verified root-mode preparation (only a copy of the installed game APK).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootPrepared {
    /// Path to `preparations/<id>`.
    pub directory: PathBuf,
    /// Identity of the installed game APK (`original.apk`).
    pub installed: ApkIdentity,
}

impl RootPrepared {
    /// Path to `original.apk` inside this preparation directory.
    pub fn apk(&self) -> PathBuf {
        self.directory.join("original.apk")
    }
}

/// Parsed and validated `preparations/<id>/receipt.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparationReceipt {
    /// Schema version (always `1`).
    pub schema: u64,
    /// Whether this is a root preparation.
    pub root: bool,
    /// Source APK identity.
    pub source: ApkIdentity,
    /// Installed source APK identity when different from `source` (shell re-patch).
    pub installed_source: Option<ApkIdentity>,
    /// Normal-signed APK identity (shell only).
    pub normal: Option<ApkIdentity>,
    /// Debuggable access APK identity (shell only).
    pub access: Option<ApkIdentity>,
    /// Engine build identifier (shell only).
    pub engine_id: Option<String>,
    /// Optional label warning metadata (shell only).
    pub label_warning: Option<Value>,
}

/// Binding object stored on `Run.preparation`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedBinding {
    /// Preparation UUID.
    pub id: String,
    /// Lowercase SHA-256 hex digest of `receipt.json`.
    pub receipt_sha256: String,
    /// Whether this binding is for a root preparation.
    pub root: bool,
    /// Bound source (or installed) APK identity.
    pub source: ApkIdentity,
    /// Bound normal APK identity (shell only).
    pub normal: Option<ApkIdentity>,
    /// Bound access APK identity (shell only).
    pub access: Option<ApkIdentity>,
}

impl PreparedBinding {
    /// Serializes this binding to its JSON representation.
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("id".into(), Value::String(self.id.clone()));
        map.insert(
            "receipt_sha256".into(),
            Value::String(self.receipt_sha256.clone()),
        );
        map.insert("root".into(), Value::Bool(self.root));
        map.insert("source".into(), self.source.to_json());
        if let Some(normal) = &self.normal {
            map.insert("normal".into(), normal.to_json());
        }
        if let Some(access) = &self.access {
            map.insert("access".into(), access.to_json());
        }
        Value::Object(map)
    }

    /// Parses a `PreparedBinding` from its JSON representation.
    pub fn from_json(value: &Value) -> Result<Self, StoreError> {
        let obj = value
            .as_object()
            .ok_or_else(|| StoreError::Validation("PreparedBinding must be an object".into()))?;
        let id = obj
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| StoreError::Validation("PreparedBinding missing id".into()))?
            .to_owned();
        if !is_valid_uuid(&id) {
            return Err(StoreError::Validation("Invalid preparation id".into()));
        }
        let receipt_sha256 = obj
            .get("receipt_sha256")
            .and_then(Value::as_str)
            .ok_or_else(|| StoreError::Validation("PreparedBinding missing receipt_sha256".into()))?
            .to_owned();
        let root = obj
            .get("root")
            .and_then(Value::as_bool)
            .ok_or_else(|| StoreError::Validation("PreparedBinding missing root".into()))?;
        let source = ApkIdentity::from_json(
            obj.get("source")
                .ok_or_else(|| StoreError::Validation("PreparedBinding missing source".into()))?,
        )?;
        let normal = obj.get("normal").map(ApkIdentity::from_json).transpose()?;
        let access = obj.get("access").map(ApkIdentity::from_json).transpose()?;
        Ok(Self {
            id,
            receipt_sha256,
            root,
            source,
            normal,
            access,
        })
    }
}

fn validate_canonical_identity(obj: &Map<String, Value>, key: &str) -> Result<(), StoreError> {
    let Some(raw) = obj.get(key) else {
        return Ok(());
    };
    let parsed = ApkIdentity::from_json(raw)?;
    if receipts::canonical(&parsed.to_json())? != receipts::canonical(raw)? {
        return Err(StoreError::Validation("Malformed APK identity".into()));
    }
    Ok(())
}

/// Validates and binds APK preparations to Start runs.
#[derive(Debug, Clone)]
pub struct PatchRequestStore {
    base: PathBuf,
}

impl PatchRequestStore {
    /// Creates a store rooted at the canonicalized `files_dir`.
    pub fn new(files_dir: PathBuf) -> Result<Self, StoreError> {
        let base = fs::canonicalize(&files_dir)?;
        Ok(Self { base })
    }

    fn receipt_path(&self, id: &str) -> Result<PathBuf, StoreError> {
        if !is_valid_uuid(id) {
            return Err(StoreError::Validation("Invalid preparation session".into()));
        }
        let folder = self.base.join("preparations").join(id);
        safe_path(&self.base, &folder, true)?;
        let receipt = folder.join("receipt.json");
        let bak = folder.join("receipt.json.bak");
        for candidate in [&receipt, &bak] {
            if candidate.exists() || fs::symlink_metadata(candidate).is_ok() {
                safe_path(&self.base, candidate, false)?;
                let len = fs::metadata(candidate)?.len();
                if !(1..=MAX_RECEIPT_BYTES as u64).contains(&len) {
                    return Err(StoreError::Validation(
                        "Preparation receipt oversized".into(),
                    ));
                }
            }
        }
        Ok(receipt)
    }

    fn read_receipt_object(&self, id: &str) -> Result<(u64, bool, Map<String, Value>), StoreError> {
        let path = self.receipt_path(id)?;
        let bytes = durable_files::read_committed(&path)?;
        if !(1..=MAX_RECEIPT_BYTES).contains(&bytes.len()) {
            return Err(StoreError::Validation(
                "Preparation receipt missing or oversized".into(),
            ));
        }
        let metadata = receipts::parse(&bytes)?;
        let obj = metadata
            .as_object()
            .ok_or_else(|| StoreError::Validation("Receipt must be a JSON object".into()))?;
        let schema = obj
            .get("schema")
            .and_then(Value::as_u64)
            .ok_or_else(|| StoreError::Validation("Receipt missing integer schema".into()))?;
        if schema != 1 {
            return Err(StoreError::Validation("Unsupported receipt schema".into()));
        }
        let root = match obj.get("root") {
            Some(Value::Bool(b)) => *b,
            Some(_) => {
                return Err(StoreError::Validation(
                    "Receipt root field must be boolean".into(),
                ));
            }
            None => false,
        };
        Ok((schema, root, obj.clone()))
    }

    fn validate_receipt_fields(root: bool, keys: &HashSet<&str>) -> Result<(), StoreError> {
        if root {
            let expected: HashSet<&str> = ["schema", "root", "source"].into_iter().collect();
            if *keys != expected {
                return Err(StoreError::Validation("Unknown preparation fields".into()));
            }
        } else {
            let required = ["schema", "source", "normal", "access", "engine_id"];
            let allowed: HashSet<&str> = [
                "schema",
                "source",
                "normal",
                "access",
                "engine_id",
                "label_warning",
                "installed_source",
            ]
            .into_iter()
            .collect();
            if !required.iter().all(|k| keys.contains(k)) || !keys.is_subset(&allowed) {
                return Err(StoreError::Validation("Unknown preparation fields".into()));
            }
        }
        Ok(())
    }

    fn receipt_from_object(
        schema: u64,
        root: bool,
        obj: &Map<String, Value>,
    ) -> Result<PreparationReceipt, StoreError> {
        for key in ["source", "installed_source", "normal", "access"] {
            validate_canonical_identity(obj, key)?;
        }

        let source = ApkIdentity::from_json(&obj["source"])?;
        let installed_source = obj
            .get("installed_source")
            .map(ApkIdentity::from_json)
            .transpose()?;
        let normal = obj.get("normal").map(ApkIdentity::from_json).transpose()?;
        let access = obj.get("access").map(ApkIdentity::from_json).transpose()?;
        let engine_id = obj
            .get("engine_id")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let label_warning = obj.get("label_warning").cloned();

        Ok(PreparationReceipt {
            schema,
            root,
            source,
            installed_source,
            normal,
            access,
            engine_id,
            label_warning,
        })
    }

    /// Loads and parses `preparations/<id>/receipt.json`, enforcing schema and identity invariants.
    pub fn load_receipt(&self, id: &str) -> Result<PreparationReceipt, StoreError> {
        let (schema, root, obj) = self.read_receipt_object(id)?;
        let keys: HashSet<&str> = obj.keys().map(String::as_str).collect();
        Self::validate_receipt_fields(root, &keys)?;
        Self::receipt_from_object(schema, root, &obj)
    }

    fn binding(
        &self,
        directory: &Path,
        source: &ApkIdentity,
        normal: Option<&ApkIdentity>,
        access: Option<&ApkIdentity>,
    ) -> Result<PreparedBinding, StoreError> {
        let id = directory
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| StoreError::Validation("Invalid preparation directory".into()))?;
        if !is_valid_uuid(id) {
            return Err(StoreError::Validation("Invalid preparation session".into()));
        }
        let expected_dir = self.base.join("preparations").join(id);
        if fs::canonicalize(directory)? != expected_dir {
            return Err(StoreError::Validation("Wrong preparation root".into()));
        }

        let path = self.receipt_path(id)?;
        let bytes = durable_files::read_committed(&path)?;
        let receipt = self.load_receipt(id)?;
        let expect_root = normal.is_none();
        if receipt.root != expect_root {
            return Err(StoreError::Validation("Wrong preparation kind".into()));
        }

        let selected = if expect_root {
            &receipt.source
        } else {
            receipt.installed_source.as_ref().unwrap_or(&receipt.source)
        };
        if selected != source {
            return Err(StoreError::Conflict(
                "Prepared source identity changed".into(),
            ));
        }
        if !expect_root && (receipt.normal.as_ref() != normal || receipt.access.as_ref() != access)
        {
            return Err(StoreError::Conflict(
                "Prepared APK identities changed".into(),
            ));
        }

        Ok(PreparedBinding {
            id: id.to_owned(),
            receipt_sha256: receipts::digest(&bytes),
            root: expect_root,
            source: source.clone(),
            normal: normal.cloned(),
            access: access.cloned(),
        })
    }

    /// Validates and builds a shell-mode `PreparedBinding` for `RunStore::bind`.
    pub fn authorize_binding<F>(
        &self,
        provider: ShellProvider,
        prepared: &PreparedPreparation,
        load_prepared: F,
    ) -> Result<PreparedBinding, StoreError>
    where
        F: FnOnce(&str) -> Result<PreparedPreparation, StoreError>,
    {
        if provider == ShellProvider::Root {
            return Err(StoreError::Validation(
                "Shell preparation cannot authorize a Root run".into(),
            ));
        }
        if prepared.requires_signature_conversion() {
            return Err(StoreError::Validation(
                "Initial game setup needs separate data-loss consent".into(),
            ));
        }
        let saved = self.binding(
            &prepared.directory,
            &prepared.source,
            Some(&prepared.normal),
            Some(&prepared.access),
        )?;
        if load_prepared(&prepared.id)? != *prepared {
            return Err(StoreError::Conflict("Prepared files changed".into()));
        }
        Ok(saved)
    }

    /// Validates and builds a root-mode `PreparedBinding` for `RunStore::bind`.
    pub fn authorize_root_binding<F>(
        &self,
        provider: ShellProvider,
        prepared: &RootPrepared,
        load_root: F,
    ) -> Result<PreparedBinding, StoreError>
    where
        F: FnOnce(&str) -> Result<RootPrepared, StoreError>,
    {
        if provider != ShellProvider::Root {
            return Err(StoreError::Validation(
                "Root preparation requires Root provider".into(),
            ));
        }
        let saved = self.binding(&prepared.directory, &prepared.installed, None, None)?;
        let id = prepared
            .directory
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| StoreError::Validation("Invalid preparation directory".into()))?;
        if load_root(id)? != *prepared {
            return Err(StoreError::Conflict("Prepared files changed".into()));
        }
        Ok(saved)
    }

    /// Returns `true` when `provider` is `ShellProvider::Root`.
    pub const fn is_root(provider: ShellProvider) -> bool {
        matches!(provider, ShellProvider::Root)
    }

    /// Re-verifies the bound preparation receipt and artifacts before claiming a run.
    pub fn claim_run<L, LR, C, T>(
        &self,
        provider: ShellProvider,
        saved: &PreparedBinding,
        load_prepared: L,
        load_root: LR,
        claim_fn: C,
    ) -> Result<T, StoreError>
    where
        L: FnOnce(&str) -> Result<PreparedPreparation, StoreError>,
        LR: FnOnce(&str) -> Result<RootPrepared, StoreError>,
        C: FnOnce() -> Result<T, StoreError>,
    {
        let path = self.receipt_path(&saved.id)?;
        if sha256_file(&path)? != saved.receipt_sha256 {
            return Err(StoreError::Conflict("Prepared receipt changed".into()));
        }
        if provider == ShellProvider::Root {
            let _ = self.load_root(provider, saved, load_root)?;
        } else {
            let _ = self.load(provider, saved, load_prepared)?;
        }
        claim_fn()
    }

    /// Re-verifies and loads a shell-mode preparation bound to a run.
    pub fn load<F>(
        &self,
        provider: ShellProvider,
        saved: &PreparedBinding,
        load_prepared: F,
    ) -> Result<PreparedPreparation, StoreError>
    where
        F: FnOnce(&str) -> Result<PreparedPreparation, StoreError>,
    {
        if provider == ShellProvider::Root {
            return Err(StoreError::Validation(
                "Cannot load shell preparation for Root provider".into(),
            ));
        }
        if sha256_file(&self.receipt_path(&saved.id)?)? != saved.receipt_sha256 {
            return Err(StoreError::Conflict("Prepared receipt changed".into()));
        }
        safe_shared_path(
            &self.base,
            &self
                .base
                .join("preparations")
                .join(&saved.id)
                .join("apks")
                .join("access.apk"),
        )?;
        let normal = saved
            .normal
            .as_ref()
            .ok_or_else(|| StoreError::Validation("Shell binding missing normal".into()))?;
        let recovery_dir = self.base.join("recovery").join(&normal.sha256);
        safe_path(&self.base, &recovery_dir.join("normal.apk"), false)?;
        safe_path(&self.base, &recovery_dir.join("identity.json"), false)?;

        let prepared = load_prepared(&saved.id)?;
        let rebound = self.binding(
            &prepared.directory,
            &prepared.source,
            Some(&prepared.normal),
            Some(&prepared.access),
        )?;
        if prepared.requires_signature_conversion()
            || receipts::canonical(&rebound.to_json())? != receipts::canonical(&saved.to_json())?
        {
            return Err(StoreError::Conflict("Prepared identities changed".into()));
        }
        Ok(prepared)
    }

    /// Re-verifies and loads a root-mode preparation bound to a run.
    pub fn load_root<F>(
        &self,
        provider: ShellProvider,
        saved: &PreparedBinding,
        load_root: F,
    ) -> Result<RootPrepared, StoreError>
    where
        F: FnOnce(&str) -> Result<RootPrepared, StoreError>,
    {
        if provider != ShellProvider::Root {
            return Err(StoreError::Validation(
                "Cannot load root preparation for shell provider".into(),
            ));
        }
        if sha256_file(&self.receipt_path(&saved.id)?)? != saved.receipt_sha256 {
            return Err(StoreError::Conflict("Prepared receipt changed".into()));
        }
        safe_shared_path(
            &self.base,
            &self
                .base
                .join("preparations")
                .join(&saved.id)
                .join("original.apk"),
        )?;
        let prepared = load_root(&saved.id)?;
        let rebound = self.binding(&prepared.directory, &prepared.installed, None, None)?;
        if receipts::canonical(&rebound.to_json())? != receipts::canonical(&saved.to_json())? {
            return Err(StoreError::Conflict("Prepared identities changed".into()));
        }
        Ok(prepared)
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
    use crate::android_stores::policy::{GAME_PACKAGE, GAME_SIGNER_CERTIFICATE_SHA256};

    const PREP_ID: &str = "00000000-0000-4000-8000-000000000044";

    fn temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("mkdir");
        dir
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

    #[test]
    fn shell_and_root_receipt_authorization_and_load() {
        let root = temp_dir("patch-req-store");
        let prep_dir = root.join("preparations").join(PREP_ID);
        fs::create_dir_all(prep_dir.join("apks")).expect("mkdir apks");
        fs::write(prep_dir.join("apks").join("access.apk"), b"apk").expect("write access");

        let normal = normal_apk();
        let access = access_apk();
        let rec_dir = root.join("recovery").join(&normal.sha256);
        fs::create_dir_all(&rec_dir).expect("mkdir recovery");
        fs::write(rec_dir.join("normal.apk"), b"normal").expect("write normal");
        fs::write(
            rec_dir.join("identity.json"),
            receipts::canonical_bytes(&normal.to_json()).expect("canon"),
        )
        .expect("write identity");

        let receipt = json!({
            "schema": 1,
            "source": normal.to_json(),
            "normal": normal.to_json(),
            "access": access.to_json(),
            "engine_id": "e".repeat(64),
        });
        let receipt_path = prep_dir.join("receipt.json");
        fs::write(
            &receipt_path,
            receipts::canonical_bytes(&receipt).expect("canon"),
        )
        .expect("write receipt");

        let store = PatchRequestStore::new(root.clone()).expect("new store");
        let prepared = PreparedPreparation {
            id: PREP_ID.into(),
            directory: prep_dir.clone(),
            receipt_sha256: sha256_file(&receipt_path).expect("sha"),
            source: normal.clone(),
            normal: normal.clone(),
            access: access.clone(),
            engine_id: "e".repeat(64),
        };

        let binding = store
            .authorize_binding(ShellProvider::Wireless, &prepared, |_| Ok(prepared.clone()))
            .expect("authorize");
        assert!(!binding.root);
        let loaded = store
            .load(ShellProvider::Wireless, &binding, |_| Ok(prepared.clone()))
            .expect("load");
        assert_eq!(loaded, prepared);

        // Tamper receipt -> load fails.
        let mut tampered = receipt.clone();
        tampered["engine_id"] = Value::String("f".repeat(64));
        fs::write(
            &receipt_path,
            receipts::canonical_bytes(&tampered).expect("canon"),
        )
        .expect("tamper");
        assert!(
            store
                .load(ShellProvider::Wireless, &binding, |_| Ok(prepared.clone()))
                .is_err()
        );

        let _ = delete_tree(&root);
    }

    #[test]
    fn root_receipt_rejects_unknown_fields_and_authorizes_root() {
        let root = temp_dir("patch-req-root");
        let prep_dir = root.join("preparations").join(PREP_ID);
        fs::create_dir_all(&prep_dir).expect("mkdir prep");
        fs::write(prep_dir.join("original.apk"), b"orig").expect("write orig");

        let installed = normal_apk();
        let receipt = json!({
            "schema": 1,
            "root": true,
            "source": installed.to_json(),
        });
        let receipt_path = prep_dir.join("receipt.json");
        fs::write(
            &receipt_path,
            receipts::canonical_bytes(&receipt).expect("canon"),
        )
        .expect("write receipt");

        let store = PatchRequestStore::new(root.clone()).expect("new store");
        let prepared = RootPrepared {
            directory: prep_dir.clone(),
            installed: installed.clone(),
        };
        let binding = store
            .authorize_root_binding(ShellProvider::Root, &prepared, |_| Ok(prepared.clone()))
            .expect("authorize root");
        assert!(binding.root);
        let loaded = store
            .load_root(ShellProvider::Root, &binding, |_| Ok(prepared.clone()))
            .expect("load root");
        assert_eq!(loaded, prepared);

        // Adding an extra field to a root receipt must be rejected.
        let bad_receipt = json!({
            "schema": 1,
            "root": true,
            "source": installed.to_json(),
            "extra": 1,
        });
        fs::write(
            &receipt_path,
            receipts::canonical_bytes(&bad_receipt).expect("canon"),
        )
        .expect("write bad");
        assert!(store.load_receipt(PREP_ID).is_err());

        let _ = delete_tree(&root);
    }
}
