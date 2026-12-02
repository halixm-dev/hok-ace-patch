"""Compare the Rust and Python APK alignment checkers on real and synthetic APKs."""
from __future__ import annotations

import argparse
from io import BytesIO
from pathlib import Path
import struct
import subprocess
import sys
from tempfile import TemporaryDirectory
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parents[2]


def elf(*, alignment: int = 16384, memory_size: int = 1) -> bytes:
    header = bytearray(64)
    header[:6] = b"\x7fELF\x02\x01"
    struct.pack_into("<H", header, 18, 183)
    struct.pack_into("<Q", header, 32, 64)
    struct.pack_into("<HH", header, 54, 56, 2)
    return bytes(header) + struct.pack("<IIQQQQQQ", 1, 5, 176, 176, 0, 1, memory_size, alignment) + bytes(56) + b"x"


def fixture(path: Path, *, alignment: int = 16384, memory_size: int = 1) -> None:
    nested = BytesIO()
    with ZipFile(nested, "w", ZIP_DEFLATED) as archive:
        archive.writestr("module/lib.so", elf(alignment=alignment, memory_size=memory_size))
    with ZipFile(path, "w", ZIP_DEFLATED) as archive:
        archive.writestr("assets/chaquopy/requirements-common.imy", nested.getvalue())
        archive.writestr("assets/chaquopy/asset.imy", b"plain file")
        archive.writestr("lib/arm64-v8a/libfixture.so", elf())


def compare(binary: Path, apk: Path, work: Path, expected: int, error: str = "") -> None:
    reference = ROOT / "tools/research/check_android_native.py"
    expected_report = work / "python.json"
    actual_report = work / "rust.json"
    for file in (expected_report, actual_report):
        file.unlink(missing_ok=True)
    python = subprocess.run([sys.executable, reference, apk, "--report", expected_report],
                            capture_output=True, check=False)
    rust = subprocess.run([binary, apk, "--report", actual_report], capture_output=True, check=False)
    assert python.returncode == rust.returncode == expected, (apk, python.stderr, rust.stderr)
    assert python.stdout.splitlines() == rust.stdout.splitlines(), (apk, python.stdout, rust.stdout)
    if error:
        assert rust.stderr.decode().strip() == error and error in python.stderr.decode(), apk
        assert not actual_report.exists() and not expected_report.exists(), apk
    else:
        assert expected_report.read_bytes() == actual_report.read_bytes(), apk
    print(f"{apk.name}: status, output and report match", flush=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("apk", type=Path)
    args = parser.parse_args()
    binary, apk = args.binary.resolve(strict=True), args.apk.resolve(strict=True)
    with TemporaryDirectory(prefix="apk-elf-parity-") as temporary:
        work = Path(temporary)
        compare(binary, apk, work, 0)
        for name, alignment, memory_size, status, error in (
            ("aligned", 16384, 1, 0, ""),
            ("misaligned", 4096, 1, 1, ""),
            ("invalid", 16384, 0, 1, "Invalid ELF load segment"),
        ):
            case = work / f"{name}.apk"
            fixture(case, alignment=alignment, memory_size=memory_size)
            compare(binary, case, work, status, error)


if __name__ == "__main__":
    main()
