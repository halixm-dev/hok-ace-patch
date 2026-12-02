r"""Check immediate Windows native Stop/Close saves with a stalled fake-phone run.

From the repo root:

    .venv\Scripts\python.exe rust\harness\windows_control_smoke.py <hok_codecs.pyd-or-dll>

The worker stalls in a UI callback. The probe asserts durable acknowledgements
before releasing it and uses a deliberately missing ADB executable.
"""
from __future__ import annotations

import argparse
from importlib.machinery import ExtensionFileLoader
from importlib.util import module_from_spec, spec_from_loader
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from threading import Event, Thread
from types import SimpleNamespace
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "app"))

import patcher_core as core  # noqa: E402
import codec_backend  # noqa: E402


def check(native, base: Path, *, preclaim_stop: bool) -> None:
    work, state = base / "w", base / "s"
    work.mkdir(parents=True)
    store = core.RunStore(state)
    target = {"serial": "fake-control-phone", "android_user": 0, "package": core.PACKAGE}
    with store.claim(work, target) as owner:
        original = owner.authorize("remove", "en")
    intent = work / "sessions" / "run-intent.json"
    before = intent.read_bytes()
    parked, release = Event(), Event()
    outcomes = []

    def event(value: dict) -> None:
        if value["state"] == "continuing":
            parked.set()
            assert release.wait(10), "saver did not return while worker was parked"

    def run(request, callback, register):
        def feed(operation, payload):
            if operation == "control" and release.is_set():
                # End this disposable run before it tries any device access.
                raise core.PatchError("error_close_preserved")
            return callback(operation, payload)

        return native.windows_mobile_run(request, feed, register)

    ui = SimpleNamespace(log=lambda _line: None, run_event=event)
    with patch.object(core, "SETTINGS", state / "settings.json"), patch.object(
        core, "Adb", return_value=SimpleNamespace(exe=str(base / "no-adb.exe"))
    ), patch.object(
        codec_backend, "native_module",
        return_value=SimpleNamespace(windows_mobile_run=run, __file__=native.__file__),
    ), patch.object(core.Patcher, "producer_identity", return_value=None), patch.dict(
        "os.environ", {"HOK_WINDOWS_WORKFLOW": "native"},
    ):
        patcher = core.Patcher(ui, work, recovery_only=True)
        if preclaim_stop:
            assert patcher.request_control(stop=True) is False
            assert intent.read_bytes() == before

        def worker() -> None:
            try:
                patcher.run()
            except BaseException as error:
                outcomes.append(error)

        thread = Thread(target=worker, daemon=True)
        thread.start()
        try:
            assert parked.wait(10), outcomes
            initial = store.load(work)
            assert initial["stop_requested"] is preclaim_stop
            assert initial["continuation"] is not preclaim_stop
            assert initial["revision"] == original["revision"] + int(preclaim_stop)
            assert patcher.request_control(close=True) is True
            closed = store.load(work)
            assert closed == {**initial, "close_preserves_continuation": True,
                              "revision": initial["revision"] + 1}
            assert patcher.request_control(stop=True) is True
            stopped = store.load(work)
            assert stopped == {**closed, "stop_requested": True, "continuation": False,
                               "revision": closed["revision"] + int(not preclaim_stop)}
            assert patcher.request_control(stop=True, close=True) is True
            assert store.load(work) == stopped
            try:
                store.claim(work, target, run_id=original["run_id"])
            except core.SessionError as error:
                assert error.key == "error_run_busy", error
            else:
                raise AssertionError("worker lost its ownership lock")
        finally:
            release.set()
            thread.join(10)
        assert not thread.is_alive(), "worker did not release ownership"
        error, = outcomes
        assert isinstance(error, core.PatchError) and error.keys == ("error_close_preserved",), error
        assert store.load(work) == stopped
        with store.claim(work, target, run_id=original["run_id"]):
            after = intent.read_bytes()
            assert patcher.request_control(stop=True, close=True) is False
            assert intent.read_bytes() == after


def main(extension: Path) -> None:
    loader = ExtensionFileLoader("hok_codecs", str(extension.resolve()))
    spec = spec_from_loader(loader.name, loader)
    native = module_from_spec(spec)
    loader.exec_module(native)
    scratch = ROOT / "build"
    scratch.mkdir(exist_ok=True)
    with TemporaryDirectory(prefix="hc-", dir=scratch) as folder:
        for preclaim in (False, True):
            check(native, Path(folder) / str(int(preclaim)), preclaim_stop=preclaim)
    print("PASS pre-claim false, immediate durable Close/Stop, monotonic flags, released owner false")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("extension", type=Path)
    main(parser.parse_args().extension)
