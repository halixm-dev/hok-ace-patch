"""Compare Rust BC7 synthetic generation and replay with the Python reference.

Run with Python 3.12 and the project's requirements installed:
    .venv/Scripts/python.exe rust/harness/bc7_corpus_parity.py <bc7_corpus.exe>
Pass --work <dir> to also replay an existing corpus without writing to it.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path
from tempfile import gettempdir
from uuid import uuid4

REFERENCE = Path(__file__).resolve().parents[2] / "tools" / "research" / "bc7_corpus.py"
TIMING_LINE = re.compile(
    r"(.*): encode_block via (python|native) over (\d+) blocks: median (\d+\.\d{3}) s "
    r"\((\d+\.\d{3}), (\d+\.\d{3}), (\d+\.\d{3})\)"
)
sys.path.insert(0, str(REFERENCE.parent))

from bc7_corpus import MODES, MODE_BYTES, RECORD, _record, _synthetic_inputs  # noqa: E402


def _run(command: list[str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(command, capture_output=True, encoding="utf-8",
                          env={**os.environ, "PYTHONUTF8": "1"})


def _compare_synthetic(binary: Path, root: Path) -> bytes:
    python_work, rust_work = root / "python synthetic", root / "rust synthetic"
    rust_corpus = rust_work / "corpus"
    rust_corpus.mkdir(parents=True)
    for name in ("synthetic.bin", "synthetic.json"):
        (rust_corpus / name).write_bytes(b"old contents")
    expected = _run([sys.executable, str(REFERENCE), "synthetic", "--work", str(python_work)])
    actual = _run([str(binary), "synthetic", "--work", str(rust_work)])
    want = expected.returncode, expected.stdout, expected.stderr
    got = actual.returncode, actual.stdout, actual.stderr
    if expected.returncode != 0 or actual.returncode != 0:
        raise AssertionError(f"synthetic command\nPython: {want!r}\nRust:   {got!r}")

    python_corpus = python_work / "corpus"
    reference = (python_corpus / "synthetic.bin").read_bytes()
    generated = (rust_corpus / "synthetic.bin").read_bytes()
    if generated != reference:
        offset = next((i for i, (a, b) in enumerate(zip(reference, generated)) if a != b),
                      min(len(reference), len(generated)))
        record, byte = divmod(offset, RECORD)
        raise AssertionError(f"synthetic.bin differs at record {record}, byte {byte} "
                             f"(Python length {len(reference)}, Rust length {len(generated)})")
    expected_meta = json.loads((python_corpus / "synthetic.json").read_text(encoding="utf-8"))
    actual_meta = json.loads((rust_corpus / "synthetic.json").read_text(encoding="utf-8"))
    expected_env, actual_env = expected_meta.pop("environment"), actual_meta.pop("environment")
    if expected_meta != actual_meta:
        raise AssertionError(f"synthetic.json\nPython: {expected_meta!r}\nRust:   {actual_meta!r}")
    if actual_env.get("encoder") != "hokace-codecs" or actual_env.get("patcher") != expected_env["patcher"]:
        raise AssertionError(f"synthetic.json Rust environment: {actual_env!r}")
    if got != want:
        raise AssertionError(f"synthetic command\nPython: {want!r}\nRust:   {got!r}")
    print(f"PASS: synthetic command matched {len(reference) // RECORD} records and all three hashes", flush=True)
    return reference


def _replay_output(stdout: str, backend: str) -> tuple[list[str], list[tuple[str, str]]]:
    lines = []
    timings = []
    for line in stdout.splitlines():
        match = TIMING_LINE.fullmatch(line)
        if match:
            name, label, count, median, *runs = match.groups()
            if label != backend or float(median) != sorted(map(float, runs))[1]:
                raise AssertionError(f"invalid {backend} timing: {line}")
            timings.append((name, count))
            continue
        if backend == "python":
            line = re.sub(r", python (matches|DIFFERS)", r", native \1", line)
            # Keep the counter values while moving them to the Rust backend's label.
            line = re.sub(r"\{'native': 0, 'python': (\d+)\}", r"{'native': \1, 'python': 0}", line)
        lines.append(line)
    return lines, timings


def _compare(binary: Path, work: Path, final: bool, status: int | None = None, *, timing: bool = False) -> None:
    args = ["replay", "--work", str(work)] + (["--final"] if final else [])
    expected = _run([sys.executable, str(REFERENCE), *args, "--backend", "python"])
    timing_args = ["--timing"] if timing else []
    actual = _run([str(binary), *args, "--backend", "native", *timing_args])
    want_lines, want_timings = _replay_output(expected.stdout, "python")
    got_lines, got_timings = _replay_output(actual.stdout, "native")
    want = (expected.returncode, want_lines, want_timings if timing else [], expected.stderr)
    got = (actual.returncode, got_lines, got_timings, actual.stderr)
    if got != want or (status is not None and expected.returncode != status):
        raise AssertionError(f"{work.name}, final={final}\nPython: {want!r}\nRust:   {got!r}")


def _flip(record: bytes, *offsets: int) -> bytes:
    data = bytearray(record)
    for offset in offsets:
        data[offset] ^= 1
    return bytes(data)


def _fixtures(root: Path, random_blocks: int, reference: bytes) -> list[tuple[Path, bool, int]]:
    count = len(_synthetic_inputs(random_blocks=0)) + random_blocks
    records = [reference[i:i + RECORD] for i in range(0, min(count * RECORD, len(reference)), RECORD)]
    if count > len(records):
        records.extend(_record(raw) for raw in _synthetic_inputs(random_blocks=random_blocks)[len(records):])
    record = records[0]
    cases = []

    def add(name: str, files: dict[str, bytes], final: bool, status: int) -> None:
        work = root / name
        folder = work / "corpus"
        folder.mkdir(parents=True)
        for filename, data in files.items():
            (folder / filename).write_bytes(data)
        cases.append((work, final, status))

    middle = len(records) // 2
    add("valid", {"z.bin": b"".join(records[middle:]), "a.bin": b"".join(records[:middle]),
                  "blank.bin": b"", ".bin": b"", "ignored.json": b"invalid metadata"}, True, 0)
    cases.append((root / "missing", True, 1))
    add("empty-folder", {}, False, 1)
    add("empty-files", {"a.bin": b"", "b.bin": b""}, True, 1)
    for size in (1, RECORD - 1, RECORD + 1):
        add(f"bad-size-{size}", {"a.bin": record, "b.bin": (record * 2)[:size], "z.bin": record}, True, 1)

    starts = [80 + i * MODE_BYTES for i in range(len(MODES))]
    # One input per mode and mismatch kind keeps each diagnostic visible before the cutoff.
    for i, (mode, index_mode) in enumerate(MODES):
        start = starts[i]
        add(f"corrupt-{mode}-{index_mode}", {"bad.bin": _flip(record, start) + _flip(record, start + 16)},
            False, 1)
    add("block-before-pixels", {"a.bin": _flip(record, starts[0], starts[0] + 16)}, False, 1)
    add("mode-cutoff", {"a.bin": _flip(record, *starts[:3]), "b.bin": _flip(record, *starts),
                        "z.bin": record}, True, 1)
    add("final-only", {"a.bin": _flip(record, 64) * 6, "z.bin": record}, True, 1)
    cases.append((root / "final-only", False, 0))
    add("mixed-cutoff", {"a.bin": _flip(record, 64) * 5 + _flip(record, starts[0]), "z.bin": record}, True, 1)
    return cases


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--blocks", type=int, default=400)
    parser.add_argument("--work", type=Path, action="append", default=[])
    args = parser.parse_args()
    if args.blocks < 0:
        parser.error("--blocks needs to be nonnegative")
    binary = args.binary.resolve(strict=True)
    # Python 3.12's private Windows temp-directory ACL excludes sandboxed child processes.
    directory = Path(gettempdir()).resolve() / f"hokace-bc7-parity-{uuid4().hex}"
    directory.mkdir()
    try:
        reference = _compare_synthetic(binary, directory)
        cases = _fixtures(directory, args.blocks, reference)
        for work, final, status in cases:
            _compare(binary, work, final, status)
        for name, status in (("final-only", 1), ("mode-cutoff", 1), ("empty-folder", 1)):
            _compare(binary, directory / name, True, status, timing=True)
        print("PASS: replay timing checks, including the mismatch cutoff", flush=True)
    finally:
        shutil.rmtree(directory)
    for work in args.work:
        _compare(binary, work, True)
    print(f"PASS: {len(cases)} fixture scenarios, {args.blocks} seeded random blocks, "
          f"{len(args.work)} existing corpus directories")


if __name__ == "__main__":
    main()
