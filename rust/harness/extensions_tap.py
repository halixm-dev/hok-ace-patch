"""Record ``tools/device_extensions``' non-texture passes for the Rust port (rust/MAP.md, wave 4).

Cases, each a line of ``<dir>/calls.jsonl`` (``{"fn", "args", "result"}``):

- ``write_assets`` on a copy of each small package of each ``--layer``: jobs of the package's own
  assets, edited (``same``, ``append:<n>``, ``cut:<n>``, ``empty``; relocate_tap.edited), the card
  dictionaries grown past their chunks, an asset in a codec it refuses and a hash it lacks;
- ``exclude_extra_chunks`` and ``relocate_text`` of each ``--replacements`` folder's packages;
- ``repair_card_dictionaries`` over each layer into an empty output, a staged one and with a skip.

A result is ``{"ok": ...}`` or ``{"error": ...}`` beside the log and the SHA-256 of every file the
call left in its output folder. Copies go under ``--work``.

    set HOK_CODECS=python
    .venv\\Scripts\\python.exe rust\\harness\\extensions_tap.py <dir> --work <scratch> --layer <game> ...
        [--replacements <folder>]
    cargo run --release -p hokace-core --example extensions_replay -- <dir> <scratch>

Migration tooling, run by hand: the exe, the APK and ``tools/`` never import it.
"""
from __future__ import annotations

import argparse
import hashlib
import json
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

import device_extensions as de  # noqa: E402
import engine_hooks  # noqa: E402
import qts_relocate  # noqa: E402
from relocate_tap import Recorder, _run, edited  # noqa: E402
from wxq_patch import adaptive, qtsvfs  # noqa: E402

BUILTIN = Path("WXQ_Data") / "Package" / "builtin"
EDITS = ["same", "append:1", "append:5000", "append:400000", "cut:1", "cut:9000", "empty"]


def tree(folder: Path) -> list:
    if not folder.exists():
        return []
    return [[str(p.relative_to(folder)).replace("\\", "/"), hashlib.sha256(p.read_bytes()).hexdigest()]
            for p in sorted(folder.rglob("*")) if p.is_file()]


def _write_assets(rec: Recorder, work: Path, layer: Path, rng: random.Random) -> None:
    for folder in sorted((layer / BUILTIN).iterdir(), key=lambda p: p.name):
        if sum(p.stat().st_size for p in folder.glob("*.db")) > 80_000_000:
            continue
        package = qtsvfs.QtsPackage(folder)
        slots = package.build_slot_map()
        readable = [h for h in package.entries if slots.get(h)]
        natives = [h for h in de.NATIVE_CHUNK_KEYS if h in package.entries]
        codec9 = [h for h in readable if package.entries[h].compression not in de.WRITABLE_COMPRESSION]
        sets = [[], rng.sample(readable, min(30, len(readable))), rng.sample(readable, min(200, len(readable)))]
        for jobs_hashes in sets:
            specs = [{"hash": h, "edit": rng.choice(EDITS)} for h in jobs_hashes]
            specs += [{"hash": h, "edit": e} for h in natives for e in ("same", "append:400000")][:4]
            specs += [{"hash": h, "edit": "same"} for h in codec9[:2]]
            _one_write(rec, work, folder, package, slots, specs)
        _one_write(rec, work, folder, package, slots,
                   [{"hash": readable[0], "edit": "same"}, {"hash": 99, "edit": "same"}] if readable else [])
        for edit in ("same", "append:1000", "append:200000", "cut:200000", "cut:1"):
            if natives:
                _one_write(rec, work, folder, package, slots, [{"hash": h, "edit": edit} for h in natives])


