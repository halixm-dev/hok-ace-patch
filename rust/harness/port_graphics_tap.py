"""Record ``tools/device_extensions.port_graphics`` for the Rust port (rust/MAP.md, wave 4).

For each ``--layer`` and ``--catalog``, every package ``adaptive.discover`` finds is run through
``port_graphics`` into an empty output (``fresh``), then again into that same output (``staged``:
the target slots come from a fresh scan). Each line of ``<dir>/calls.jsonl`` holds the report or
the error, the log and the SHA-256 of every file the call left in the package's output folder.

    set HOK_CODECS=python
    set HOK_ASTC_ENCODER=python
    .venv\\Scripts\\python.exe rust\\harness\\port_graphics_tap.py <dir> --work <scratch> ^
        --layer <game> ... --catalog resources\\catalog --catalog resources\\catalog_id
    cargo run --release -p hokace-core --example port_graphics_replay -- <dir> <scratch>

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
import qts_relocate  # noqa: E402
from extensions_tap import tree  # noqa: E402
from relocate_tap import Recorder, _run  # noqa: E402
from wxq_patch import adaptive  # noqa: E402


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
    output = args.work / "graphics-out"
    for catalog_dir in args.catalog:
        catalog = adaptive.load_catalog(catalog_dir)
        for layer in args.layer:
            packages, _skipped = adaptive.discover(layer, catalog)
            shutil.rmtree(output, ignore_errors=True)
            output.mkdir(parents=True)
            for case in ("fresh", "staged"):
                for package in packages:
                    logs: list[str] = []
                    result = _run(lambda: de.port_graphics(package, catalog, catalog_dir, output, logs.append))
                    rec.write("port_graphics",
                              {"game": str(layer), "catalog": str(catalog_dir), "case": case,
                               "package": package.package_id},
                              {"result": result, "log": logs, "files": tree(output / package.package_id)})
            print(f"{catalog_dir.name} {layer}: {len(packages)} packages", flush=True)
    shutil.rmtree(output, ignore_errors=True)
    print(f"{rec.count} calls recorded in {args.out / 'calls.jsonl'}")


if __name__ == "__main__":
    main()
