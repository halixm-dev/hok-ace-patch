"""Record ``tools/qts_relocate`` for the Rust port to replay (rust/MAP.md, wave 4).

Cases, each a line of ``<dir>/calls.jsonl`` (``{"fn", "args", "result"}``; a result is ``{"ok": ...}``
or ``{"error": "Class: message"}``):

- ``red_black`` for 0 to 200 rows, and ``chunk_size_for`` over a grid with its zero divisions;
- ``shard``: a copy of one shard (``source``) driven through a list of operations -- ``relocate`` of
  live and stale slots, ``append_slot`` and ``append_record`` under generated keys (enough to split
  a single leaf, then a leaf under the root, and to run out of free pages), ``split_root_leaf``,
  ``split_leaf``, ``insert_key`` and ``btree_offsets`` -- each op's return or error, then ``save``
  and the saved file's SHA-256 and size; also on shards cut short;
- ``read_raw`` of every asset of every package of each ``--layer`` through the B-tree-aware slot
  map, as a SHA-256 (or None), and ``unreachable_slots`` over every entry plus absent hashes;
- ``asset_fingerprints``: ``package_assets``, ``_stored`` and ``asset_bodies`` of every package (and an
  empty folder), and ``changed_assets`` of each package of the second layer against the first, a
  missing pristine folder and itself;
- with ``--prime``, ``qts_insert.add_assets`` into a copy of the first layer's package, of assets
  only the prime package holds, each edited (``same``, ``append:<n>``, ``cut:<n>``, ``empty``), with
  its result, log and both files' SHA-256 (``--only-insert`` records just these).

A payload is ``{"seed", "len"}``: the bytes of SHA-256(f"{seed}:{i}") for i = 0, 1, ... cut to
``len``. Shard copies go under ``--work`` (point it at a drive with room); the replay copies again.

    set HOK_CODECS=python
    .venv\\Scripts\\python.exe rust\\harness\\relocate_tap.py <dir> --work <scratch> --layer <game> ...
    cargo run --release -p hokace-core --example relocate_replay -- <dir> <scratch>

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
from types import SimpleNamespace

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
sys.path.append(str(ROOT / "resources" / "runtime"))

os.environ.setdefault("HOK_CODECS", "python")

import asset_fingerprints  # noqa: E402
import engine_hooks  # noqa: E402
import qts_insert  # noqa: E402
import qts_relocate  # noqa: E402
from wxq_patch import qtsvfs  # noqa: E402

BUILTIN = Path("WXQ_Data") / "Package" / "builtin"
SLOT_FIELDS = ("hash1", "header_flags", "file_hash", "reserved", "chunk_id", "slot_offset")


def payload(seed: int, length: int) -> bytes:
    out = bytearray()
    i = 0
    while len(out) < length:
        out += hashlib.sha256(f"{seed}:{i}".encode()).digest()
        i += 1
    return bytes(out[:length])


class Recorder:
    def __init__(self, folder: Path) -> None:
        self.handle = (folder / "calls.jsonl").open("w", encoding="utf-8", newline="\n")
        self.count = 0

    def write(self, fn: str, args: dict, result: dict) -> None:
        self.handle.write(json.dumps({"fn": fn, "args": args, "result": result}) + "\n")
        self.count += 1

    def call(self, fn: str, args: dict, call) -> None:
        self.write(fn, args, _run(call))


def _run(call) -> dict:
    try:
        return {"ok": call()}
    except Exception as error:  # noqa: BLE001 - the error is the recording
        return {"error": f"{type(error).__name__}: {error}"}


def _offsets_digest(offsets: dict[int, set[int]]) -> str:
    text = ";".join(f"{k}:{','.join(map(str, sorted(v)))}" for k, v in sorted(offsets.items()))
    return hashlib.sha256(text.encode()).hexdigest()


def _slot_args(slot) -> dict:
    return {name: getattr(slot, name) for name in SLOT_FIELDS}


def _apply(shard, op: dict):
    kind = op["op"]
    if kind in ("relocate", "append_slot"):
        slot = SimpleNamespace(**op["slot"])
        data = payload(op["seed"], op["len"])
        return getattr(shard, kind)(slot, data, op["raw_size"], op.get("reserved"))
    if kind == "append_record":
        record = bytearray(payload(op["seed"], op["len"]))
        record[8:12] = len(record).to_bytes(4, "little")
        return shard.append_record(bytes(record), op["key"])
    if kind == "insert_key":
        return shard.insert_key(op["key"], op["value"])
    if kind == "split_root_leaf":
        return shard.split_root_leaf()
    if kind == "split_leaf":
        return shard.split_leaf(op["logical"])
    if kind == "btree_offsets":
        return _offsets_digest(qts_relocate.btree_offsets(shard))
    if kind == "state":
        return [shard.data_end, shard.leaves, shard.relocated, len(shard.data)]
    raise ValueError(kind)


def _shard_case(rec: Recorder, work: Path, name: str, source: Path, ops: list[dict],
                cut: int | None = None) -> None:
    target = work / "shard.db"
    if cut is None:
        shutil.copyfile(source, target)
    else:
        target.write_bytes(source.read_bytes()[:cut])
    results = []
    opened = _run(lambda: qts_relocate.Shard(target) and None)
    if "error" in opened:
        rec.write("shard", {"name": name, "source": str(source), "cut": cut, "ops": ops},
                  {"ok": {"open": opened, "ops": [], "save": None}})
        return
    shard = qts_relocate.Shard(target)
    for op in ops:
        results.append(_run(lambda op=op: _apply(shard, op)))
    saved = _run(shard.save)
    if "ok" in saved:
        data = target.read_bytes()
        saved = {"ok": [hashlib.sha256(data).hexdigest(), len(data)]}
    rec.write("shard", {"name": name, "source": str(source), "cut": cut, "ops": ops},
              {"ok": {"open": opened, "ops": results, "save": saved}})
    target.unlink()


def _new_key(rng: random.Random, taken: set[int]) -> int:
    while True:
        key = rng.getrandbits(32)
        if key not in taken:
            taken.add(key)
            return key


def _ops_for(source: Path, rng: random.Random, inserts: int, relocations: int) -> list[dict]:
    slots = list(qtsvfs.iter_chunk_slots(source)) if source.stem.count("_") else []
    shard = qts_relocate.Shard(source)
    live = qts_relocate.btree_offsets(shard)
    taken = set(live)
    ops: list[dict] = [{"op": "state"}, {"op": "btree_offsets"}]
    live_slots = [s for s in slots if s.slot_offset in live.get(s.hash1 & 0xFFFFFFFF, ())]
    for slot in rng.sample(live_slots, min(relocations, len(live_slots))):
        args = _slot_args(slot)
        if rng.random() < 0.2:
            args["slot_offset"] += 4  # stale: UnreachableSlot
        ops.append({"op": "relocate", "slot": args, "seed": rng.getrandbits(32),
                    "len": rng.randrange(0, 6000), "raw_size": rng.randrange(0, 1 << 20),
                    "reserved": rng.choice([None, 0, 1])})
    template = slots[0] if slots else None
    for i in range(inserts):
        key = _new_key(rng, taken)
        if template is not None and i % 2 == 0:
            args = _slot_args(template)
            args["hash1"] = (rng.getrandbits(32) << 32) | key
            args["chunk_id"] = rng.randrange(0, 8)
            ops.append({"op": "append_slot", "slot": args, "seed": rng.getrandbits(32),
                        "len": rng.randrange(0, 600), "raw_size": rng.randrange(0, 5000),
                        "reserved": None})
        else:
            ops.append({"op": "append_record", "key": key, "seed": rng.getrandbits(32),
                        "len": rng.randrange(16, 160)})
        if i % 97 == 0:
            ops.append({"op": "state"})
    ops += [{"op": "btree_offsets"}, {"op": "state"}]
    return ops


def _shards(rec: Recorder, work: Path, layers: list[Path]) -> None:
    rng = random.Random(20261128)
    for layer in layers:
        for package in sorted((layer / BUILTIN).iterdir(), key=lambda p: p.name):
            for source in sorted(package.glob("*.db")):
                big = source.stat().st_size > 80_000_000
                if big:
                    continue
                label = f"{layer.name}/{package.name}/{source.name}"
                for inserts in (0, 40, 700, 1500):
                    ops = _ops_for(source, rng, inserts, 12 if inserts < 700 else 3)
                    _shard_case(rec, work, f"{label}+{inserts}", source, ops)
                ops = [{"op": "split_root_leaf"}, {"op": "state"}, {"op": "split_leaf", "logical": 0x1000},
                       {"op": "split_leaf", "logical": 0x5000}, {"op": "split_leaf", "logical": 0x3000},
                       {"op": "state"}, {"op": "btree_offsets"}]
                _shard_case(rec, work, f"{label}:splits", source, ops)
                size = source.stat().st_size
                for cut in (0x40, 0x1a010, size // 2, size - 0x1000):
                    _shard_case(rec, work, f"{label}:cut{cut}", source,
                                _ops_for(source, rng, 30, 3) if cut > 0x30000 else [{"op": "state"}],
                                cut=cut)


def _grid(rec: Recorder) -> None:
    rec.call("red_black", {"counts": list(range(201))},
             lambda: [qts_relocate._red_black(n) for n in range(201)])
    rng = random.Random(7)
    cases = [(0, 0, 0), (0, 0x1000, 0), (1, 0, 1), (1, 1, 0), (5, 1, 0), (0, 5, 3)]
    for _ in range(3000):
        size = rng.choice([1, 0x400, 0x1000, 0x8000, 0x10000, rng.randrange(1, 1 << 20)])
        length = rng.randrange(0, 1 << rng.choice([8, 16, 24, 28]))
        count = max(0, -(-length // size) + rng.choice([-2, -1, 0, 0, 1, 3]))
        cases.append((length, size, count))
    for length, size, count in cases:
        rec.call("chunk_size_for", {"length": length, "chunk_size": size, "chunk_count": count},
                 lambda a=(length, size, count): qts_relocate.chunk_size_for(*a))


def _packages(rec: Recorder, layers: list[Path]) -> None:
    engine_hooks.install_btree_slot_map()
    for layer in layers:
        for folder in sorted((layer / BUILTIN).iterdir(), key=lambda p: p.name):
            package = qtsvfs.QtsPackage(folder)
            slots = package.build_slot_map()
            digests = []
            for file_hash in package.entries:
                raw = qts_relocate.read_raw(package, slots, file_hash)
                digests.append([file_hash, None if raw is None else hashlib.sha256(raw).hexdigest()])
            rec.write("read_raw", {"package": str(folder)}, {"ok": digests})
            wanted = set(package.entries) | {1, 2, 0xFFFFFFFFFFFFFFFF}
            rec.call("unreachable_slots", {"package": str(folder), "wanted": sorted(wanted)},
                     lambda: [[str(u.path), u.key, u.slot_offset]
                              for u in qts_relocate.unreachable_slots(package, wanted)])
            rec.call("unreachable_slots", {"package": str(folder), "wanted": [3]},
                     lambda: [[str(u.path), u.key, u.slot_offset]
                              for u in qts_relocate.unreachable_slots(package, {3})])


def _bodies(found: dict) -> list:
    return [[name, hashlib.sha256(record).hexdigest(), head,
             [[size, hashlib.sha256(data).hexdigest()] for size, data in chunks]]
            for name, (record, head, chunks) in found.items()]


def _fingerprints(rec: Recorder, work: Path, layers: list[Path]) -> None:
    empty = work / "empty" / "7"
    empty.mkdir(parents=True, exist_ok=True)
    folders = [folder for layer in layers
               for folder in sorted((layer / BUILTIN).iterdir(), key=lambda p: p.name)]
    for folder in folders + [empty]:
        rec.call("package_assets", {"package": str(folder), "wanted": None},
                 lambda f=folder: list(asset_fingerprints.package_assets(f).items()))
        names = [f"{h:016X}" for h in qtsvfs.QtsPackage(folder).entries] if folder != empty else []
        wanted = sorted(set(names[::7]) | {"0000000000000001"})
        rec.call("package_assets", {"package": str(folder), "wanted": wanted},
                 lambda f=folder, w=wanted: list(asset_fingerprints.package_assets(f, set(w)).items()))
        rec.call("stored", {"package": str(folder)},
                 lambda f=folder: [[n, [c, [list(x) for x in chunks]]]
                                   for n, (c, chunks) in asset_fingerprints._stored(f).items()])
        rec.call("asset_bodies", {"package": str(folder), "wanted": wanted},
                 lambda f=folder, w=wanted: _bodies(asset_fingerprints.asset_bodies(f, set(w))))
    if len(layers) >= 2:
        for folder in sorted((layers[1] / BUILTIN).iterdir(), key=lambda p: p.name):
            for pristine in (layers[0] / BUILTIN / folder.name, work / "missing" / folder.name, folder):
                rec.call("changed_assets", {"pristine": str(pristine), "staged": str(folder)},
                         lambda a=pristine, b=folder: [[n, v] for n, v in
                                                       asset_fingerprints.changed_assets(a, b).items()])
        rec.call("changed_assets", {"pristine": str(folder), "staged": str(empty)},
                 lambda: list(asset_fingerprints.changed_assets(folder, empty).items()))


def edited(raw: bytes, edit: str) -> bytes:
    kind, _, amount = edit.partition(":")
    if kind == "same":
        return raw
    if kind == "append":
        return raw + payload(len(raw), int(amount))
    if kind == "cut":
        return raw[:max(0, len(raw) - int(amount))]
    if kind == "empty":
        return b""
    raise ValueError(edit)


def _insert(rec: Recorder, work: Path, prime: Path, layer: Path) -> None:
    engine_hooks.install_btree_slot_map()
    rng = random.Random(4)
    edits = ["same", "append:1", "append:5000", "append:300000", "cut:1", "cut:4097", "empty"]
    for source_dir in sorted(prime.iterdir(), key=lambda p: p.name):
        package_id = source_dir.name
        pristine = layer / BUILTIN / package_id
        if not (pristine / f"{package_id}.db").is_file():
            continue
        source = qtsvfs.QtsPackage(source_dir)
        if len(source.shard_paths) != 1:
            continue
        slots = source.build_slot_map()
        present = set(qtsvfs.QtsPackage(pristine).entries)
        missing = [h for h in source.entries if h not in present and slots.get(h)]
        for count in (0, 5, 60, 400):
            chosen = rng.sample(missing, min(count, len(missing)))
            specs = []
            for file_hash in chosen:
                if qts_relocate.read_raw(source, slots, file_hash) is not None:
                    specs.append({"hash": file_hash, "edit": rng.choice(edits)})
            for extra in ([] if count != 5 else [[{"hash": 12345, "edit": "same"}]]):
                specs = specs + extra
            target = work / "insert" / package_id
            shutil.rmtree(target, ignore_errors=True)
            shutil.copytree(pristine, target)
            assets = []
            for spec in specs:
                if spec["hash"] in source.entries:
                    raw = edited(qts_relocate.read_raw(source, slots, spec["hash"]), spec["edit"])
                else:
                    raw = b"x"
                assets.append({"file_hash": spec["hash"], "raw": raw})
            logs: list[str] = []

            def run(target=target, assets=assets, logs=logs):
                written = qts_insert.add_assets(package_id, target, assets, source, logs.append)
                return written

            result = _run(run)
            files = [[name, hashlib.sha256((target / name).read_bytes()).hexdigest()]
                     for name in (f"{package_id}.db", f"{package_id}_0.db")]
            rec.write("add_assets", {"package_id": package_id, "source": str(source_dir),
                                     "pristine": str(pristine), "assets": specs},
                      {"result": result, "log": logs, "files": files})
            shutil.rmtree(target)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("out", type=Path)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--layer", type=Path, action="append", default=[])
    parser.add_argument("--prime", type=Path, help="prime packages to add assets from (qts_insert)")
    parser.add_argument("--only-insert", action="store_true")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    args.work.mkdir(parents=True, exist_ok=True)
    rec = Recorder(args.out)
    if not args.only_insert:
        _grid(rec)
        _shards(rec, args.work, args.layer)
        _packages(rec, args.layer)
        _fingerprints(rec, args.work, args.layer)
    if args.prime:
        _insert(rec, args.work, args.prime, args.layer[0])
    print(f"{rec.count} calls recorded in {args.out / 'calls.jsonl'}")


if __name__ == "__main__":
    main()
