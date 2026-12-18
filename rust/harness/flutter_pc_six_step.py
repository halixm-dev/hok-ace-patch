"""Compare the Flutter PC controller + hokace-bridge against Python on packages 0 and 10."""
from __future__ import annotations

import argparse
import base64
import hashlib
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "app"))
sys.path.insert(0, str(ROOT / "rust" / "harness"))

import pc_edition as pc  # noqa: E402
from pc_staging_parity import BUILTIN, PLUGINS, PLUGIN_FILES, inventory  # noqa: E402


def _copy_fixture(source: Path, game: Path, originals: Path | None = None) -> None:
    for package in ("0", "10"):
        shutil.copytree(source / BUILTIN / package, game / BUILTIN / package)
        if originals is not None:
            orig_pkg = originals / BUILTIN / package
            if orig_pkg.is_dir():
                for item in orig_pkg.iterdir():
                    if item.is_file():
                        shutil.copyfile(item, game / BUILTIN / package / item.name)
    (game / PLUGINS).mkdir(parents=True)
    for plugin in PLUGIN_FILES:
        shutil.copyfile(source / PLUGINS / plugin, game / PLUGINS / plugin)
    shutil.copyfile(source / "LocalFileList.json", game / "LocalFileList.json")
    (game / "WXQ.exe").touch()


