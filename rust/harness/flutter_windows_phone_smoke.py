"""Run the fake-ADB Windows phone smoke from the Flutter entry point and compare with Python."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from zipfile import ZipFile


ROOT = Path(__file__).resolve().parents[2]
FLUTTER_DIR = ROOT / "flutter"
PACKAGE_FILE = "packages/1/1.info"
SHARD_FILE = "packages/1/1_0.db"


def _file_identity(path: Path) -> dict[str, object]:
    with path.open("rb") as stream:
        return {
            "size": path.stat().st_size,
            "sha256": hashlib.file_digest(stream, "sha256").hexdigest(),
        }


def _run_flutter_smoke(
    config: dict[str, object],
    *,
    phone_dir: Path | None = None,
    connect_once: Path | None = None,
    bridge_dll: Path | None = None,
) -> dict[str, object]:
    with tempfile.NamedTemporaryFile(
        mode="w",
        suffix=".json",
        prefix="hok-usb-cfg-",
        delete=False,
        encoding="utf-8",
    ) as cfg_file:
        cfg_path = Path(cfg_file.name)
    out_path = cfg_path.with_suffix(".out.json")
    try:
        payload = {**config, "output_json": str(out_path)}
        cfg_path.write_text(json.dumps(payload), encoding="utf-8")
        env = {
            **os.environ,
            "HOK_USB_SMOKE_CONFIG": str(cfg_path),
            "PYTHONPATH": os.pathsep.join((str(ROOT / "app"), str(ROOT / "tools"))),
        }
        if phone_dir is not None:
            env["HOKACE_FIXTURE_PHONE"] = str(phone_dir)
        if connect_once is not None:
            env["HOKACE_FIXTURE_CONNECT_ONCE"] = str(connect_once)
        if bridge_dll is not None:
            env["HOKACE_BRIDGE_DLL"] = str(bridge_dll)
        subprocess.run(
            ["flutter.bat", "test", "test/windows_phone_smoke_test.dart"],
            cwd=FLUTTER_DIR,
            env=env,
            check=True,
        )
        return json.loads(out_path.read_text(encoding="utf-8"))
    finally:
        cfg_path.unlink(missing_ok=True)
        out_path.unlink(missing_ok=True)


def main(
    extension: Path,
    game: Path | None,
    originals: Path | None,
    release_dir: Path | None = None,
) -> None:
    sys.path.insert(0, str(ROOT / "app"))
    sys.path.insert(0, str(ROOT / "tools" / "research"))
    sys.path.insert(0, str(ROOT / "rust" / "harness"))
    import apk_tools
    import patcher_core
    import pristine_delta
    from axml_set_debuggable import patch as set_debuggable
    from check_windows_recovery import signed_fixture
    from run_artifacts import verify_receipt
    from windows_workflow_smoke import SERIAL, build_fake_adb

    # Build a synthetic normal APK and official-signed APK with no external phone needed.
    with tempfile.TemporaryDirectory(prefix="fwp-") as temporary:
        base = Path(temporary)
        resources_dir = ROOT / "resources"
        bridge_dll: Path | None = None
        if release_dir is not None:
            rd = release_dir.resolve()
            dll = rd / "hokace_bridge.dll"
            res = rd / "resources"
            if not dll.is_file():
                raise SystemExit(f"Release dir missing hokace_bridge.dll: {dll}")
            if not res.is_dir():
                raise SystemExit(f"Release dir missing resources/: {res}")
            bridge_dll = dll
            resources_dir = res

        def run_smoke(
            config: dict[str, object],
            *,
            phone_dir: Path | None = None,
            connect_once: Path | None = None,
        ) -> dict[str, object]:
            return _run_flutter_smoke(
                config,
                phone_dir=phone_dir,
                connect_once=connect_once,
                bridge_dll=bridge_dll,
            )
        bundle = build_fake_adb(base)
        adb_exe = bundle / "adb" / "adb.exe"

        effective_game: Path | None = game
        if effective_game is not None and not (effective_game / "1" / "1_0.db").is_file():
            if originals is None:
                effective_game = None
            else:
                pkg1_dir = base / "pkg1-fixture"
                (pkg1_dir / "1").mkdir(parents=True)
                shutil.copyfile(effective_game / "1" / "1.info", pkg1_dir / "1" / "1.info")
                for fname in ("1.db", "1_0.db"):
                    shutil.copyfile(originals / "1" / fname, pkg1_dir / "1" / fname)
                effective_game = pkg1_dir

        unsigned = base / "fixture-unsigned.apk"
        normal_apk = base / "fixture-normal.apk"
        official_apk = signed_fixture(base, debug=False, official=True)
        manifest = set_debuggable(patcher_core.apk_manifest(official_apk), debuggable=False)
        with ZipFile(official_apk) as src, ZipFile(unsigned, "w") as dst:
            for item in src.infolist():
                if item.filename == "AndroidManifest.xml":
                    dst.writestr("AndroidManifest.xml", manifest)
                elif not item.filename.startswith("META-INF/"):
                    dst.writestr(item, src.read(item.filename))
        key_der = (patcher_core.BUNDLE / "key" / "key.pk8").read_bytes()
        cert_der = (patcher_core.BUNDLE / "key" / "cert.der").read_bytes()
        apk_tools.sign_v2(unsigned, normal_apk, key_der, cert_der)

        # 1. Run Python reference smoke first for parity baseline.
        baseline_cmd = [
            sys.executable,
            str(ROOT / "rust" / "harness" / "windows_workflow_smoke.py"),
            str(extension),
            str(normal_apk),
        ]
        if effective_game is not None:
            baseline_cmd.append(str(effective_game))
        subprocess.run(baseline_cmd, check=True)
        print("Python windows_workflow_smoke.py baseline: PASS")

        producer_file = {"size": 1, "sha256": "1" * 64}
        producer_json = json.dumps(
            {
                "schema": 1,
                "complete": True,
                "kind": "windows-frozen",
                "components": {
                    "executable": producer_file,
                    "bundle": {"manifest_key": "2" * 64, "files": 1},
                    "native": {"module": producer_file},
                },
            }
        )

        # 2. Guard 1: recoveryOnly with no pending runs -> nothing_to_recover, no ADB.
        g1_work = base / "g1-work"
        g1_work.mkdir()
        g1_state = base / "g1-state"
        res1 = run_smoke(
            {
                "mode": "run",
                "state_dir": str(g1_state),
                "work_dir": str(g1_work),
                "resources_dir": str(resources_dir),
                "adb_path": str(base / "no-adb.exe"),
                "recovery_only": True,
            }
        )
        assert res1["result_kind"] is None, res1
        assert ["nothing_to_recover", "none"] in res1["phases"], res1
        assert not (g1_work / "sessions" / "run-intent.json").exists()
        print("Flutter Guard 1 (empty recoveryOnly): PASS")

        # 3. Guard 2: Low disk space before claiming fresh run -> error_work_dir_full (0.1).
        res2 = run_smoke(
            {
                "mode": "run",
                "state_dir": str(g1_state),
                "work_dir": str(g1_work),
                "resources_dir": str(resources_dir),
                "adb_path": str(base / "no-adb.exe"),
                "free_space_override_bytes": 107374182,
            }
        )
        assert res2["error_keys"] == ["error_work_dir_full"], res2
        assert res2["error_values"]["free"] == "0.1", res2
        assert not (g1_work / "sessions" / "run-intent.json").exists()
        print("Flutter Guard 2 (low disk space before claim): PASS")

        # 4. Guard 3: Unauthorized legacy pending file -> error_run_pending.
        pending = g1_work / "sessions" / "legacy" / "delta.pending.bin"
        pending.parent.mkdir(parents=True)
        pending.write_bytes(b"legacy pending data")
        res3 = run_smoke(
            {
                "mode": "run",
                "state_dir": str(g1_state),
                "work_dir": str(g1_work),
                "resources_dir": str(resources_dir),
                "adb_path": str(base / "no-adb.exe"),
                "recovery_only": True,
            }
        )
        assert res3["error_keys"] == ["error_run_pending"], res3
        assert pending.read_bytes() == b"legacy pending data"
        pending.unlink()
        print("Flutter Guard 3 (unauthorized pending run): PASS")

        # 5. Guard 4: Held Stop lock -> error_run_busy, saved record untouched.
        store = patcher_core.RunStore(g1_state)
        target = {"serial": SERIAL, "android_user": 0, "package": patcher_core.PACKAGE}
        with store.claim(g1_work, target) as owner:
            owner.authorize("remove", "en")
            owner.stop()
            before = store.load(g1_work)
            res4 = run_smoke(
                {
                    "mode": "run",
                    "state_dir": str(g1_state),
                    "work_dir": str(g1_work),
                    "resources_dir": str(resources_dir),
                    "adb_path": str(base / "no-adb.exe"),
                    "recovery_only": True,
                }
            )
            assert res4["error_keys"] == ["error_run_busy"], res4
            assert store.load(g1_work) == before
        print("Flutter Guard 4 (held Stop request lock): PASS")

        # 6. Guard 5: Wrong phone on first probe + low space -> waits for saved phone then refuses.
        g5_work = base / "g5-work"
        g5_work.mkdir()
        g5_state = base / "g5-state"
        g5_store = patcher_core.RunStore(g5_state)
        with g5_store.claim(g5_work, target) as owner:
            owner.authorize("translate", "en")
        res5 = run_smoke(
            {
                "mode": "run",
                "state_dir": str(g5_state),
                "work_dir": str(g5_work),
                "resources_dir": str(resources_dir),
                "adb_path": str(adb_exe),
                "free_space_override_bytes": 107374182,
            },
            connect_once=base / "first-probe",
        )
        assert res5["error_keys"] == ["error_work_dir_full"], res5
        assert res5["error_values"]["free"] == "0.1", res5
        assert res5["phases"][:2] == [
            ["continuing", "reconcile"],
            ["waiting", "connect_saved_phone"],
        ], res5
        saved5 = g5_store.load(g5_work)
        assert saved5["lifecycle"] == "preparing", saved5
        assert saved5["children"] == {}, saved5
        print("Flutter Guard 5 (waits for saved phone, rechecks space): PASS")

        # Prepare pristine/translated delta for Remove cases.
        original = b"fixture pristine shard"
        translated = b"fixture rewritten shard"
        pristine_dir = base / "pristine-fixture"
        staged_dir = base / "translated-fixture"
        for layer, data in ((pristine_dir, original), (staged_dir, translated)):
            (layer / "1").mkdir(parents=True)
            (layer / "1" / "1_0.db").write_bytes(data)
        delta = pristine_delta.make(pristine_dir, staged_dir)

        def setup_phone_case(name: str, *, remove: bool, official: bool = False) -> tuple[Path, Path, Path]:
            case = base / name
            work, phone, state = case / "w", case / "phone", case / "state"
            (work / "pristine").mkdir(parents=True)
            packages = phone / "layer" / "packages"
            (packages / "1").mkdir(parents=True)
            if remove:
                pristine_delta.write(delta, work / "pristine" / "delta.bin")
                (phone / "layer" / PACKAGE_FILE).write_bytes(b'{"version":"fixture"}')
                (packages / "1" / "1.db").write_bytes(b"fixture index")
                (phone / "layer" / SHARD_FILE).write_bytes(translated)
            else:
                for fname in ("1.db", "1_0.db", "1.info"):
                    if effective_game is not None:
                        shutil.copyfile(effective_game / "1" / fname, packages / "1" / fname)
                    else:
                        (packages / "1" / fname).write_bytes(b"fixture")
            (phone / "layer" / "Watchdog").mkdir()
            (phone / "layer" / "Watchdog" / "state").write_bytes(b"fixture watchdog")
            shutil.copyfile(official_apk if official else normal_apk, phone / "installed.apk")
            (phone / "mutations").touch()
            return work, phone, state

        # 7. Remove uninterrupted.
        w_rem, p_rem, s_rem = setup_phone_case("fl-rem", remove=True)
        res_rem = run_smoke(
            {
                "mode": "run",
                "state_dir": str(s_rem),
                "work_dir": str(w_rem),
                "resources_dir": str(resources_dir),
                "adb_path": str(adb_exe),
                "producer_json": producer_json,
                "free_space_override_bytes": 16 * 1024**3,
                "remove": True,
            },
            phone_dir=p_rem,
        )
        assert res_rem["result_kind"] == "removed", res_rem
        assert res_rem["removed_count"] == 1, res_rem
        saved_rem = patcher_core.RunStore(s_rem).load(w_rem)
        assert saved_rem["lifecycle"] == "finalized", saved_rem
        assert (p_rem / "layer" / SHARD_FILE).read_bytes() == original
        assert not (w_rem / "pristine" / "delta.bin").exists()
        assert not (p_rem / "layer" / "Watchdog" / "state").exists()
        session_rem = w_rem / "sessions" / saved_rem["children"]["data_session"]
        completion_rem = json.loads((session_rem / "completion-receipt.json").read_text(encoding="utf-8"))
        assert completion_rem["outcome"] == "verified_complete"
        build_rem = session_rem / "build-attempts" / saved_rem["children"]["build_attempt"] / "committed"
        assert verify_receipt(build_rem, stage="staged")["run_id"] == saved_rem["run_id"]
        print("Flutter Remove (uninterrupted): PASS")

        # 8. Remove + Stop safely.
        w_stop, p_stop, s_stop = setup_phone_case("fl-stop", remove=True)
        res_stop = run_smoke(
            {
                "mode": "run",
                "state_dir": str(s_stop),
                "work_dir": str(w_stop),
                "resources_dir": str(resources_dir),
                "adb_path": str(adb_exe),
                "producer_json": producer_json,
                "free_space_override_bytes": 16 * 1024**3,
                "remove": True,
                "control_on_pull_done": "stop",
            },
            phone_dir=p_stop,
        )
        assert res_stop["result_kind"] == "cancelled", res_stop
        saved_stop = patcher_core.RunStore(s_stop).load(w_stop)
        assert saved_stop["lifecycle"] == "cancelled", saved_stop
        assert saved_stop["stop_requested"] is True, saved_stop
        assert (p_stop / "layer" / SHARD_FILE).read_bytes() == translated
        assert (p_stop / "mutations").read_text(encoding="utf-8").splitlines() == ["access", "normal"]
        assert (w_stop / "pristine" / "delta.bin").exists()
        assert (p_stop / "layer" / "Watchdog" / "state").read_bytes() == b"fixture watchdog"
        print("Flutter Remove (Stop safely): PASS")

        # 9. Remove + Close, then recover after simulated restart.
        w_close, p_close, s_close = setup_phone_case("fl-close", remove=True)
        res_close = run_smoke(
            {
                "mode": "close_then_recover",
                "state_dir": str(s_close),
                "work_dir": str(w_close),
                "resources_dir": str(resources_dir),
                "adb_path": str(adb_exe),
                "producer_json": producer_json,
                "free_space_override_bytes": 16 * 1024**3,
                "remove": True,
                "control_on_pull_done": "close",
            },
            phone_dir=p_close,
        )
        assert res_close["result_kind"] == "removed", res_close
        assert res_close["removed_count"] == 1, res_close
        saved_close = patcher_core.RunStore(s_close).load(w_close)
        assert saved_close["lifecycle"] == "finalized", saved_close
        assert saved_close["close_preserves_continuation"] is True, saved_close
        assert (p_close / "layer" / SHARD_FILE).read_bytes() == original
        assert not (w_close / "pristine" / "delta.bin").exists()
        assert not (p_close / "layer" / "Watchdog" / "state").exists()
        print("Flutter Remove (Close + restart recovery): PASS")

        # 10. Install (package 1) when a mobile package 1 dump is available.
        if effective_game is not None:
            w_inst, p_inst, s_inst = setup_phone_case("fl-inst", remove=False)
            res_inst = run_smoke(
                {
                    "mode": "run",
                    "state_dir": str(s_inst),
                    "work_dir": str(w_inst),
                    "resources_dir": str(resources_dir),
                    "adb_path": str(adb_exe),
                    "producer_json": producer_json,
                    "free_space_override_bytes": 16 * 1024**3,
                    "remove": False,
                },
                phone_dir=p_inst,
            )
            assert res_inst["result_kind"] == "added", res_inst
            assert res_inst["added_counts"]["text_tables"] > 0, res_inst
            saved_inst = patcher_core.RunStore(s_inst).load(w_inst)
            assert saved_inst["lifecycle"] == "finalized", saved_inst
            assert (w_inst / "pristine" / "delta.bin").exists()
            assert not (p_inst / "layer" / "Watchdog" / "state").exists()
            print("Flutter Install (package 1): PASS")

        # 11. Operator prompt: SetupConsent declined -> cancels cleanly.
        w_decl, p_decl, s_decl = setup_phone_case("fl-consent-decline", remove=False, official=True)
        res_decl = run_smoke(
            {
                "mode": "run",
                "state_dir": str(s_decl),
                "work_dir": str(w_decl),
                "resources_dir": str(resources_dir),
                "adb_path": str(adb_exe),
                "producer_json": producer_json,
                "free_space_override_bytes": 16 * 1024**3,
                "remove": False,
                "approve_setup": False,
            },
            phone_dir=p_decl,
        )
        assert res_decl["result_kind"] == "cancelled", res_decl
        assert (p_decl / "mutations").read_text(encoding="utf-8").splitlines() == []
        print("Flutter Operator Prompt (SetupConsent declined): PASS")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--extension",
        type=Path,
        default=ROOT / "build" / "native" / "hok_codecs.pyd",
    )
    parser.add_argument("--game", type=Path, default=None, help="optional read-only mobile packages root containing 1/")
    parser.add_argument(
        "--originals",
        type=Path,
        default=None,
        help="optional pristine Package/builtin root supplying 1/1.db and 1/1_0.db",
    )
    parser.add_argument(
        "--release-dir",
        type=Path,
        default=None,
        help="optional unpacked Windows release folder containing hokace_bridge.dll and resources/",
    )
    args = parser.parse_args()
    main(args.extension, args.game, args.originals, args.release_dir)
