"""Compare the PC job's Python and Rust control flow with a read-only fixture host."""
from __future__ import annotations

import hashlib
import importlib.machinery
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
from unittest.mock import DEFAULT, patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "app"))

import pc_edition as pc  # noqa: E402
import codec_backend  # noqa: E402


def run(native, backend: str, action: str, *, installed: str | None = None,
        current: str = pc.NOT_INSTALLED, language: str = "en", quick: bool = False,
        receipt: bool = False, changed: bool = False, pending: bool = False,
        recovered: bool = False, foreign_scan: bool = False, verify: bool = True):
    trace = []
    files = {"1/1.db": "digest"}
    completed = [{"files": [{"relative": "1/1.db", "after": "digest"}]}]
    state = ({"language": installed, "version": "v1", "files": files} if installed else None)
    reads = 0

    def observe(name, result=None):
        def call(*args, **kwargs):
            trace.append((name, args))
            return result
        return call

    def receipts(_):
        nonlocal reads
        reads += 1
        trace.append(("receipts",))
        return completed if receipt or (action == "install" and reads > 1) else []

    def classify(game, saved, receipts, _observed):
        trace.append(("classify", game, saved, receipts))
        return current

    def matching(game, written, _observed):
        trace.append(("matching", game, written))
        return ([], list(written)) if changed else (list(written), [])

    def engine(action, game, catalog, work):
        trace.append(("engine", action, game, catalog, work))
        counts = {"already_english": 9 if foreign_scan and action == "status" else 0, "translated": 2}
        return {"counts": counts, "message": "engine report"}

    def stage(game, work, code, saved, _log, cycles):
        trace.append(("stage", game, work, code, saved, cycles))
        return SimpleNamespace(catalog=Path("catalog/staged"), patched={"asset": "digest"}, skipped=["bad atlas"])

    class FixtureState(type(Path())):
        def unlink(self, *, missing_ok=False):
            trace.append(("clear_state", self, missing_ok))

    replacements = {
        "resolve": Path, "guard": observe("guard"), "receipts_root": Path,
        "_empty_replacements": observe("empty"), "read_state": observe("read_state", state),
        "_install_receipts": receipts, "_pending": observe("pending", pending),
        "_recover_pending": observe("recover", recovered), "_classify": classify,
        "_matching": matching, "_stage": stage, "_engine": engine,
        "_bundled_catalog": observe("bundled", Path("catalog/bundled")), "_version": lambda: "v1",
        "state_path": lambda *_: FixtureState("work/state.json"),
        "_write_json": observe("write_state"), "_sha256": observe("verify", "digest" if verify else "changed"),
        "_drop_staged": observe("drop"),
    }
    with patch.dict(os.environ, {"HOK_PC_WORKFLOW": backend}), patch.object(
        codec_backend, "native_module", return_value=native
    ), patch.object(pc.engine_hooks, "install"), patch.multiple(pc, **replacements):
        try:
            answer = pc.run(action, Path("game"), Path("work"), language,
                            log=observe("log"), cycle_assets=frozenset({123}), quick_status=quick)
        except pc.PatchError as error:
            return (error.keys, error.values), trace
        answer.pop("seconds")
        return answer, trace


