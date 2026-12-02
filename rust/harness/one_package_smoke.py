"""Compare the standalone mobile staging CLIs on a small synthetic package."""
from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory

import lz4.block

from runtime_tap import ROOT, _index, _shard


def fixture(root: Path) -> tuple[Path, Path]:
    game = root / "game"
    package = game / "WXQ_Data" / "Package" / "builtin" / "1"
    package.mkdir(parents=True)
    asset = 0x1234
    original = bytes(range(32, 112))
    changed = b"translated"
    compressed = lz4.block.compress(original, store_size=False)
    (package / "1.db").write_bytes(_index([(asset, 1, 307200, len(original))]))
    (package / "1_0.db").write_bytes(_shard([(asset, 0, compressed, len(original), 0x12345678)]))
    catalog = root / "catalog"
    catalog.mkdir()
    data = {
        "schema": 1, "unique": {}, "contextual": [], "table_hashes": [],
        "graphics": [{
            "hash": f"{asset:016X}", "payload": "translated.bin",
            "source_sha256": hashlib.sha256(original).hexdigest(),
            "patched_sha256": hashlib.sha256(changed).hexdigest(),
        }],
    }
    (catalog / "catalog.json.gz").write_bytes(gzip.compress(json.dumps(data).encode()))
    (catalog / "translated.bin").write_bytes(changed)
    return game, catalog


def run(command: list[str], root: Path, game: Path, catalog: Path, fit: bool) -> tuple:
    work, output = root / "work", root / "out"
    result = subprocess.run(
        [*command, "--runtime", str(ROOT / "resources" / "runtime"), "--game", str(game),
         "--catalog", str(catalog), "--work", str(work), "--output", str(output),
         *(["--fit-only"] if fit else [])],
        cwd=ROOT, env={**os.environ, "HOK_CODECS": "python"}, capture_output=True, check=False,
    )
    assert result.returncode == 0, result.stderr.decode(errors="replace")
    return result.stdout, {
        file.relative_to(output).as_posix(): hashlib.sha256(file.read_bytes()).hexdigest()
        for file in output.rglob("*") if file.is_file()
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    python = [sys.executable, str(ROOT / "tools" / "build_mobile_patch.py")]
    rust = [str(args.binary.resolve())]
    with TemporaryDirectory(prefix="hokace-onepkg-") as directory:
        root = Path(directory)
        game, catalog = fixture(root)
        for fit in (False, True):
            # The report embeds the output path. Replay under the exact same root.
            case = root / "case"
            reference = run(python, case, game, catalog, fit)
            shutil.rmtree(case)
            actual = run(rust, case, game, catalog, fit)
            assert actual == reference, (fit, reference, actual)
            shutil.rmtree(case)
            print(f"Python and Rust match for {'fit-only' if fit else 'full'} staging")


if __name__ == "__main__":
    main()
