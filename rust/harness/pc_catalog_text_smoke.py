"""Compare the PC catalog's reader, Lua and candidate config entries against Python."""
from __future__ import annotations

import argparse
import gzip
import hashlib
from importlib.machinery import ExtensionFileLoader
from importlib.util import module_from_spec, spec_from_loader
import json
import os
from pathlib import Path
import shutil
import sys
from tempfile import TemporaryDirectory
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
sys.path.append(str(ROOT / "resources" / "runtime"))

import codec_backend  # noqa: E402
import engine_hooks  # noqa: E402
import extra_text  # noqa: E402
import languages  # noqa: E402
import pc_catalog  # noqa: E402


def capture(game: Path, language: str, extension: object, reader_backend=None) -> tuple:
    bundle = languages.catalog_dir(ROOT / "resources", language)
    log = []
    reader = (pc_catalog._NativeReader(game, log.append, reader_backend) if reader_backend
              else pc_catalog._Reader(game, log.append))
    data = {"graphics": []}
    overrides, patched, valid = {}, {}, {}
    candidates = frozenset(extra_text.CANDIDATE_ASSETS)
    with patch.object(codec_backend, "native_module", return_value=extension):
        pc_catalog._scripts(reader, bundle, data, overrides, patched, valid, log.append)
        pc_catalog._config_bins(reader, bundle, language, data, overrides, patched, valid,
                                candidates, log.append)
    return data, overrides, patched, valid, list(reader.inputs.items()), list(reader.where.items()), log


def check_reader(game: Path, backend) -> None:
    from wxq_patch.qtsvfs import QtsPackage

    index = pc_catalog._builtin(game) / "30" / "30.db"
    entries = QtsPackage(index.parent).entries
    asset = next(iter(entries))
    with TemporaryDirectory(prefix="hokace-pc-catalog-reader-") as folder:
        game = Path(folder)
        builtin = pc_catalog._builtin(game)
        for package in ("10", "2", "²"):
            (builtin / package).mkdir(parents=True)
            shutil.copyfile(index, builtin / package / f"{package}.db")
        (builtin / "1").mkdir()
        (builtin / "1" / "1.db").write_bytes(b"short")
        missing = 0
        while missing in entries:
            missing += 1

        def capture_reader(factory):
            log = []
            reader = factory(game, log.append)
            assert reader.holder(asset, "2") == "2"
            assert reader.holder(asset, "999") == "10"
            assert reader.holder(asset, "999") == "10"
            assert reader.holder(missing, "999") is None
            assert reader.read("1", asset) is None
            assert reader.read("10", missing) is None
            try:
                reader.read("10", asset)
            except ValueError as error:
                refusal = str(error)
            else:
                raise AssertionError("index without shards should fail extraction")
            assert not reader.inputs and not reader.where
            return log, refusal

        def native(game, log):
            return pc_catalog._NativeReader(game, log, backend)

        assert capture_reader(native) == capture_reader(pc_catalog._Reader)
        for factory in (native, pc_catalog._Reader):
            attempts = []

            def refuse(line):
                attempts.append(line)
                raise RuntimeError("log failed")

            reader = factory(game, refuse)
            for _ in range(2):
                try:
                    reader.read("1", asset)
                except RuntimeError as error:
                    assert str(error) == "log failed"
                else:
                    raise AssertionError("reader should raise the callback error")
            assert len(attempts) == 2 and attempts[0] == attempts[1]
    print("reader: package priority, misses, bad indexes, extraction and log refusals matched")


