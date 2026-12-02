"""Run the Windows controls reference suite and replay its core seams offline."""

from __future__ import annotations

import argparse
from contextlib import redirect_stdout
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "app"), str(ROOT / "tools"), str(ROOT / "tools/research")]

UI_ONLY = {
    "test_cancelled_download_wait_cannot_answer_close_as_ready",
    "test_cancelled_ui_wait_persists_stop_without_control_save_thread",
    "test_failed_control_save_cannot_acknowledge_stopping_or_close",
    "test_pump_preserves_measured_bytes_and_operation_detail",
    "test_recover_button_dispatches_recovery_only",
    "test_repeat_close_queues_one_control_and_never_kills_shared_adb",
    "test_same_app_retry_keeps_unsaved_stop_before_replacement_worker",
    "test_startup_idle_without_saved_authorization_never_dispatches",
    "test_ui_callback_exception_releases_waiter",
    "test_worker_cannot_upgrade_unverified_return_to_success",
    "test_worker_reports_nothing_to_recover_not_success",
}


def serve(scenario: str) -> None:
    """Expose the reference fixture's fake ADB, and arm cuts at actual writes."""
    output = sys.stdout
    with redirect_stdout(sys.stderr):
        from check_windows_checkpoints import CheckpointContinuation
        from patcher_core import PatchError

        case = CheckpointContinuation("test_snapshot_reopen_has_zero_transfer_and_one_build")

        def send(value: dict) -> None:
            print(json.dumps(value), file=output, flush=True)

        try:
            case.setUp()
            if scenario in {"close_after_rename", "stop_on_normal", "stop_after_finalize"}:
                case.stage()
            hit = case.adb.faults.hit
            signal = None

            def observe_rename(name: str) -> None:
                nonlocal signal
                hit(name)
                if name == "after_rename" and scenario == "close_after_rename":
                    signal = "close"

            case.adb.faults.hit = observe_rename
            data = dict(work=str(case.work), state=str(case.base / "state"),
                        phone=str(case.phone), session=str(case.session),
                        target=case.target, run_id=case.owner.run_id, producer=case.producer)
            normal = case.journal.apk("normal").read_bytes()
            case.owner.close()
            send(data)
            cut_seen = False
            for line in sys.stdin:
                request = json.loads(line)
                if request.get("op") == "audit":
                    send({"debuggable": case.adb.installed_identity()["debuggable"],
                          "tars": case.adb.tars, "cut_seen": cut_seen})
                    continue
                args = request["args"]
                if args[:1] == ["-s"]:
                    assert args[1] == case.adb.serial, args
                    args = args[2:]
                signal = None
                try:
                    if args[0] == "shell":
                        result = case.adb.shell(args[1])
                    elif args[0] == "exec-out":
                        result = case.adb.exec_out(args[1])
                    else:
                        result = case.adb.run(*args)
                        if (args[0] == "install" and scenario == "stop_on_normal"
                                and Path(args[-1]).read_bytes() == normal):
                            signal = "stop"
                    response = {"success": True, "stdout": result}
                except PatchError as error:
                    response = {"success": False, "stderr": str(error)}
                if signal and not cut_seen:
                    response["control"] = signal
                    cut_seen = True
                send(response)
        finally:
            case.doCleanups()


def main(binary: Path, extension: Path | None) -> None:
    build = ROOT / "build"
    build.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="controls-", dir=build) as directory:
        work = Path(directory).resolve()
        # Reference transaction attempts use several UUID path components.
        # Keep their temp parent short enough for ordinary Windows path APIs.
        environment = {**os.environ, "TEMP": str(build), "TMP": str(build),
                       "PYTHONDONTWRITEBYTECODE": "1", "PYTHONUTF8": "1",
                       "HOK_WINDOWS_WORKFLOW": "python", "HOK_APK": "python"}
        reference = ROOT / "tools/research/check_windows_controls.py"
        subprocess.run([sys.executable, reference, "-v"], env=environment, check=True)
        command = [binary.resolve(), sys.executable, Path(__file__).resolve(),
                   work, ROOT / "resources"]
        passed = set()
        with subprocess.Popen(command, env=environment, text=True, stdout=subprocess.PIPE) as replay:
            assert replay.stdout is not None
            for line in replay.stdout:
                print(line, end="", flush=True)
                if line.startswith("PASS "):
                    passed.add(line.rstrip().removeprefix("PASS "))
            if status := replay.wait():
                raise subprocess.CalledProcessError(status, command)
        from check_windows_controls import WindowsControlRecovery, WindowsControls, WindowsRecoveryOnly

        reference_cases = {name for suite in (WindowsControlRecovery, WindowsControls,
                                              WindowsRecoveryOnly)
                           for name in dir(suite) if name.startswith("test_")}
        if passed != reference_cases - UI_ONLY:
            raise AssertionError(f"Windows controls coverage changed: {passed ^ (reference_cases - UI_ONLY)}")
        if extension:
            subprocess.run([sys.executable, ROOT / "rust/harness/windows_control_smoke.py",
                            extension.resolve()], env=environment, check=True)
        print(f"{len(passed)} Rust controls cases passed matching Python assertions. "
              f"{len(UI_ONLY)} Tk-controller cases stayed in the Python suite.")
        print("Coverage differences: the resolved-run case resolves before Rust discovery; "
              "the Python test injects a stale discovery result. The retry fault enters at "
              "Rust's work-directory host seam. The Rust build cut fires at the first "
              "production build progress callback. The Python test cuts after its synthetic "
              "builder returns. Rust returns a stopped_consistent receipt when already "
              "finalized; the app maps that receipt to cancellation. All phones and APKs "
              "are synthetic. No Tk window or real ADB process is opened.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, nargs="?")
    parser.add_argument("--extension", type=Path)
    parser.add_argument("--serve", metavar="SCENARIO")
    args = parser.parse_args()
    if args.serve:
        serve(args.serve)
    elif args.binary:
        main(args.binary, args.extension)
    else:
        parser.error("the Rust checker binary is required")
