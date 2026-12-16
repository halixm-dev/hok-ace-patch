//! Game file path policy, APK identity, cryptographic digests, and path containment checks.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use super::error::StoreError;

/// Package name of Honor of Kings: ACE.
pub const GAME_PACKAGE: &str = "com.tencent.tmgp.osgame";

/// Expected lowercase SHA-256 hex digest of the release game APK signing certificate.
pub const GAME_SIGNER_CERTIFICATE_SHA256: &str =
    "a4b22b2385dab6c96768231611a23a9d742779f5a3ddf5c2fc34751b0c7fbc0a";

/// Supported patch languages.
pub const PATCH_LANGUAGES: [&str; 2] = ["en", "id"];

/// Maximum allowed game APK size in bytes (3 GiB).
pub const MAX_APK_BYTES: u64 = 3_221_225_472_u64;

/// Returns `true` if `value` is a canonical lowercase UUID string (`8-4-4-4-12`).
pub fn is_valid_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (idx, &b) in bytes.iter().enumerate() {
        if matches!(idx, 8 | 13 | 18 | 23) {
            if b != b'-' {
                return false;
            }
        } else if !matches!(b, b'0'..=b'9' | b'a'..=b'f') {
            return false;
        }
    }
    true
}

/// Returns `true` if `value` is a 64-character lowercase hexadecimal SHA-256 digest.
pub fn is_valid_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Validates a relative path under the game's `QtsVFSCache` directory.
///
/// Mirrors `GameFilePolicy.validate` in the Android app.
pub fn validate_game_relative_path(relative: &str, writable: bool) -> Result<(), StoreError> {
    if relative.chars().count() > 512 || relative.starts_with('/') {
        return Err(StoreError::Validation("Invalid game data path".into()));
    }
    let parts: Vec<&str> = relative.split('/').collect();
    if parts
        .iter()
        .any(|p| p.is_empty() || *p == "." || *p == "..")
    {
        return Err(StoreError::Validation("Invalid game data path".into()));
    }
    if !writable && relative == "packages/builtin/Globalindex/GlobalIndexPrime.data" {
        return Ok(());
    }
    if parts[0] == "Watchdog" {
        let valid_watchdog = (2..=5).contains(&parts.len())
            && parts[1..].iter().all(|part| {
                (1..=128).contains(&part.len())
                    && part.bytes().all(|b| {
                        matches!(b, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-')
                    })
            });
        if !valid_watchdog {
            return Err(StoreError::Validation(
                "Unsupported Watchdog filename".into(),
            ));
        }
        return Ok(());
    }
    if parts.len() != 3 || parts[0] != "packages" {
        return Err(StoreError::Validation("Unsupported game data path".into()));
    }
    let id = parts[1];
    let id_valid = (1..=10).contains(&id.len())
        && id.bytes().all(|b| b.is_ascii_digit())
        && id.parse::<u64>().is_ok_and(|n| n <= 0xFFFF_FFFF);
    if !id_valid {
        return Err(StoreError::Validation("Invalid package ID".into()));
    }
    let file_name = parts[2];
    let info_name = format!("{id}.info");
    let is_db = file_name
        .strip_prefix(id)
        .and_then(|rest| rest.strip_suffix(".db"))
        .is_some_and(|mid| {
            mid.is_empty()
                || mid.strip_prefix('_').is_some_and(|digits| {
                    (1..=3).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
                })
        });
    if !is_db && file_name != info_name {
        return Err(StoreError::Validation(
            "Unsupported package filename".into(),
        ));
    }
    Ok(())
}

/// Verified identity metadata for a game APK.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApkIdentity {
    /// File size in bytes.
    pub bytes: u64,
    /// Lowercase SHA-256 hex digest of the APK file.
    pub sha256: String,
    /// Android package name.
    pub package: String,
    /// Android `longVersionCode`.
    pub version_code: u64,
    /// Android `versionName`.
    pub version_name: String,
    /// Lowercase SHA-256 hex digest of the signing certificate.
    pub certificate_sha256: String,
    /// Whether `android:debuggable` is true in the manifest.
    pub debuggable: bool,
}

