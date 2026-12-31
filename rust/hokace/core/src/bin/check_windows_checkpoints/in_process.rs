use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use hokace_core::{adb_device::Output, scan::PyError};

use super::{
    Result, cases, fixture,
    windows_test_support::{self, fake_adb::FakeAdb},
};

const ALL_CASES: [&str; 29] = [
    "snapshot_reopen_has_zero_transfer_and_one_build",
    "completed_fresh_start_skips_restore_build_but_audits_and_restores_normal",
    "completed_mutations_decline_without_modifying_old_cache",
    "completed_copy_low_space_and_cut_keep_prior_receipt",
    "completed_deletion_declaration_is_a_miss_before_allocation",
    "stop_while_completion_hashing_cannot_publish_success",
    "stop_queued_during_candidate_receipt_publication_cannot_publish_success",
    "staged_reopen_build_and_transfer_counts_stay_zero",
    "summary_only_restarts_build_in_fresh_owned_attempt",
    "changed_engine_keeps_snapshot_but_rebuilds_stage",
    "live_game_change_rejects_snapshot_before_apply",
    "restored_but_unstaged_file_is_in_committed_output",
    "incomplete_apply_rolls_back_then_reuses_stage",
    "final_install_only_no_build_transfer_or_payload_writes",
    "realistic_run_as_requires_access_before_normal_callback",
    "blocked_final_install_names_the_cause_and_continues",
    "corrupt_result_cannot_be_published_as_verified_counts",
    "stop_during_normal_install_blocks_first_finalization",
    "stop_after_finalization_intent_is_not_verified_complete",
    "checkpoint_invalidation_never_resets_attempt_budget",
    "cleanup_pins_every_unresolved_reference",
    "incomplete_normal_preparation_uses_new_child",
    "signed_output_before_official_setup_requires_new_consent_route",
    "stop_before_official_setup_keeps_original_and_cancels",
    "changed_preparation_source_refuses_before_retiring_material",
    "stop_with_unknown_installed_bytes_never_resolves",
    "safety_access_scope_survives_exhausted_ordinary_cycles",
    "cleanup_keeps_newest_resolved_cache_plus_pending",
    "remove_reopen_reuses_stage_and_retires_delta",
];

pub(super) fn new_fake_adb(root: &Path) -> Result<FakeAdb> {
    let mut adb = FakeAdb::new(&root.join("phone"))?;
    adb.require_debuggable_run_as = true;
    Ok(adb)
}

pub(super) fn run_adb(
    adb: &mut FakeAdb,
    args: &[OsString],
) -> std::result::Result<Output, PyError> {
    let str_args: Vec<String> = args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let stripped = if str_args.len() >= 2 && str_args[0] == "-s" {
        &str_args[2..]
    } else {
        &str_args[..]
    };
    if stripped.first().map(String::as_str) == Some("exec-out") {
        return Err(PyError::new("FixtureError", "unexpected game data transfer"));
    }
    let stdout = adb.run_adb_bytes(&str_args)?;
    Ok(Output {
        success: true,
        stdout,
        stderr: Vec::new(),
    })
}

pub(super) fn self_check() -> Result<()> {
    let temp = windows_test_support::resolved_temp_dir("win-ckpt");
    let inputs = temp.path().join("in");
    let resources = Path::new("resources");
    let vectors =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/run_artifacts/vectors.json");
    windows_test_support::build_checkpoint_fixtures(&inputs, resources, &vectors)?;
    let empty = Path::new("");
    for (index, case) in ALL_CASES.iter().enumerate() {
        let case_root = temp.path().join(format!("c{index}"));
        let mut fixture = fixture::Fixture::new(
            &case_root,
            &inputs,
            resources,
            empty,
            empty,
            *case == "remove_reopen_reuses_stage_and_retires_delta",
            *case == "changed_engine_keeps_snapshot_but_rebuilds_stage",
        )
        .map_err(|err| format!("{case}: {err}"))?;
        cases::exercise(case, &mut fixture).map_err(|err| format!("{case}: {err}"))?;
    }
    println!(
        "PASS check_windows_checkpoints --self-check ({} cases)",
        ALL_CASES.len()
    );
    Ok(())
}
