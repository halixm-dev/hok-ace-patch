"""Compare Android scratch staging and input refusals against Python."""

from __future__ import annotations

import argparse
import gzip
from importlib.machinery import ExtensionFileLoader
from importlib.util import module_from_spec, spec_from_loader
import json
import os
from pathlib import Path
import shutil
import sys
from tempfile import TemporaryDirectory
from unittest.mock import patch
from zipfile import ZipFile, ZipInfo

import lz4.block

from runtime_tap import ROOT, _index, _record, _shard

sys.path[:0] = [str(ROOT / "android/app/src/main/python"), str(ROOT / "tools")]
sys.path.append(str(ROOT / "resources/runtime"))

import android_bridge as bridge
import build_device_patch
import codec_backend
from pristine_delta import sha256_file


def capture(root: Path, backend: str, case: str) -> tuple:
    session = root / "session"
    if session.exists():
        shutil.rmtree(session)
    session.mkdir()
    shutil.copytree(root / "game", session / "game")
    builtin = session / "game/WXQ_Data/Package/builtin"
    apk = session / "normal.apk"
    with ZipFile(apk, "w") as archive:
        archive.writestr(ZipInfo("marker"), "scratch fixture")
    files = {file.relative_to(builtin).as_posix(): sha256_file(file)
             for file in sorted(builtin.rglob("*.db"))}
    control = {"verified_source_files": files, "apk": {"sha256": sha256_file(apk)}}
    if case in {"source-drift", "trusted"}:
        files["1/1.db"] = "changed"
    if case == "apk-drift":
        control["apk"]["sha256"] = "changed"
    if case == "escape":
        files["1/../escape"] = "ignored"
    if case == "occupied":
        (session / "work").mkdir()
    if case == "missing-apk":
        apk.unlink()
    (session / "control.json").write_text(json.dumps(control), encoding="utf-8")
    language = "id" if case == "indonesian" else "en"
    with patch.dict(os.environ, {"HOK_SCRATCH": backend, "HOK_PIPELINE": "python"}), patch.object(
        bridge, "_prepare",
    ), patch.object(bridge, "REQUIRED_CODECS", ()), patch.object(
        build_device_patch, "build_patch",
        side_effect=AssertionError("native scratch called the Python pipeline")
        if backend == "native" else None, wraps=build_device_patch.build_patch,
    ):
        try:
            result = json.loads(bridge._build_scratch(
                root, session, language, trusted=builtin if case == "trusted" else None))
            bridge._fresh_checkpoint_delta(session, {} if case == "text-refusal" else result, language)
        except bridge.PatchError as error:
            result = str(error)
    files_after = {file.relative_to(session).as_posix(): sha256_file(file)
                   for file in session.rglob("*") if file.is_file() and file.name != "metrics.json"}
    if isinstance(result, dict):
        metrics = json.loads((session / "metrics.json").read_text(encoding="utf-8"))
        assert metrics["elapsed_seconds"] >= 0
    return result, files_after


def fixture(root: Path) -> Path:
    package = root / "game/WXQ_Data/Package/builtin/1"
    package.mkdir(parents=True)
    strings = {"正确的输入": "Valid input", "重新载入游戏": "Reload"}
    original = b"".join(_record(f"k{i}".encode(), source.encode()) for i, source in enumerate(strings))
    compressed = lz4.block.compress(original, store_size=False)
    asset = 0x1234
    (package / "1.db").write_bytes(_index([(asset, 1, 307200, len(original))]))
    (package / "1_0.db").write_bytes(_shard([(asset, 0, compressed, len(original), 0x12345678)]))
    catalog = root / "catalog"
    catalog.mkdir()
    data = {"schema": 1, "unique": strings, "contextual": [],
            "table_hashes": [f"{asset:016X}"], "graphics": []}
    (catalog / "catalog.json.gz").write_bytes(gzip.compress(json.dumps(data).encode()))
    catalog_id = root / "catalog_id"
    catalog_id.mkdir()
    data["unique"] = dict(zip(strings, ("Masukan valid", "Muat ulang"), strict=True))
    (catalog_id / "catalog.json.gz").write_bytes(gzip.compress(json.dumps(data).encode()))
    return package.parent


def load_extension(extension: Path):
    loader = ExtensionFileLoader("hok_codecs", str(extension.resolve()))
    spec = spec_from_loader(loader.name, loader)
    native = module_from_spec(spec)
    loader.exec_module(native)
    return native


def main(extension: Path) -> None:
    native = load_extension(extension)
    with TemporaryDirectory(prefix="hokace-scratch-") as temporary, patch.object(
        codec_backend, "native_module", return_value=native,
    ):
        root = Path(temporary)
        fixture(root)
        cases = {
            "build": None,
            "indonesian": None,
            "trusted": None,
            "text-refusal": "Checkpoint source is not pristine: the text pass found no Chinese text table",
            "source-drift": "Scratch source differs from desktop control: 1/1.db",
            "apk-drift": "Scratch APK differs from desktop control",
            "escape": "Invalid control input path",
            "occupied": "Use a new scratch session: work/out already exists",
            "missing-apk": "Scratch session requires game/ and a verified matching normal.apk",
        }
        for case, expected in cases.items():
            want = capture(root, "python", case)
            have = capture(root, "native", case)
            assert want[0] == have[0], (case, want[0], have[0])
            differences = {name for name in want[1].keys() | have[1].keys()
                           if want[1].get(name) != have[1].get(name)}
            assert not differences, (case, differences)
            if expected is None:
                assert "out/device_patch_summary.json" in have[1]
                assert bridge.SESSION_DELTA in have[1]
                assert json.loads((root / "session/staged-hashes.json").read_text(encoding="utf-8"))
            else:
                assert have[0] == expected, (case, have[0])
                assert bridge.SESSION_DELTA not in have[1]
        print(f"{len(cases)}/{len(cases)} Android scratch staging cases matched Python")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("extension", type=Path)
    main(parser.parse_args().extension)
