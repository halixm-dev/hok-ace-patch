"""Record ``tools/package_rebuild``'s append path for the Rust port (rust/MAP.md, wave 4).

Cases, each a line of ``<dir>/calls.jsonl`` (``{"fn", "args", "result"}``):

- ``extract_prime`` of every index, of two packages with one the APK lacks, and the same again
  (the size check skips the copy);
- ``transform`` (``make_transform``) on every asset of the prime packages 1 and 1050016095 that it
  may change, per ``--catalog``, with no candidates and with every candidate, beside its log and the
  textures it refused;
- ``add_prime_only`` over each ``--layer`` and catalog into an empty output, again into that output,
  and with package 1 skipped.

Outputs are SHA-256 digests; a result is ``{"ok": ...}`` or ``{"error": ...}`` beside the log.

    set HOK_CODECS=python
    set HOK_ASTC_ENCODER=python
    .venv\\Scripts\\python.exe rust\\harness\\rebuild_tap.py <dir> --work <scratch> --apk <normal.apk> ^
        --layer <game> ... --catalog resources\\catalog --catalog resources\\catalog_id
    cargo run --release -p hokace-core --example rebuild_replay -- <dir> <scratch>

The calls run in this order in one process: the ASTC encoder's first block sets a process-wide quirk.
Migration tooling, run by hand: the exe, the APK and ``tools/`` never import it.
"""
from __future__ import annotations

import argparse
import hashlib
import os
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

import engine_hooks  # noqa: E402
import extra_text  # noqa: E402
import package_rebuild as pr  # noqa: E402
import qts_relocate  # noqa: E402
from extensions_tap import tree  # noqa: E402
from relocate_tap import Recorder, _run  # noqa: E402
from wxq_patch import adaptive, qtsvfs  # noqa: E402

TRANSFORM_PACKAGES = ("1", "1050016095")


def digest(data):
    return None if data is None else {"sha256": hashlib.sha256(data).hexdigest(), "len": len(data)}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("out", type=Path)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--apk", type=Path, required=True)
    parser.add_argument("--layer", type=Path, action="append", default=[])
    parser.add_argument("--catalog", type=Path, action="append", default=[])
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    engine_hooks.install_btree_slot_map()
    rec = Recorder(args.out)
    shutil.rmtree(args.work / "extract", ignore_errors=True)
    for name, ids, index_only in (("index", None, True), ("index", None, True),
                                  ("two", ["1050016095", "nope"], False), ("two", ["1050016095", "nope"], False)):
        target = args.work / "extract" / name
        rec.call("extract_prime", {"apk": str(args.apk), "ids": ids, "target": str(target), "index_only": index_only},
                 lambda: {"found": {k: str(v) for k, v in pr.extract_prime(args.apk, None if ids is None else set(ids),
                                                                         target, index_only).items()},
                          "files": tree(target)})
    prime = pr.extract_prime(args.apk, set(TRANSFORM_PACKAGES), args.work / "prime")
    candidates = sorted(extra_text.CANDIDATE_ASSETS)
    for catalog_dir in args.catalog:
        catalog = adaptive.load_catalog(catalog_dir)
        for cands in ([], candidates):
            for package_id in TRANSFORM_PACKAGES:
                package = qtsvfs.QtsPackage(prime[package_id])
                slots = package.build_slot_map()
                logs: list[str] = []
                refused: set[int] = set()
                transform = pr.make_transform(catalog, catalog_dir, logs.append, refused, frozenset(cands))
                wanted = transform.graphics | transform.tables | transform.scripts | transform.config
                results = []
                for file_hash in package.entries:
                    if file_hash not in wanted or not slots.get(file_hash):
                        continue
                    raw = qts_relocate.read_raw(package, slots, file_hash)
                    if not raw:
                        continue
                    results.append([f"{file_hash:016X}", _run(lambda: digest(transform(file_hash, raw)))])
                rec.write("transform", {"package": str(prime[package_id]), "catalog": str(catalog_dir),
                                        "candidates": [f"{h:016X}" for h in cands]},
                          {"results": results, "log": logs, "refused": sorted(f"{h:016X}" for h in refused)})
                print(f"transform {catalog_dir.name} {package_id} {len(cands)}: {len(results)}", flush=True)
        for layer in args.layer:
            output = args.work / "append-out"
            shutil.rmtree(output, ignore_errors=True)
            output.mkdir(parents=True)
            for case, skip in (("fresh", []), ("staged", []), ("skip", ["1"])):
                if case == "skip":
                    shutil.rmtree(output, ignore_errors=True)
                    output.mkdir(parents=True)
                logs = []
                refused = set()
                transform = pr.make_transform(catalog, catalog_dir, logs.append, refused)
                result = _run(lambda: list(pr.add_prime_only(layer, args.apk, transform, args.work, output,
                                                             set(skip), logs.append)))
                rec.write("add_prime_only", {"game": str(layer), "catalog": str(catalog_dir), "case": case,
                                             "work": str(args.work), "apk": str(args.apk),
                                             "skip": skip},
                          {"result": result, "log": logs, "refused": sorted(f"{h:016X}" for h in refused),
                           "files": tree(output)})
                print(f"add_prime_only {catalog_dir.name} {layer.name} {case}", flush=True)
            shutil.rmtree(output, ignore_errors=True)
    print(f"{rec.count} calls recorded in {args.out / 'calls.jsonl'}")


if __name__ == "__main__":
    main()
