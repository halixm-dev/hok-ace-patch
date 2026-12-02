"""Replay synthetic append checks through real package indexes and shards."""
from __future__ import annotations

import argparse
import gzip
import json
import shutil
import struct
import subprocess
import tempfile
from pathlib import Path
from zipfile import ZipFile

from rebuild_tap import ROOT, Recorder, adaptive, pr, qts_relocate, tree
from runtime_tap import BASE, _index, _record, _shard

SOURCE = "你好"
TARGET = "welcome " * 6 + "friend"
RAW = _record(b"fixture", SOURCE.encode())
TABLE = 256
PAGE = 4096


def set_tree(data: bytearray, slots: list[tuple[int, int]], full: bool = False) -> bytes:
    struct.pack_into("<I", data, 0x10, 1)
    struct.pack_into("<I", data, 0x18, 0xFFFFFFFF)
    struct.pack_into("<III", data, 0x30, TABLE, 256, TABLE)
    struct.pack_into("<I", data, TABLE + 4, 1)
    struct.pack_into("<II", data, TABLE + 24, 1, PAGE)
    if full:
        slots = [(key, slots[0][1]) for key in range(1, 511)]
    for i, (key, offset) in enumerate(slots):
        struct.pack_into("<I", data, PAGE + i * 4, key)
        struct.pack_into("<I", data, PAGE + 2040 + i * 4, offset)
    struct.pack_into("<IIII", data, PAGE + 4080, 1, 0xFFFFFFFF, 0xFFFFFFFF, 0x30000 | len(slots))
    return bytes(data)


def package(root: Path, package_id: str, assets: dict[int, int], full: bool = False) -> None:
    folder = root / package_id
    folder.mkdir(parents=True)
    index = bytearray(_index([(asset, codec, 307200, len(RAW)) for asset, codec in assets.items()]))
    offsets = [(asset, BASE + i * 84) for i, asset in enumerate(assets)]
    for asset, offset in offsets:
        struct.pack_into("<I", index, offset + 12, asset)
    (folder / f"{package_id}.db").write_bytes(set_tree(index, offsets))

    slots = [(asset, 0, RAW, len(RAW), asset) for asset in assets]
    shard = bytearray(_shard(slots))
    size = 48 + ((len(RAW) + 3) & ~3)
    shard_offsets = [(asset, BASE + i * size) for i, asset in enumerate(assets)]
    (folder / f"{package_id}_0.db").write_bytes(set_tree(shard, shard_offsets, full))


def catalog(work: Path, assets: list[int]) -> Path:
    folder = work / "catalog"
    folder.mkdir()
    data = {"schema": 1, "unique": {SOURCE: TARGET}, "contextual": [], "graphics": [],
            "table_hashes": [f"{asset:016X}" for asset in assets]}
    (folder / "catalog.json.gz").write_bytes(gzip.compress(json.dumps(data).encode()))
    return folder


def verify(work: Path, replay: Path) -> None:
    record = Recorder(work)
    qts_relocate.install_btree_slot_map()

    def case(name: str, *, full: bool = False, seed: bool = False, later: bool = False,
             refused: bool = False, all_refused: bool = False) -> None:
        scratch = work / name
        game = scratch / "game"
        builtin = game / "WXQ_Data/Package/builtin"
        prime = scratch / "prime-input"
        package(builtin, "10", {1: 1}, full=full)
        donors = {1: 1, 2: 2 if all_refused else 1, 3: 2 if refused else 1}
        package(prime, "10", donors)
        if later:
            package(builtin, "20", {5: 1})
            package(prime, "20", {5: 1, 6: 1})
        apk = scratch / "installed.apk"
        with ZipFile(apk, "x") as archive:
            for path in sorted(prime.glob("*/*.db")):
                archive.write(path, f"{pr.PRIME_PREFIX}{path.relative_to(prime).as_posix()}")
        output = scratch / "append-out"
        original = None
        if seed:
            original = scratch / "earlier" / "10"
            shutil.copytree(builtin / "10", original)
            (original / "earlier.txt").write_bytes(b"existing staged output")
            shutil.copytree(original, output / "10")
        initial_assets = [2] if all_refused or seed or name == "incremental" else [2, 3]
        catalogs = [catalog(scratch, initial_assets + ([6] if later else []))]
        if name == "incremental":
            expanded = scratch / "expanded"
            expanded.mkdir()
            catalogs.append(catalog(expanded, [2, 3]))
        elif name in {"rerun", "mixed-refusal"}:
            catalogs.append(catalogs[0])

        results = []
        for i, directory in enumerate(catalogs):
            logs: list[str] = []
            refused_graphics: set[int] = set()
            transform = pr.make_transform(adaptive.load_catalog(directory), directory, logs.append, refused_graphics)
            entries, skipped = pr.add_prime_only(game, apk, transform, scratch, output, set(), logs.append)
            results.append((entries, skipped))
            call = {"game": str(game), "catalog": str(directory), "case": "staged" if i else name,
                    "work": str(scratch), "apk": str(apk), "skip": []}
            if original and not i:
                call["seed"] = str(original)
            record.write("add_prime_only", call, {"result": {"ok": [entries, skipped]}, "log": logs,
                        "refused": sorted(f"{asset:016X}" for asset in refused_graphics), "files": tree(output)})
        entries, skipped = results[0]
        if full:
            assert [entry["package_id"] for entry in entries] == (["20"] if later else [])
            assert len(skipped) == 1 and "no room" in skipped[0]["reason"], skipped
            assert (output / "10").exists() == seed
            if original:
                assert tree(output / "10") == tree(original)
        elif all_refused:
            assert entries == [] and skipped[0]["reason"] == "no asset could be re-encoded"
            assert not (output / "10").exists()
        elif refused:
            assert entries[0]["assets"] == 1 and skipped[0]["assets"] == 1
            again, skipped_again = results[1]
            assert again == [] and skipped_again[0]["reason"] == "no asset could be re-encoded"
        elif name == "incremental":
            assert entries[0]["assets"] == results[1][0][0]["assets"] == 1
        else:
            assert entries[0]["assets"] == 2 and results[1] == ([], [])
        # Start the Rust replay with the same staged output.
        if output.exists():
            shutil.rmtree(output)

    with record.handle:
        case("full", full=True, later=True)
        case("earlier", full=True, seed=True)
        case("rerun")
        case("incremental")
        case("mixed-refusal", refused=True)
        case("all-refused", all_refused=True)
    subprocess.run([replay, work], cwd=ROOT, check=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("replay", type=Path)
    parser.add_argument("--work-parent", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="append-parity-", dir=args.work_parent) as work:
        verify(Path(work).resolve(), args.replay.resolve())


if __name__ == "__main__":
    main()