def check_windows_host(native) -> None:
    from wxq_patch import installation

    with TemporaryDirectory(prefix="hokace-pc-host-") as folder:
        work = Path(folder)
        config = work / "local" / "WXQLauncher" / "configs"
        config.mkdir(parents=True)

        def game(root):
            (root / "WXQ_Data" / "Package" / "builtin").mkdir(parents=True)
            (root / "WXQ.exe").touch()
            return root.resolve()

        first = game(work / "first")
        second = game(work / "second" / "Game" / "WXQ")
        remembered = game(work / "remembered")
        unrelated = game(work / "unrelated")
        (config / "launcher.json").write_text(json.dumps({
            "items": ["%HOKACE_PC_TEST_GAME%", str(second.parents[1]), str(first / "WXQ.exe")],
        }), encoding="utf-8")
        (config / "broken.json").write_text("{broken", encoding="utf-8")
        (config / "account.json").write_text(json.dumps([str(unrelated)]), encoding="utf-8")
        settings = work / "settings.json"
        settings.write_text(json.dumps({pc.SETTINGS_KEY: str(remembered / "WXQ.exe")}), encoding="utf-8")
        environment = {
            "LOCALAPPDATA": str(work / "local"), "APPDATA": str(work / "roaming"),
            "PROGRAMDATA": str(work / "program-data"), "HOKACE_PC_TEST_GAME": str(first),
        }
        with patch.dict(os.environ, {**environment, "HOK_PC_WORKFLOW": "python"}), patch.object(
            codec_backend, "native_module", return_value=None
        ):
            expected = pc.find_games(settings)
        assert expected[0] == remembered and first in expected and second in expected
        assert unrelated not in expected
        with patch.dict(os.environ, {**environment, "HOK_PC_WORKFLOW": "native"}), patch.object(
            codec_backend, "native_module", return_value=native
        ), patch.object(installation, "registry_candidates", side_effect=AssertionError("Python registry used")):
            assert pc.find_games(settings) == expected

        probe = work / "WxQNativeGuardProbe.exe"
        shutil.copyfile(Path(os.environ["SystemRoot"]) / "System32" / "ping.exe", probe)
        child = subprocess.Popen([probe, "-n", "20", "127.0.0.1"], creationflags=subprocess.CREATE_NO_WINDOW,
                                 stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            until = time.monotonic() + 5
            while probe.name not in pc.running_processes() and child.poll() is None and time.monotonic() < until:
                time.sleep(0.05)
            with patch.dict(os.environ, {"HOK_PC_WORKFLOW": "python"}), patch.object(
                codec_backend, "native_module", return_value=None
            ):
                assert probe.name in pc.blocking_processes()
            with patch.dict(os.environ, {"HOK_PC_WORKFLOW": "native"}), patch.object(
                codec_backend, "native_module", return_value=native
            ), patch.object(pc.ctypes, "WinDLL", side_effect=AssertionError("Python process snapshot used")):
                assert probe.name in pc.blocking_processes()
            try:
                native.pc_run_native(
                    "restore", first, ROOT / "resources" / "catalog", work,
                    work / "receipts", ROOT / "resources" / "catalog_supplement", print,
                )
            except RuntimeError as error:
                assert str(error).startswith("Close the game before patching: ")
                assert probe.name in str(error)
            else:
                raise AssertionError("the standalone transaction guard accepted a running game")
        finally:
            if child.poll() is None:
                child.terminate()
            child.wait(timeout=5)
        print("Windows host: registry and config discovery, remembered priority and process guard matched")


def check_engine(native, source: Path) -> None:
    from wxq_patch import adaptive

    with TemporaryDirectory(prefix="hokace-pc-engine-") as folder:
        work = Path(folder)
        game = source.resolve()
        receipts = pc.receipts_root(work)
        pc.engine_hooks.install(receipts=receipts)

        def forbidden(*_args, **_kwargs):
            raise AssertionError("native engine used a Python runtime callback")

        for language in ("en", "id"):
            catalog = pc.languages.catalog_dir(pc.BUNDLE, language)
            with patch.dict(os.environ, {"HOK_PC_WORKFLOW": "python"}):
                expected = native.pc_run("status", game, catalog, work)
            with patch.dict(os.environ, {"HOK_PC_WORKFLOW": "native"}), patch.object(
                codec_backend, "native_module", return_value=native
            ), patch.multiple(
                adaptive, run=forbidden, scan=forbidden, receipt_root=forbidden,
                load_catalog=forbidden, _assert_game_stopped=forbidden,
                stage_unity_package=forbidden, query_package_hash=forbidden,
                stage_package_hash_metadata_batch=forbidden,
            ):
                actual = pc._engine("status", game, catalog, work)
            assert expected.pop("seconds") >= 0
            assert actual.pop("seconds") >= 0
            assert actual == expected, (language, expected, actual)
            assert actual["counts"]["translated"] > 0
            assert not any(work.iterdir())
            print(f"Native engine: {language} status matched with Python runtime callbacks disabled")


def check_recovery(native) -> None:
    from wxq_patch import adaptive

    with TemporaryDirectory(prefix="hokace-pc-recovery-") as folder:
        work = Path(folder)
        game = work / "disposable-game"
        game.mkdir()
        live = game / "payload"
        original = game / "payload.ace-old"
        receipts = pc.receipts_root(work)
        pc.engine_hooks.install(receipts=receipts)
        root = Path(adaptive.receipt_root(game))
        receipt = root / "interrupted" / "receipt.json"
        receipt.parent.mkdir(parents=True)
        assert Path(native.pc_receipt_root(receipts, game)) == root
        data = {"state": "pending", "files": [{
            "relative": "payload", "before": hashlib.sha256(b"original").hexdigest(),
            "after": hashlib.sha256(b"translated").hexdigest(),
        }]}

        def restore():
            live.write_bytes(b"translated")
            original.write_bytes(b"original")
            receipt.write_text(json.dumps(data), encoding="utf-8")

        restore()
        assert adaptive.pending_recovery(game)
        assert adaptive.recover_pending(game) == 1
        expected = receipt.read_bytes(), live.read_bytes()
        restore()
        with patch.dict(os.environ, {"HOK_PC_WORKFLOW": "native"}), patch.object(
            codec_backend, "native_module", return_value=native
        ), patch.object(pc, "guard") as guard, patch.multiple(
            adaptive,
            pending_recovery=DEFAULT, recover_pending=DEFAULT, receipt_root=DEFAULT,
        ) as callbacks:
            for callback in callbacks.values():
                callback.side_effect = AssertionError("native recovery used a Python runtime callback")
            assert pc.receipts_root_for(game) == root
            assert pc._pending(game)
            assert pc._recover_pending(game)
            assert not pc._pending(game)
            assert not pc._recover_pending(game)
            guard.assert_called_once_with()
        assert (receipt.read_bytes(), live.read_bytes()) == expected
        assert not original.exists()
        print("Native recovery: restored bytes and receipt matched Python with runtime callbacks disabled")


def load_extension(path: Path):
    loader = importlib.machinery.ExtensionFileLoader("hok_codecs", str(path.resolve()))
    spec = importlib.util.spec_from_loader(loader.name, loader)
    native = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(native)
    return native


def job_worker(extension: Path, backend: str, game: Path, work: Path, action: str,
               language: str, quick: bool):
    """Run a real job in its own process, as the Windows app does."""
    from wxq_patch import adaptive

    native = load_extension(extension)
    log = []

    def forbidden(*_args, **_kwargs):
        raise AssertionError("native job used a Python workflow or runtime callback")

    with patch.dict(os.environ, {"HOK_PC_WORKFLOW": backend}), patch.object(
        codec_backend, "native_module", return_value=native
    ):
        if backend == "python":
            # Keep the launcher's size contract while using the Python workflow and scan.
            with patch.object(adaptive, "run", native.pc_run):
                result = pc.run(action, game, work, language, quick_status=quick, log=log.append)
        else:
            methods = (
                "guard", "read_state", "_install_receipts", "_pending", "_recover_pending",
                "_matching", "_stage", "_engine", "_write_json", "_drop_staged",
            )
            with patch.multiple(pc, **dict.fromkeys(methods, forbidden)), patch.object(
                pc.engine_hooks, "install", forbidden
            ), patch.multiple(adaptive, run=forbidden, scan=forbidden, receipt_root=forbidden):
                result = pc.run(action, game, work, language, quick_status=quick, log=log.append)
    assert result.pop("seconds") >= 0
    print(json.dumps({"result": result, "log": log}))


def check_jobs(extension: Path, source: Path, executable: Path | None = None) -> None:
    """Compare reports, state and live bytes through a disposable Install/Switch/Restore."""
    from pc_staging_parity import BUILTIN, PLUGINS, PLUGIN_FILES, inventory
    from catalog_supplement import _data_dir

    with TemporaryDirectory(prefix="hokace-pc-job-") as folder:
        root = Path(folder)
        cases = {}
        backends = ("python", "native", "standalone") if executable else ("python", "native")
        for name in backends:
            game, work = root / name / "game", root / name / "work"
            for package in ("0", "10"):
                shutil.copytree(source / BUILTIN / package, game / BUILTIN / package)
            (game / PLUGINS).mkdir(parents=True)
            for plugin in PLUGIN_FILES:
                shutil.copyfile(source / PLUGINS / plugin, game / PLUGINS / plugin)
            shutil.copyfile(source / "LocalFileList.json", game / "LocalFileList.json")
            (game / "WXQ.exe").touch()
            work.mkdir()
            cases[name] = game, work

        def hashes(game):
            return {path.relative_to(game): sha for path, sha in inventory(game).items()}

        pristine = hashes(cases["native"][0])
        steps = (
            ("status", "en", True, pc.NOT_INSTALLED),
            ("install", "en", False, pc.INSTALLED),
            ("status", "en", True, pc.INSTALLED),
            ("install", "id", False, pc.INSTALLED),
            ("status", "id", True, pc.INSTALLED),
            ("restore", "id", False, pc.NOT_INSTALLED),
        )
        for action, language, quick, state in steps:
            answers = {}
            for backend, (game, work) in cases.items():
                if backend == "standalone":
                    result = subprocess.run(
                        [str(executable.resolve()), "job", action, str(game), str(pc.BUNDLE),
                         str(work), str(_data_dir()), pc._version(), language,
                         "quick" if quick else "full"],
                        encoding="utf-8", capture_output=True,
                    )
                    assert result.returncode == 0, (action, language, result.stderr)
                    report = json.loads(result.stdout)
                    assert report.pop("seconds") >= 0
                    answer = {"result": report, "log": result.stderr.splitlines()}
                else:
                    result = subprocess.run(
                        [sys.executable, "-u", __file__, "--job-worker", str(extension.resolve()),
                         backend, str(game), str(work), action, language, str(int(quick))],
                        encoding="utf-8", errors="replace", stdout=subprocess.PIPE, check=True,
                    )
                    answer = json.loads(result.stdout.splitlines()[-1])
                saved = next((work / "pc").glob("*/state.json"), None)
                answers[backend] = answer, saved.read_bytes() if saved else None, hashes(game)
            reference = answers["python"]
            for backend in backends[1:]:
                actual = answers[backend]
                assert actual[0] == reference[0], (backend, action, language, reference[0], actual[0])
                assert actual[1:] == reference[1:], (backend, action, language, "state or game bytes differ")
                assert actual[0]["result"]["state"] == state
                assert actual[2][Path("LocalFileList.json")] == pristine[Path("LocalFileList.json")]
                print(f"{backend} job {action} {language}: report, logs, state and game hashes match")
        for backend in backends:
            assert answers[backend][1] is None and answers[backend][2] == pristine


def main(path: Path, source: Path | None = None) -> None:
    native = load_extension(path)
    check_windows_host(native)
    cases = (
        ("pending Check", "status", {"pending": True}),
        ("quick installed Check", "status", {"quick": True, "current": pc.INSTALLED, "installed": "en"}),
        ("partial Check", "status", {"current": pc.PARTLY, "receipt": True}),
        ("quick foreign Check", "status", {"quick": True, "foreign_scan": True}),
        ("full Check", "status", {}),
        ("fresh Install", "install", {}),
        ("post-update Install", "install", {"current": pc.REPLACED}),
        ("repeat Install", "install", {"current": pc.INSTALLED, "installed": "en", "receipt": True}),
        ("language Switch", "install", {"current": pc.INSTALLED, "installed": "en", "language": "id", "receipt": True}),
        ("foreign Install refused", "install", {"foreign_scan": True}),
        ("partial Install refused", "install", {"current": pc.PARTLY, "installed": "en"}),
        ("unverified Install refused", "install", {"verify": False}),
        ("verified Restore", "restore", {"current": pc.INSTALLED, "installed": "en", "receipt": True}),
        ("recovered Restore", "restore", {"recovered": True}),
        ("changed Restore refused", "restore", {"receipt": True, "changed": True}),
        ("missing receipt Restore refused", "restore", {}),
    )
    for name, action, fixture in cases:
        reference = run(native, "python", action, **fixture)
        actual = run(SimpleNamespace(pc_workflow=native.pc_workflow), "native", action, **fixture)
        assert actual == reference, (name, reference, actual)
        print(f"PASS {name}")
    check_recovery(native)
    if source is not None:
        check_engine(native, source)


if __name__ == "__main__":
    if sys.argv[1] == "--job-worker":
        _, _, extension, backend, game, work, action, language, quick = sys.argv
        job_worker(Path(extension), backend, Path(game), Path(work), action, language, quick == "1")
    elif sys.argv[1] == "--jobs":
        check_jobs(Path(sys.argv[2]), Path(sys.argv[3]), Path(sys.argv[4]) if len(sys.argv) > 4 else None)
    else:
        main(Path(sys.argv[1]), Path(sys.argv[2]) if len(sys.argv) > 2 else None)
