"""Compare the Rust research check with Python on disposable Re-download fixtures.

Run with Python 3.12: check_unreachable_redownload_parity.py <Rust checker executable>.
Both planners use real synthetic indexes, shard trees, snapshots and kept deltas.
The checkpoint probe starts at relocation. Python produces the refusal record for the read-side checks.
"""
from __future__ import annotations

import argparse
import gzip
import io
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile
from contextlib import contextmanager
from unittest.mock import patch
from uuid import uuid4

from runtime_tap import BASE, ROOT, _index, _shard

sys.path[:0] = [str(ROOT / "tools/research"), str(ROOT / "tools"), str(ROOT / "android/app/src/main/python")]
sys.path.append(str(ROOT / "resources/runtime"))

import check_unreachable_redownload as reference
import pristine_delta as delta
from check_btree_split import DATA, one_leaf_shard
from mobile_snapshot import extract_snapshot, verify_snapshot
from qts_relocate import KEYS_PER_PAGE, Shard, UnreachableSlot
from run_artifacts import file_identity, identity_key, tree_manifest
from wxq_patch.qtsvfs import QtsPackage

bridge = reference.bridge
ASSET = 0x0111F5872C9B2275
KEY = 0x7F3EE20EDD242E3E
OFFSET = 0x1DD2C4
PLAN = "redownload-plans/first"
GRAPHICS_CASES = {"mixed-and-broken", "two-broken", "live", "already-selected", "rebuild", "bad-tree"}


@contextmanager
def temporary_directory(suffix=None, prefix=None, dir=None):
    # The private ACL of Python's Windows TemporaryDirectory excludes the sandbox token.
    path = Path(dir or tempfile.gettempdir()).resolve() / f"{prefix or 'hc-'}{uuid4().hex}{suffix or ''}"
    path.mkdir()
    try:
        yield str(path)
    finally:
        shutil.rmtree(path)


def _rust(binary: Path, operation: str, root: Path, *args: str):
    output = subprocess.run([str(binary), operation, str(root), *args], capture_output=True, encoding="utf-8")
    if output.returncode or output.stderr:
        raise AssertionError(f"{root.name} {operation}: {output}")
    return json.loads(output.stdout)


def _json(path: Path, value) -> None:
    path.write_text(json.dumps(value), encoding="utf-8")


def _broken_shard(root: Path) -> bytes:
    seed = root / "tree.db"
    one_leaf_shard(seed, [KEY & 0xFFFFFFFF])
    data = bytearray(seed.read_bytes())
    seed.unlink()
    payload = b"texture"
    # An unused slot spans the gap so the real scanners find the distant texture slot.
    data.extend(bytes(OFFSET - len(data)))
    struct.pack_into("<IiI", data, DATA, DATA, -1, OFFSET - DATA)
    body = bytearray(_shard([(ASSET, 0, payload, len(payload), KEY)], live=None)[BASE:])
    struct.pack_into("<I", body, 0, OFFSET)
    data += body
    struct.pack_into("<I", data, 8, len(data))
    return bytes(data)


def _live(shard: bytes) -> bytes:
    data = bytearray(shard)
    struct.pack_into("<I", data, 0x1000 + KEYS_PER_PAGE * 4, OFFSET)
    return bytes(data)


def _watchdog(package: str) -> bytes:
    name = package.encode()
    body = bytearray(68)
    struct.pack_into("<II", body, 0, 8, 60 + len(name))
    struct.pack_into("<Q", body, 16, ASSET)
    struct.pack_into("<I", body, 64, len(name))
    return struct.pack("<IiIQ", 0, -1, len(body) + len(name), 0) + body + name