impl ApkIdentity {
    /// Parses an `ApkIdentity` from its JSON object representation.
    pub fn from_json(value: &Value) -> Result<Self, StoreError> {
        let obj = value
            .as_object()
            .ok_or_else(|| StoreError::Validation("ApkIdentity must be a JSON object".into()))?;
        let bytes = obj
            .get("bytes")
            .and_then(Value::as_u64)
            .ok_or_else(|| StoreError::Validation("ApkIdentity missing integer bytes".into()))?;
        let sha256 = obj
            .get("sha256")
            .and_then(Value::as_str)
            .ok_or_else(|| StoreError::Validation("ApkIdentity missing sha256".into()))?
            .to_owned();
        let package = obj
            .get("package")
            .and_then(Value::as_str)
            .ok_or_else(|| StoreError::Validation("ApkIdentity missing package".into()))?
            .to_owned();
        let version_code = obj
            .get("version_code")
            .and_then(Value::as_u64)
            .ok_or_else(|| {
                StoreError::Validation("ApkIdentity missing integer version_code".into())
            })?;
        let version_name = obj
            .get("version_name")
            .and_then(Value::as_str)
            .ok_or_else(|| StoreError::Validation("ApkIdentity missing version_name".into()))?
            .to_owned();
        let certificate_sha256 = obj
            .get("certificate_sha256")
            .and_then(Value::as_str)
            .ok_or_else(|| StoreError::Validation("ApkIdentity missing certificate_sha256".into()))?
            .to_owned();
        let debuggable = obj
            .get("debuggable")
            .and_then(Value::as_bool)
            .ok_or_else(|| StoreError::Validation("ApkIdentity missing debuggable".into()))?;
        Ok(Self {
            bytes,
            sha256,
            package,
            version_code,
            version_name,
            certificate_sha256,
            debuggable,
        })
    }

    /// Serializes this `ApkIdentity` to a JSON object with the exact 7 schema fields.
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("bytes".into(), self.bytes.into());
        map.insert("sha256".into(), Value::String(self.sha256.clone()));
        map.insert("package".into(), Value::String(self.package.clone()));
        map.insert("version_code".into(), self.version_code.into());
        map.insert(
            "version_name".into(),
            Value::String(self.version_name.clone()),
        );
        map.insert(
            "certificate_sha256".into(),
            Value::String(self.certificate_sha256.clone()),
        );
        map.insert("debuggable".into(), Value::Bool(self.debuggable));
        Value::Object(map)
    }

    /// Enforces that this APK is a non-debuggable, release-signed Honor of Kings: ACE APK.
    pub fn require_recovery(&self) -> Result<(), StoreError> {
        if self.debuggable
            || self.certificate_sha256 != GAME_SIGNER_CERTIFICATE_SHA256
            || self.package != GAME_PACKAGE
        {
            return Err(StoreError::Validation(
                "Recovery requires a verified normal game APK".into(),
            ));
        }
        Ok(())
    }
}

fn is_symlink_or_reparse(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    let reparse = {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let reparse = false;
    meta.file_type().is_symlink() || reparse
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(seg) => out.push(seg),
        }
    }
    out
}

fn to_abs(path: &Path) -> Result<PathBuf, StoreError> {
    if path.is_absolute() {
        Ok(lexical_normalize(path))
    } else {
        Ok(lexical_normalize(&std::env::current_dir()?.join(path)))
    }
}

