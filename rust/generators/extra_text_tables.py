"""Write the tables the Rust core's `extra_text` reads (rust/MAP.md, wave 4).

``tools/extra_text.py`` builds its Lua edits (``SCRIPT_EDITS``) with Python functions that measure and
compose source text, and keeps its allowlists as Python sets. The Rust port reads their values from
``rust/hokace/core/data/extra_text.json`` rather than repeating that code, so the Python module stays
the one source. Dict entries keep their order, and ``script_assets`` keeps the frozenset's own
iteration order, which decides the order the pass writes its scripts in.

Re-run after changes to the tables in ``tools/extra_text.py`` or ``tools/s2_lua.py``.
``--check`` fails when the committed file is stale.

    .venv\\Scripts\\python.exe rust\\generators\\extra_text_tables.py [--check]
"""
from __future__ import annotations

import argparse
import json
import pathlib
import sys
from struct import pack

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
sys.path.append(str(ROOT / "resources" / "runtime"))

import extra_text as et  # noqa: E402
import lua_edits as le  # noqa: E402
import s2_lua  # noqa: E402

TABLE = ROOT / "rust" / "hokace" / "core" / "data" / "extra_text.json"


def _hex(value: int) -> str:
    return f"{value:016X}"


def _s2_scripts() -> dict[str, dict]:
    """Export measured offsets and compiled hook bytes from the Python reference."""
    scripts = {}
    for asset, digest in s2_lua._SOURCES.items():
        edit = {"sha256": digest}
        if asset == s2_lua.FILTER:
            edit["kind"] = "filter"
        elif asset == s2_lua.RANK:
            edit["kind"] = "rank"
        elif asset == s2_lua.CAREER_RANK:
            edit.update(kind="splices", splices=[
                [start, end, replacement.hex()]
                for start, end, replacement in s2_lua._career_rank_edits()
            ])
        else:
            site = s2_lua._SITES[asset]
            instructions = s2_lua._hook_instructions(site)
            code_at = site.code_count_at + len(s2_lua._size(site.instruction_count))
            hook_asset = s2_lua.ATLAS_EFFECT if asset in s2_lua.ATLAS_ITEMS else asset
            edit.update(
                kind="hook",
                count_at=site.code_count_at,
                code_at=code_at,
                insert_at=code_at + 4 * site.insert_pc,
                children_at=site.children_at,
                debug_end=site.debug_end,
                count=s2_lua._size(site.instruction_count + len(instructions)).hex(),
                instructions=pack(f"<{len(instructions)}I", *instructions).hex(),
                hook=s2_lua._HOOKS[hook_asset].hex(),
            )
        scripts[_hex(asset)] = edit
    return scripts


def table_bytes() -> bytes:
    data = {
        "bot_name_assets": [_hex(h) for h in sorted(et.BOT_NAME_ASSETS)],
        "safe_assets": [_hex(h) for h in sorted(et.SAFE_ASSETS)],
        "pc_safe_assets": [_hex(h) for h in sorted(et.PC_SAFE_ASSETS)],
        "config_pc_package": et.CONFIG_PC_PACKAGE,
        "candidate_assets": [[_hex(h), note] for h, note in et.CANDIDATE_ASSETS.items()],
        "skipped_strings": sorted(et.SKIPPED_STRINGS),
        "unity_text_packages": [],
        "official_fixes": [[k, v] for k, v in et.OFFICIAL_FIXES.items()],
        "excluded_packages": sorted(et.EXCLUDED_PACKAGES),
        "script_labels": [[_hex(h), [list(pair) for pair in pairs]] for h, pairs in le.SCRIPT_LABELS.items()],
        "script_edits": [[_hex(h), [list(pair) for pair in pairs]] for h, pairs in le.SCRIPT_EDITS.items()],
        "script_translations": [[_hex(h), name, list(sources)]
                                for h, (name, sources) in le.SCRIPT_TRANSLATIONS.items()],
        "script_assets": [_hex(h) for h in le.SCRIPT_ASSETS],
        "script_pc_package": le.SCRIPT_PC_PACKAGE,
        "s2_scripts": _s2_scripts(),
    }
    return (json.dumps(data, ensure_ascii=False, indent=1) + "\n").encode("utf-8")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--check", action="store_true", help="fail when the committed file is stale")
    args = parser.parse_args()
    data = table_bytes()
    if args.check:
        current = TABLE.read_bytes() if TABLE.is_file() else b""
        print("extra_text tables are current" if current == data else f"stale: re-run {pathlib.Path(__file__).name}")
        return 0 if current == data else 1
    TABLE.parent.mkdir(parents=True, exist_ok=True)
    TABLE.write_bytes(data)
    print(f"wrote {TABLE.relative_to(ROOT)} ({len(data):,} bytes)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
