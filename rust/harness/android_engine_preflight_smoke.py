"""Verify Android's Rust startup checks and compare the shipped catalogs with Python."""

from __future__ import annotations

import argparse
from collections.abc import Callable
from hashlib import sha256
import json
import os
from pathlib import Path
import shutil
import sys
from tempfile import TemporaryDirectory
from unittest.mock import patch

from android_scratch_smoke import ROOT, bridge, codec_backend, load_extension


def inventory(root: Path) -> dict[str, str]:
    return {file.relative_to(root).as_posix(): sha256(file.read_bytes()).hexdigest()
            for file in root.rglob("*") if file.is_file()}


def refusal(check: Callable[[], object], error_type: type[Exception], message: str) -> None:
    try:
        check()
    except error_type as error:
        assert message in str(error), str(error)
    else:
        raise AssertionError(f"Expected {error_type.__name__}: {message}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("extension", type=Path)
    native = load_extension(parser.parse_args().extension)
    with TemporaryDirectory(prefix="hokace-engine-") as temp, patch.object(
        codec_backend, "native_module", return_value=native,
    ), patch.dict(sys.modules, {"hok_codecs": native, "android_bridge": bridge}):
        root = Path(temp)
        for name in ("catalog", "catalog_id"):
            (root / name).mkdir()
            shutil.copyfile(ROOT / "resources" / name / "catalog.json.gz",
                            root / name / "catalog.json.gz")

        # The direct Rust entry point needs only catalog files.
        before = inventory(root)
        direct = json.loads(native.mobile_engine_preflight(root))
        assert inventory(root) == before

        (root / "tools").mkdir()
        runtime = root / "runtime/wxq_patch"
        runtime.mkdir(parents=True)
        shutil.copyfile(ROOT / "resources/runtime/wxq_patch/__init__.pyc", runtime / "__init__.pyc")
        before = inventory(root)
        with patch.dict(os.environ, {"HOK_ENGINE_PREFLIGHT": "python"}):
            reference = json.loads(bridge.engine_preflight(str(root)))

        from wxq_patch import adaptive
        import lz4.block
        import zstandard

        with patch.dict(os.environ, {"HOK_ENGINE_PREFLIGHT": "native"}), patch.object(
            bridge, "diagnostics", side_effect=AssertionError("Python diagnostics ran"),
        ), patch.object(
            adaptive, "load_catalog", side_effect=AssertionError("Python loaded the catalog"),
        ), patch.object(
            lz4.block, "compress", side_effect=AssertionError("Python compressed LZ4"),
        ), patch.object(
            zstandard, "ZstdCompressor", side_effect=AssertionError("Python compressed Zstandard"),
        ):
            wired = json.loads(bridge.engine_preflight(str(root)))
            assert wired == direct, (wired, direct)
        assert inventory(root) == before
        for field in ("languages", "catalog_tables", "catalog_textures", "lz4_roundtrip", "full_codec_gate"):
            assert direct[field] == reference[field], field
        assert set(direct["languages"]) == {"en", "id"}
        assert direct["catalog_textures"] == 398
        assert direct["codec_backend"] == "native"
        assert all(direct[flag] is True for flag in ("lz4_roundtrip", "zstd_decode", "oodle_stored_roundtrip",
                                                    "astc_solid_roundtrip", "bc7_roundtrip", "full_codec_gate"))

        indonesian = root / "catalog_id/catalog.json.gz"
        indonesian.unlink()
        for backend in ("python", "native"):
            with patch.dict(os.environ, {"HOK_ENGINE_PREFLIGHT": backend}):
                refusal(lambda: bridge.engine_preflight(str(root)), bridge.PatchError,
                        "The Bahasa Indonesia catalog is missing from the engine")
        indonesian.write_bytes(b"invalid gzip")
        refusal(lambda: native.mobile_engine_preflight(root), bridge.PatchError,
                "The Bahasa Indonesia catalog could not be loaded")

        with patch.dict(os.environ, {"HOK_ENGINE_PREFLIGHT": "native"}):
            with patch.object(bridge, "_codec_imports", return_value={"ooz": {"loaded": False}}):
                refusal(lambda: bridge.engine_preflight(str(root)), bridge.PatchError, "requires all codecs")
            with patch.object(codec_backend, "native_module", return_value=None):
                refusal(lambda: bridge.engine_preflight(str(root)), RuntimeError, "requires the Rust engine preflight")
        with patch.dict(os.environ, {"HOK_ENGINE_PREFLIGHT": "invalid"}):
            refusal(lambda: bridge.engine_preflight(str(root)), ValueError, "must be native or python")
    print(f"Android engine preflight: both catalogs match {direct['languages']}, "
          f"{direct['catalog_textures']} textures, five Rust codecs, read-only; six refusals pass")


if __name__ == "__main__":
    main()
