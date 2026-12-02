"""Compare Rust atlas_sprites commands with the offline Python reference."""

from __future__ import annotations

import argparse
import contextlib
import difflib
import io
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from types import SimpleNamespace

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]


def equal(label: str, expected: object, actual: object) -> None:
    if expected != actual:
        if "JSON bytes" in label and isinstance(expected, bytes) and isinstance(actual, bytes):
            equal(label, expected.decode("utf-8", errors="backslashreplace"),
                  actual.decode("utf-8", errors="backslashreplace"))
        if isinstance(expected, str) and isinstance(actual, str):
            diff = difflib.unified_diff(expected.splitlines(), actual.splitlines(), "Python", "Rust")
            raise AssertionError(f"{label} differs\n" + "\n".join(diff))
        raise AssertionError(f"{label} differs")


def compare_files(python: Path, rust: Path, pattern: str) -> int:
    expected = sorted(path.name for path in python.glob(pattern))
    actual = sorted(path.name for path in rust.glob(pattern))
    equal(pattern + " filenames", expected, actual)
    if not expected:
        raise AssertionError(f"reference produced no files matching {pattern}")
    for name in expected:
        if name.endswith(".png"):
            with Image.open(python / name) as a, Image.open(rust / name) as b:
                equal(name + " dimensions", a.size, b.size)
                equal(name + " mode", a.mode, b.mode)
                equal(name + " RGBA pixels", a.convert("RGBA").tobytes(), b.convert("RGBA").tobytes())
        else:
            equal(name + " JSON bytes", (python / name).read_bytes(), (rust / name).read_bytes())
    return len(expected)


def verify_layout(work, reference, compare_command, pristine: Path) -> None:
    shipped = reference.ART
    make_layout = reference.make_layout
    layout = make_layout(pristine)
    reference.make_layout = lambda _: layout
    options = SimpleNamespace(pristine=pristine, check=False)
    reference.ART = work / "layout-art"
    path = reference.title_layout_file()
    path.parent.mkdir(parents=True)
    python_bytes = b""

    def save_reference(args) -> int:
        nonlocal python_bytes
        status = reference.cmd_layout(args)
        python_bytes = path.read_bytes()
        path.unlink()
        return status

    try:
        summary = compare_command(save_reference, options,
                                  "layout", "--pristine", pristine, "--out", path, status=0)
        equal("layout JSON bytes", python_bytes, path.read_bytes())
        options.check = True
        compare_command(reference.cmd_layout, options,
                        "layout", "--pristine", pristine, "--out", path, "--check", status=0)
        reference.ART = shipped
        output = compare_command(reference.cmd_layout, options, "layout", "--pristine", pristine, "--check")
    finally:
        reference.ART = shipped
        reference.make_layout = make_layout
    dump = " (package 1 present beside package 19)" if (pristine.parent / "1" / "1.db").is_file() else ""
    print(f"Byte-identical layout{dump}: {summary.splitlines()[0].strip()}")
    print(f"Fresh and shipped layout checks matched ({'shipped is stale' if 'FAILED:' in output else 'shipped is current'})")


def verify_labels(work, reference, compare_command) -> None:
    shipped = reference.ART
    options = SimpleNamespace(out=None, check=True)
    output = compare_command(reference.cmd_labels, options, "labels", "--check", status=0)
    fixture = work / "label-art"
    shutil.copytree(shipped, fixture)
    career, secret = (fixture / atlas / "labels" for atlas in (reference.CAREER, reference.SECRET_TITLES))
    lobby = fixture / "C9F49510F2F67402" / "labels"
    ready = fixture / "E86DF43167CA2143" / "labels"
    standalone = fixture / "A71C734D3EFAFBFF" / "labels"
    Image.new("RGB", (2, 2), (20, 255, 20)).save(career / "Image_410780920.png")
    Image.new("RGBA", (2, 2), "white").save(secret / "Image_608660137.png")
    Image.new("RGBA", (2, 2), "black").save(ready / "Image_1495219937.png")
    Image.new("RGB", (1, 1)).save(standalone / "en" / "start_game.png")
    (standalone / "id" / "start_game.png").unlink()
    (lobby / "en" / "Image_2023783232.png").unlink()
    unknown = career.parent / "labels_legacy"
    unknown.mkdir()
    Image.new("RGBA", (2, 2)).save(unknown / "Image_000000.png")
    reference.ART = fixture
    try:
        compare_command(reference.cmd_labels, options, "labels", "--check", "--art", fixture, status=1)
    finally:
        reference.ART = shipped
    print(f"Exact labels validation output for {len(output.splitlines())} shipped PNGs and the invalid fixture")


