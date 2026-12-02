"""Compare the Python and Rust lineup verifiers against a game dump and its APK."""
from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from zipfile import ZipFile

import lz4.block

from runtime_tap import ROOT, _index, _shard

RESEARCH = ROOT / "tools/research"
REFERENCE = RESEARCH / "check_lineup_cycle.py"
PRIME = "assets/bin/Data/Package/builtin/1/"


def write_package(root: Path, asset: int, raw: bytes) -> None:
    folder = root / "1"
    folder.mkdir(parents=True)
    chunks = [raw[start:start + 307200] for start in range(0, len(raw), 307200)]
    slots = [(asset, i, lz4.block.compress(chunk, store_size=False), len(chunk), i + 1)
             for i, chunk in enumerate(chunks)]
    (folder / "1.db").write_bytes(_index([(asset, 1, 307200, len(raw))]))
    (folder / "1_0.db").write_bytes(_shard(slots))


def extract_prime(apk: Path, target: Path) -> None:
    target.mkdir(parents=True)
    with ZipFile(apk) as archive:
        for member in ("1.db", "1_0.db"):
            with archive.open(PRIME + member) as source, (target / member).open("xb") as output:
                shutil.copyfileobj(source, output)


def verify(binary: Path, game: Path, apk: Path, work: Path) -> None:
    prime = work / "prime"
    extract_prime(apk, prime / "1")
    env = {**os.environ, "HOK_CODECS": "python", "PYTHONUTF8": "1"}

    def compare(*args: str | Path, status: int | None = None) -> subprocess.CompletedProcess:
        expected = subprocess.run([sys.executable, REFERENCE, *args], cwd=ROOT, env=env,
                                  capture_output=True, text=True, encoding="utf-8")
        actual = subprocess.run([binary, *args], cwd=ROOT, env=env,
                                capture_output=True, text=True, encoding="utf-8")
        assert actual.returncode == expected.returncode, (actual, expected)
        allowed = (0, 1) if status is None else (status,)
        assert expected.returncode in allowed, expected
        assert expected.stdout == actual.stdout, (expected.stdout, actual.stdout)
        return actual

    live = compare("--game", game, "--prime", prime)
    assert live.stdout.count("-> {") >= 2, live
    assert "prime " in live.stdout and "override " in live.stdout, live

    sys.path.insert(0, str(RESEARCH))
    import check_lineup_cycle as reference

    reference.install_terminology(log=lambda _message: None)
    catalogs = {code: (reference.adaptive.load_catalog(directory), reference.for_catalog(directory).resource_terms)
                for code, directory in reference.CATALOGS.items()}
    catalog, terms = catalogs["id"]
    raw_assets = dict(reference._assets(reference._package_dir(game, "1"),
                                       set(reference.lineup_codes.LINEUP_BINS)))
    for name, raw in raw_assets.items():
        changed = reference.extra_text.rewrite_config(int(name, 16), raw, catalog, lambda _: None, terms)
        if changed and all(reference._ok(reference.check_bin(int(name, 16), raw, *translation))
                           for translation in catalogs.values()):
            break
    else:
        raise AssertionError("No passing lineup asset available for the control fixture")
    original, control, cycle = (work / folder for folder in ("original", "control", "cycle"))
    for root, data in ((original, raw), (control, raw), (cycle, changed)):
        write_package(root, int(name, 16), data)
    summary = cycle / "device_patch_summary.json"
    args = ("--game", original, "--prime", original, "--control", control, "--cycle", cycle, "--language", "id")
    summary.write_text(json.dumps({"cycle_assets": [name]}), encoding="utf-8")
    matched = compare(*args, status=0)
    assert "cycle is the pass's output: True" in matched.stdout
    summary.write_text(json.dumps({"cycle_assets": []}), encoding="utf-8")
    compare(*args, status=1)
    verdict = live.stdout.splitlines()[-1]
    print(f"PASS exact Rust/Python lineup reports and cycle comparison "
          f"({live.stdout.count('-> {')} layer/language checks, real-data verdict: {verdict})")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--game", required=True, type=Path)
    parser.add_argument("--apk", required=True, type=Path)
    parser.add_argument("--work-parent", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(dir=args.work_parent, prefix="lineup-cycle-") as work:
        verify(args.binary.resolve(), args.game.resolve(), args.apk.resolve(), Path(work))


if __name__ == "__main__":
    main()
