"""Check the Rust watchdog decoder and historical assertions with Python and synthetic files.

Run with .venv/Scripts/python.exe rust/harness/check_watchdog_history_parity.py <checker.exe>.
All fixture files are generated in a temporary directory.
"""
from __future__ import annotations

import argparse
import io
import json
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import unittest
from datetime import datetime, timedelta
from pathlib import Path
from tempfile import gettempdir
from uuid import uuid4

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools" / "research"))
import check_watchdog_history as checker
import watchdog_history as decoder

WHEN = (2026, 10, 16, 10, 5, 35, 506)
MEMBER = "Watchdog/History.db"


def _body(text=b"1|prime|base", when=WHEN, kind=2, *, marker=8, body=None, length=None, tail=b"") -> bytes:
    return struct.pack("<11I", marker, len(text) if body is None else body, *when, kind,
                       len(text) if length is None else length) + text + tail


def _append(data: bytearray, payload: bytes, *, marker=-1, size=None, offset_delta=0) -> None:
    data.extend(bytes(-len(data) % 4))
    data.extend(struct.pack("<IiIQ", len(data) + offset_delta, marker,
                            len(payload) if size is None else size, 0xDEADBEEF01020304))
    data.extend(payload)


def _decoder_fixture() -> bytes:
    data = bytearray(b"arbitrary header bytes")
    _append(data, _body(b"2|later", when=(2026, 10, 16, 10, 6, 2, 1)))
    malformed = [b"", b"\0" * 43, _body(marker=9), _body(b""), _body(body=0),
                 _body(length=2**32 - 1), _body(body=2, length=3), _body(b"1|\xff")]
    for payload in malformed:
        _append(data, payload)
    for options in ({"marker": -2}, {"size": 0}, {"size": 2**32 - 1}, {"offset_delta": 4}):
        _append(data, _body(), **options)
    invalid_dates = [
        (0, 0), (0, 10000), (0, 2**32 - 1), (1, 0), (1, 13), (2, 0), (2, 32),
        (3, 24), (4, 60), (5, 60), (6, 1000), (6, 2**32 - 1),
    ]
    for field, invalid in invalid_dates:
        when = list(WHEN)
        when[field] = invalid
        _append(data, _body(when=when))
    for year, month, day in ((1900, 2, 29), (2100, 2, 29), (2025, 2, 29), (2026, 4, 31)):
        _append(data, _body(when=(year, month, day, *WHEN[3:])))

    _append(data, _body(b"007", when=(2000, 2, 29, 23, 59, 59, 999), body=9000))
    _append(data, _body(b"1|wrong kind", kind=2**32 - 1))
    _append(data, _body(b"|empty package"))
    _append(data, _body(b"-1|nonnumeric package"))
    _append(data, _body(b"3|at cutoff"))
    _append(data, _body(b"4|tie follows", tail=b"\xff" * 12))
    _append(data, _body(b"5|\x00\x7f\n", when=(1, 1, 1, 0, 0, 0, 0)))
    _append(data, _body(b"9|max date", when=(9999, 12, 31, 23, 59, 59, 999)))

    # The reader scans every four bytes, including a valid slot inside a rejected payload.
    outer_offset = (len(data) + 3) // 4 * 4
    nested = _body(b"6|nested valid slot")
    outer_body = b"\0" * 44 + struct.pack("<IiIQ", outer_offset + 64, -1, len(nested), 0) + nested
    _append(data, outer_body)
    unaligned = (len(data) + 3) // 4 * 4 + 1
    data.extend(bytes(unaligned - len(data)))
    payload = _body(b"0|unaligned slot")
    data.extend(struct.pack("<IiIQ", unaligned, -1, len(payload), 0) + payload)
    _append(data, _body(b"8|ends exactly at EOF"))
    return bytes(data)


