"""Compare the Rust language payload generator with Python without editing the catalogs."""
from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from unittest.mock import patch

import make_language_payloads as reference
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]


def _run(*command: str | Path) -> tuple[int, str, str]:
    completed = subprocess.run([str(arg) for arg in command], cwd=ROOT,
                               env={**os.environ, "PYTHONUTF8": "1"},
                               capture_output=True, text=True, encoding="utf-8")
    return completed.returncode, completed.stdout, completed.stderr


def _equal(label: str, actual: object, expected: object) -> None:
    if actual != expected:
        raise AssertionError(f"{label}\nPython: {expected!r}\nRust:   {actual!r}")


def _check_copy(binary: Path, root: Path, names: list[str]) -> None:
    source = reference.RESOURCES
    resources = root / "resources"
    catalog = resources / "catalog_id"
    (resources / "catalog").mkdir(parents=True)
    (catalog / "previews").mkdir(parents=True)
    targets = reference.LABELS["catalog_id"]
    graphics = reference._graphics(source / "catalog_id")
    with gzip.open(catalog / "catalog.json.gz", "wt", encoding="utf-8") as handle:
        json.dump({"graphics": [graphics[target] for target, _, _ in targets]}, handle)
    for name in names:
        shutil.copyfile(source / "catalog" / name, resources / "catalog" / name)
        shutil.copyfile(source / "catalog_id" / name, catalog / name)
    for render in {render for _, _, render in targets}:
        path = Path("previews") / f"{render}.png"
        shutil.copyfile(source / "catalog_id" / path, catalog / path)

    first = catalog / names[0]
    data = first.read_bytes()
    first.write_bytes(bytes([data[0] ^ 1]) + data[1:])
    (catalog / names[1]).unlink()

    command = [binary, "--resources", resources]
    python = _run(sys.executable, "-B", "-c",
                  ("import sys; from pathlib import Path; sys.path.insert(0, 'tools/research'); "
                   "import make_language_payloads as ref; ref.RESOURCES = Path(sys.argv.pop()); "
                   "ref.ENGLISH = ref.RESOURCES / 'catalog'; sys.exit(ref.main())"),
                  "--check", resources)
    _equal("corrupt RGBA32 and missing BC7", _run(*command, "--check"), python)
    if python[0] != 1 or python[2] or python[1].count("DIFF ") != 2:
        raise AssertionError(f"Expected two DIFF lines and exit 1: {python!r}")
    _equal("check preserved corrupted copy", first.read_bytes() == bytes([data[0] ^ 1]) + data[1:], True)
    _equal("check preserved missing copy", (catalog / names[1]).exists(), False)
    print("PASS check reports both a changed and a missing payload, exit 1")

    forbidden = catalog / "nested-output"
    result = _run(*command, "--output", forbidden)
    if result[0] == 0 or forbidden.exists() or "output must be outside the resource catalogs" not in result[2]:
        raise AssertionError(f"Output inside catalog was not refused: {result!r}")
    print("PASS output inside a catalog is refused")

    # Change corners and an interior pixel to exercise both whole and partial BC7 blocks.
    _, _, render = targets[0]
    preview = catalog / "previews" / f"{render}.png"
    with Image.open(preview) as image:
        changed = image.convert("RGBA")
    changed.putpixel((0, 0), (19, 233, 11, 152))
    changed.putpixel((changed.width - 1, changed.height - 1), (250, 14, 135, 59))
    changed.putpixel((changed.width // 2, changed.height // 2), (177, 91, 49, 210))
    changed.save(preview)
    with patch.multiple(reference, RESOURCES=resources, ENGLISH=resources / "catalog"):
        expected = reference.build("catalog_id")
    output = root / "changed-output"
    result = _run(*command, "--output", output)
    if result[0] != 0 or result[2]:
        raise AssertionError(f"Changed render generation failed: {result!r}")
    for name, (payload, _) in expected.items():
        _equal(f"{name} changed preview bytes", (output / "catalog_id" / name).read_bytes() == payload, True)
        _equal(f"{name} changed preview affects payload", payload == (source / "catalog_id" / name).read_bytes(), False)
    print("PASS both outputs match Python with a changed preview")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--scratch", type=Path, help="existing parent for small disposable fixtures")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    python = _run(sys.executable, "-B", str(Path(reference.__file__)), "--check")
    _equal("checkout --check", _run(binary, "--check"), python)
    if python[0] != 0 or python[2]:
        raise AssertionError(f"Expected clean checkout payloads: {python!r}")
    print(python[1], end="")

    expected = reference.build("catalog_id")
    with tempfile.TemporaryDirectory(prefix="hokace-payloads-", dir=args.scratch) as directory:
        root = Path(directory)
        output = root / "output"
        result = _run(binary, "--output", output)
        _equal("output report", result, (0, python[1].replace("ok  ", "wrote"), ""))
        generated = output / "catalog_id"
        _equal("generated file names", sorted(path.name for path in generated.iterdir()), sorted(expected))
        for name, (payload, quality) in expected.items():
            actual = (generated / name).read_bytes()
            _equal(f"{name} payload bytes", actual == payload, True)
            digest = hashlib.sha256(actual).hexdigest()
            error = "" if quality is None else f", Python mean error {quality:.12f}/255"
            print(f"PASS {name} {len(actual)} bytes SHA-256 {digest}{error}")
        _check_copy(binary, root, list(expected))


if __name__ == "__main__":
    main()
