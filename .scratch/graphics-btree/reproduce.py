"""Replay the recovery log's texture through the real graphics staging path, offline.

Usage: .venv/Scripts/python.exe .scratch/graphics-btree/reproduce.py --package <package-15-dir>
Temporary package copies live in the system temporary directory and are removed on exit.
"""
from __future__ import annotations

import argparse
import sys
import tempfile
import time
from pathlib import Path
from types import SimpleNamespace

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
sys.path.append(str(ROOT / "resources" / "runtime"))

import mobile_graphics as mg
from device_extensions import port_graphics
from qts_relocate import _read_btree_offsets, install_btree_slot_map, read_raw
from wxq_patch import adaptive
from wxq_patch.qtsvfs import QtsPackage

ASSET = 0x0111F5872C9B2275


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--package", type=Path, required=True)
    args = parser.parse_args()
    started = time.perf_counter()
    install_btree_slot_map()
    package = QtsPackage(args.package.resolve())
    catalog_dir = ROOT / "resources" / "catalog"
    catalog = adaptive.load_catalog(catalog_dir)
    graphic = mg.catalog_graphics(catalog.graphics)[ASSET]
    slots = package.build_slot_map()
    for slot in slots[ASSET].values():
        live = _read_btree_offsets(slot.shard_path)
        print(f"asset {ASSET:016X}, shard {slot.shard_path.name}, "
              f"slot {slot.slot_offset:#x}, key {slot.hash1 & 0xFFFFFFFF:08X}, "
              f"live {slot.slot_offset in live.get(slot.hash1 & 0xFFFFFFFF, ())}", flush=True)
    raw = read_raw(package, slots, ASSET)
    assert raw is not None, "Logged texture is unreadable"
    expected = mg.english_raw(raw, graphic, catalog_dir)
    assert expected is not None, "Logged texture's geometry is unsupported"
    with tempfile.TemporaryDirectory(prefix="hok-graphics-btree-") as temporary:
        output = Path(temporary)
        report = port_graphics(package, SimpleNamespace(graphics={ASSET: graphic}),
                               catalog_dir, output, print)
        assert not report["skipped"], report
        if expected != raw:
            assert report["written"] == 1, report
            staged = QtsPackage(output / package.package_id)
            assert read_raw(staged, staged.build_slot_map(), ASSET) == expected, "Read-back mismatch"
        else:
            assert report["written"] == 0, report
    print(f"PASS: logged texture stages and reads back correctly ({time.perf_counter() - started:.2f}s)")


if __name__ == "__main__":
    main()