def _run(binary: Path, *args: str | Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run([str(binary), *(str(arg) for arg in args)], capture_output=True, encoding="utf-8")


def _run_decoder(binary: Path, root: Path) -> None:
    data = _decoder_fixture()
    records = decoder.parse(data)
    assert [record.package for record in records] == ["2", "007", "1", "", "-1", "3", "4", "5", "9", "6", "8"]
    cases = {"empty": b"", "garbage": b"\xff" * 4096, "mixed": data, "truncated": data[:-1]}
    cutoffs = (None, "2026-10-16T10:05:35.506", "2026-10-16T10:05:35.505999",
               "0001-01-01T00:00:00", "9999-12-31T23:59:59.999999")
    for name, fixture in cases.items():
        path = root / f"{name}.db"
        path.write_bytes(fixture)
        for since in cutoffs if name == "mixed" else (None,):
            actual = _run(binary, "decode", path, *(["--since", since] if since else []))
            expected = decoder.parse(fixture)
            if since:
                expected = decoder.merges_after(expected, datetime.fromisoformat(since))
            want = [{"when": r.when.isoformat(), "kind": r.kind, "text": r.text,
                     "package": r.package, "merge": r.merge} for r in expected]
            if actual.returncode or actual.stderr or json.loads(actual.stdout) != want:
                raise AssertionError(f"decode {name} since {since}: {actual}\nExpected {want!r}")

    for invalid in ("1900-02-29T00:00:00", "2026-10-16T24:00:00", "2026-10-16T10:05:35.0000000"):
        actual = _run(binary, "decode", root / "mixed.db", "--since", invalid)
        assert actual.returncode == 2 and not actual.stdout, actual


def _archive(path: Path, entries: list[tuple[str, bytes]], mode="w") -> None:
    with tarfile.open(path, mode) as out:
        for name, data in entries:
            info = tarfile.TarInfo(name)
            info.size = len(data)
            out.addfile(info, io.BytesIO(data))


def _run_checker(binary: Path, root: Path) -> None:
    history = bytearray()
    first = datetime(2026, 10, 16, 10, 5, 35)
    for i in reversed(range(214)):
        event = first + timedelta(milliseconds=i * 27506 // 213)
        when = (event.year, event.month, event.day, event.hour, event.minute, event.second, event.microsecond // 1000)
        _append(history, _body(f"{i % 9}|some hashes".encode(), when=when))
    stuck = root / "stuck.db"
    data = bytearray()
    _append(data, _body(b"package=playerdata", kind=0))
    stuck.write_bytes(data)

    tar, gz, missing_member, bad_history = (root / name for name in ("plain.tar", "compressed.tar.gz", "missing.tar", "bad.tar"))
    entries = [(MEMBER, b"discard this duplicate"), ("other", b"junk"), (MEMBER, bytes(history))]
    _archive(tar, entries)
    _archive(gz, entries, "w:gz")
    _archive(missing_member, entries[1:2])
    _archive(bad_history, [(MEMBER, b"")])
    missing = root / "absent"
    cases = [(missing, missing, (1, 4, 0)), (missing, stuck, (2, 3, 0)),
             (tar, missing, (4, 1, 0)), (tar, stuck, (5, 0, 0)), (gz, stuck, (5, 0, 0)),
             (missing_member, stuck, (2, 0, 3)), (bad_history, stuck, (2, 0, 3))]
    for snapshot, stuck_path, expected in cases:
        checker.SNAPSHOT_1601, checker.STUCK_1022 = snapshot, stuck_path
        python = unittest.TestResult()
        suite = unittest.defaultTestLoader.loadTestsFromModule(checker)
        tests = [test for group in suite for test in group]
        suite.run(python)
        failed = len(python.errors) + len(python.failures)
        skipped = len(python.skipped)
        assert (python.testsRun - skipped - failed, skipped, failed) == expected, python
        statuses = {test: "FAIL" for test, _ in python.errors + python.failures}
        statuses.update((test, "SKIP") for test, _ in python.skipped)
        want = [(statuses.get(test, "PASS"), ".".join(test.id().rsplit(".", 2)[-2:])) for test in tests]
        rust = _run(binary, "--snapshot", snapshot, "--stuck", stuck_path)
        got = re.findall(r"^(PASS|SKIP|FAIL) ([^:\s]+)", rust.stdout, re.MULTILINE)
        assert got == want, (got, want)
        summary = re.search(r"^(\d+) passed, (\d+) skipped, (\d+) failed$", rust.stdout, re.MULTILINE)
        assert summary and tuple(map(int, summary.groups())) == expected, rust
        assert rust.returncode == int(bool(failed)) and not rust.stderr, rust


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    binary = parser.parse_args().binary.resolve(strict=True)
    root = Path(gettempdir()).resolve() / f"hokace-watchdog-parity-{uuid4().hex}"
    root.mkdir()
    try:
        _run_decoder(binary, root)
        _run_checker(binary, root)
    finally:
        shutil.rmtree(root)
    print("PASS: watchdog decoder, date and file order, strict cutoff, and seven historic checker scenarios")


if __name__ == "__main__":
    main()
