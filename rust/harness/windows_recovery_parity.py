"""Run both recovery probes against their own assertions on disposable fixtures."""
from __future__ import annotations

import argparse
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/research"))
import check_windows_recovery as reference


PAIRS = {
    "discovery": "DurableRuns.test_discovery_without_installed_game_and_selected_root",
    "stop-exhaustion": "DurableRuns.test_stop_and_exhaustion_survive_claim",
    "registry-damage": "DurableRuns.test_registry_torn_missing_drive_and_conflicting_identity",
    "retry-success": "DurableRuns.test_success_after_retry_retains_counts_without_pause",
    "retained-checkpoint": "DurableRuns.test_attempt_records_failure_then_completes_within_budget",
    "destructive-budget": "DurableRuns.test_attempt_named_failure_and_destructive_budget",
    "rearm": "DurableRuns.test_rearm_idempotent_skips_destructive_and_keeps_stop",
    "observed": "DurableRuns.test_complete_observed_ignores_unstarted_keys",
    "pending-ownership": "DurableRuns.test_owned_pending_correlates_but_foreign_pending_blocks",
    "legacy": "DurableRuns.test_idle_and_legacy_do_not_create_authorization",
    "process-locks": "DurableRuns.test_process_locks_same_root_and_same_phone",
    "wrong-device-session": "CurrentLayerGaps.test_current_wrong_device_must_refuse_session_reuse",
    "resume-routes": "DurableRuns.test_resume_point_cases_read_only_what_each_gate_needs",
    "bound-adb": "DurableRuns.test_all_device_argv_bind_saved_serial_and_profile",
    "failed-normal": "Transport.test_current_normal_restore_must_block_false_success",
    "missing-game": "Transport.test_current_first_setup_gap_must_restore_missing_game",
    "lost-install-reply": "Transport.test_ambiguous_install_is_audited_before_retry",
    "incomplete-pull": "Transport.test_incomplete_apk_pull_is_retryable_during_recovery",
    "changed-during-pull": "Transport.test_apk_changed_on_phone_during_pull_blocks_recovery",
    "foreign-and-tampered": "Transport.test_unrelated_app_and_tampered_saved_apk_refuse",
    "source-remains": "Transport.test_original_still_present_requires_new_consent",
    "loose-normal": "Transport.test_loose_normal_apk_is_not_recovery_authorization",
    "false-success": "Transport.test_adb_success_text_does_not_prove_installed_bytes",
    "fresh-preparation": "Transport.test_fresh_preparation_binds_official_and_patcher_signed_sources",
}

PYTHON_ONLY = (
    "DurableRuns.test_child_keeps_locks_after_parent_process_dies",
    "Transport.test_upload_does_not_write_live",
    "Transport.test_temp_cut_keeps_live_and_rename_reply_loss_commits",
    "Transport.test_installer_commits_then_loses_reply",
    "Transport.test_hooks_bracket_journal_and_finalization",
)
TRANSACTION_ALIAS = "CurrentLayerGaps.test_current_direct_copy_cut_must_preserve_live_original"


def reference_cases() -> unittest.TestSuite:
    tests = unittest.TestSuite()
    for name in (*PAIRS.values(), *PYTHON_ONLY, TRANSACTION_ALIAS):
        class_name, method = name.split(".")
        tests.addTest(getattr(reference, class_name)(method))
    return tests


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--file-transaction", type=Path, help="rerun the shared partial-copy case")
    args = parser.parse_args()
    (ROOT / "build").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="windows-recovery-", dir=ROOT / "build") as temporary:
        work = Path(temporary).resolve()
        reference_env = {"HOK_APK": "python", "HOK_WINDOWS_WORKFLOW": "python"}
        # The recovery checks use fresh preparation. The signing harness owns producer receipts.
        with patch.object(tempfile, "tempdir", str(work)), patch.dict(os.environ, reference_env), \
                patch.object(reference.Patcher, "producer_identity", return_value=None):
            report = unittest.TextTestRunner(verbosity=2).run(reference_cases())
            if not report.wasSuccessful():
                raise SystemExit("Python recovery reference failed")
            for case, reason in report.skipped:
                if case.id().split(".", 1)[1] in PAIRS.values():
                    raise SystemExit(f"Paired Python case skipped: {case}: {reason}")
            inputs = work / "fixtures"
            inputs.mkdir()
            for name, debug, official in [
                ("source", False, True), ("normal", False, False),
                ("access", True, False), ("foreign", False, True),
            ]:
                reference.signed_fixture(inputs, debug=debug, official=official).rename(inputs / f"{name}.apk")

        run = subprocess.run(
            [str(args.binary.resolve()), str(work / "native"), str(inputs), str(reference.patcher_core.BUNDLE)],
            capture_output=True, encoding="utf-8", errors="replace", timeout=180,
        )
        print(run.stdout, end="", flush=True)
        print(run.stderr, end="", file=sys.stderr, flush=True)
        run.check_returncode()
        names = [line.split()[1] for line in run.stdout.splitlines() if line.startswith("PASS ")]
        if names != list(PAIRS):
            raise SystemExit(f"Unexpected Rust coverage: {names}")
        for name, method in PAIRS.items():
            print(f"PAIRED {name}: {method}")

    print(f"{len(PAIRS)} paired offline scenarios passed on both implementations (assertion-level).")
    print("Scope differences:")
    print("- Resume routes match; lazy Python attribute-access order remains Python-only.")
    print("- APK tests exercise the native journal, ADB audit and setup recovery. Python wrapper")
    print("  exception chaining, UI flags, and Patcher.run dispatch stay with the reference.")
    print("- Child kept locks after parent death: Python inherited-handle case only.")
    print("- Four FakeAdb/Faults self-tests: Python fixture-only; no Rust pass counted.")
    print("- Direct-copy cut: reuses check_windows_file_transaction's partial-copy case.")
    print("- Aggregate includes FileTransactions, WindowsControls, WindowsControlRecovery,")
    print("  CheckpointContinuation and SigningReuse. Their Rust checkers own those results;")
    print("  see the Windows controls harness UI_ONLY list for the Tk paths kept in Python.")
    if args.file_transaction:
        subprocess.run(
            [sys.executable, str(ROOT / "rust/harness/windows_file_transaction_parity.py"),
             str(args.file_transaction.resolve()), "--case", "partial-copy"],
            check=True, timeout=180,
        )


if __name__ == "__main__":
    main()
