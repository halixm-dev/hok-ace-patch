"""Compare the native asset-restore check with Python on an offline package fixture."""
from __future__ import annotations

import argparse
import dataclasses
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zlib

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / name) for name in (
    "tools", "tools/research", "android/app/src/main/python", "resources/runtime",
)]

import android_bridge as bridge  # noqa: E402
import asset_fingerprints as af  # noqa: E402
import pristine_delta as delta  # noqa: E402
from check_asset_restore import merge_chinese_asset  # noqa: E402


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def synthetic_stage(pristine: Path, staged: Path) -> None:
    from device_extensions import WRITABLE_COMPRESSION, write_assets
    from engine_hooks import install_btree_slot_map
    from qts_relocate import read_raw
    from wxq_patch.qtsvfs import QtsPackage

    install_btree_slot_map()
    shutil.copytree(pristine, staged)
    package = QtsPackage(pristine)
    slots = package.build_slot_map()
    written = []
    for file_hash, entry in sorted(package.entries.items()):
        if entry.compression not in WRITABLE_COMPRESSION or len(slots.get(file_hash, ())) != 1:
            continue
        raw = read_raw(package, slots, file_hash)
        if raw and len(raw) > 64:
            changed = bytes(byte ^ 0x21 for byte in raw[:32]) + raw[32:]
            result, _ = write_assets(staged, {file_hash: changed})
            written.extend(result)
        if len(written) >= 3:
            break
    assert len(written) == 3, written


