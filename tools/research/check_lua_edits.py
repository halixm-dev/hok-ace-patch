"""Verify the `lua_edits` split, public S2 Lua seam, and removal of dead prefab text wiring.

Run by hand from the project root:

    .venv\\Scripts\\python.exe tools\\research\\check_lua_edits.py
"""
from __future__ import annotations

import ast
import sys
import unittest
from pathlib import Path
from types import SimpleNamespace

ROOT = Path(__file__).resolve().parents[2]
TOOLS = ROOT / "tools"
RESEARCH = ROOT / "tools" / "research"
ANDROID_PY = ROOT / "android" / "app" / "src" / "main" / "python"


class LuaEditsSplitTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        for path in (TOOLS, RESEARCH):
            if str(path) not in sys.path:
                sys.path.insert(0, str(path))

    def test_s2_hook_sources_compile_to_shipped_hooks(self) -> None:
        from lupa.lua54 import LuaRuntime
        import check_s2_lua
        import lua_edits
        import s2_lua

        sources = lua_edits.s2_hook_sources()
        expected_assets = {
            s2_lua.CAMP_ITEM,
            s2_lua.LORD_LIST,
            s2_lua.MAIN_MENU,
            s2_lua.CAREER,
            s2_lua.CAREER_STAT,
            s2_lua.PRIVILEGE,
            s2_lua.LORD_DETAIL,
            s2_lua.HERO_DETAIL,
            s2_lua.HERO_DETAIL_PAGE,
            s2_lua.ATLAS_TABS,
        }
        self.assertEqual(set(sources), expected_assets)
        hooks = check_s2_lua._hooks(LuaRuntime(encoding=None))
        self.assertEqual(hooks, s2_lua._HOOKS)

    def test_check_s2_lua_uses_no_private_symbols_or_extra_text(self) -> None:
        source = (RESEARCH / "check_s2_lua.py").read_text(encoding="utf-8")
        tree = ast.parse(source)
        for node in ast.walk(tree):
            if isinstance(node, ast.Import):
                for alias in node.names:
                    self.assertNotEqual(alias.name, "extra_text")
            elif isinstance(node, ast.ImportFrom):
                self.assertNotEqual(node.module, "extra_text")
            elif isinstance(node, ast.Attribute) and isinstance(node.value, ast.Name):
                if node.value.id in ("lua_edits", "extra_text"):
                    self.assertFalse(
                        node.attr.startswith("_"),
                        f"private attribute {node.value.id}.{node.attr} scraped in check_s2_lua.py",
                    )

    def test_extra_text_has_only_config_bin_allowlist_and_no_unity_text_wiring(self) -> None:
        import extra_text

        removed = (
            "SCRIPT_LABELS",
            "SCRIPT_EDITS",
            "SCRIPT_TRANSLATIONS",
            "SCRIPT_ASSETS",
            "SCRIPT_PC_PACKAGE",
            "rewrite_script",
            "plan_scripts",
            "UNITY_TEXT_PACKAGES",
            "plan_unity_package",
        )
        for name in removed:
            self.assertFalse(hasattr(extra_text, name), f"extra_text still exposes {name}")

        build_storage_text = (ANDROID_PY / "build_storage.py").read_text(encoding="utf-8")
        self.assertNotIn("UNITY_TEXT_PACKAGES", build_storage_text)

    def test_unity_text_serialized_file_intact_for_card_titles(self) -> None:
        import card_titles
        from unity_text import SerializedFile, UnsupportedFile

        self.assertTrue(callable(card_titles.relayout))
        self.assertTrue(hasattr(SerializedFile, "rewrite"))
        with self.assertRaises(UnsupportedFile):
            SerializedFile(b"too short")

    def test_rewrite_script_labels_edits_and_translations(self) -> None:
        import lua_edits

        catalog = SimpleNamespace(unique={"通用": "General", "五连绝世无人能挡": "Penta Kill"})
        label_src = b'local x = { name = "\xe9\x80\x9a\xe7\x94\xa8" }\n'
        label_out = lua_edits.rewrite_script(0x9BD30F0DF58B1FBF, label_src, catalog)
        self.assertEqual(label_out, b'local x = { name = "General" }\n')
        self.assertIsNone(lua_edits.rewrite_script(0x9BD30F0DF58B1FBF, label_out, catalog))

        moment_src = b'local t = _HOKACE_MOMENT_TITLES[title] or title\n'
        moment_out = lua_edits.rewrite_script(0xCC55DC213C5C6913, moment_src, catalog)
        self.assertIsNotNone(moment_out)
        self.assertIn(b'local _HOKACE_MOMENT_TITLES = { ["\xe4\xba\x94\xe8\xbf\x9e\xe7\xbb\x9d\xe4\xb8\x96\xe6\x97\xa0\xe4\xba\xba\xe8\x83\xbd\xe6\x8c\xa1"] = "Penta Kill", }', moment_out)
        self.assertIsNone(lua_edits.rewrite_script(0xCC55DC213C5C6913, moment_out, catalog))


if __name__ == "__main__":
    unittest.main()
