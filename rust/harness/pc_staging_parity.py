r"""Compare official Python and Rust PC staging on a small, offline Windows fixture.

From the repo root, using Python 3.12 and the rebuilt Windows extension:

    .venv\Scripts\python.exe rust\harness\pc_staging_parity.py <hok_codecs.pyd-or-dll> <game-dir> --work build

The fixture needs builtin packages 0 and 30, the game's QtsVFS DLLs, and
LocalFileList.json. The probe copies these into a temporary directory under
--work, runs pc_run("stage") with a synthetic scan plan, and compares against
the Python stager. The source game is used only to read fixture files.
"""
from __future__ import annotations

import argparse
import hashlib
from importlib.machinery import ExtensionFileLoader
from importlib.util import module_from_spec, spec_from_loader
from pathlib import Path
import random
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
from types import ModuleType
from unittest.mock import patch

import lz4.block

ROOT = Path(__file__).resolve().parents[2]
sys.path.append(str(ROOT / "resources" / "runtime"))

from wxq_patch import adaptive, qtsvfs, unity_package_installer  # noqa: E402

BUILTIN = Path("WXQ_Data/Package/builtin")
PLUGINS = Path("WXQ_Data/Plugins/x86_64")
PACKAGE_ID = "30"
PLUGIN_FILES = (
    "QtsVFS.dll", "QtskDB.dll", "msvcr100.dll", "QtsFileSystemPlugin.dll",
    "QtsResourcesVolumePlugin.dll", "zlib.dll", "zlibwapi.dll",
)
CASES = ("original", "changed", "donation", "missing-export")