def verify_drafts(work, reference, compare_command, binary) -> None:
    expected, actual = work / "python-drafts", work / "rust-drafts"
    compare_command(reference.cmd_labels, SimpleNamespace(out=expected, check=False),
                    "labels", "--out", actual, status=0)
    expected_paths = {path.relative_to(expected) for path in expected.rglob("*.png")}
    actual_paths = {path.relative_to(actual) for path in actual.rglob("*.png")}
    equal("draft names", expected_paths, actual_paths)
    equal("draft count", 34, len(actual_paths))

    minimum_overlap, maximum_shift = 1.0, 0
    for path in sorted(actual_paths):
        with Image.open(expected / path) as want, Image.open(actual / path) as got:
            equal(f"{path}: format and dimensions", ("RGBA", want.size), (got.mode, got.size))
            if path.parts[0] == reference.CAREER:
                equal(f"{path}: pixels", want.tobytes(), got.tobytes())
                continue

            alphas = [image.getchannel("A") for image in (want, got)]
            masks = [image.point(lambda alpha: 255 if alpha > 127 else 0) for image in alphas]
            # ADR-028 uses unhinted rasterization for draft titles. Compare geometry and visible ink.
            pairs = list(zip(*(mask.tobytes() for mask in masks), strict=True))
            union = sum(bool(a or b) for a, b in pairs)
            overlap = sum(bool(a and b) for a, b in pairs) / union if union else 0
            boxes = [image.point(lambda alpha: 255 if alpha > 8 else 0).getbbox() for image in alphas]
            if None in boxes or overlap < 0.9:
                raise AssertionError(f"{path}: unexpected title alpha overlap ({overlap:.1%})")
            shift = max(abs(a - b) for a, b in zip(*boxes, strict=True))
            if shift > 2:
                raise AssertionError(f"{path}: visible title bounds differ by {shift} pixels")
            minimum_overlap = min(minimum_overlap, overlap)
            maximum_shift = max(maximum_shift, shift)

    art = work / "protected-art"
    art.mkdir()
    output = art / "must-not-create"
    result = subprocess.run([binary, "labels", "--art", art, "--out", output],
                            cwd=ROOT, capture_output=True, encoding="utf-8", check=False)
    if result.returncode != 2 or "inside approved art" not in result.stderr or output.exists():
        raise AssertionError(f"Drafts did not refuse a path in the approved art tree: {result.stderr}")

    print(f"34 drafts: 2 pixel-identical Career labels and 32 titles "
          f"with at least {minimum_overlap:.1%} solid-alpha overlap and up to {maximum_shift}px bounds difference.")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", type=Path, required=True)
    parser.add_argument("--case", choices=("table-restore", "layout", "labels", "drafts"), default="table-restore")
    parser.add_argument("--pristine", type=Path, help="path to pristine package 19")
    parser.add_argument("--layout", type=Path, action="append", default=[])
    parser.add_argument("--work-parent", type=Path, help="existing directory for temporary outputs")
    args = parser.parse_args()
    if args.case in {"table-restore", "layout"} and args.pristine is None:
        parser.error("--pristine is required for this case")
    binary = args.bin.resolve(strict=True)
    pristine = args.pristine.resolve(strict=True) if args.pristine else None
    layouts = [path.resolve(strict=True) for path in args.layout]

    # Use the independent Python codecs and keep imports from writing into the checkout.
    os.environ["HOK_CODECS"] = "python"
    sys.dont_write_bytecode = True
    sys.path.insert(0, str(ROOT / "tools/research"))
    import atlas_sprites as reference

    shipped_art = reference.ART

    def compare_command(command, options, *rust_args, status=None) -> str:
        stdout = io.StringIO()
        with contextlib.redirect_stdout(stdout):
            expected = command(options)
        result = subprocess.run(
            [binary, *rust_args], cwd=ROOT, capture_output=True, encoding="utf-8", check=False,
        )
        if result.returncode != expected:
            raise AssertionError(
                f"{rust_args[0]} exit: Python {expected}, Rust {result.returncode}\n{result.stderr}"
            )
        if status is not None:
            equal(rust_args[0] + " expected exit", status, expected)
        equal(rust_args[0] + " stdout", stdout.getvalue(), result.stdout)
        return result.stdout

    with tempfile.TemporaryDirectory(prefix="atlas-sprites-parity-", dir=args.work_parent) as work:
        work = Path(work)
        if args.case == "layout":
            verify_layout(work, reference, compare_command, pristine)
            return 0
        if args.case == "labels":
            verify_labels(work, reference, compare_command)
            return 0
        if args.case == "drafts":
            verify_drafts(work, reference, compare_command, binary)
            return 0
        py_table, rs_table = work / "python-table", work / "rust-table"
        compare_command(reference.cmd_table, SimpleNamespace(package=pristine, out=py_table),
                        "table", "--package", pristine, "--out", rs_table, status=0)
        tables = compare_files(py_table, rs_table, "*_rects.json")
        renders = compare_files(py_table, rs_table, "*_rects.png")

        reference.ART = work / "python-art"
        py_restore = reference.ART / reference.CAREER / "restore"
        rs_restore = work / "rust-restore"
        restore_cli = ["restore", "--pristine", pristine]
        for layout in layouts:
            restore_cli.extend(("--layout", layout))
        restore_options = SimpleNamespace(pristine=pristine, layout=layouts, check=False)
        try:
            compare_command(reference.cmd_restore, restore_options,
                            *restore_cli, "--out", rs_restore, status=0)
            crops = compare_files(py_restore, rs_restore, "*.png")
            restore_options.check = True
            compare_command(reference.cmd_restore, restore_options,
                            *restore_cli, "--check", "--out", rs_restore, status=0)

            names = sorted(path.name for path in py_restore.glob("*.png"))
            for folder in (py_restore, rs_restore):
                (folder / names[0]).rename(folder / "unexpected.png")
                if len(names) > 1:
                    path = folder / names[1]
                    with Image.open(path) as image:
                        changed = image.convert("RGBA")
                    r, g, b, a = changed.getpixel((0, 0))
                    changed.putpixel((0, 0), (r ^ 1, g, b, a))
                    changed.save(path)
            output = compare_command(reference.cmd_restore, restore_options,
                                     *restore_cli, "--check", "--out", rs_restore, status=1)
            equal("stale and unexpected report", True,
                  all(Path(name).stem in output.partition("FAILED:")[2] for name in names[:2])
                  and "'unexpected'" in output.partition("FAILED:")[2])
        finally:
            reference.ART = shipped_art
        output = compare_command(reference.cmd_restore, restore_options, *restore_cli, "--check")
        print(f"{tables} exact JSON files, {renders} renders and {crops} crops with exact RGBA pixels")
        print(f"Restore check matched for fresh, stale/unexpected, and shipped crops ({output.splitlines()[-1]})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
