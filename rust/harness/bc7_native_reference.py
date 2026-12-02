"""Record Python's smoke, hand-made and random inputs for bc7_corpus check-native."""
from __future__ import annotations

import argparse
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/research"))

import bc7_corpus as corpus
from check_bc7_native import _fixture


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--blocks", type=int, default=400)
    args = parser.parse_args()
    if args.blocks < 0:
        parser.error("--blocks must be non-negative")
    args.work.mkdir(parents=True, exist_ok=False)
    raw, expected = _fixture()
    first = corpus._record(raw)
    assert first[64:80] == expected, "Python's smoke fixture output changed"
    blocks = corpus._synthetic_inputs(random_blocks=args.blocks)
    corpus._write(args.work, "native-check", [first, *(corpus._record(block) for block in blocks)],
                  {"seed": 7, "random_blocks": args.blocks})


if __name__ == "__main__":
    main()
