"""Verify the 28 paired Windows checkpoint scenarios plus Flutter entry-point continuations."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import uuid
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FLUTTER_DIR = ROOT / "flutter"
VERSION = '{"version":"synthetic"}'
SERIAL = "fixture-phone"


def _run_flutter_checkpoint(
    config: dict[str, object],
    *,
    phone_dir: Path,
    bridge_dll: Path | None = None,
) -> dict[str, object]:
    with tempfile.NamedTemporaryFile(
        mode="w",
        suffix=".json",
        prefix="hok-ckpt-cfg-",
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
            "HOKACE_FIXTURE_PHONE": str(phone_dir),
            "PYTHONPATH": os.pathsep.join((str(ROOT / "app"), str(ROOT / "tools"))),
        }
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


def _file_identity(path: Path) -> dict[str, object]:
    with path.open("rb") as stream:
        return {
            "size": path.stat().st_size,
            "sha256": hashlib.file_digest(stream, "sha256").hexdigest(),
        }


def _inventory_layer(layer: Path) -> dict[str, object]:
    files: dict[str, object] = {}
    dirs: list[str] = []
    for path in sorted(layer.rglob("*")):
        rel = path.relative_to(layer).as_posix()
        if path.is_dir():
            dirs.append(rel)
        else:
            files[rel] = _file_identity(path)
    return {"files": files, "directories": dirs}


def _seed_checkpoint_case(
    base: Path,
    name: str,
    *,
    normal_apk: Path,
    access_apk: Path,
    official_apk: Path,
    producer: dict[str, object],
    remove: bool = False,
    official: bool = False,
    stage: bool = True,
    apply_payload: bool = False,
    corrupt_summary: bool = False,
    stop_requested: bool = False,
    missing_installed_apk: bool = False,
) -> tuple[Path, Path, Path, Path]:
    sys.path[:0] = [
        str(ROOT / "app"),
        str(ROOT / "tools"),
        str(ROOT / "tools" / "research"),
    ]
    import patcher_core
    import pristine_delta
    from check_windows_repatch import ENGLISH, PRISTINE, PRISTINE_SUMMARY, _write
    from patch_session import ApkJournal, RunStore
    from run_artifacts import publish_json
    from windows_checkpoints import Checkpoints, owned_attempt

    case = base / name
    work = case / "work"
    work.mkdir(parents=True)
    state = case / "state"
    phone = case / "phone"
    layer = phone / "layer"
    packages = layer / "packages"
    _write(packages, {**PRISTINE, "1/1.info": VERSION.encode("utf-8")})
    if remove:
        (work / "pristine").mkdir(parents=True)
        pristine_dir = case / "pristine-src"
        translated_dir = case / "translated-src"
        _write(pristine_dir, PRISTINE)
        _write(translated_dir, ENGLISH)
        delta = pristine_delta.make(pristine_dir, translated_dir, fingerprint=False)
        pristine_delta.write(delta, work / "pristine" / "delta.bin")
        _write(packages, ENGLISH)
    (layer / "Watchdog").mkdir(parents=True, exist_ok=True)
    (layer / "Watchdog" / "state").write_bytes(b"fixture watchdog")
    (phone / "mutations").touch()

    installed_src = official_apk if official else normal_apk
    if not missing_installed_apk:
        shutil.copyfile(installed_src, phone / "installed.apk")

    store = RunStore(state)
    target = {"serial": SERIAL, "android_user": 0, "package": patcher_core.PACKAGE}
    owner = store.claim(work, target)
    try:
        owner.authorize("remove" if remove else "translate", "en")
        owner.update(lifecycle="preparing")
        journal = ApkJournal(owner, create=True)
        roles = (
            ("source", official_apk if official else normal_apk),
            ("normal", normal_apk),
            ("access", access_apk),
        )
        apks: dict[str, object] = {}
        for role, src in roles:
            dst = journal.apk(role)
            shutil.copyfile(src, dst)
            apks[role] = patcher_core.apk_tools.apk_identity(dst)
        journal.update(apks=apks)
        publish_json(
            journal.directory / "preparation-source.json",
            {
                "schema": 1,
                "run_id": owner.run_id,
                "target": target,
                "source": apks["source"],
            },
        )
        if official:
            if stop_requested:
                owner.stop()
            return work, phone, state, work / "sessions"

        session = work / "sessions" / str(uuid.uuid4())
        owner.update(children={**owner.record["children"], "data_session": session.name})
        shutil.copytree(packages, session / patcher_core.LAYER)
        shutil.copytree(layer, session / "recovery")
        live = _inventory_layer(layer)
        publish_json(session / "recovery-manifest.json", {**live, "target": target})
        publish_json(
            session / "pull.json",
            {
                "data_version": VERSION,
                "target": target,
                "mode": "full",
                "sha256": {
                    rel.removeprefix("packages/"): info["sha256"]
                    for rel, info in live["files"].items()
                    if rel.startswith("packages/")
                },
            },
        )
        checkpoint = Checkpoints(owner, session)
        checkpoint.publish_snapshot(apks, producer)
        owner.update(lifecycle="snapshot")

        if stage:
            attempt = owned_attempt(owner, session, "build")
            staged_payload = attempt / "payload"
            restored_files: list[str] = []
            if remove:
                restored_files = sorted(PRISTINE.keys())
                _write(staged_payload, PRISTINE)
                summary: dict[str, object] = {"packages": [], "removed": restored_files}
            else:
                _write(staged_payload, ENGLISH)
                summary = dict(PRISTINE_SUMMARY)

            identity = checkpoint.identity(apks, producer)
            committed = attempt / "committed"
            committed.mkdir(parents=True, exist_ok=True)
            shutil.copytree(staged_payload, committed / "payload")
            publish_json(committed / "device_patch_summary.json", summary)

            expected = _inventory_layer(layer)
            for rel, info in _inventory_layer(committed / "payload")["files"].items():
                expected["files"][f"packages/{rel}"] = info
            publish_json(committed / "expected-layer.json", expected)

            artifacts = {
                f"payload/{rel}": info
                for rel, info in _inventory_layer(committed / "payload")["files"].items()
            }
            artifacts["device_patch_summary.json"] = _file_identity(
                committed / "device_patch_summary.json"
            )
            artifacts["expected-layer.json"] = _file_identity(
                committed / "expected-layer.json"
            )
            publish_json(
                committed / "build-receipt.json",
                {
                    "schema": 1,
                    "stage": "staged",
                    "run_id": owner.run_id,
                    "target": target,
                    "identity": identity,
                    "artifacts": artifacts,
                    "references": {"delta": None if remove else "pristine/delta.bin"},
                },
            )
            owner.update(lifecycle="building")
            owner.update(lifecycle="staged")

            if corrupt_summary:
                publish_json(
                    committed / "device_patch_summary.json",
                    {"packages": [], "counts": {"tables": 999}},
                )

            if apply_payload:
                _write(packages, ENGLISH)
                publish_json(
                    session / "file-transaction.json",
                    {
                        "schema": 1,
                        "run_id": owner.run_id,
                        "target": target,
                        "session": session.name,
                        "phase": "payload_verified",
                        "cycle": 0,
                    },
                )
                owner.update(lifecycle="applying")

        if stop_requested:
            owner.stop()
        return work, phone, state, session
    finally:
        owner.close()


def main(binary: Path, release_dir: Path | None = None) -> None:
    # 1. Run all 28 paired Rust-vs-Python checkpoint scenarios on shared hokace-core.
    subprocess.run(
        [
            sys.executable,
            str(ROOT / "rust" / "harness" / "windows_checkpoints_parity.py"),
            str(binary.resolve()),
        ],
        check=True,
    )
    print("28 paired Rust/Python checkpoint scenarios: PASS")

    # 2. Exercise end-to-end continuation scenarios from the Flutter entry point.
    sys.path[:0] = [
        str(ROOT / "app"),
        str(ROOT / "tools" / "research"),
        str(ROOT / "rust" / "harness"),
    ]
    from check_windows_recovery import signed_fixture
    from patch_session import RunStore
    from run_artifacts import read_record
    from windows_workflow_smoke import build_fake_adb

    vectors = read_record(ROOT / "rust/hokace/core/fixtures/run_artifacts/vectors.json")
    producer = vectors["receipt"]["identity"]["producer"]
    producer_json = json.dumps(producer)

    with tempfile.TemporaryDirectory(prefix="fckpt-") as temporary:
        base = Path(temporary).resolve()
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

        def run_checkpoint(
            config: dict[str, object],
            *,
            phone_dir: Path,
        ) -> dict[str, object]:
            return _run_flutter_checkpoint(
                config,
                phone_dir=phone_dir,
                bridge_dll=bridge_dll,
            )
        bundle = build_fake_adb(base)
        adb_exe = bundle / "adb" / "adb.exe"

        normal_apk = base / "normal.apk"
        access_apk = base / "access.apk"
        official_apk = base / "official.apk"
        for target_apk, debug, official in (
            (normal_apk, False, False),
            (access_apk, True, False),
            (official_apk, False, True),
        ):
            shutil.copyfile(
                signed_fixture(base, debug=debug, official=official),
                target_apk,
            )

        # Case A: official setup with signed output -> prompts SetupConsent; decline cancels cleanly.
        w_off, p_off, s_off, _ = _seed_checkpoint_case(
            base,
            "official-consent",
            normal_apk=normal_apk,
            access_apk=access_apk,
            official_apk=official_apk,
            producer=producer,
            official=True,
            stage=False,
        )
        res_off = run_checkpoint(
            {
                "mode": "recover",
                "state_dir": str(s_off),
                "work_dir": str(w_off),
                "resources_dir": str(resources_dir),
                "adb_path": str(adb_exe),
                "producer_json": producer_json,
                "free_space_override_bytes": 16 * 1024**3,
                "approve_setup": False,
            },
            phone_dir=p_off,
        )
        assert res_off["result_kind"] == "cancelled", res_off
        assert (p_off / "mutations").read_text(encoding="utf-8").splitlines() == []
        print("Flutter checkpoint (official consent declined): PASS")

        # Case B: stop before official setup -> keeps original APK and cancels without prompting.
        w_stop_off, p_stop_off, s_stop_off, _ = _seed_checkpoint_case(
            base,
            "stop-official",
            normal_apk=normal_apk,
            access_apk=access_apk,
            official_apk=official_apk,
            producer=producer,
            official=True,
            stage=False,
            stop_requested=True,
        )
        res_stop_off = run_checkpoint(
            {
                "mode": "recover",
                "state_dir": str(s_stop_off),
                "work_dir": str(w_stop_off),
                "resources_dir": str(resources_dir),
                "adb_path": str(adb_exe),
                "producer_json": producer_json,
                "free_space_override_bytes": 16 * 1024**3,
                "approve_setup": False,
            },
            phone_dir=p_stop_off,
        )
        assert res_stop_off["result_kind"] == "cancelled", res_stop_off
        saved_stop_off = RunStore(s_stop_off).load(w_stop_off)
        assert saved_stop_off["lifecycle"] == "cancelled", saved_stop_off
        assert (p_stop_off / "mutations").read_text(encoding="utf-8").splitlines() == []
        print("Flutter checkpoint (stop before official setup): PASS")

        # Case C: stop with unknown installed APK bytes -> never resolves, lifecycle=attention.
        w_unk, p_unk, s_unk, _ = _seed_checkpoint_case(
            base,
            "stop-unknown-apk",
            normal_apk=normal_apk,
            access_apk=access_apk,
            official_apk=official_apk,
            producer=producer,
            stage=False,
            stop_requested=True,
            missing_installed_apk=True,
        )
        res_unk = run_checkpoint(
            {
                "mode": "recover",
                "state_dir": str(s_unk),
                "work_dir": str(w_unk),
                "resources_dir": str(resources_dir),
                "adb_path": str(adb_exe),
                "producer_json": producer_json,
                "free_space_override_bytes": 16 * 1024**3,
            },
            phone_dir=p_unk,
        )
        assert res_unk["result_kind"] == "failed", res_unk
        saved_unk = RunStore(s_unk).load(w_unk)
        assert saved_unk["lifecycle"] == "attention", saved_unk
        assert saved_unk["stop_requested"] is True, saved_unk
        print("Flutter checkpoint (stop with unknown installed bytes): PASS")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "binary",
        type=Path,
        help="Path to compiled check_windows_checkpoints.exe",
    )
    parser.add_argument(
        "--release-dir",
        type=Path,
        default=None,
        help="Optional unpacked Windows release folder containing hokace_bridge.dll and resources/",
    )
    args = parser.parse_args()
    main(args.binary, args.release_dir)