def _hashes(game: Path) -> dict[Path, str]:
    return {path.relative_to(game): sha for path, sha in inventory(game).items()}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--source", type=Path, required=True, help="Installed PC game root (read-only)")
    parser.add_argument(
        "--originals",
        type=Path,
        default=None,
        help="Optional receipt originals folder to overlay onto the disposable copy",
    )
    parser.add_argument(
        "--extension",
        type=Path,
        default=ROOT / "build" / "native" / "hok_codecs.pyd",
        help="Compiled hok_codecs extension for the Python reference run",
    )
    parser.add_argument(
        "--release-dir",
        type=Path,
        default=None,
        help="Optional unpacked Windows release folder containing hokace_bridge.dll and resources/",
    )
    args = parser.parse_args()

    source = args.source.resolve()
    originals = args.originals.resolve() if args.originals is not None else None
    extension = args.extension.resolve()
    extra_env: dict[str, str] = {}
    if args.release_dir is not None:
        rd = args.release_dir.resolve()
        dll = rd / "hokace_bridge.dll"
        res = rd / "resources"
        if not dll.is_file():
            raise SystemExit(f"Release dir missing hokace_bridge.dll: {dll}")
        if not res.is_dir():
            raise SystemExit(f"Release dir missing resources/: {res}")
        extra_env = {
            "HOKACE_BRIDGE_DLL": str(dll),
            "HOK_PC_FIXTURE_RESOURCES": str(res),
        }
    smoke_script = ROOT / "rust" / "harness" / "pc_workflow_smoke.py"

    with TemporaryDirectory(prefix="hokace-flutter-pc-6step-") as folder:
        root = Path(folder)
        py_game, py_work = root / "python" / "game", root / "python" / "work"
        fl_game, fl_work = root / "flutter" / "game", root / "flutter" / "work"
        _copy_fixture(source, py_game, originals)
        _copy_fixture(source, fl_game, originals)
        py_work.mkdir(parents=True)
        fl_work.mkdir(parents=True)

        pristine = _hashes(fl_game)
        installed_en_hashes: dict[Path, str] | None = None
        steps = (
            ("status", "en", True, pc.NOT_INSTALLED),
            ("install", "en", False, pc.INSTALLED),
            ("status", "en", True, pc.INSTALLED),
            ("install", "en", False, pc.INSTALLED),
            ("install", "id", False, pc.INSTALLED),
            ("status", "id", True, pc.INSTALLED),
            ("restore", "id", False, pc.NOT_INSTALLED),
        )

        for idx, (action, language, quick, expected_state) in enumerate(steps, 1):
            proc = subprocess.run(
                [
                    sys.executable,
                    "-u",
                    str(smoke_script),
                    "--job-worker",
                    str(extension),
                    "python",
                    str(py_game),
                    str(py_work),
                    action,
                    language,
                    str(int(quick)),
                ],
                encoding="utf-8",
                errors="replace",
                stdout=subprocess.PIPE,
                check=True,
            )
            py_ans = json.loads(proc.stdout.splitlines()[-1])
            py_saved = next((py_work / "pc").glob("*/state.json"), None)
            py_state = py_saved.read_bytes() if py_saved else None

            fl_out = root / f"flutter_step_{idx}.json"
            fl_env = {
                **os.environ,
                "HOK_PC_FIXTURE_MODE": "step",
                "HOK_PC_FIXTURE_ACTION": action,
                "HOK_PC_FIXTURE_LANG": language,
                "HOK_PC_FIXTURE_QUICK": "1" if quick else "0",
                "HOK_PC_FIXTURE_GAME": str(fl_game),
                "HOK_PC_FIXTURE_WORK": str(fl_work),
                "HOK_PC_FIXTURE_OUT": str(fl_out),
                **extra_env,
            }
            subprocess.run(
                ["flutter.bat", "test", "-r", "expanded", "test/pc_six_step_fixture_test.dart"],
                cwd=str(ROOT / "flutter"),
                env=fl_env,
                check=True,
            )
            fl_step = json.loads(fl_out.read_text(encoding="utf-8"))
            fl_ans = {"result": fl_step["result"], "log": fl_step["log"]}
            fl_state = base64.b64decode(fl_step["state_b64"]) if fl_step["state_b64"] else None

            assert fl_ans == py_ans, f"step {idx} ({action} {language}) mismatch:\nPY: {py_ans}\nFL: {fl_ans}"
            fl_norm = fl_state.replace(b"\r\n", b"\n") if fl_state is not None else None
            py_norm = py_state.replace(b"\r\n", b"\n") if py_state is not None else None
            assert fl_norm == py_norm, (
                f"step {idx} ({action} {language}) state.json differs:\n"
                f"PY: {py_state!r}\nFL: {fl_state!r}"
            )
            assert fl_ans["result"]["state"] == expected_state
            fl_hashes = _hashes(fl_game)
            py_hashes = _hashes(py_game)
            assert fl_hashes == py_hashes, f"step {idx} ({action} {language}) game file hashes differ"
            assert fl_hashes[Path("LocalFileList.json")] == pristine[Path("LocalFileList.json")]
            if idx == 2:
                installed_en_hashes = fl_hashes
            elif idx == 4:
                assert fl_hashes == installed_en_hashes, (
                    "repeat install en changed game file hashes"
                )
            print(f"flutter step {idx} {action} {language}: report, logs, state and game hashes match Python")

        assert _hashes(fl_game) == pristine, "Flutter Restore did not return fixture to pristine hashes"

        # Verify restarted-app pending-file recovery through PcController.
        game_id = pc.engine_hooks.game_id(fl_game)
        receipt_dir = fl_work / "pc" / "receipts" / game_id / "interrupted"
        receipt_dir.mkdir(parents=True, exist_ok=True)
        live = fl_game / "payload"
        backup = fl_game / "payload.ace-old"
        live.write_bytes(b"translated")
        backup.write_bytes(b"original")
        (receipt_dir / "receipt.json").write_text(
            json.dumps({
                "state": "pending",
                "files": [{
                    "relative": "payload",
                    "before": hashlib.sha256(b"original").hexdigest(),
                    "after": hashlib.sha256(b"translated").hexdigest(),
                }],
            }),
            encoding="utf-8",
        )
        rec_env = {
            **os.environ,
            "HOK_PC_FIXTURE_MODE": "recovery",
            **extra_env,
            "HOK_PC_FIXTURE_GAME": str(fl_game),
            "HOK_PC_FIXTURE_WORK": str(fl_work),
        }
        subprocess.run(
            ["flutter.bat", "test", "-r", "expanded", "test/pc_six_step_fixture_test.dart"],
            cwd=str(ROOT / "flutter"),
            env=rec_env,
            check=True,
        )
        assert live.read_bytes() == b"original"
        assert not backup.exists()
        print(
            f"OK: all {len(steps)} steps (including repeat Install) matched Python reference, "
            "restored to pristine hashes, and pending recovery passed"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
