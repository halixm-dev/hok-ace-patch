"""Run the Windows transaction drivers against isolated copies on the same fake device."""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/research"))
from check_windows_file_transaction import patcher_core
from _windows_fake_device import FakeAdb, Faults

CASES = {
    "before_upload": "test_each_temp_boundary_keeps_live_original",
    "after_upload": "test_each_temp_boundary_keeps_live_original",
    "before_temp_copy": "test_each_temp_boundary_keeps_live_original",
    "after_temp_copy": "test_each_temp_boundary_keeps_live_original",
    "before_temp_hash": "test_each_temp_boundary_keeps_live_original",
    "after_temp_hash": "test_each_temp_boundary_keeps_live_original",
    "before_rename": "test_each_temp_boundary_keeps_live_original",
    "partial-copy": "test_partial_temp_copy_preserves_live_original",
    "explicit-removal": "test_created_file_remove_and_rollback_use_explicit_deletion",
    "unrelated-delta": "test_unrelated_valid_delta_refuses_before_file_mutation",
    "lost-reply": "test_post_rename_lost_reply_is_reconciled",
    "interrupted-rollback": "test_between_file_and_repeated_rollback_interruptions",
    "watchdog-rollback": "test_watchdog_restoration_can_be_interrupted_and_repeated",
    "external-change": "test_external_change_blocks_rollback_and_full_audit",
    "corrupt-live": "test_corrupt_post_rename_readback_blocks_success",
    "normal-failure": "test_normal_failure_keeps_pending_and_blocks_finalization",
    "finalize-replay": "test_lost_journal_ack_and_finalization_repeat",
    "remove-retired": "test_remove_recovers_after_delta_retired_before_hash_publication",
    "retry-budget": "test_retry_budget_survives_rollback_and_reopen",
    "stop-rollback": "test_stop_restores_actual_pre_action_translation",
    "staged-corruption": "test_staged_corruption_does_not_destroy_originals_recovery",
}


def serve(root: Path) -> None:
    device = FakeAdb(root / "phone")
    for line in sys.stdin:
        request = json.loads(line)
        value = None
        try:
            match request["op"]:
                case "shell":
                    value = device.shell(request["command"])
                case "push":
                    device.run("push", request["source"], request["destination"])
                case "faults":
                    device.faults = Faults(request["cuts"])
                case "partial":
                    device.partial_temp_copy = request["bytes"]
                case "corrupt-rename":
                    rename = device.rename

                    def corrupt(source: Path, target: Path) -> None:
                        rename(source, target)
                        target.write_bytes(b"corrupt live bytes")

                    device.rename = corrupt
                case "counts":
                    value = {"renames": device.faults.calls["before_rename"],
                             "live_bytes": device.faults.bytes["live_copy"],
                             "installs": device.install_attempts}
                case "last-write":
                    writes = (
                        json.loads(command.split("\n", 1)[0].removeprefix("# hok-file-transaction "))
                        for command in reversed(device.commands)
                        if command.startswith("# hok-file-transaction ")
                    )
                    value = next(item["name"] for item in writes if item["operation"] == "write")
                case _:
                    raise AssertionError(f"Unexpected fixture request {request}")
        except patcher_core.PatchError as error:
            print(json.dumps({"error": str(error)}), flush=True)
        else:
            print(json.dumps({"ok": value}), flush=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", nargs="?", type=Path)
    parser.add_argument("--serve", type=Path, help=argparse.SUPPRESS)
    parser.add_argument("--case", action="append", choices=CASES)
    args = parser.parse_args()
    if args.serve:
        serve(args.serve)
        return
    if not args.binary:
        parser.error("a Rust checker binary is required")
    cases = args.case or list(CASES)
    build = ROOT / "build"
    build.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="file-tx-parity-", dir=build) as work:
        work = Path(work)
        environment = {**os.environ, "TMP": str(work), "TEMP": str(work)}
        suite = list(dict.fromkeys(f"FileTransactions.{CASES[key]}" for key in cases))
        # Run the reference's own assertions with the research module as the test entry point.
        subprocess.run(
            [sys.executable, str(ROOT / "tools/research/check_windows_file_transaction.py"), *suite],
            env=environment, check=True, timeout=300,
        )
        for case in cases:
            subprocess.run(
                [str(args.binary.resolve()), case, str(work / case), sys.executable, str(Path(__file__).resolve())],
                env=environment, check=True, timeout=60,
            )
    print(f"{len(cases)} Rust fixture cases pass the matching Python checks")


if __name__ == "__main__":
    main()
