//! Independent installed APK verification and manifest-only source proof.
//!
//! Port of `InstalledGameVerifier.kt`.

use std::collections::{BTreeMap, HashSet};
use std::io::{self, Write};
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::android_stores::policy::{ApkIdentity, GAME_PACKAGE, MAX_APK_BYTES, is_valid_sha256};
use crate::pyzip::ZipFile;

use super::worker::{AndroidWorker, PackageMetadataProvider, WorkerError};
use super::worker_status::DIFFERENT_APP;

const MAX_APK_ENTRIES: usize = 100_000;

/// Whether `error` from `verify_installed` is a shell provider loss rather than a verdict on the
/// installed app (`InstalledGameVerifier.providerLost`).
pub fn provider_lost(error: &WorkerError, binder_alive: bool) -> bool {
    error.is_provider_loss(binder_alive)
}

fn hex_lower(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Bounded writer that hashes incoming bytes while rejecting any stream larger than `max_bytes`.
struct BoundedSha256Writer {
    hasher: Sha256,
    written: u64,
    max_bytes: u64,
}

impl BoundedSha256Writer {
    fn new(max_bytes: u64) -> Self {
        Self {
            hasher: Sha256::new(),
            written: 0,
            max_bytes,
        }
    }

    fn finish(self) -> (u64, String) {
        (self.written, hex_lower(&self.hasher.finalize()))
    }
}

impl Write for BoundedSha256Writer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let next = self.written.saturating_add(buf.len() as u64);
        if next > self.max_bytes {
            return Err(io::Error::other(format!(
                "{DIFFERENT_APP}: it is larger than the expected {} bytes",
                self.max_bytes
            )));
        }
        self.hasher.update(buf);
        self.written = next;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Verify installed content through `worker.copy_game_apk` and `PackageMetadataProvider`,
/// independently of installer acknowledgments.
pub fn verify_installed(
    worker: &dyn AndroidWorker,
    pm: &dyn PackageMetadataProvider,
    expected: &ApkIdentity,
) -> Result<(), WorkerError> {
    if expected.package != GAME_PACKAGE {
        return Err(WorkerError::Refusal(
            "Expected APK does not belong to Honor of Kings: ACE".to_owned(),
        ));
    }
    if expected.bytes == 0 || expected.bytes > MAX_APK_BYTES {
        return Err(WorkerError::Refusal("Invalid expected APK size".to_owned()));
    }
    if !is_valid_sha256(&expected.sha256) {
        return Err(WorkerError::Refusal(
            "Invalid expected APK digest".to_owned(),
        ));
    }

    let meta = pm.installed_game_meta()?;
    let expected_version_code = i64::try_from(expected.version_code)
        .map_err(|_| WorkerError::Refusal(format!("{DIFFERENT_APP}: version code overflow")))?;
    if meta.package_name != GAME_PACKAGE
        || meta.version_code != expected_version_code
        || meta.version_name != expected.version_name
        || meta.certificate_sha256 != expected.certificate_sha256
        || meta.debuggable != expected.debuggable
    {
        return Err(WorkerError::Refusal(format!(
            "{DIFFERENT_APP}: its version, signature or debug flag differs"
        )));
    }

    let mut sink = BoundedSha256Writer::new(expected.bytes);
    worker.copy_game_apk(&mut sink)?;
    let (length, digest) = sink.finish();
    if length != expected.bytes {
        return Err(WorkerError::Refusal(format!(
            "{DIFFERENT_APP}: it is {length} bytes, expected {}",
            expected.bytes
        )));
    }
    if digest != expected.sha256 {
        return Err(WorkerError::Refusal(format!(
            "{DIFFERENT_APP}: its contents differ"
        )));
    }
    Ok(())
}

/// Independent original -> normal content proof for completed-install reuse.
/// Verifies every ZIP entry except `AndroidManifest.xml` and `META-INF/*.{SF,RSA,DSA,EC,MF}`
/// matches byte-for-byte in length and SHA-256.
pub fn verify_manifest_only_source(source: &Path, normal: &Path) -> Result<(), String> {
    fn entries(file: &Path) -> Result<BTreeMap<String, String>, String> {
        let mut zip = ZipFile::open(file).map_err(|e| e.message)?;
        let mut result = BTreeMap::new();
        let mut seen = HashSet::new();
        let members = zip.members.clone();
        for member in &members {
            if seen.len() >= MAX_APK_ENTRIES || !seen.insert(member.filename.clone()) {
                return Err("Duplicate or oversized APK inventory".to_owned());
            }
            let upper = member.filename.to_ascii_uppercase();
            let is_sig = upper.starts_with("META-INF/")
                && [".SF", ".RSA", ".DSA", ".EC", ".MF"]
                    .iter()
                    .any(|ext| upper.ends_with(ext));
            if member.filename == "AndroidManifest.xml" || is_sig {
                continue;
            }
            let mut data = Vec::new();
            zip.copy_member(member, &mut data).map_err(|e| e.message)?;
            let len = data.len() as u64;
            if len > MAX_APK_BYTES || len != member.file_size {
                return Err(format!("Invalid APK entry length: {}", member.filename));
            }
            let mut hasher = Sha256::new();
            hasher.update(&data);
            result.insert(
                member.filename.clone(),
                format!("{len}:{}", hex_lower(&hasher.finalize())),
            );
        }
        if !seen.contains("AndroidManifest.xml") {
            return Err("APK is missing AndroidManifest.xml".to_owned());
        }
        Ok(result)
    }

    if entries(source)? != entries(normal)? {
        return Err("Normal APK differs beyond its manifest/signature records".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use crate::android_stores::GAME_SIGNER_CERTIFICATE_SHA256;
    use crate::android_stores::policy::sha256_hex;

    use super::super::worker::{FakeAndroidWorker, InstalledPackageMeta};
    use super::*;

    fn temp_dir(prefix: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    #[test]
    fn a_dead_worker_or_ended_stream_is_a_provider_loss() {
        assert!(provider_lost(
            &WorkerError::Refusal(format!("{DIFFERENT_APP}: it is 0 bytes")),
            false
        ));
        assert!(provider_lost(&WorkerError::Eof("eof".to_owned()), true));
        assert!(provider_lost(
            &WorkerError::Timeout("timeout".to_owned()),
            true
        ));
        assert!(provider_lost(
            &WorkerError::Remote("dead".to_owned()),
            true
        ));
    }

    #[test]
    fn a_different_app_with_a_live_worker_stays_a_different_app() {
        assert!(!provider_lost(
            &WorkerError::Refusal(format!("{DIFFERENT_APP}: its contents differ")),
            true
        ));
        assert!(!provider_lost(
            &WorkerError::Refusal("Check failed.".to_owned()),
            true
        ));
    }

    #[test]
    fn verify_installed_checks_bytes_digest_and_package_metadata() {
        let dir = temp_dir("verify-installed");
        let apk = dir.join("normal.apk");
        let payload = b"fake-normal-apk-bytes";
        fs::write(&apk, payload).expect("write apk");

        let worker = FakeAndroidWorker::new(dir.join("game"));
        let meta = InstalledPackageMeta {
            package_name: GAME_PACKAGE.to_owned(),
            version_code: 100,
            version_name: "1.10.0".to_owned(),
            certificate_sha256: GAME_SIGNER_CERTIFICATE_SHA256.to_owned(),
            debuggable: false,
        };
        worker.set_installed_apk(apk, meta);

        let expected = ApkIdentity {
            bytes: payload.len() as u64,
            sha256: sha256_hex(payload),
            package: GAME_PACKAGE.to_owned(),
            version_code: 100,
            version_name: "1.10.0".to_owned(),
            certificate_sha256: GAME_SIGNER_CERTIFICATE_SHA256.to_owned(),
            debuggable: false,
        };
        verify_installed(&worker, &worker, &expected).expect("matches");

        let mut wrong_debug = expected.clone();
        wrong_debug.debuggable = true;
        let before_calls = worker
            .calls()
            .iter()
            .filter(|c| c.as_str() == "copy_game_apk")
            .count();
        let err = verify_installed(&worker, &worker, &wrong_debug).unwrap_err();
        assert!(err.message().starts_with(DIFFERENT_APP));
        let after_calls = worker
            .calls()
            .iter()
            .filter(|c| c.as_str() == "copy_game_apk")
            .count();
        assert_eq!(
            after_calls, before_calls,
            "metadata mismatch must fail before streaming copy_game_apk"
        );

        let mut wrong_version = expected.clone();
        wrong_version.version_code = 999;
        let err = verify_installed(&worker, &worker, &wrong_version).unwrap_err();
        assert!(err.message().starts_with(DIFFERENT_APP));
        let after_version_calls = worker
            .calls()
            .iter()
            .filter(|c| c.as_str() == "copy_game_apk")
            .count();
        assert_eq!(
            after_version_calls, before_calls,
            "version mismatch must fail before streaming copy_game_apk"
        );

        let mut wrong_sha = expected;
        wrong_sha.sha256 = "0".repeat(64);
        let err = verify_installed(&worker, &worker, &wrong_sha).unwrap_err();
        assert!(err.message().contains("contents differ"));

        let _ = fs::remove_dir_all(&dir);
    }
}