/// Verifies `path` is inside `base`, contains no symlinks or reparse points along the path
/// from `base` to `path`, and has the expected file/directory kind.
pub fn safe_path(base: &Path, path: &Path, directory: bool) -> Result<PathBuf, StoreError> {
    let base_abs = to_abs(base)?;
    let target_abs = if path.is_absolute() {
        lexical_normalize(path)
    } else {
        lexical_normalize(&base_abs.join(path))
    };

    let base_meta = fs::symlink_metadata(&base_abs)?;
    if is_symlink_or_reparse(&base_meta) || !base_meta.is_dir() {
        return Err(StoreError::Validation(format!(
            "Unsafe base directory: {}",
            base_abs.display()
        )));
    }

    let rel = target_abs.strip_prefix(&base_abs).map_err(|_| {
        StoreError::Validation(format!("Artifact path escaped: {}", target_abs.display()))
    })?;

    let mut cursor = base_abs.clone();
    for comp in rel.components() {
        cursor.push(comp.as_os_str());
        let meta = fs::symlink_metadata(&cursor)?;
        if is_symlink_or_reparse(&meta) {
            return Err(StoreError::Validation(format!(
                "Linked artifact: {}",
                cursor.display()
            )));
        }
    }

    let canonical_base = fs::canonicalize(&base_abs)?;
    let canonical_target = fs::canonicalize(&target_abs)?;
    if !canonical_target.starts_with(&canonical_base) {
        return Err(StoreError::Validation(format!(
            "Artifact path escaped: {}",
            target_abs.display()
        )));
    }

    let final_meta = fs::symlink_metadata(&target_abs)?;
    let kind_ok = if directory {
        final_meta.is_dir()
    } else {
        final_meta.is_file()
    };
    if !kind_ok {
        return Err(StoreError::Validation(format!(
            "Unexpected artifact kind: {}",
            target_abs.display()
        )));
    }
    Ok(canonical_target)
}

/// Verifies `path` is a safe file inside `base`, allowing a symlink at the leaf only if its
/// parent is a `safe_path`, its canonical target is a `safe_path` regular file inside `base`,
/// and the target is read-only / non-writable.
pub fn safe_shared_path(base: &Path, path: &Path) -> Result<PathBuf, StoreError> {
    let base_abs = to_abs(base)?;
    let target_abs = if path.is_absolute() {
        lexical_normalize(path)
    } else {
        lexical_normalize(&base_abs.join(path))
    };

    let parent = target_abs.parent().ok_or_else(|| {
        StoreError::Validation(format!("Missing parent for {}", target_abs.display()))
    })?;
    if target_abs != base_abs {
        safe_path(&base_abs, parent, true)?;
    }

    let leaf_meta = fs::symlink_metadata(&target_abs)?;
    if !is_symlink_or_reparse(&leaf_meta) {
        return safe_path(&base_abs, &target_abs, false);
    }

    let canonical_base = fs::canonicalize(&base_abs)?;
    let canonical_target = fs::canonicalize(&target_abs)?;
    if !canonical_target.starts_with(&canonical_base) {
        return Err(StoreError::Validation(format!(
            "Shared symlink target escaped base: {}",
            target_abs.display()
        )));
    }
    let verified = safe_path(&canonical_base, &canonical_target, false)?;

    let target_meta = fs::metadata(&verified)?;
    #[cfg(unix)]
    let is_read_only = {
        use std::os::unix::fs::PermissionsExt;
        target_meta.permissions().mode() & 0o222 == 0
    };
    #[cfg(not(unix))]
    let is_read_only = target_meta.permissions().readonly();

    if !is_read_only {
        return Err(StoreError::Validation(format!(
            "Shared symlink target must be read-only: {}",
            verified.display()
        )));
    }
    Ok(verified)
}

/// Returns the lowercase hexadecimal SHA-256 digest of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Streams `path` in 1 MiB chunks and returns its lowercase hexadecimal SHA-256 digest.
pub fn sha256_file(path: &Path) -> Result<String, StoreError> {
    let mut file = File::open(path)?;
    let mut digest = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    Ok(digest
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}
