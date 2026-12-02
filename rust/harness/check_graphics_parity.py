"""Compare the offline Python and Rust check_graphics reports and exit status."""

from __future__ import annotations

import argparse
import difflib
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
REFERENCE = ROOT / "tools" / "research" / "check_graphics.py"
TIME = re.compile(r"^\d+\.\d+s$")
BC7_FRESH = re.compile(
    r"^  PASS  (the Career atlas ports in BC7|the Secret Technique titles draw in BC7)"
    r"  ([1-9]\d*) blocks encoded in \d+\.\d+s$"
)
BC7_RERUN = "  PASS  a re-run over its own output re-encodes nothing  0 blocks encoded"


def normalize(output: str) -> tuple[list[str], list[int]]:
    lines, calls = [], []
    for line in output.splitlines():
        if TIME.fullmatch(line):
            continue
        if fresh := BC7_FRESH.fullmatch(line):
            calls.append(int(fresh[2]))
            line = f"  PASS  {fresh[1]}  {fresh[2]} blocks encoded"
        if line == BC7_RERUN:
            calls.append(0)
        lines.append(line)
    return lines, calls


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", type=Path, required=True)
    parser.add_argument("--game", type=Path)
    parser.add_argument("--table", action="store_true")
    parser.add_argument("--skip-slow", action="store_true")
    args = parser.parse_args()
    command_args = []
    if args.skip_slow:
        command_args.append("--skip-slow")
    if args.game is not None:
        command_args.extend(("--game", str(args.game.resolve(strict=True))))
    if args.table:
        command_args.append("--table")
    env = os.environ | {"PYTHONDONTWRITEBYTECODE": "1", "PYTHONIOENCODING": "utf-8"}

    def run(command: list) -> subprocess.CompletedProcess:
        return subprocess.run(
            [*command, *command_args], cwd=ROOT, env=env, capture_output=True,
            encoding="utf-8", check=False,
        )

    python = run([sys.executable, REFERENCE])
    rust = run([args.bin.resolve(strict=True)])
    if python.stderr or rust.stderr or python.returncode not in (0, 1) or rust.returncode not in (0, 1):
        print(f"Python exit {python.returncode}\n{python.stderr}Rust exit {rust.returncode}\n{rust.stderr}",
              file=sys.stderr)
        for result in (python, rust):
            print("\n".join(result.stdout.splitlines()[-8:]), file=sys.stderr)
        return 1
    expected, calls = normalize(python.stdout)
    actual, rust_calls = normalize(rust.stdout)
    if expected != actual or python.returncode != rust.returncode:
        print(f"Python exit {python.returncode}, Rust exit {rust.returncode}", file=sys.stderr)
        print("\n".join(difflib.unified_diff(expected, actual, "Python", "Rust", lineterm="")),
              file=sys.stderr)
        return 1
    if len(calls) != 4 or calls[1] != 0 or calls[3] != 0 or calls != rust_calls:
        print(f"Incorrect BC7 counts: Python {calls}, Rust {rust_calls}", file=sys.stderr)
        return 1
    sections = [m[1] for line in expected if (m := re.match(r"^\[(\d+)\] ", line))]
    passed = sum(line.startswith("  PASS  ") for line in expected)
    failed = sum(line.startswith("  FAIL  ") for line in expected)
    print(f"Matched sections {', '.join(sections)}. {passed} PASS, {failed} FAIL, exit {rust.returncode}.")
    print(f"BC7 encoder calls matched: Career {calls[0]} -> {calls[1]}, titles {calls[2]} -> {calls[3]}.")
    if args.game:
        for line in expected:
            if "the dump carries catalog textures" in line or "every texture the dump carries is ported" in line:
                print(line.strip())
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
