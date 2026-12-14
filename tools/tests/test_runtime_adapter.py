"""Tests for the centralized Runtime adapter, native extension loader, pure Catalog loader, and supplement data_dir."""
from __future__ import annotations

from collections import Counter
import gzip
import json
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from types import ModuleType, SimpleNamespace
import unittest

TOOLS_DIR = Path(__file__).resolve().parents[1]
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))


class NativeExtensionLoaderTests(unittest.TestCase):
    def test_load_native_extension_returns_importable_module_and_checks_required_attr(self) -> None:
        import engine_hooks

        fake_mod = SimpleNamespace(encode_search=lambda: None)
        sys.modules["_test_fake_ext_ok"] = fake_mod
        sys.modules["_test_fake_ext_old"] = SimpleNamespace()
        try:
            self.assertIs(
                engine_hooks.load_native_extension("_test_fake_ext_ok", required_attr="encode_search"),
                fake_mod,
            )
            self.assertIsNone(
                engine_hooks.load_native_extension("_test_fake_ext_old", required_attr="encode_search"),
            )
            self.assertIsNone(
                engine_hooks.load_native_extension("_test_nonexistent_ext_xyz"),
            )
        finally:
            sys.modules.pop("_test_fake_ext_ok", None)
            sys.modules.pop("_test_fake_ext_old", None)


class SupplementDataDirTests(unittest.TestCase):
    def test_public_data_dir_resolves_supplement_folder(self) -> None:
        import catalog_supplement

        folder = catalog_supplement.data_dir()
        self.assertTrue(folder.is_dir())
        self.assertTrue((folder / "texts.json").is_file())
        self.assertTrue((folder / "leaderboards.json").is_file())


class PureCatalogLoadingTests(unittest.TestCase):
    def test_load_catalog_data_runs_without_wxq_patch_or_hooks(self) -> None:
        import engine_hooks

        with TemporaryDirectory() as tmp:
            catalog_dir = Path(tmp) / "catalog"
            catalog_dir.mkdir()
            payload = {
                "unique": {"夺取": "Plunder"},
                "context": {},
                "table_hashes": ["C13DF45E3492CA0C", "DD5B5EDFBB69FEED"],
                "english_updates": [],
                "graphics": {},
            }
            with gzip.open(catalog_dir / "catalog.json.gz", "wt", encoding="utf-8") as handle:
                json.dump(payload, handle)

            data, supplemented, terminology = engine_hooks.load_catalog_data(catalog_dir)

            self.assertNotIn("wxq_patch", sys.modules)
            self.assertEqual(data["unique"]["夺取"], "Steal")
            self.assertIn("39E980368CABE4A4", data["table_hashes"])
            self.assertGreater(supplemented, 0)
            self.assertEqual(terminology.get("Steal"), 1)
            self.assertTrue(any(row[0] == "DD5B5EDFBB69FEED" for row in data["english_updates"]))


