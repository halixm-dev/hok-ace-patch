"""Record ``tools/device_extensions.extend_graphics`` for the Rust port (rust/MAP.md, wave 4).

For each ``--layer`` and ``--catalog``: the texture and extra-text passes into an empty output, with
no skip and no candidates, then with package 15 skipped and every candidate enabled. Each line of
``<dir>/calls.jsonl`` holds the result or the error, the log and the SHA-256 of every output file.

    set HOK_CODECS=python
    set HOK_ASTC_ENCODER=python
    .venv\\Scripts\\python.exe rust\\harness\\extend_graphics_tap.py <dir> --work <scratch> ^
        --layer <game> ... --catalog resources\\catalog --catalog resources\\catalog_id
    cargo run --release -p hokace-core --example extend_graphics_replay -- <dir> <scratch>

The calls run in this order in one process: the ASTC encoder's first block sets a process-wide quirk.
Migration tooling, run by hand: the exe, the APK and ``tools/`` never import it.
"""
from __future__ import annotations

import argparse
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

import device_extensions as de  # noqa: E402
import extra_text  # noqa: E402
import qts_relocate  # noqa: E402
from extensions_tap import tree  # noqa: E402
from relocate_tap import Recorder, _run  # noqa: E402


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("out", type=Path)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--layer", type=Path, action="append", default=[])
    parser.add_argument("--catalog", type=Path, action="append", default=[])
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    qts_relocate.install_btree_slot_map()
    rec = Recorder(args.out)
    output = args.work / "extend-graphics-out"
    candidates = sorted(extra_text.CANDIDATE_ASSETS)
    for catalog_dir in args.catalog:
        for layer in args.layer:
            for skip, cands in (([], []), (["15"], candidates)):
                shutil.rmtree(output, ignore_errors=True)
                output.mkdir(parents=True)
                logs: list[str] = []
                result = _run(lambda: list(de.extend_graphics(layer, catalog_dir, output, logs.append,
                                                              set(skip), frozenset(cands))))
                rec.write("extend_graphics", {"game": str(layer), "catalog": str(catalog_dir), "skip": skip,
                                              "candidates": [f"{h:016X}" for h in cands]},
                          {"result": result, "log": logs, "files": tree(output)})
                print(f"{catalog_dir.name} {layer.name} {skip}", flush=True)
    shutil.rmtree(output, ignore_errors=True)
    print(f"{rec.count} calls recorded in {args.out / 'calls.jsonl'}")


if __name__ == "__main__":
    main()