def check_cache(game: Path, backend, name: str, digest: str, package: str) -> None:
    with TemporaryDirectory(prefix="hokace-pc-catalog-cache-") as folder:
        stage = Path(folder)
        (stage / "catalog.json.gz").touch()
        path = stage / pc_catalog.STAGE_RECORD
        current = pc_catalog._stamps(game, {package})
        assert current
        for label, stamps, checksum, version in (
            ("warm", current, digest, "version"),
            ("stale stamps", {}, digest, "version"),
            ("changed asset", {}, "0" * 64, "version"),
            ("changed identity", current, digest, "old-version"),
        ):
            record = {"schema": 1, "version": version, "language": "en", "catalog": "catalog",
                      "packages": {name: package}, "stamps": stamps, "inputs": {name: [checksum]},
                      "skipped": [], "patched": {}}
            original = json.dumps(record)
            log = []
            reference = pc_catalog._Reader(game, log.append)
            native = pc_catalog._NativeReader(game, log.append, backend)

            def cached(reader):
                path.write_text(original, encoding="utf-8")
                result = pc_catalog._cached(stage, reader, "version", "en", "catalog", [])
                return result, path.read_bytes(), reader.inputs, reader.where

            expected = cached(reference)
            assert cached(native) == expected, label
            if label == "stale stamps":
                assert expected[0]["stamps"] == current and expected[2] == {name: digest}
            elif label == "warm":
                assert expected[0] == record and not expected[2]
            else:
                assert expected[0] is None
            assert not log
    print("cache: warm reuse, stale stamps, changed bytes and changed identity matched")


def check_full_build(game: Path, extension) -> None:
    resources = ROOT / "resources"
    candidates = frozenset(extra_text.CANDIDATE_ASSETS)
    with TemporaryDirectory(prefix="hokace-pc-catalog-build-") as folder:
        work = Path(folder)

        def build(language, backend_name):
            log = []
            with (patch.dict(os.environ, HOK_PC_WORKFLOW=backend_name),
                  patch.object(codec_backend, "native_module", return_value=extension)):
                stage = pc_catalog.build(game, resources, language, work / backend_name,
                                         version="parity", cycle_assets=candidates, log=log.append)
            return stage, log

        def files(stage):
            return {path.name: hashlib.sha256(
                gzip.decompress(path.read_bytes()) if path.name == "catalog.json.gz" else path.read_bytes()
            ).hexdigest() for path in stage.catalog.iterdir()}

        def result(stage):
            return stage.catalog.parts[-3:], stage.language, stage.cached, stage.patched, stage.skipped

        for language in ("en", "id"):
            reference, reference_log = build(language, "python")
            with patch.object(pc_catalog, "_Reader", side_effect=AssertionError("native build used Python reader")):
                native, log = build(language, "native")
                reused, reuse_log = build(language, "native")
            assert not reference.cached and result(native) == result(reference), language
            assert native.patched, f"{language} fixture did not produce patched assets"
            assert log == reference_log, (language, log, reference_log)
            reference_files, native_files = files(reference), files(native)
            mismatches = sorted(name for name in native_files.keys() | reference_files.keys()
                                if native_files.get(name) != reference_files.get(name))
            assert not mismatches, (language, mismatches)
            expected_reuse, expected_log = build(language, "python")
            assert reused.cached and result(reused) == result(expected_reuse) and reuse_log == expected_log
            print(f"{language}: full catalog matched ({len(native.patched)} assets, {len(native_files)} files), "
                  "including cache reuse")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("extension", type=Path)
    parser.add_argument("game", type=Path)
    parser.add_argument("--full", action="store_true", help="also compare complete cold and warm builds")
    args = parser.parse_args()
    loader = ExtensionFileLoader("hok_codecs", str(args.extension.resolve()))
    spec = spec_from_loader(loader.name, loader)
    extension = module_from_spec(spec)
    loader.exec_module(extension)
    engine_hooks.install()
    check_reader(args.game, extension.PcCatalogReader)
    for language in ("en", "id"):
        reference = capture(args.game, language, None)
        native = capture(args.game, language, extension, extension.PcCatalogReader)
        assert native == reference, language
        assert native[4], f"{language} fixture did not read a script or config asset"
        print(f"{language}: {len(native[4])} inputs and {len(native[0]['graphics'])} PC entries matched")
        if language == "en":
            name, digest = native[4][0]
            check_cache(args.game, extension.PcCatalogReader, name, digest, dict(native[5])[name])
    if args.full:
        check_full_build(args.game, extension)


if __name__ == "__main__":
    main()
