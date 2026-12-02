"""Record the runtime's in-place stager for the Rust port (rust/MAP.md, waves 4 and 7).

``wxq_patch.unity_package_installer.stage_unity_package`` and ``capacity_report`` as
``build_device_patch.build_patch`` calls them (the synthetic metadata builder, no native
verification, ``verify_all_unrelated=False``), with and without global donations, over replacement
folders made from packages 1, 10 and 1050016095 of each ``--layer``:

- ``same``: three assets as they are;
- ``grow``: one-chunk assets grown by a little and by a lot of compressible text;
- ``extend``: a multi-chunk asset doubled (new chunks, position insertions);
- ``random``: incompressible bytes of each asset's length (blocked, or a donation);
- ``mixed``: all of the above at once;
- refusals: a lowercase name, a name that is not hex, a hash the package lacks, an empty folder.

Each line of ``<dir>/calls.jsonl`` is ``{"fn", "args", "result"}``. A stage result is the report or
the error (class, text and the ``file_hash`` local of the stager frame, as
``build_device_patch.attribute_failure`` reads it), with the SHA-256 of every file it left. Each
case's replacement folder stays under ``<dir>/inputs/<n>`` for the replay.

    .venv\\Scripts\\python.exe rust\\harness\\stage_tap.py <dir> --work <scratch> --layer <game> ...
    cargo run --release -p hokace-core --example stage_replay -- <dir>

Migration tooling, run by hand: the exe, the APK and ``tools/`` never import it.
"""
from __future__ import annotations

import argparse
import os
import random
import shutil
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "tools"))
sys.path.insert(0, str(HERE))
sys.path.append(str(ROOT / "resources" / "runtime"))
os.environ.setdefault("HOK_CODECS", "python")
os.environ.setdefault("HOK_ASTC_ENCODER", "python")

from build_mobile_patch import synthetic_metadata_builder  # noqa: E402
from engine_hooks import install as install_engine_hooks  # noqa: E402
from extensions_tap import tree  # noqa: E402
from qts_relocate import install_btree_slot_map  # noqa: E402
from relocate_tap import Recorder  # noqa: E402
from stage_bridge import _failure  # noqa: E402
from wxq_patch import qtsvfs  # noqa: E402
from wxq_patch.unity_package_installer import capacity_report, stage_unity_package  # noqa: E402

PACKAGES = ("1", "10", "1050016095")
TEXT = b"The quick brown fox jumps over the lazy dog. " * 4


def choose(package: qtsvfs.QtsPackage, slot_map: dict) -> dict[str, list[int]]:
    """Small LZ4 assets by chunk count, in hash order so both runs pick the same ones."""
    single, multi = [], []
    for file_hash in sorted(slot_map):
        entry = package.entries.get(file_hash)
        if entry is None or entry.compression != qtsvfs.COMP_LZ4:
            continue
        chunks = slot_map[file_hash]
        if sorted(chunks) != list(range(len(chunks))):
            continue
        if len(chunks) == 1 and len(single) < 6:
            single.append(file_hash)
        elif len(chunks) > 1 and len(multi) < 2:
            multi.append(file_hash)
    other = sorted(h for h, e in package.entries.items() if e.compression != qtsvfs.COMP_LZ4 and h in slot_map)
    return {"single": single, "multi": multi, "other": other[:1]}


def cases(package: qtsvfs.QtsPackage, slot_map: dict) -> list[tuple[str, dict[str, bytes]]]:
    picked = choose(package, slot_map)
    rng = random.Random(f"stage:{package.package_id}")

    def raw(file_hash: int) -> bytes:
        return package.extract(file_hash, slot_map)

    def name(file_hash: int) -> str:
        return f"{file_hash:016X}.assets"

    single, multi = picked["single"], picked["multi"]
    found: list[tuple[str, dict[str, bytes]]] = []
    if single:
        found.append(("same", {name(h): raw(h) for h in single[:3]}))
        found.append(("grow-little", {name(single[0]): raw(single[0]) + TEXT[:40]}))
        found.append(("grow-lot", {name(single[1 % len(single)]): raw(single[1 % len(single)]) + TEXT * 40}))
        found.append(("random", {name(h): rng.randbytes(len(raw(h))) for h in single[3:5] or single[:1]}))
        found.append(("lowercase", {name(single[0]).lower(): raw(single[0])}))
    if multi:
        found.append(("extend", {name(multi[0]): raw(multi[0]) * 2}))
    if picked["other"]:
        found.append(("not-lz4", {name(picked["other"][0]): TEXT}))
    mixed = {}
    for _, files in found[1:4]:
        mixed.update(files)
    if multi:
        mixed[name(multi[-1])] = raw(multi[-1]) + TEXT * 8
    if mixed:
        found.append(("mixed", mixed))
    found.append(("not-hex", {"ZZZZZZZZZZZZZZZZ.assets": b"x"}))
    found.append(("absent", {"FFFFFFFFFFFFFFFE.assets": b"x"}))
    found.append(("empty", {}))
    return found


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("out", type=Path)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--layer", type=Path, action="append", default=[])
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    install_btree_slot_map()
    install_engine_hooks(log=lambda line: None)
    rec = Recorder(args.out)
    base = args.work / "stage-tap"
    for layer in args.layer:
        for package_id in PACKAGES:
            package_dir = layer / "WXQ_Data" / "Package" / "builtin" / package_id
            if not package_dir.is_dir():
                continue
            package = qtsvfs.QtsPackage(package_dir)
            slot_map = package.build_slot_map()
            for case, files in cases(package, slot_map):
                replacements = args.out / "inputs" / str(rec.count)
                shutil.rmtree(replacements, ignore_errors=True)
                replacements.mkdir(parents=True)
                for file_name, data in files.items():
                    (replacements / file_name).write_bytes(data)
                try:
                    capacity = {"ok": capacity_report(package_dir, replacements)}
                except Exception as error:  # noqa: BLE001 - the failure is the result
                    capacity = {"error": _failure(error)}
                rec.write("capacity", {"case": case, "package": str(package_dir), "replacements": str(replacements)},
                          capacity)
                for donations in (False, True):
                    stage_root = base / "stage"
                    shutil.rmtree(stage_root, ignore_errors=True)

                    def builder(game_dir, assets, build_root):
                        return synthetic_metadata_builder(package, game_dir, assets, build_root)

                    try:
                        result = {"ok": stage_unity_package(
                            layer, replacements, stage_root, source_package_dir=package.package_dir,
                            metadata_builder=builder, verify_all_unrelated=False,
                            global_donations=donations, source_hashes=None)}
                    except Exception as error:  # noqa: BLE001 - the failure is the result
                        result = {"error": _failure(error)}
                    result["files"] = tree(stage_root)
                    rec.write("stage", {"case": case, "package": str(package_dir), "replacements": str(replacements),
                                        "stage_root": str(stage_root), "donations": donations}, result)
                    print(f"stage {layer.name} {package_id} {case} donations={donations}: "
                          f"{'ok' if 'ok' in result else result['error']['message'][:80]}", flush=True)
    shutil.rmtree(base, ignore_errors=True)
    print(f"{rec.count} calls recorded in {args.out / 'calls.jsonl'}")


if __name__ == "__main__":
    main()
