"""Verify the mobile staging pass order, shared catalog load, and acyclic module imports.

Run by hand from the project root:

    .venv\\Scripts\\python.exe tools\\research\\check_staging_passes.py
"""
from __future__ import annotations

import ast
from pathlib import Path
import shutil
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
TOOLS = ROOT / "tools"
RUNTIME = ROOT / "resources" / "runtime"
CATALOG = ROOT / "resources" / "catalog"


def _tool_import_sccs() -> list[list[str]]:
    """Return strongly connected components of size > 1 across ``tools/*.py``."""
    mods = {path.stem for path in TOOLS.glob("*.py")}
    edges: dict[str, set[str]] = {mod: set() for mod in mods}
    for path in sorted(TOOLS.glob("*.py")):
        tree = ast.parse(path.read_text(encoding="utf-8"))
        for node in ast.walk(tree):
            if isinstance(node, ast.Import):
                for alias in node.names:
                    name = alias.name.split(".")[0]
                    if name in mods and name != path.stem:
                        edges[path.stem].add(name)
            elif isinstance(node, ast.ImportFrom) and node.module:
                name = node.module.split(".")[0]
                if name in mods and name != path.stem:
                    edges[path.stem].add(name)

    index = 0
    indices: dict[str, int] = {}
    lowlink: dict[str, int] = {}
    stack: list[str] = []
    on_stack: set[str] = set()
    sccs: list[list[str]] = []

    def strongconnect(node: str) -> None:
        nonlocal index
        indices[node] = lowlink[node] = index
        index += 1
        stack.append(node)
        on_stack.add(node)
        for dep in sorted(edges[node]):
            if dep not in indices:
                strongconnect(dep)
                lowlink[node] = min(lowlink[node], lowlink[dep])
            elif dep in on_stack:
                lowlink[node] = min(lowlink[node], indices[dep])
        if lowlink[node] == indices[node]:
            scc = []
            while True:
                member = stack.pop()
                on_stack.remove(member)
                scc.append(member)
                if member == node:
                    break
            if len(scc) > 1:
                sccs.append(sorted(scc))

    for mod in sorted(mods):
        if mod not in indices:
            strongconnect(mod)
    return sccs


class StagingPassesTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        if str(TOOLS) not in sys.path:
            sys.path.insert(0, str(TOOLS))
        if str(RUNTIME) not in sys.path:
            sys.path.append(str(RUNTIME))

    def test_no_circular_imports_in_tools(self) -> None:
        self.assertEqual(_tool_import_sccs(), [])

    def test_extend_graphics_does_not_invoke_extend_text_or_reload_catalog(self) -> None:
        import device_extensions
        import extra_text
        from wxq_patch import adaptive

        temp = Path(tempfile.mkdtemp(prefix="staging-passes-"))
        try:
            game = temp / "game"
            (game / "WXQ_Data" / "Package" / "builtin").mkdir(parents=True)
            output = temp / "output"
            output.mkdir()
            loaded_catalog = adaptive.load_catalog(CATALOG)
            with patch.object(adaptive, "load_catalog", side_effect=AssertionError("reloaded catalog")):
                with patch.object(extra_text, "extend_text", side_effect=AssertionError("extend_text called")):
                    reports, skipped = device_extensions.extend_graphics(
                        game, loaded_catalog, CATALOG, output, lambda _msg: None,
                    )
            self.assertEqual(reports, [])
            self.assertEqual(skipped, [])
        finally:
            shutil.rmtree(temp, ignore_errors=True)

    def test_build_patch_invokes_passes_in_order_with_shared_catalog(self) -> None:
        import build_device_patch
        import device_extensions
        import engine_hooks
        import extra_text
        import languages
        from wxq_patch import adaptive

        temp = Path(tempfile.mkdtemp(prefix="staging-order-"))
        try:
            game = temp / "game"
            (game / "WXQ_Data" / "Package" / "builtin").mkdir(parents=True)
            work = temp / "work"
            output = temp / "output"
            calls: list[tuple[str, object]] = []
            real_install = engine_hooks.install
            real_graphics = device_extensions.extend_graphics
            real_text = extra_text.extend_text
            real_repair = device_extensions.repair_card_dictionaries
            loaded_ref: list[object] = []

            def spy_install(*args, **kwargs):
                real_install(*args, **kwargs)
                hooked_load = adaptive.load_catalog

                def spy_load(path: Path):
                    cat = hooked_load(path)
                    loaded_ref.append(cat)
                    return cat

                adaptive.load_catalog = spy_load

            def spy_graphics(game_arg, cat_arg, cat_dir_arg, out_arg, log_arg, skip=frozenset()):
                calls.append(("extend_graphics", cat_arg))
                return real_graphics(game_arg, cat_arg, cat_dir_arg, out_arg, log_arg, skip=skip)

            def spy_text(game_arg, cat_arg, out_arg, log_arg, skip_packages=frozenset(),
                         candidates=frozenset(), terms=None):
                calls.append(("extend_text", (cat_arg, candidates, terms)))
                return real_text(game_arg, cat_arg, out_arg, log_arg, skip_packages,
                                 candidates=candidates, terms=terms)

            def spy_repair(game_arg, cat_arg, out_arg, log_arg, skip=frozenset()):
                calls.append(("repair_card_dictionaries", cat_arg))
                return real_repair(game_arg, cat_arg, out_arg, log_arg, skip=skip)

            cycle = frozenset({0x3914DBBFECD1E54D})
            with (
                patch.object(engine_hooks, "install", side_effect=spy_install),
                patch.object(device_extensions, "extend_graphics", side_effect=spy_graphics),
                patch.object(extra_text, "extend_text", side_effect=spy_text),
                patch.object(device_extensions, "repair_card_dictionaries", side_effect=spy_repair),
            ):
                build_device_patch.build_patch(
                    game, CATALOG, work, output, cycle_assets=cycle, log=lambda _msg: None,
                )

            self.assertEqual([name for name, _ in calls],
                             ["extend_graphics", "extend_text", "repair_card_dictionaries"])
            shared = loaded_ref[0]
            self.assertIs(calls[0][1], shared)
            self.assertIs(calls[1][1][0], shared)
            self.assertEqual(calls[1][1][1], cycle)
            self.assertEqual(calls[1][1][2], languages.for_catalog(CATALOG).resource_terms)
            self.assertIs(calls[2][1], shared)
        finally:
            shutil.rmtree(temp, ignore_errors=True)


if __name__ == "__main__":
    unittest.main()
