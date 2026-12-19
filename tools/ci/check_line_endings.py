"""Report staged files whose line endings were mixed by this commit.

A file counts as mixed when it contains at least one CRLF sequence and at least one
bare LF (a newline not preceded by CR). The local pre-commit hook passes the
staged path list; with no arguments every tracked file is scanned. Exits 0 when
clean, 1 when any path is mixed.

Note: this repo is checked out with `core.autocrlf=true` on Windows, so most
working-copy files are CRLF while some are LF; mixing endings inside one file
happens when an editor (for example the `edit` tool) writes LF lines into a CRLF
file. Use the hook to catch that at commit time.
"""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

SKIP_SUFFIXES = {
    ".png", ".jpg", ".jpeg", ".gif", ".webp", ".ico", ".icns", ".bmp",
    ".zip", ".gz", ".apk", ".exe", ".dll", ".so", ".dylib", ".a", ".o", ".rlib",
    ".db", ".bin", ".luac", ".pyc", ".class", ".jar", ".woff", ".woff2",
    ".ttf", ".otf", ".pdf", ".mp3", ".mp4", ".wav", ".ogg", ".aidl",
}


def _tracked_files() -> list[Path]:
    out = subprocess.run(["git", "ls-files", "-z"], capture_output=True, check=True).stdout
    return [Path(p) for p in out.decode("utf-8").split("\0") if p]


def _is_mixed(path: Path) -> bool:
    if path.suffix.lower() in SKIP_SUFFIXES:
        return False
    try:
        data = path.read_bytes()
    except OSError:
        return False
    if b"\0" in data[:8192] or b"\r\n" not in data:
        return False
    return b"\n" in data.replace(b"\r\n", b"")


def main(argv: list[str]) -> int:
    paths = [Path(a) for a in argv[1:]] or _tracked_files()
    mixed = [str(p) for p in paths if p.is_file() and _is_mixed(p)]
    for p in mixed:
        print(f"mixed line endings: {p}", file=sys.stderr)
    return 1 if mixed else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
