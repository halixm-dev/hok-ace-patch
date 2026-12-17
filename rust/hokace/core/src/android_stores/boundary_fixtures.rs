//! Reopen and downgrade-compatibility tests against all 12 Ticket 06 Kotlin saved-state boundaries.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use super::durable_files::delete_tree;
use super::emergency_restore_store::{EmergencyRestoreStatus, EmergencyRestoreStore};
use super::first_setup_journal::{FirstSetupJournal, FirstSetupPhase};
use super::first_setup_request_store::FirstSetupRequestStore;
use super::patch_request_store::PatchRequestStore;
use super::preferences::{AndroidPreferencesStore, ShellProvider};
use super::receipts;
use super::recovery_store::RecoveryStore;
use super::redownload_consent::RedownloadState;
use super::run_store::RunStore;
use super::session_journal::SessionJournal;

pub(crate) const FIXTURE_WORK_ROOT: &str = "/data/user/0/dev.halixm.hokacepatcher/files";
const FIXTURE_STARTER_KEY: &str =
    "own:fixture/device/build:15/AP3A/1:user/release-keys:13:1300";

pub(crate) fn fixtures_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .join("tools/research/fixtures/kotlin_saved_state")
}

pub(crate) fn temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).expect("mkdir");
    dir.canonicalize().unwrap_or(dir)
}

/// Keeps a folder that was empty on the phone in git; never part of the saved state.
const EMPTY_FOLDER_MARKER: &str = ".gitkeep";

/// Copies a fixture tree, leaving out the empty-folder markers.
pub(crate) fn copy_dir_recursive(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).expect("mkdir dst");
    for entry in fs::read_dir(src).expect("read_dir") {
        let entry = entry.expect("dir entry");
        if entry.file_name() == EMPTY_FOLDER_MARKER {
            continue;
        }
        let file_type = entry.file_type().expect("file_type");
        let target = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&entry.path(), &target);
        } else if file_type.is_file() {
            fs::copy(entry.path(), &target).expect("copy file");
        }
    }
}

