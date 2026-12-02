"""Check the Rust continuation-control CLI against a synthetic Python capture."""
from __future__ import annotations

import argparse
import json
import subprocess
import sys
import tempfile
from pathlib import Path

import lz4.block

from runtime_tap import ROOT, _index, _shard

REFERENCE = ROOT / "tools/research/compare_continuation_controls.py"
SUMMARY = "device_patch_summary.json"
WORK = r"D:\scratch\run\work"
GAME = r"D:\scratch\game\WXQ_Data\Package\builtin"


def package(root: Path, raw: bytes) -> None:
    folder = root / "1"
    folder.mkdir(parents=True)
    asset = 0x1234
    payload = lz4.block.compress(raw, store_size=False)
    (folder / "1.db").write_bytes(_index([(asset, 1, 307200, len(raw))]))
    (folder / "1_0.db").write_bytes(_shard([(asset, 0, payload, len(raw), 0x12345678)]))


def write_json(path: Path, data: dict) -> None:
    path.write_text(json.dumps(data), encoding="utf-8")


def verify(binary: Path, root: Path) -> None:
    pristine = root / "game/WXQ_Data/Package/builtin"
    staged = root / "out"
    apk = root / "game.apk"
    apk.write_bytes(b"APK input identity")
    package(pristine, bytes(range(32, 112)))
    package(staged, bytes(range(33, 113)))
    note = staged / "nested/\u00e9vidence.txt"
    note.parent.mkdir()
    note.write_bytes(b"created")
    summary = staged / SUMMARY
    builtin = {"package_id": "15", "mode": "rebuilt", "source_package": GAME + r"\15"}
    prime = {"package_id": "21", "mode": "added-from-apk", "source_package": WORK + r"\prime\21"}
    posix = {"package_id": "10", "mode": "added-from-apk", "source_package": "/tmp/work/prime/10"}
    write_json(summary, {"packages": [builtin, prime, posix, {"package_id": "1"}]})

    def parity(*args: str | Path, status: int, error: str = "") -> str:
        reference = subprocess.run([sys.executable, REFERENCE, *args], capture_output=True, text=True)
        actual = subprocess.run([binary, *args], capture_output=True, text=True)
        for run in (reference, actual):
            assert run.returncode == status, (args, run.returncode, run.stdout, run.stderr)
            assert error in run.stderr, (args, run.stderr, error)
        assert actual.stdout == reference.stdout, (args, reference.stdout, actual.stdout)
        return actual.stdout

    capture = ("capture", "--staged", staged, "--pristine", pristine, "--apk", apk, "--report")
    want, have = root / "python.json", root / "rust.json"
    for command, report in (([sys.executable, REFERENCE], want), ([binary], have)):
        subprocess.run([*command, *capture, report], check=True, capture_output=True)
    assert want.read_bytes() == have.read_bytes(), (want, have)
    data = json.loads(have.read_bytes())
    assert data["delta"]["range_bytes"] > 0
    assert data["delta"]["kept_body_bytes"] > 0
    assert data["delta"]["assets"]["1"]["0000000000001234"]
    assert data["delta"]["bodies"]["1"]["0000000000001234"]["chunks"]
    assert "nested/\u00e9vidence.txt" in data["output"]
    assert SUMMARY not in data["output"]
    assert [p.get("source_package") for p in data["summary"]["packages"]] == [
        "<builtin>/15", "<work>/prime/21", "<work>/prime/10", None,
    ]

    parity("compare", want, have, status=0)
    older = root / "older.json"
    write_json(older, {**data, "normalizations": data["normalizations"][:1]})
    parity("compare", older, have, status=0)
    write_json(older, {**data, "schema": True})
    parity("compare", older, have, status=0)
    write_json(older, {**data, "output": {}, "apk": {}})
    assert parity("compare", older, have, status=1).strip().endswith("apk, output")
    write_json(older, {**data, "schema": 2})
    parity("compare", older, have, status=2, error="Unsupported control schema")

    original = have.read_bytes()
    parity(*capture, have, status=1)
    assert have.read_bytes() == original
    for report in (staged / "refused.json", pristine / "refused.json"):
        parity(*capture, report, status=2, error="Report must be outside both input directories")
        assert not report.exists()
    apk_bytes = apk.read_bytes()
    parity(*capture, apk, status=2, error="Report must not replace the APK input")
    assert apk.read_bytes() == apk_bytes

    rejected = root / "refused.json"
    for record, error in (
        ({**prime, "source_package": WORK + r"\prime\10"}, "unrecognized prime source path"),
        ({**prime, "source_package": WORK + r"\other\21"}, "unrecognized prime source path"),
        ({**prime, "mode": "rebuilt"}, "unrecognized summary source path"),
        ({**builtin, "source_package": GAME + r"\15\nested"}, "unrecognized package path"),
        ({**builtin, "source_package": GAME + "\\"}, "unrecognized package path"),
    ):
        write_json(summary, {"packages": [record]})
        parity(*capture, rejected, status=1, error=error)
        assert not rejected.exists()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--work-parent", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="continuation-", dir=args.work_parent) as work:
        verify(args.binary.resolve(), Path(work))
    print("PASS byte-identical continuation capture and 14 comparison and refusal checks")


if __name__ == "__main__":
    main()