def sha256(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def inventory(game: Path) -> dict[Path, str]:
    return {path: sha256(path) for path in game.rglob("*") if path.is_file()}


def copy_fixture(source: Path, game: Path) -> None:
    for package in ("0", PACKAGE_ID):
        shutil.copytree(source / BUILTIN / package, game / BUILTIN / package)
    (game / PLUGINS).mkdir(parents=True)
    for name in PLUGIN_FILES:
        shutil.copy2(source / PLUGINS / name, game / PLUGINS / name)
    shutil.copy2(source / "LocalFileList.json", game / "LocalFileList.json")


def write_replacements(folder: Path, assets: dict[int, bytes]) -> None:
    folder.mkdir()
    for file_hash, raw in assets.items():
        (folder / f"{file_hash:016X}.assets").write_bytes(raw)


class Probe:
    def __init__(self, native: ModuleType, game: Path, work: Path) -> None:
        self.native = native
        self.game = game
        self.work = work
        self.package = qtsvfs.QtsPackage(game / BUILTIN / PACKAGE_ID)
        paths = (self.package.index_path, *self.package.shard_paths)
        self.fingerprints = {str(path.relative_to(game)): sha256(path) for path in paths}
        self.source_hashes = {Path(path).name: digest for path, digest in self.fingerprints.items()}

    def python_stage(self, replacements: Path, stage: Path) -> dict:
        return unity_package_installer.stage_unity_package(
            self.game, replacements, stage, source_package_dir=self.package.package_dir,
            global_donations=True, verify_all_unrelated=False, source_hashes=self.source_hashes,
        )

    def rust_stage(self, replacements: Path, work: Path) -> dict:
        def scan(_game: Path, _assets: Path, _work: Path, *, materialize: bool) -> tuple:
            assert materialize
            return [(self.package, replacements, {})], self.fingerprints, {}, []

        def forbid_python_stage(*_args, **_kwargs):
            raise AssertionError("pc_run used a Python staging or package metadata callback")

        with patch.multiple(
            adaptive,
            scan=scan,
            receipt_root=lambda _game: self.work / "receipts",
            stage_unity_package=forbid_python_stage,
            query_package_hash=forbid_python_stage,
            stage_package_hash_metadata_batch=forbid_python_stage,
        ), patch.dict("os.environ", {"HOK_PC_WORKFLOW": "native"}):
            report = self.native.pc_run("stage", self.game, self.work, work)
        assert not list(work.glob("ace-package-hash-*")), "package hash query left scratch behind"
        return report

    def compare(self, label: str, assets: dict[int, bytes], *, donation: bool = False) -> None:
        replacements = self.work / f"{label}-assets"
        python_stage = self.work / f"{label}-python"
        rust_work = self.work / f"{label}-rust"
        write_replacements(replacements, assets)
        cwd = Path.cwd()
        expected = self.python_stage(replacements, python_stage)
        assert Path.cwd() == cwd, "Python stager did not restore CWD"
        result = self.rust_stage(replacements, rust_work)
        actual, = result["stages"]
        assert Path.cwd() == cwd, "Rust stager did not restore CWD"
        assert actual == expected, (label, expected, actual)
        assert actual["native_verification"]["native_assets_verified"] == len(assets), label
        assert bool(actual["slot_donation_updates"]) == donation, label
        rust_stage = rust_work / "staged" / PACKAGE_ID
        manifest = f"package{PACKAGE_ID}_stage_manifest.json"
        assert (python_stage / manifest).read_bytes() == (rust_stage / manifest).read_bytes(), label
        for row in actual["files"]:
            name = row["name"]
            assert sha256(python_stage / PACKAGE_ID / name) == row["staged_sha256"], name
            assert sha256(rust_stage / PACKAGE_ID / name) == row["staged_sha256"], name
        expected_hash = adaptive.query_package_hash(self.game, python_stage / PACKAGE_ID)
        metadata = adaptive.stage_package_hash_metadata_batch(
            self.game, {PACKAGE_ID: expected_hash}, self.work / f"{label}-python-index.db",
        )
        actual_metadata = result["package_metadata"]
        assert Path(metadata["path"]).read_bytes() == Path(actual_metadata["path"]).read_bytes(), label
        assert {**metadata, "path": actual_metadata["path"]} == actual_metadata, label
        if label != "original":
            assert any(row["source_sha256"] != row["staged_sha256"] for row in actual["files"]), label
        print(f"PASS {label}: manifest, staged file hashes and package metadata match ({len(assets)} assets)")


def donation_candidate(probe: Probe, singles: dict[int, tuple[bytes, int]]) -> dict[int, bytes]:
    """Find a same-length replacement just large enough to need a slot donation."""
    rng = random.Random(30)
    candidates = []
    for file_hash, (raw, slot_size) in singles.items():
        noise = rng.randbytes(len(raw))

        def deficit(size: int) -> int:
            packed = lz4.block.compress(
                noise[:size] + raw[size:], mode="high_compression", compression=12, store_size=False,
            )
            return 48 + ((len(packed) + 3) & ~3) - slot_size

        low, high = 0, len(raw)
        if deficit(low) > 0 or deficit(high) <= 0:
            continue
        while high - low > 1:
            middle = (low + high) // 2
            if deficit(middle) > 0:
                high = middle
            else:
                low = middle
        candidates.append((deficit(high), file_hash, noise[:high] + raw[high:]))
    for index, (_, file_hash, raw) in enumerate(sorted(candidates)[:30]):
        assets = {file_hash: raw}
        replacements = probe.work / f"donation-probe-{index}"
        write_replacements(replacements, assets)
        try:
            report = probe.python_stage(replacements, probe.work / f"donation-stage-{index}")
        except RuntimeError as error:
            if "Global QtsVFS donation cannot supply" not in str(error):
                raise
            continue
        if report["slot_donation_updates"]:
            return assets
    raise AssertionError("package 30 fixture has no suitable slot donation candidate")


def check_missing_export(
    native: ModuleType, game: Path, scratch: Path, assets: dict[int, bytes],
) -> None:
    broken = scratch / "missing-export-game"
    copy_fixture(game, broken)
    shutil.copyfile(broken / PLUGINS / "QtskDB.dll", broken / PLUGINS / "QtsVFS.dll")
    probe = Probe(native, broken, scratch)
    replacements = scratch / "missing-export-assets"
    write_replacements(replacements, assets)
    cwd = Path.cwd()
    errors = []
    for name, stage in (("python", probe.python_stage), ("rust", probe.rust_stage)):
        output = scratch / f"missing-export-{name}"
        try:
            stage(replacements, output)
        except AttributeError as error:
            errors.append(str(error))
        else:
            raise AssertionError(f"{name} accepted a missing builder export")
        assert Path.cwd() == cwd, name
        assert not list(output.rglob("*stage_manifest.json")), name
    assert errors[0] == errors[1] and "VFS_BuildPackage" in errors[0], errors
    print("PASS missing builder export: matching error, restored CWD, no manifest")


def check(extension: Path, source: Path, scratch: Path, case: str) -> None:
    loader = ExtensionFileLoader("hok_codecs", str(extension))
    spec = spec_from_loader(loader.name, loader)
    native = module_from_spec(spec)
    loader.exec_module(native)
    game = scratch / "game"
    copy_fixture(source, game)
    before = inventory(game)
    probe = Probe(native, game, scratch)
    slots = probe.package.build_slot_map()
    single_chunks, multi_chunks = {}, {}
    for file_hash, entry in probe.package.entries.items():
        chunks = slots.get(file_hash, {})
        if entry.compression != qtsvfs.COMP_LZ4 or not chunks or sorted(chunks) != list(range(len(chunks))):
            continue
        if len(chunks) == 1:
            raw = probe.package.extract(file_hash, slots)
            single_chunks[file_hash] = (raw, chunks[0].slot_size)
        elif not multi_chunks:
            raw = probe.package.extract(file_hash, slots)
            if any(raw):
                multi_chunks[file_hash] = raw
    single = next(((key, raw) for key, (raw, _) in single_chunks.items() if any(raw)), None)
    assert single and multi_chunks, "package 30 fixture needs both single- and multi-chunk LZ4 assets"
    original = {single[0]: single[1], **multi_chunks}
    if case == "original":
        probe.compare(case, original)
    elif case == "changed":
        probe.compare(case, {key: bytes(len(raw)) for key, raw in original.items()})
    elif case == "donation":
        probe.compare(case, donation_candidate(probe, single_chunks), donation=True)
    else:
        check_missing_export(native, game, scratch, original)
    assert inventory(game) == before, "offline game copy changed"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("extension", type=Path)
    parser.add_argument("game", type=Path)
    parser.add_argument("--work", type=Path, default=Path("build"))
    parser.add_argument("--scratch", type=Path, help=argparse.SUPPRESS)
    parser.add_argument("--case", choices=CASES, help=argparse.SUPPRESS)
    args = parser.parse_args()
    extension, game = args.extension.resolve(), args.game.resolve()
    work = (args.scratch or args.work).resolve()
    if work.is_relative_to(game):
        parser.error("the scratch directory must be outside the source game")
    if args.scratch:
        if args.case is None:
            parser.error("a scratch worker needs a case")
        check(extension, game, work, args.case)
        return
    work.mkdir(parents=True, exist_ok=True)
    # QtsVFS keeps process-wide state and the Python verifier retains open handles.
    for case in CASES:
        with TemporaryDirectory(prefix="pc-staging-parity-", dir=work) as folder:
            subprocess.run(
                [sys.executable, "-u", __file__, str(extension), str(game),
                 "--scratch", folder, "--case", case],
                check=True,
            )


if __name__ == "__main__":
    main()
