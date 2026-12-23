//! Reopen parity tests verifying Ticket 08's state machine reaches the exact same next step
//! as the Kotlin app for all 12 Ticket 06 saved-state boundaries.

use std::fs;

use serde_json::Value;

use crate::android_stores::boundary_fixtures::{
    FIXTURE_WORK_ROOT, copy_dir_recursive, fixtures_root, temp_dir,
};
use crate::android_stores::durable_files::delete_tree;

use super::route::evaluate_saved_state;

#[test]
fn all_twelve_ticket_06_boundaries_reach_exact_kotlin_reopen_decision() {
    let root = fixtures_root();
    let manifest_bytes = fs::read(root.join("manifest.json")).expect("read manifest.json");
    let manifest: Value = serde_json::from_slice(&manifest_bytes).expect("parse manifest.json");
    let boundaries = manifest["boundaries"]
        .as_array()
        .expect("manifest boundaries array");
    assert_eq!(boundaries.len(), 12, "expected 12 Ticket 06 boundaries");

    // Opening a run store creates its lock file, so evaluate copies and keep the fixtures as recorded.
    let scratch = temp_dir("boundary-reopen");

    for entry in boundaries {
        let name = entry["boundary"].as_str().expect("boundary name");
        let boundary_dir = root.join("boundaries").join(name);
        let expected_bytes =
            fs::read(boundary_dir.join("expected-reopen.json")).expect("read expected-reopen.json");
        let expected: Value =
            serde_json::from_slice(&expected_bytes).expect("parse expected-reopen.json");

        assert_eq!(
            expected["boundary"].as_str(),
            Some(name),
            "{name}: expected-reopen boundary name mismatch"
        );

        let files_dir = scratch.join(name).join("files");
        copy_dir_recursive(&boundary_dir.join("files"), &files_dir);
        let actual = evaluate_saved_state(&files_dir, Some(FIXTURE_WORK_ROOT))
            .unwrap_or_else(|e| panic!("{name}: evaluate_saved_state failed: {e}"));

        let expected_launch = expected["launch"].as_str().expect("expected launch");
        assert_eq!(
            actual.launch.as_str(),
            expected_launch,
            "{name}: launch mismatch"
        );

        let expected_step = expected["step"].as_str().expect("expected step");
        assert_eq!(
            actual.decision.step.as_str(),
            expected_step,
            "{name}: step mismatch"
        );

        let expected_id = expected["decision_id"].as_str();
        assert_eq!(
            actual.decision.id.as_deref(),
            expected_id,
            "{name}: decision_id mismatch"
        );

        let expected_pending_work = expected["pending_work"]
            .as_bool()
            .expect("expected pending_work");
        assert_eq!(
            actual.pending_work, expected_pending_work,
            "{name}: pending_work mismatch"
        );

        // Flutter always auto-approves re-download plans (no Review Re-download card),
        // so Kotlin's recorded REDOWNLOAD_ANSWER wait intentionally resolves to None here.
        let expected_wait = if name == "07a-redownload-consent" {
            None
        } else {
            expected["wait"].as_str()
        };
        assert_eq!(
            actual.wait.map(|w| w.as_str()),
            expected_wait,
            "{name}: wait mismatch"
        );
    }
    let _ = delete_tree(&scratch);
}
