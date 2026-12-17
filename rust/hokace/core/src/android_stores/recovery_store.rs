//! Retain independently verified normal APKs, separate from source/access APKs and build outputs.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use super::durable_files;
use super::error::StoreError;
use super::policy::{ApkIdentity, is_valid_sha256};
use super::receipts;

pub(crate) fn set_read_only(path: &Path) -> Result<(), StoreError> {
    let mut perms = fs::metadata(path)?.permissions();
    perms.set_readonly(true);
    fs::set_permissions(path, perms)?;
    Ok(())
}

/// Durable store for verified normal-signed recovery APKs under `<files_dir>/recovery/<sha256>/`.
#[derive(Debug, Clone)]
pub struct RecoveryStore {
    root: PathBuf,
}

impl RecoveryStore {
    /// Creates a store rooted at `<files_dir>/recovery`.
    pub fn new(files_dir: &Path) -> Self {
        Self {
            root: files_dir.join("recovery"),
        }
    }

    /// Returns `<files_dir>/recovery/<id>/normal.apk` after validating `id` is a 64-char hex SHA-256.
    pub fn normal_path(&self, id: &str) -> Result<PathBuf, StoreError> {
        if !is_valid_sha256(id) {
            return Err(StoreError::Validation("Invalid recovery identity".into()));
        }
        Ok(self.root.join(id).join("normal.apk"))
    }

    /// Reads and validates `identity.json` for `id`, enforcing recovery eligibility and matching `sha256`.
    pub fn expected(&self, id: &str) -> Result<ApkIdentity, StoreError> {
        let normal = self.normal_path(id)?;
        let folder = normal
            .parent()
            .ok_or_else(|| StoreError::Validation("Invalid recovery path".into()))?;
        let bytes = durable_files::read_committed(&folder.join("identity.json"))?;
        let parsed = receipts::parse(&bytes)?;
        let expected = ApkIdentity::from_json(&parsed)?;
        expected.require_recovery()?;
        if expected.sha256 != id {
            return Err(StoreError::Integrity(
                "Recovery metadata identity differs".into(),
            ));
        }
        Ok(expected)
    }

    /// Re-verifies `normal.apk` against `identity.json` using `verify_apk`.
    pub fn verify<F>(&self, id: &str, verify_apk: F) -> Result<ApkIdentity, StoreError>
    where
        F: Fn(&Path) -> Result<ApkIdentity, StoreError>,
    {
        let expected = self.expected(id)?;
        let actual = verify_apk(&self.normal_path(id)?)?;
        actual.require_recovery()?;
        if actual != expected {
            return Err(StoreError::Integrity(
                "Recovery APK changed; do not install it".into(),
            ));
        }
        Ok(actual)
    }

    /// Copies `candidate` into `<files_dir>/recovery/<sha256>/normal.apk`, sets it read-only,
    /// writes `identity.json`, and verifies the retained material.
    pub fn adopt<F>(&self, candidate: &Path, verify_apk: F) -> Result<ApkIdentity, StoreError>
    where
        F: Fn(&Path) -> Result<ApkIdentity, StoreError>,
    {
        let identity = verify_apk(candidate)?;
        identity.require_recovery()?;
        let target = self.normal_path(&identity.sha256)?;
        let parent = target
            .parent()
            .ok_or_else(|| StoreError::Validation("Invalid recovery target".into()))?;
        durable_files::create_directories(parent)?;

        if !target.exists() {
            let temp = parent.join("normal.apk.partial");
            let copy_result = (|| -> Result<(), StoreError> {
                let mut input = File::open(candidate)?;
                let mut output = OpenOptions::new()
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .open(&temp)?;
                io::copy(&mut input, &mut output)?;
                output.sync_all()?;
                Ok(())
            })();
            if let Err(err) = copy_result {
                let _ = fs::remove_file(&temp);
                return Err(err);
            }

            let copied_identity = verify_apk(&temp)?;
            if copied_identity != identity {
                let _ = fs::remove_file(&temp);
                return Err(StoreError::Integrity("Recovery copy differs".into()));
            }
            set_read_only(&temp)?;
            fs::rename(&temp, &target)
                .map_err(|err| StoreError::Io(format!("Cannot retain recovery APK: {err}")))?;
            durable_files::sync_directory(parent)?;
        } else {
            let existing_identity = verify_apk(&target)?;
            if existing_identity != identity {
                return Err(StoreError::Integrity(
                    "Existing recovery APK differs".into(),
                ));
            }
            set_read_only(&target)?;
        }

        let identity_bytes = receipts::canonical_bytes(&identity.to_json())?;
        durable_files::write_atomic(&parent.join("identity.json"), &identity_bytes)?;
        self.verify(&identity.sha256, verify_apk)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;
    use crate::android_stores::durable_files::delete_tree;
    use crate::android_stores::policy::{
        GAME_PACKAGE, GAME_SIGNER_CERTIFICATE_SHA256, sha256_file,
    };

    fn temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    fn reader(path: &Path) -> Result<ApkIdentity, StoreError> {
        let bytes = fs::metadata(path)?.len();
        let sha256 = sha256_file(path)?;
        Ok(ApkIdentity {
            bytes,
            sha256,
            package: GAME_PACKAGE.into(),
            version_code: 100,
            version_name: "1.0.0".into(),
            certificate_sha256: GAME_SIGNER_CERTIFICATE_SHA256.into(),
            debuggable: false,
        })
    }

    #[test]
    fn adopt_expected_verify_and_read_only_enforcement() {
        let root = temp_dir("recovery-store");
        let candidate = root.join("candidate.apk");
        fs::write(&candidate, b"normal-apk-payload").expect("write candidate");

        let store = RecoveryStore::new(&root);
        let adopted = store.adopt(&candidate, reader).expect("adopt");
        let normal_path = store.normal_path(&adopted.sha256).expect("normal_path");
        assert!(normal_path.is_file());
        assert!(
            fs::metadata(&normal_path)
                .expect("meta")
                .permissions()
                .readonly()
        );

        assert_eq!(store.expected(&adopted.sha256).expect("expected"), adopted);
        assert_eq!(
            store.verify(&adopted.sha256, reader).expect("verify"),
            adopted
        );

        // Re-adopting identical APK succeeds idempotently.
        assert_eq!(store.adopt(&candidate, reader).expect("re-adopt"), adopted);

        // Clear read-only on Windows so delete_tree can clean up cleanly, and also test corruption.
        let mut perms = fs::metadata(&normal_path).expect("meta").permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        fs::set_permissions(&normal_path, perms).expect("writable");
        fs::write(&normal_path, b"corrupted-payload").expect("corrupt");
        let err = store
            .verify(&adopted.sha256, reader)
            .expect_err("corrupted recovery apk must fail");
        assert!(matches!(err, StoreError::Integrity(_)));

        let _ = delete_tree(&root);
    }
}