class RuntimeAdapterHookOwnershipTests(unittest.TestCase):
    def test_btree_slot_map_owned_by_engine_hooks_without_attribute_flags(self) -> None:
        import engine_hooks
        import qts_relocate

        class FakeQtsPackage:
            def __init__(self, shard_paths):
                self.shard_paths = shard_paths

            def build_slot_map(self):
                return {}

        fake_qtsvfs = ModuleType("wxq_patch.qtsvfs")
        fake_qtsvfs.QtsPackage = FakeQtsPackage
        fake_qtsvfs.ChunkSlot = lambda path, *row: (path, *row)
        fake_qtsvfs.iter_chunk_slots = lambda path: ()
        fake_wxq = ModuleType("wxq_patch")
        fake_wxq.qtsvfs = fake_qtsvfs

        saved = {k: sys.modules.get(k) for k in ("wxq_patch", "wxq_patch.qtsvfs")}
        sys.modules["wxq_patch"] = fake_wxq
        sys.modules["wxq_patch.qtsvfs"] = fake_qtsvfs
        try:
            self.assertFalse(hasattr(qts_relocate, "install_btree_slot_map"))
            self.assertFalse(hasattr(qts_relocate, "live_slot_replacements"))
            self.assertFalse(engine_hooks.is_btree_slot_map_installed())

            engine_hooks.install_btree_slot_map()
            self.assertTrue(engine_hooks.is_btree_slot_map_installed())
            self.assertFalse(hasattr(FakeQtsPackage.build_slot_map, "_btree_aware"))
            self.assertFalse(hasattr(FakeQtsPackage.build_slot_map, "_engine_hooks"))

            # Idempotent second call keeps the same wrapper
            wrapped = FakeQtsPackage.build_slot_map
            engine_hooks.install_btree_slot_map()
            self.assertIs(FakeQtsPackage.build_slot_map, wrapped)
            self.assertEqual(FakeQtsPackage([]).build_slot_map(), {})
        finally:
            for k, v in saved.items():
                if v is None:
                    sys.modules.pop(k, None)
                else:
                    sys.modules[k] = v

    def test_scan_text_tracks_uncatalogued_tables_and_restores_translate_table(self) -> None:
        import engine_hooks

        def orig_translate(raw: bytes, asset: int, active_catalog, *, build_output: bool = True):
            if asset == 1:
                return b"ok", Counter(tables=1, strings=2, translated=2)
            return raw, Counter(strings=3)

        fake_adaptive = ModuleType("wxq_patch.adaptive")
        fake_adaptive.translate_table = orig_translate

        def fake_scan(game, catalog, work, *, materialize=True):
            cat = SimpleNamespace(known={1})
            _, c1 = fake_adaptive.translate_table(b"", 1, cat, build_output=materialize)
            _, c2 = fake_adaptive.translate_table(b"", 2, cat, build_output=materialize)
            total = Counter(tables=2, strings=5, translated=2)
            return [], {}, total, []

        fake_adaptive.scan = fake_scan
        fake_wxq = ModuleType("wxq_patch")
        fake_wxq.adaptive = fake_adaptive

        saved = {k: sys.modules.get(k) for k in ("wxq_patch", "wxq_patch.adaptive")}
        sys.modules["wxq_patch"] = fake_wxq
        sys.modules["wxq_patch.adaptive"] = fake_adaptive
        try:
            _, _, counts, _ = engine_hooks.scan_text(Path("g"), Path("c"), Path("w"))
            self.assertEqual(counts, Counter(tables=1, strings=2, translated=2))
            self.assertIs(fake_adaptive.translate_table, orig_translate)
        finally:
            for k, v in saved.items():
                if v is None:
                    sys.modules.pop(k, None)
                else:
                    sys.modules[k] = v

    def test_install_owns_hooks_without_cross_module_attribute_flags(self) -> None:
        import engine_hooks

        class FakeCatalog:
            def __init__(self, data):
                self.unique = data.get("unique", {})
                self.context = {}
                self.english_updates = {}
                self.english_sources = {}

        class FakeQtsPackage:
            def extract(self, file_hash, slots=None):
                return b""

        fake_adaptive = ModuleType("wxq_patch.adaptive")
        fake_adaptive.Catalog = FakeCatalog
        fake_adaptive.ProtobufError = ValueError
        fake_adaptive.load_catalog = lambda folder: None
        fake_adaptive.translate_table = lambda raw, asset, catalog, *, build_output=True: (raw, Counter())
        fake_adaptive.scan = lambda game, assets, work, *, materialize=True: ([], {}, {}, [])
        fake_adaptive.receipt_root = lambda game: Path(".")
        fake_adaptive.run = lambda *args, **kwargs: None

        fake_qtsvfs = ModuleType("wxq_patch.qtsvfs")
        fake_qtsvfs.QtsPackage = FakeQtsPackage
        fake_qtsvfs.parse_index = lambda index_path: {}
        fake_qtsvfs.iter_chunk_slots = lambda shard_path, *, include_reserved_variants=False: ()

        fake_installer = ModuleType("wxq_patch.installer")
        fake_native_verify = ModuleType("wxq_patch.native_verify")
        fake_unity = ModuleType("wxq_patch.unity_package_installer")
        fake_unity._load_qtsvfs = lambda game: (SimpleNamespace(VFS_BuildPackage=lambda *a: True), None, None)

        fake_wxq = ModuleType("wxq_patch")
        fake_wxq.adaptive = fake_adaptive
        fake_wxq.qtsvfs = fake_qtsvfs
        fake_wxq.installer = fake_installer
        fake_wxq.native_verify = fake_native_verify
        fake_wxq.unity_package_installer = fake_unity

        modules = {
            "wxq_patch": fake_wxq,
            "wxq_patch.adaptive": fake_adaptive,
            "wxq_patch.qtsvfs": fake_qtsvfs,
            "wxq_patch.installer": fake_installer,
            "wxq_patch.native_verify": fake_native_verify,
            "wxq_patch.unity_package_installer": fake_unity,
        }
        saved = {k: sys.modules.get(k) for k in modules}
        sys.modules.update(modules)
        try:
            engine_hooks.install()
            self.assertTrue(engine_hooks.is_installed("load_catalog"))
            self.assertFalse(engine_hooks.is_installed("scan"))
            self.assertFalse(engine_hooks.is_installed("receipt_root"))

            load_hook = fake_adaptive.load_catalog
            engine_hooks.install()
            self.assertIs(fake_adaptive.load_catalog, load_hook)

            engine_hooks.install(receipts=Path("receipts"))
            self.assertTrue(engine_hooks.is_installed("scan"))
            self.assertTrue(engine_hooks.is_installed("receipt_root"))
            self.assertTrue(engine_hooks.is_installed("pc_builder_layout"))

            for fn in (
                fake_adaptive.load_catalog,
                fake_adaptive.translate_table,
                fake_adaptive.scan,
                fake_adaptive.receipt_root,
                fake_qtsvfs.parse_index,
                fake_qtsvfs.QtsPackage.extract,
                fake_unity._load_qtsvfs,
            ):
                self.assertFalse(hasattr(fn, "_engine_hooks"))
                self.assertFalse(hasattr(fn, "_native_scan"))
        finally:
            for k, v in saved.items():
                if v is None:
                    sys.modules.pop(k, None)
                else:
                    sys.modules[k] = v


if __name__ == "__main__":
    unittest.main()