def fixture(root: Path, pristine: Path, staged: Path | None, packages: list[str]):
    from engine_hooks import install_btree_slot_map

    install_btree_slot_map()
    for name in ("pristine", "staged", "keep", "engine"):
        (root / name).mkdir()
    (root / "engine/identity.txt").write_bytes(b"asset restore fixture")
    for package in packages:
        if not package.isascii() or not package.isdecimal():
            raise ValueError(f"expected a numeric package ID: {package}")
        shutil.copytree(pristine / package, root / "pristine" / package)
        if staged:
            shutil.copytree(staged / package, root / "staged" / package)
        else:
            synthetic_stage(root / "pristine" / package, root / "staged" / package)
    record = delta.make(root / "pristine", root / "staged", info={"check": "restore"}, fingerprint=True)
    assert set(record.assets) == set(packages), (list(record.assets), packages)
    mixed = root / "session/snapshot/packages"
    shutil.copytree(root / "staged", mixed)
    merged = {package: merge_chinese_asset(mixed / package, record.assets[package]) for package in packages}
    files = {f"packages/{name}": {"bytes": (mixed / name).stat().st_size, "sha256": delta.sha256_file(mixed / name)}
             for name in delta.package_files(mixed)}
    manifest = {"schema": 1, "files": files, "directories": []}
    (root / "session/snapshot/manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
    delta.write(record, root / "keep" / delta.DELTA_NAME)
    delta.record_staged_hashes(root / "keep" / delta.STAGED_HASHES_NAME, record.staged_hashes)
    return record, manifest, merged


def cache_steps(root: Path, record, manifest: dict, report, package: str) -> list[dict]:
    session, keep, engine = (root / name for name in ("session", "keep", "engine"))
    trial = session / bridge.RESTORE_TRIAL
    marker = keep / bridge.RESTORE_REFUSED_NAME
    bridge._forget_mixed_decisions()
    steps = []
    keys = ("computed", "reused", "recorded", "invalidated", "restores", "copied_bytes")
    for step in ("first", "reuse", "marker", "restart"):
        if step == "marker":
            marker.write_text(json.dumps({"packages": [package]}), encoding="utf-8")
        if step == "restart":
            marker.unlink()
            bridge._forget_mixed_decisions()
        before = dict(bridge.MIXED_DECISION_STATS)
        evidence = bridge._mixed_evidence(engine, session, keep, manifest)
        proof = bridge._mixed_proof(evidence, report)
        kept = bridge._kept_decision(evidence, proof)
        if kept is not None:
            bridge._count("reused")
            refused = kept["refused"]
        else:
            try:
                accepted, taken, refused, failed = bridge._decide_mixed(
                    session / "snapshot/packages", record, report, keep, trial,
                )
            finally:
                shutil.rmtree(trial, ignore_errors=True)
            after = bridge._mixed_evidence(engine, session, keep, manifest) if proof else None
            bridge._record_decision(evidence, proof, after, accepted, taken, refused, failed)
        steps.append({"step": step, "refused": refused,
                      **{key: int(bridge.MIXED_DECISION_STATS[key] - before[key]) for key in keys}})
    fresh, reused, invalidated, restarted = steps
    assert fresh["recorded"] == 1 and fresh["restores"] > 0, steps
    assert reused["reused"] == 1 and reused["restores"] == reused["copied_bytes"] == reused["computed"] == 0, steps
    assert reused["refused"] == fresh["refused"] == restarted["refused"], steps
    assert invalidated["invalidated"] == 1 and package in invalidated["refused"], steps
    assert restarted["computed"] == 1 and restarted["reused"] == 0, steps
    return steps


def reference(root: Path, record, manifest: dict, merged: dict) -> dict:
    from wxq_patch.qtsvfs import QtsPackage

    pristine, mixed, work = (root / name for name in ("pristine", "session/snapshot/packages", "python"))
    kept = {package: {name for name, (before, _) in assets.items() if before is not None}
            for package, assets in record.assets.items()}
    assert {package: set(bodies) for package, bodies in record.bodies.items() if bodies} == {
        package: names for package, names in kept.items() if names}
    for package, names in kept.items():
        originals = af.asset_bodies(pristine / package, names)
        for name, (index, head, chunks) in originals.items():
            body = record.bodies[package][name]
            assert (body.record, body.head_size, list(body.chunks)) == (index, head, list(chunks))
    encoded = delta.encode(record)
    assert delta.decode(encoded) == record
    legacy = dataclasses.replace(record, bodies=None)
    legacy_bytes = delta.encode(legacy)
    assert delta.decode(legacy_bytes) == legacy and b"asset_bodies" not in legacy_bytes
    header, payload = encoded[len(delta.MAGIC):].split(b"\n", 1)
    ranges = zlib.decompress(payload)
    header = json.loads(header)
    assert len(ranges) == header["body_bytes"] and digest(ranges) == header["body_sha256"]
    report = delta.rebuild(mixed, record, work / "rebuilt")
    accepted, restorable, refused = delta.accept_replaced(mixed, record, report)
    assert restorable and not accepted, (accepted, restorable, refused)
    for package, assets in record.assets.items():
        if any(before is None for before, _ in assets.values()):
            assert "added by the patcher" in refused[package], refused
    old = delta.accept_replaced(mixed, legacy, report)
    assert not old[1] and set(restorable) <= set(old[2]), old
    restored = {}
    for package in restorable:
        target = work / "restore" / package
        shutil.copytree(mixed / package, target)
        before = af._stored(target)
        original = af._stored(pristine / package)
        names = delta.restore_assets(target, record.assets[package], record.bodies[package])
        after = af._stored(target)
        assert names and merged[package] not in names
        assert af.package_assets(target, set(names)) == {name: record.assets[package][name][0] for name in names}
        assert all(after[name] == original[name] for name in names)
        assert all(after[name] == body for name, body in before.items() if name not in names)
        assert not delta.restore_assets(target, record.assets[package], record.bodies[package])
        token = work / "token" / package
        shutil.copytree(mixed / package, token)
        index = QtsPackage(token)
        data = bytearray(index.index_path.read_bytes())
        data[index.entries[int(names[0], 16)].entry_offset + delta.TOKEN_START] ^= 1
        index.index_path.write_bytes(data)
        try:
            delta.restore_assets(token, record.assets[package], record.bodies[package])
        except delta.DeltaError as error:
            assert "check token" in str(error), error
            restored[package] = {"names": names, "token_error": str(error)}
        else:
            raise AssertionError("changed token accepted")
    decision = bridge._decide_mixed(mixed, record, report, root / "keep", work / "decision")
    assert set(decision[1]) == set(restorable) and decision[2] == refused and not decision[3], decision
    cache = cache_steps(root, record, manifest, report, next(iter(restorable)))
    return {"encoded": digest(encoded), "legacy_encoded": digest(legacy_bytes),
            "kept": {package: len(names) for package, names in kept.items() if names},
            "accepted": accepted, "restorable": restorable, "refused": refused, "legacy": list(old),
            "restored": restored, "decision": [*decision[:3], sorted(decision[3])], "cache": cache}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--work", required=True, type=Path)
    parser.add_argument("--pristine", required=True, type=Path)
    parser.add_argument("--staged", type=Path, help="use a staged install instead of rewriting three fixture assets")
    parser.add_argument("--package", action="append", required=True)
    args = parser.parse_args()
    for env in ("HOK_CODECS", "HOK_MIXED", "HOK_PIPELINE", "HOK_APK"):
        os.environ[env] = "python"
    with tempfile.TemporaryDirectory(prefix="asset-restore-", dir=args.work) as directory:
        root = Path(directory)
        record, manifest, merged = fixture(root, args.pristine, args.staged, args.package)
        expected = reference(root, record, manifest, merged)
        result = subprocess.run([args.binary.resolve(), root], capture_output=True, text=True)
        if result.returncode:
            raise RuntimeError(f"Rust checker exited {result.returncode}: {result.stderr.strip()}")
        actual = json.loads(result.stdout)
        for key in expected:
            assert actual[key] == expected[key], (key, expected[key], actual[key])
        snapshot = root / "session/snapshot"
        for name, identity in manifest["files"].items():
            assert delta.sha256_file(snapshot / name) == identity["sha256"], name
        assert delta.sha256_file(root / "keep" / delta.DELTA_NAME) == actual["encoded"]
        assert not (root / "keep" / bridge.RESTORE_REFUSED_NAME).exists()
        print(json.dumps({"fixture": "staged install" if args.staged else "deterministic rewrites",
                          "files": len(record.files), "delta_bytes": len(delta.encode(record)),
                          "appended": {package: sum(before is None for before, _ in assets.values())
                                       for package, assets in record.assets.items()},
                          "merged": merged, "kept": actual["kept"], "restored": {
                              package: len(result["names"]) for package, result in actual["restored"].items()},
                          "refused": actual["refused"], "cache": actual["cache"]}, indent=2))
        print(f"{len(expected)} observation groups match Python")


if __name__ == "__main__":
    main()