def _snapshot(binary: Path, root: Path, case: str, broken: bytes) -> dict:
    visible = case in GRAPHICS_CASES
    engine = root / "engine"
    for language in ("catalog", "catalog_id"):
        directory = engine / language
        directory.mkdir(parents=True)
        catalog = {"schema": 1, "unique": {}, "contextual": [], "table_hashes": [], "graphics": []}
        if visible and language == "catalog_id":
            catalog["graphics"] = [{"hash": f"{ASSET:016X}", "payload": "fixture.bin"}]
        (directory / "catalog.json.gz").write_bytes(gzip.compress(json.dumps(catalog).encode(), mtime=0))
    (engine / "code.bin").write_bytes(b"synthetic engine identity")
    (root / "keep").mkdir()
    session = root / "session"
    session.mkdir()

    index = _index([(ASSET, 1, 307200, len(b"texture"))])
    data = {"packages/1/1.info": b'{"version":"fixture"}', "packages/1/1.db": index,
            "packages/15/15.db": index, "packages/15/15_0.db": broken,
            "packages/15/15.info": b"fixture version", "packages/19/19.db": index,
            "Watchdog/BrokenList.db": b""}
    if case == "two-broken":
        data["packages/1/1_0.db"] = broken
    if case == "live":
        data["packages/15/15_0.db"] = _live(broken)
    if case in {"bad-tree", "already-selected"}:
        data["packages/15/15_0.db"] = _shard([(ASSET, 0, b"texture", 7, KEY)], live="short")
    if case == "already-selected":
        data["Watchdog/BrokenList.db"] = _watchdog("15")
    if visible:
        data["packages/19/19_0.db"] = _shard([(ASSET, 0, b"updated", 7, KEY)])

    archive = root / "snapshot.tar"
    with tarfile.open(archive, "w") as tar:
        for name, body in data.items():
            entry = tarfile.TarInfo(name)
            entry.size = len(body)
            tar.addfile(entry, io.BytesIO(body))
    with archive.open("rb") as stream:
        expected = extract_snapshot(stream, root / "python-snapshot")
    _rust(binary, "extract", root)
    actual = verify_snapshot(session / "snapshot")
    assert actual == expected, (actual, expected)
    return actual


def _kept_delta(root: Path, case: str, manifest: dict, broken: bytes) -> None:
    keep = root / "keep"
    for name, payload in (("prior-clean", b"before!"), ("prior-stage", b"treated")):
        folder = root / name / "19"
        folder.mkdir(parents=True)
        (folder / "19_0.db").write_bytes(_shard([(ASSET, 0, payload, len(payload), KEY)]))
        if case == "rebuild":
            shard = root / name / "15" / "15_0.db"
            shard.parent.mkdir()
            shard.write_bytes(_live(broken) if name == "prior-clean" else broken)
    delta.write(delta.make(root / "prior-clean", root / "prior-stage"), keep / delta.DELTA_NAME)
    delta.record_staged_hashes(keep / delta.STAGED_HASHES_NAME, [manifest["files"]["packages/1/1.db"]["sha256"]])


def _exception(error: Exception | None):
    return None if error is None else {"class": type(error).__name__, "message": str(error)}


def _stage(binary: Path, root: Path, package: str) -> tuple[str, UnreachableSlot]:
    result = _rust(binary, "stage", root, package)
    snapshot = root / "session/snapshot/packages/15"
    scratch = root / "session/build-attempts" / result["attempt"] / "scratch"
    path = scratch / "out" / package / f"{package}_0.db"
    slot = QtsPackage(snapshot).build_slot_map()[ASSET][0]
    try:
        Shard(path).relocate(slot, b"fixture texture", 15)
    except UnreachableSlot as error:
        assert result["error"] == _exception(error), (result, error)
        assert str(error) == reference.SYMPTOM.replace("15_0.db", f"{package}_0.db")
        return result["attempt"], error
    raise AssertionError("Python accepted the unreachable slot")


def _plan_python(root: Path, target: Path) -> dict:
    try:
        review = json.loads(bridge.redownload_plan(*map(str, (root / "engine", root / "session", root / "keep", target))))
    except Exception as error:
        assert not (target / "staged-hashes.json").exists() and not (target / "out").exists()
        return {"error": _exception(error), "cause": _exception(error.__cause__)}
    return {"review": review, "summary": json.loads((target / "out/device_patch_summary.json").read_bytes()),
            "hashes": json.loads((target / "staged-hashes.json").read_bytes())}


