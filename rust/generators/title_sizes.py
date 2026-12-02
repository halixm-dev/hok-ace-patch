"""Record the reference title sizes for the Rust atlas layout tool (ADR-028)."""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
OUTPUT = ROOT / "rust/hokace/core/data/title_sizes.json"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    sys.path.insert(0, str(ROOT / "tools/research"))
    import atlas_sprites as reference

    titles = reference.mg.ATLAS_LABELS[reference.SECRET_TITLES]
    data = {
        "points": reference.TITLE_POINTS,
        "titles": {name: [text, reference.title_size(text)] for name, text in sorted(titles.items())},
    }
    encoded = (json.dumps(data, indent=1) + "\n").encode()
    if args.check:
        if OUTPUT.read_bytes() != encoded:
            print(f"{OUTPUT} is out of date", file=sys.stderr)
            return 1
    else:
        OUTPUT.write_bytes(encoded)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
