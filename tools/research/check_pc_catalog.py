"""Offline synthetic tests for the shared Atlas translation interface and PC catalog assembly.

Run by hand from the project root:

    .venv\\Scripts\\python.exe tools\\research\\check_pc_catalog.py
"""
from __future__ import annotations

import gzip
import json
from pathlib import Path
import shutil
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
TOOLS = ROOT / "tools"
RUNTIME = ROOT / "resources" / "runtime"
RESOURCES = ROOT / "resources"
CATALOG = RESOURCES / "catalog"


class AtlasTranslationTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        for path in (TOOLS, RUNTIME):
            if str(path) not in sys.path:
                sys.path.insert(0, str(path))

    def test_public_dimensions_and_premultiplied_diff(self) -> None:
        import mobile_graphics as mg
        from block_scan import premultiplied_diff

        self.assertEqual(mg.dimensions({"width": "128", "height": "64", "format": "BC7"}), (128, 64, "bc7"))
        self.assertEqual(mg.dimensions({"width": "bad", "height": "64", "format": "BC7"}), (0, 0, None))
        left = bytes([200, 100, 50, 128, 0, 0, 0, 0])
        right = bytes([100, 50, 25, 255, 10, 20, 30, 0])
        self.assertEqual(mg.premultiplied_diff(left, right, 0), premultiplied_diff(left, right, 0))
        self.assertEqual(mg.premultiplied_diff(left, right, 4), 0)

        # Bottom-up 4x4 image, top-down box (0, 0, 2, 2)
        image = bytearray(4 * 4 * 4)
        pixels = bytes([255, 0, 0, 255] * 4)
        diff = mg.sprite_diff(bytes(image), 4, 4, (0, 0, 2, 2), pixels)
        self.assertEqual(diff, 255.0)

    def test_translate_regioned_atlas_refuses_without_table_adr0006(self) -> None:
        import mobile_graphics as mg

        graphic = {"hash": "13C19E4E4486B31C", "width": 64, "height": 64, "format": "bc7",
                   "payload": "13C19E4E4486B31C.blocks", "regions": []}
        res = mg.translate_regioned_atlas(0x13C19E4E4486B31C, bytes(64 * 64), None, CATALOG,
                                          codec="bc7", graphic=graphic)
        self.assertIsNone(res.result)
        self.assertEqual(res.moved, {})
        self.assertFalse(res.dropped)

    def test_translate_regioned_atlas_s2_lobby_moved_detection(self) -> None:
        from unittest.mock import patch
        import mobile_graphics as mg

        entry = {"hash": f"{mg.LOBBY_ATLAS:016X}", "width": 1024, "height": 512, "format": "bc7",
                 "payload": f"{mg.LOBBY_ATLAS:016X}.blocks",
                 "regions": [{"sprite": "OldStartBtn", "box": [0, 0, 4, 4]}]}
        with patch("mobile_graphics.sprite_rects", return_value={"OtherSprite": (0, 0, 4, 4)}):
            res = mg.translate_regioned_atlas(mg.LOBBY_ATLAS, bytes(1024 * 512), b"table", CATALOG,
                                              codec="bc7", graphic=entry)
        self.assertTrue(res.dropped)
        self.assertIsNone(res.result)
        self.assertEqual(res.moved, {})

    def test_translate_regioned_atlas_title_relayout_atomic_rollback_adr0009(self) -> None:
        from unittest.mock import patch
        import mobile_graphics as mg

        atlas = mg.TITLE_ATLAS
        fake_jobs = {0x1111: b"moved-bytes"}
        # Relayout succeeds, but label_atlas fails (wrong source size) -> moved must be rolled back.
        with patch("mobile_graphics.load_title_layout", return_value={"sprite_table": "1111", "timi_atlas": "2222",
                                                                      "titles": {}, "art": {}, "boxes": {}}), \
             patch("mobile_graphics.relayout_titles", return_value=fake_jobs), \
             patch("sprite_table.sprite_rects", return_value={"TitleA": (0, 0, 8, 8)}):
            res = mg.translate_regioned_atlas(atlas, b"bad-size", b"table", CATALOG, codec="bc7",
                                              read_asset=lambda _h: b"asset")
        self.assertIsNone(res.result)
        self.assertEqual(res.moved, {})
        self.assertFalse(res.dropped)

        # can_write=False refuses relayout too.
        width, height = mg.LABEL_ATLASES[atlas]
        with patch("mobile_graphics.load_title_layout", return_value={"sprite_table": "1111", "timi_atlas": "2222",
                                                                      "titles": {}, "art": {}, "boxes": {}}), \
             patch("mobile_graphics.relayout_titles", return_value=fake_jobs):
            res = mg.translate_regioned_atlas(atlas, bytes(width * height), b"table", CATALOG, codec="astc",
                                              read_asset=lambda _h: b"asset", can_write=lambda _jobs: False)
        self.assertIsNone(res.result)
        self.assertEqual(res.moved, {})

    def test_translate_label_texture_and_banner_edits(self) -> None:
        import mobile_graphics as mg

        tex = next(iter(mg.LABEL_TEXTURES))
        w, h, _ = mg.LABEL_TEXTURES[tex]
        self.assertEqual(mg.pc_label_codec(0xB489EB914A8019A3, bytes(380 * 120)), "bc7")
        self.assertEqual(mg.pc_label_codec(tex, bytes(w * h * 4)), "rgba32")

        drawn = mg.translate_label_texture(bytes(w * h * 4), f"{tex:016X}", CATALOG, codec="rgba32")
        self.assertIsNotNone(drawn)
        self.assertEqual(len(drawn), w * h * 4)

        self.assertTrue(mg.banner_edits(CATALOG, codec="astc"))
        self.assertTrue(mg.banner_edits(CATALOG, codec="bc7"))


class PcCatalogSyntheticTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        for path in (TOOLS, RUNTIME):
            if str(path) not in sys.path:
                sys.path.insert(0, str(path))

    def _make_fixture(self, tmp: Path, graphics_entries: list[dict], packages: dict[str, dict[int, bytes]]):
        game = tmp / "game"
        builtin = game / "WXQ_Data" / "Package" / "builtin"
        for pkg_id in packages:
            pkg_dir = builtin / pkg_id
            pkg_dir.mkdir(parents=True, exist_ok=True)
            (pkg_dir / f"{pkg_id}.db").write_bytes(b"db")
            (pkg_dir / f"{pkg_id}.000").write_bytes(b"shard")

        res = tmp / "resources"
        cat = res / "catalog"
        cat.mkdir(parents=True, exist_ok=True)
        with gzip.open(cat / "catalog.json.gz", "wt", encoding="utf-8") as handle:
            json.dump({"graphics": graphics_entries, "texts": {}}, handle)
        shutil.copytree(RESOURCES / "sprites", res / "sprites")
        shutil.copytree(RESOURCES / "catalog_supplement", res / "catalog_supplement")
        work = tmp / "work"
        work.mkdir(parents=True, exist_ok=True)

        class _FakePackage:
            def __init__(self, folder: Path) -> None:
                self._data = packages[folder.name]
                self.entries = {asset: object() for asset in self._data}

            def extract(self, asset: int) -> bytes:
                return self._data[asset]

        return game, res, work, _FakePackage

    def test_pc_catalog_caching(self) -> None:
        import pc_catalog

        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            atlas = 0x13C19E4E4486B31C
            packages = {"19": {atlas: bytes(64 * 64)}}
            entry = {"hash": f"{atlas:016X}", "package": "19", "width": 64, "height": 64,
                     "format": "bc7", "payload": f"{atlas:016X}.blocks", "regions": []}
            game, res, work, fake_pkg = self._make_fixture(tmp, [entry], packages)

            with patch("wxq_patch.qtsvfs.QtsPackage", fake_pkg), \
                 patch("codec_backend.native_module", return_value=None), \
                 patch("hand_card_titles.load_pc_faction_edits", return_value={}):
                first = pc_catalog.build(game, res, "en", work, version="1.0.0", log=lambda _m: None)
                self.assertFalse(first.cached)
                second = pc_catalog.build(game, res, "en", work, version="1.0.0", log=lambda _m: None)
                self.assertTrue(second.cached)

                # Changing an input asset invalidates the cache.
                packages["19"][atlas] = b"\x01" + bytes(64 * 64 - 1)
                db = game / "WXQ_Data" / "Package" / "builtin" / "19" / "19.db"
                db.write_bytes(b"db-updated")
                third = pc_catalog.build(game, res, "en", work, version="1.0.0", log=lambda _m: None)
                self.assertFalse(third.cached)

                # Changing cycle_assets also invalidates the cache.
                fourth = pc_catalog.build(game, res, "en", work, version="1.0.0",
                                          cycle_assets=frozenset({0xDEADBEEF}), log=lambda _m: None)
                self.assertFalse(fourth.cached)

    def test_pc_catalog_moved_atlas_drop(self) -> None:
        import mobile_graphics as mg
        import pc_catalog

        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            from sprite_table import REGION_SPRITE_ASSETS

            table_asset = REGION_SPRITE_ASSETS[mg.LOBBY_ATLAS]
            packages = {"19": {mg.LOBBY_ATLAS: bytes(1024 * 512), table_asset: b"table"}}
            entry = {"hash": f"{mg.LOBBY_ATLAS:016X}", "package": "19", "width": 1024, "height": 512,
                     "format": "bc7", "payload": f"{mg.LOBBY_ATLAS:016X}.blocks",
                     "regions": [{"sprite": "OldStartBtn", "box": [0, 0, 4, 4]}]}
            game, res, work, fake_pkg = self._make_fixture(tmp, [entry], packages)

            with patch("wxq_patch.qtsvfs.QtsPackage", fake_pkg), \
                 patch("codec_backend.native_module", return_value=None), \
                 patch("hand_card_titles.load_pc_faction_edits", return_value={}), \
                 patch("mobile_graphics.sprite_rects", return_value={"NewSprite": (0, 0, 4, 4)}):
                stage = pc_catalog.build(game, res, "en", work, version="1.0.0", log=lambda _m: None)

            self.assertNotIn(f"{mg.LOBBY_ATLAS:016X}", stage.skipped)
            with gzip.open(stage.catalog / "catalog.json.gz", "rt", encoding="utf-8") as handle:
                staged = json.load(handle)
            hashes = {item["hash"] for item in staged["graphics"]}
            self.assertNotIn(f"{mg.LOBBY_ATLAS:016X}", hashes)

    def test_pc_catalog_refusal_never_falls_back_adr0006(self) -> None:
        import pc_catalog

        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            atlas = 0x13C19E4E4486B31C
            packages = {"19": {atlas: bytes(64 * 64)}}  # sprite table absent
            entry = {"hash": f"{atlas:016X}", "package": "19", "width": 64, "height": 64,
                     "format": "bc7", "payload": f"{atlas:016X}.blocks",
                     "regions": [{"sprite": "SomeSprite", "box": [0, 0, 4, 4]}]}
            game, res, work, fake_pkg = self._make_fixture(tmp, [entry], packages)

            with patch("wxq_patch.qtsvfs.QtsPackage", fake_pkg), \
                 patch("codec_backend.native_module", return_value=None), \
                 patch("hand_card_titles.load_pc_faction_edits", return_value={}):
                stage = pc_catalog.build(game, res, "en", work, version="1.0.0", log=lambda _m: None)

            self.assertIn(f"{atlas:016X}", stage.skipped)
            with gzip.open(stage.catalog / "catalog.json.gz", "rt", encoding="utf-8") as handle:
                staged = json.load(handle)
            hashes = {item["hash"] for item in staged["graphics"]}
            self.assertNotIn(f"{atlas:016X}", hashes)

    def test_pc_catalog_title_relayout_rollback_adr0009(self) -> None:
        import mobile_graphics as mg
        import pc_catalog
        from sprite_table import REGION_SPRITE_ASSETS

        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            atlas = mg.TITLE_ATLAS
            table_asset = REGION_SPRITE_ASSETS[atlas]
            moved_prefab = 0x123456789ABCDEF0
            packages = {"19": {atlas: b"wrong-size", table_asset: b"table", moved_prefab: b"prefab"}}
            game, res, work, fake_pkg = self._make_fixture(tmp, [], packages)

            with patch("wxq_patch.qtsvfs.QtsPackage", fake_pkg), \
                 patch("codec_backend.native_module", return_value=None), \
                 patch("hand_card_titles.load_pc_faction_edits", return_value={}), \
                 patch("mobile_graphics.relayout_titles", return_value={table_asset: b"new-table", moved_prefab: b"new-prefab"}), \
                 patch("mobile_graphics.sprite_rects", return_value={"TitleA": (0, 0, 8, 8)}):
                stage = pc_catalog.build(game, res, "en", work, version="1.0.0", log=lambda _m: None)

            self.assertIn(f"{atlas:016X}", stage.skipped)
            self.assertNotIn(f"{atlas:016X}", stage.patched)
            self.assertNotIn(f"{table_asset:016X}", stage.patched)
            self.assertNotIn(f"{moved_prefab:016X}", stage.patched)
            with gzip.open(stage.catalog / "catalog.json.gz", "rt", encoding="utf-8") as handle:
                staged = json.load(handle)
            self.assertEqual(staged["graphics"], [])
            self.assertFalse((stage.catalog / f"{moved_prefab:016X}.pc.asset").exists())


if __name__ == "__main__":
    unittest.main()