def _compare(binary: Path, root: Path, case: str, expected: str | list[str], broken: bytes) -> None:
    manifest = _snapshot(binary, root, case, broken)
    engine, session, keep = root / "engine", root / "session", root / "keep"
    marker = session / bridge.PACKAGE_REFUSED_NAME
    if case in GRAPHICS_CASES or case == "mixed-error":
        _kept_delta(root, case, manifest, broken)
    if case == "mixed-error":
        # The real mixed inspection fails with a valid measured failure already on disk.
        _json(keep / bridge.RESTORE_REFUSED_NAME, {"packages": ["invalid"]})
    if case in {"logged", "engine-changed", "kept-changed", "snapshot-changed", "broken-record", "absent", "mixed-error"}:
        package = "21" if case == "absent" else "15"
        attempt, error = _stage(binary, root, package)
        scratch = session / "build-attempts" / attempt / "scratch"
        recorded = bridge._record_unreachable_slot(engine, session, scratch, keep, manifest, error)
        assert recorded == (package == "15")
        if not recorded:
            assert not marker.exists()
            # The Rust planner must reject even a pinned marker naming a package absent from the snapshot.
            evidence = bridge._mixed_evidence(engine, session, keep, manifest)
            _json(marker, {"schema": 1, "evidence": identity_key(evidence), "packages": {package: str(error)}})
        saved = marker.read_bytes()
        _rust(binary, "reset", root, attempt)
        assert not scratch.exists() and marker.read_bytes() == saved
    if case == "engine-changed":
        (engine / "code.bin").write_bytes(b"different engine")
    if case == "kept-changed":
        _json(keep / bridge.RESTORE_REFUSED_NAME, {"packages": []})
    if case == "snapshot-changed":
        name = "packages/15/15.info"
        file = session / "snapshot" / name
        file.write_bytes(b"new fixture version")
        identity = file_identity(file)
        manifest["files"][name] = {"bytes": identity["size"], "sha256": identity["sha256"]}
        manifest["bytes"] = sum(item["bytes"] for item in manifest["files"].values())
        _json(session / "snapshot/manifest.json", manifest)
    if case == "broken-record":
        _json(marker, {"packages": {"19": "wrong package"}})
    if case == "lookalike":
        assert not marker.exists()
        _json(marker, {"log": reference.SYMPTOM})
    target = session / PLAN
    immutable = engine, keep, session / "snapshot"
    before = [tree_manifest(path) for path in immutable]
    want = _plan_python(root, target)
    assert before == [tree_manifest(path) for path in immutable]
    output = tree_manifest(target)
    shutil.rmtree(target)
    got = _rust(binary, "plan", root)
    assert got == want, (case, got, want)
    assert tree_manifest(target) == output and before == [tree_manifest(path) for path in immutable]
    assert not (keep / bridge.REDOWNLOAD_NAME).exists()
    if isinstance(expected, list):
        assert list(got["review"]["packages"]) == expected, (case, got)
        files = manifest["files"]
        names = sorted(name for name in files if name.split("/")[0] == "packages" and name.split("/")[1] in expected)
        assert sorted(got["review"]["files"]) == names
        assert got["hashes"] == {name.removeprefix("packages/"): files[name]["sha256"] for name in names}
        if case == "logged":
            assert got["review"]["packages"]["15"] == reference.SYMPTOM
    else:
        assert expected in got["error"]["message"], (case, got)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--scratch", type=Path, help="Parent for the disposable fixture directory")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    nothing = bridge.NOTHING_TO_REDOWNLOAD
    cases = {"logged": ["15"], "healthy": nothing, "mixed-and-broken": ["19", "15"],
             "two-broken": ["19", "1", "15"], "live": ["19"], "already-selected": ["19", "15"],
             "rebuild": ["19"], "bad-tree": "inspection could not finish package 15",
             "mixed-error": "invalid literal for int()", "engine-changed": nothing, "kept-changed": nothing,
             "snapshot-changed": nothing, "lookalike": nothing, "broken-record": nothing, "absent": nothing}
    with temporary_directory(prefix="hc-unreachable-", dir=args.scratch) as directory, patch.object(bridge, "_prepare"), \
         patch.object(tempfile, "TemporaryDirectory", temporary_directory), \
         patch.dict(os.environ, {"HOK_REDOWNLOAD": "python", "HOK_MIXED": "python", "HOK_CODECS": "python"}):
        path = Path(directory)
        fixture = _broken_shard(path)
        for name, expected in cases.items():
            _compare(binary, path / name, name, expected, fixture)
    print(f"{len(cases)}/{len(cases)} synthetic Re-download scenarios matched Python")


if __name__ == "__main__":
    main()