def _one_write(rec, work, folder, package, slots, specs) -> None:
    target = work / "write" / folder.name
    shutil.rmtree(target, ignore_errors=True)
    shutil.copytree(folder, target)
    jobs = {}
    for spec in specs:
        raw = qts_relocate.read_raw(package, slots, spec["hash"]) if spec["hash"] in package.entries else b"x"
        jobs[spec["hash"]] = edited(raw or b"", spec["edit"])
    result = _run(lambda: list(de.write_assets(target, jobs)))
    rec.write("write_assets", {"package": str(folder), "jobs": specs},
              {"result": result, "files": tree(target)})
    shutil.rmtree(target)


def _replacements(rec: Recorder, work: Path, layer: Path, replacements: Path) -> None:
    for folder in sorted(replacements.iterdir(), key=lambda p: p.name):
        device = layer / BUILTIN / folder.name
        if not (device / f"{folder.name}.db").is_file():
            continue
        if sum(p.stat().st_size for p in device.glob("*.db")) > 80_000_000:
            continue
        package = qtsvfs.QtsPackage(device)
        logs: list[str] = []
        out = work / "exclude"
        shutil.rmtree(out, ignore_errors=True)
        result = _run(lambda: [str(x) if isinstance(x, Path) else x
                               for x in de.exclude_extra_chunks(package, folder, out, logs.append)])
        rec.write("exclude_extra_chunks", {"package": str(device), "replacements": str(folder)},
                  {"result": result, "log": logs, "files": tree(out)})
        excluded = result.get("ok", [None, []])[1]
        dropped = {int(name, 16): folder / f"{name}.assets" for name in excluded}
        dropped.update({int(p.stem, 16): p for p in sorted(folder.glob("*.assets"))[:5]})
        output = work / "relocate"
        shutil.rmtree(output, ignore_errors=True)
        logs = []
        result = _run(lambda: list(de.relocate_text(package, output, dropped, logs.append)))
        rec.write("relocate_text", {"package": str(device),
                                    "dropped": [[h, str(p)] for h, p in dropped.items()]},
                  {"result": result, "log": logs, "files": tree(output)})
        shutil.rmtree(output, ignore_errors=True)


def resize(layer: Path, output: Path) -> None:
    """A staged package 1 whose card dictionaries' index records name another chunk size."""
    source = layer / BUILTIN / "1"
    target = output / "1"
    shutil.copytree(source, target)
    package = qtsvfs.QtsPackage(target)
    index = bytearray(package.index_path.read_bytes())
    for file_hash in de.NATIVE_CHUNK_KEYS:
        entry = package.entries.get(file_hash)
        if entry is not None:
            at = entry.entry_offset + entry.head_size + 24
            index[at:at + 4] = (0x80000).to_bytes(4, "little")
    package.index_path.write_bytes(bytes(index))


def _repair(rec: Recorder, work: Path, layer: Path) -> None:
    catalog = adaptive.load_catalog(ROOT / "resources" / "catalog")
    output = work / "repair"
    for case, skip in (("empty", []), ("staged", []), ("skip", ["1", "10"]), ("resized", []),
                       ("resized", ["1"])):
        if case != "staged":
            shutil.rmtree(output, ignore_errors=True)
            output.mkdir(parents=True)
        if case == "resized":
            resize(layer, output)
        logs: list[str] = []
        result = _run(lambda: list(de.repair_card_dictionaries(layer, catalog, output, logs.append, set(skip))))
        rec.write("repair_card_dictionaries", {"game": str(layer), "case": case, "skip": skip},
                  {"result": result, "log": logs, "files": tree(output)})
    shutil.rmtree(output, ignore_errors=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("out", type=Path)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--layer", type=Path, action="append", default=[])
    parser.add_argument("--replacements", type=Path)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    args.work.mkdir(parents=True, exist_ok=True)
    engine_hooks.install_btree_slot_map()
    rec = Recorder(args.out)
    rng = random.Random(28)
    for layer in args.layer:
        _write_assets(rec, args.work, layer, rng)
        if args.replacements:
            _replacements(rec, args.work, layer, args.replacements)
        _repair(rec, args.work, layer)
    print(f"{rec.count} calls recorded in {args.out / 'calls.jsonl'}")


if __name__ == "__main__":
    main()
