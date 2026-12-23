"""Compare the offline Python checkpoint probes with the Rust fixture checker."""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
REFERENCE = ROOT / "tools/research/check_windows_checkpoints.py"
sys.path.insert(0, str(REFERENCE.parent))
import check_windows_checkpoints as reference_checks
from check_windows_checkpoints import CheckpointContinuation, FakeAdb, patcher_core
from check_windows_recovery import signed_fixture
from check_windows_repatch import ENGLISH, INDONESIAN, PRISTINE, PRISTINE_SUMMARY, _write
from run_artifacts import read_record

CASES = (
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
)


def prepare(root: Path) -> None:
    root.mkdir()
    for name, debug, official in (("normal", False, False), ("access", True, False),
                                  ("official", False, True)):
        shutil.copyfile(signed_fixture(root, debug=debug, official=official), root / f"{name}.apk")
    for name, files in (("pristine", PRISTINE), ("en", ENGLISH), ("id", INDONESIAN)):
        _write(root / name, files)
    (root / "pristine/1/1.info").write_bytes(b'{"version":"synthetic"}')
    (root / "summary.json").write_text(json.dumps(PRISTINE_SUMMARY), encoding="utf-8")
    vectors = read_record(ROOT / "rust/hokace/core/fixtures/run_artifacts/vectors.json")
    (root / "producer.json").write_text(json.dumps(vectors["receipt"]["identity"]["producer"]),
                                        encoding="utf-8")


def _dispatch_transaction(phone: FakeAdb, marker: dict) -> str:
    from _windows_fake_device import FakeFileTransport
    from device_transaction import ShellTransport
    from run_artifacts import file_identity

    transport = FakeFileTransport(phone)
    op = marker["operation"]
    session = marker["session"]
    if op == "inventory":
        inv = transport.inventory(session)
        lines = [f"D {d}" for d in inv["directories"]]
        lines.extend(
            f"F {info['sha256']} {info['size']} {name}"
            for name, info in inv["files"].items()
        )
        return "\n".join(lines)
    if op == "directory":
        transport.directories(session, [marker["name"]])
        return ""
    if op == "clear_temp":
        transport.clear_temp(session, marker["name"])
        return ""
    if op == "remove":
        transport.remove(session, marker["name"], marker["before"])
        return ""
    if op == "write":
        name = marker["name"]
        before = marker["before"]
        after = marker["after"]
        upload = marker["upload"]
        transport._require_access(session)
        target = phone._path("files/QtsVFSCache/" + name)
        temporary = phone._path(ShellTransport._temp(session, name))
        actual = file_identity(target) if target.exists() else None
        if actual != before:
            raise patcher_core.PatchError("error_files_changed", detail=name)
        phone.copy(phone._path(upload), temporary, temporary=True)
        if {"sha256": phone.digest(temporary, temporary=True), "size": temporary.stat().st_size} != after:
            raise patcher_core.PatchError("error_files_changed", detail="temporary bytes differ")
        phone.faults.operation("sync", lambda: None)
        phone.rename(temporary, target)
        phone.faults.operation("sync", lambda: None)
        if {"sha256": phone.digest(target), "size": target.stat().st_size} != after:
            raise patcher_core.PatchError("error_files_changed", detail="live bytes differ")
        return ""
    raise AssertionError(f"Unsupported transaction marker: {marker}")


def serve(root: Path) -> None:
    phone = FakeAdb(root / "phone")
    phone.require_debuggable_run_as = True
    events = []
    for line in sys.stdin:
        request = json.loads(line)
        value = None
        try:
            match request["op"]:
                case "adb":
                    args = request["args"]
                    if args != ["devices"]:
                        assert args[:2] == ["-s", phone.serial], args
                        args = args[2:]
                    if args[0] == "shell":
                        script = args[1]
                        if script.startswith("# hok-file-transaction "):
                            marker = json.loads(script.split("\n", 1)[0].removeprefix("# hok-file-transaction "))
                            events.append(marker["operation"])
                            value = _dispatch_transaction(phone, marker)
                        elif (
                            script.startswith("# hok-file-upload ")
                            or (
                                script.startswith("[ ! -L /data ] && ")
                                and "mkdir -p /data/local/tmp/hokace/" in script
                            )
                            or (
                                script.startswith("[ ! -L /data/local/tmp/hokace/")
                                and "chmod 644 " in script
                            )
                        ):
                            value = ""
                        else:
                            value = phone.shell(script)
                    elif args[0] == "exec-out":
                        raise AssertionError("unexpected game data transfer")
                    else:
                        value = phone.run(*args)
                        if args[0] == "install":
                            events.append("install:" + Path(args[-1]).stem)
                case "installed":
                    source = request["path"]
                    phone.installed = Path(source).read_bytes() if source is not None else None
                case "require-access":
                    phone.require_debuggable_run_as = request["enabled"]
                case "partial":
                    phone.partial_temp_copy = request["bytes"]
                case "stats":
                    value = {"transfers": len(phone.tars), "writes": phone.faults.bytes["temp_copy"],
                             "live_bytes": phone.faults.bytes["live_copy"],
                             "installs": phone.install_attempts, "uninstalls": phone.uninstall_attempts,
                             "debuggable": (phone.installed_identity() or {}).get("debuggable")}
                case "audit":
                    value = events
                case _:
                    raise AssertionError(f"Unexpected fixture request {request}")
        except patcher_core.PatchError as error:
            print(json.dumps({"error": str(error), "key": error.keys[0]}), flush=True)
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
    cases = args.case or CASES
    reference_cases = {name.removeprefix("test_") for name in dir(CheckpointContinuation)
                       if name.startswith("test_")}
    assert set(CASES) <= reference_cases, set(CASES) - reference_cases
    build = ROOT / "build"
    build.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="ckpt-", dir=build) as directory:
        work = Path(directory)
        environment = {**os.environ, "TEMP": str(work), "TMP": str(work),
                       "HOK_APK": "python", "HOK_PIPELINE": "python"}
        def short_directory(*, prefix: str) -> tempfile.TemporaryDirectory:
            # Python 3.12's atomic temp leaf adds a UUID to a long receipt
            # path. Shorten only the fixture's outer directory on Windows.
            assert prefix == "windows-checkpoints-", prefix
            return tempfile.TemporaryDirectory(dir=work, prefix="p")

        suite = unittest.TestSuite(CheckpointContinuation(f"test_{case}") for case in cases)
        with patch.dict(os.environ, environment), patch.object(
            reference_checks, "tempfile", SimpleNamespace(TemporaryDirectory=short_directory)
        ):
            reference = unittest.TextTestRunner(verbosity=2).run(suite)
        if not reference.wasSuccessful():
            raise SystemExit("Python reference scenarios failed")
        fixtures = work / "inputs"
        with patch.dict(os.environ, environment):
            prepare(fixtures)
        failures = []
        for index, case in enumerate(cases):
            result = subprocess.run(
                [str(args.binary.resolve()), case, str(work / str(index)), str(fixtures),
                 str(patcher_core.BUNDLE), sys.executable, str(Path(__file__).resolve())],
                env=environment, timeout=90,
            )
            print(f"{'FAIL' if result.returncode else 'PASS'} {case}", flush=True)
            if result.returncode:
                failures.append(case)
        if failures:
            raise SystemExit(f"{len(failures)}/{len(cases)} Rust checkpoint fixtures failed")
    print(f"{len(cases)} Rust fixtures passed the paired Python checkpoint scenarios")


if __name__ == "__main__":
    main()