#[test]
fn all_kotlin_saved_state_boundaries_load_and_preserve_shared_prefs_for_downgrade() {
    let root = fixtures_root();
    let manifest_bytes = fs::read(root.join("manifest.json")).expect("read manifest.json");
    let manifest: Value = serde_json::from_slice(&manifest_bytes).expect("parse manifest.json");
    let boundaries = manifest["boundaries"]
        .as_array()
        .expect("manifest boundaries array");
    assert_eq!(boundaries.len(), 12, "expected 12 Ticket 06 boundaries");

    let scratch = temp_dir("kotlin-saved-state-boundaries");

    for entry in boundaries {
        let name = entry["boundary"].as_str().expect("boundary name");
        let src_boundary = root.join("boundaries").join(name);
        let dst_boundary = scratch.join(name);
        copy_dir_recursive(&src_boundary, &dst_boundary);

        let files_dir = dst_boundary.join("files");
        let shared_prefs_dir = dst_boundary.join("shared_prefs");

        // 1. RunStore: validate every saved run and pending() listing.
        let run_store = RunStore::with_work_root(&files_dir, FIXTURE_WORK_ROOT)
            .unwrap_or_else(|e| panic!("{name}: RunStore::with_work_root failed: {e}"));
        let pending_runs = run_store
            .pending()
            .unwrap_or_else(|e| panic!("{name}: RunStore::pending failed: {e}"));

        let runs_dir = files_dir.join("runs");
        if runs_dir.is_dir() {
            for item in fs::read_dir(&runs_dir).expect("read runs dir") {
                let item = item.expect("run entry");
                let path = item.path();
                if path.extension().and_then(|s| s.to_str()) == Some("json") {
                    let id = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .expect("run stem");
                    let loaded = run_store
                        .load(id)
                        .unwrap_or_else(|e| panic!("{name}: RunStore::load({id}) failed: {e}"));
                    assert_eq!(loaded.id, id, "{name}: loaded run id mismatch");

                    // Byte-for-byte canonical write-back parity against Kotlin-captured run JSON.
                    let raw_bytes = fs::read(&path).expect("read run json bytes");
                    let parsed = receipts::parse(&raw_bytes)
                        .unwrap_or_else(|e| panic!("{name}: parse run({id}) failed: {e}"));
                    let reencoded = receipts::canonical_bytes(&parsed)
                        .unwrap_or_else(|e| panic!("{name}: canonical_bytes({id}) failed: {e}"));
                    assert_eq!(
                        reencoded, raw_bytes,
                        "{name}: canonical write-back mismatch for run {id}"
                    );
                }
            }
        }

        // 2. SessionJournal: load every session directory and history().
        let sessions_dir = files_dir.join("sessions");
        if sessions_dir.is_dir() {
            let _ = SessionJournal::history(&sessions_dir)
                .unwrap_or_else(|e| panic!("{name}: SessionJournal::history failed: {e}"));
            for item in fs::read_dir(&sessions_dir).expect("read sessions dir") {
                let item = item.expect("session entry");
                if item.file_type().expect("ft").is_dir() {
                    let _ = SessionJournal::load(&item.path()).unwrap_or_else(|e| {
                        panic!("{name}: SessionJournal::load failed: {e}")
                    });
                }
            }
        }

        // 3. FirstSetupJournal: load every setup directory and history()/pending().
        let setups_dir = files_dir.join("first-setups");
        if setups_dir.is_dir() {
            let _ = FirstSetupJournal::history(&files_dir)
                .unwrap_or_else(|e| panic!("{name}: FirstSetupJournal::history failed: {e}"));
            for item in fs::read_dir(&setups_dir).expect("read first-setups dir") {
                let item = item.expect("setup entry");
                if item.file_type().expect("ft").is_dir() {
                    let _ = FirstSetupJournal::load(&item.path()).unwrap_or_else(|e| {
                        panic!("{name}: FirstSetupJournal::load failed: {e}")
                    });
                }
            }
        }

        // 4. FirstSetupRequestStore: read every setup request JSON.
        let reqs_dir = files_dir.join("setup-requests");
        if reqs_dir.is_dir() {
            let req_store = FirstSetupRequestStore::new(files_dir.clone());
            for item in fs::read_dir(&reqs_dir).expect("read setup-requests dir") {
                let item = item.expect("req entry");
                let path = item.path();
                if path.extension().and_then(|s| s.to_str()) == Some("json") {
                    let id = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .expect("req stem");
                    let _ = req_store
                        .parent(id)
                        .unwrap_or_else(|e| panic!("{name}: FirstSetupRequestStore::parent failed: {e}"));
                }
            }
        }

        // 5. EmergencyRestoreStore: snapshot when present.
        if files_dir.join("emergency-restore.json").is_file() {
            let emergency = EmergencyRestoreStore::new(files_dir.clone());
            let record = emergency
                .snapshot()
                .unwrap_or_else(|e| panic!("{name}: EmergencyRestoreStore::snapshot failed: {e}"))
                .expect("emergency-restore.json present");
            assert_eq!(
                record.status,
                EmergencyRestoreStatus::VerificationPending,
                "{name}: expected verification_pending"
            );
        }

        // 6. RecoveryStore: validate every recovery/<sha256>/identity.json.
        let recovery_dir = files_dir.join("recovery");
        if recovery_dir.is_dir() {
            let recovery = RecoveryStore::new(&files_dir);
            for item in fs::read_dir(&recovery_dir).expect("read recovery dir") {
                let item = item.expect("recovery entry");
                if item.file_type().expect("ft").is_dir() {
                    let sha = item.file_name().to_string_lossy().into_owned();
                    let _ = recovery
                        .expected(&sha)
                        .unwrap_or_else(|e| panic!("{name}: RecoveryStore::expected({sha}) failed: {e}"));
                }
            }
        }

        // 7. PatchRequestStore: validate every preparations/<uuid>/receipt.json.
        let preps_dir = files_dir.join("preparations");
        if preps_dir.is_dir() {
            let patch_req = PatchRequestStore::new(files_dir.clone())
                .unwrap_or_else(|e| panic!("{name}: PatchRequestStore::new failed: {e}"));
            for item in fs::read_dir(&preps_dir).expect("read preparations dir") {
                let item = item.expect("prep entry");
                if item.file_type().expect("ft").is_dir() {
                    let prep_id = item.file_name().to_string_lossy().into_owned();
                    let _ = patch_req.load_receipt(&prep_id).unwrap_or_else(|e| {
                        panic!("{name}: PatchRequestStore::load_receipt({prep_id}) failed: {e}")
                    });
                }
            }
        }

        // 8. SharedPreferences first-start migration + downgrade compatibility on real XML files.
        let shell_xml_path = shared_prefs_dir.join("shell-provider.xml");
        let starter_xml_path = shared_prefs_dir.join("worker-starter.xml");
        let shell_xml_before = fs::read(&shell_xml_path).expect("read shell-provider.xml");
        let starter_xml_before = fs::read(&starter_xml_path).expect("read worker-starter.xml");

        let prefs_store =
            AndroidPreferencesStore::new(files_dir.clone(), shared_prefs_dir.clone());
        let migrated = prefs_store
            .load_or_migrate()
            .unwrap_or_else(|e| panic!("{name}: load_or_migrate failed: {e}"));
        assert!(migrated.migrated_from_shared_prefs);
        assert_eq!(migrated.provider.as_deref(), Some("shizuku"));
        assert_eq!(migrated.worker_starter.get(FIXTURE_STARTER_KEY), Some(&true));

        // Mutating Rust-owned preferences must never modify legacy XML files needed on downgrade.
        prefs_store
            .set_provider(ShellProvider::Wireless)
            .expect("set_provider");
        prefs_store
            .set_worker_starter("own:new-build:1:1", false)
            .expect("set_worker_starter");
        assert_eq!(
            fs::read(&shell_xml_path).expect("re-read shell-provider.xml"),
            shell_xml_before,
            "{name}: shell-provider.xml mutated during migration/update"
        );
        assert_eq!(
            fs::read(&starter_xml_path).expect("re-read worker-starter.xml"),
            starter_xml_before,
            "{name}: worker-starter.xml mutated during migration/update"
        );

        // 9. Boundary-specific sanity checks against manifest expectations.
        match name {
            "01-idle" => assert!(pending_runs.is_empty(), "01-idle should have no pending runs"),
            "05-stop-pending" => {
                assert_eq!(pending_runs.len(), 1);
                assert!(pending_runs[0].stop_requested);
            }
            "07a-redownload-consent" => {
                assert_eq!(pending_runs.len(), 1);
                assert_eq!(
                    pending_runs[0].redownload.as_ref().map(|r| r.state),
                    Some(RedownloadState::AwaitingConsent)
                );
            }
            "09-first-setup-waiting" => {
                let pending_setups =
                    FirstSetupJournal::pending(&files_dir).expect("pending setups");
                assert_eq!(pending_setups.len(), 1);
                assert_eq!(pending_setups[0].phase(), FirstSetupPhase::WaitingForGameUpdate);
            }
            _ => {}
        }
    }

    let _ = delete_tree(&scratch);
}
