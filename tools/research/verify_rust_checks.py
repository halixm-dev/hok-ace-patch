r"""Compare the Rust repository checks with Python on this checkout and temporary fixtures.

Run after building the research_checks binary:
    .venv\Scripts\python.exe tools\research\verify_rust_checks.py rust\hokace\target\debug\research_checks.exe

Add --btree <check_btree_split.exe> to compare shard diagnostics, and optionally --game <saved-layer>.
"""
from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).relative_to(ROOT).parent
SCRIPTS = ("check_references", "check_staging_contract", "check_ui_strings")
WINDOWS_FILES = (
    "hok_patcher.py", "patcher_core.py", "adb_device.py", "pristine_layer.py", "apk_preparation.py",
    "game_data_pull.py", "translation_payload.py", "pc_edition.py",
)
ANDROID = Path("android/app/src/main")
KOTLIN = ANDROID / "java/dev/halixm/hokacepatcher"


def _write(root: Path, relative: str | Path, text: str) -> None:
    path = root / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def _run(command: list[str], root: Path, scratch: Path | None = None) -> tuple[int, str, str]:
    env = {**os.environ, "PYTHONUTF8": "1"}
    if scratch is not None:
        env.update({key: str(scratch) for key in ("TEMP", "TMP", "TMPDIR")})
    result = subprocess.run(command, cwd=root, env=env,
                            capture_output=True, text=True, encoding="utf-8")
    return result.returncode, result.stdout, result.stderr


def _compare(binary: Path, root: Path, check: str, case: str, status: int) -> None:
    python = _run([sys.executable, "-B", str(root / HERE / f"{check}.py")], root)
    rust = _run([str(binary), check, str(root)], root)
    if python != rust or python[0] != status:
        raise AssertionError(f"{check}/{case} (expected exit {status})\nPython {python!r}\nRust   {rust!r}")
    print(f"PASS {check}/{case} (exit {status})")


def _references(binary: Path, root: Path) -> None:
    subprocess.run(["git", "init", "--quiet", str(root)], check=True)
    _write(root, ".gitignore", "build/\ndocs/private/\n")
    _write(root, "docs/space name.md", "# Space\n")
    _write(root, "tools/example.py", "# Example\n")
    _write(root, ".scratch/spec.md", "tasks\x2fold\n")
    _write(root, "README.md", """[relative](docs/space%20name.md#title)
[absolute](/docs/space%20name.md:12 "title")
[ignored path](docs/private/missing.md)
[ignored directory](build/missing.md)
[outside](../elsewhere.md)
[external](https://example.com/anything)
`tools\\example.function`
`docs/<name>.md`
~~~python
[missing but fenced](docs/fenced.md)
~~~
""")
    _compare(binary, root, "check_references", "resolved-and-ignored", 0)
    with (root / "README.md").open("a", encoding="utf-8") as file:
        file.write("[missing](docs/absent.md:7)\n`docs\\also-absent.md`\nsee tasks\x2fold and MEMORY\x2emd\n")
    _write(root, "docs/nested.md", "[normalized](../docs/../tools/absent.py)\nfoo/tasks/old\n")
    _compare(binary, root, "check_references", "missing-and-retired", 1)


def _staging(binary: Path, root: Path) -> None:
    path = "tools/build_device_patch.py"
    pointer = "See `tools/build_device_patch.py` and the `build_patch` docstring.\n"
    shutil.copyfile(ROOT / path, root / path)
    _write(root, "AGENTS.md", pointer)
    _compare(binary, root, "check_staging_contract", "copied-contract", 0)
    source = (root / path).read_text(encoding="utf-8")
    _write(root, path, source.replace("language: <name>", "language: placeholder", 1))
    _write(root, "AGENTS.md", "The `mode` is `full`.\n")
    _compare(binary, root, "check_staging_contract", "missing-term-and-pointer", 1)
    _write(root, "AGENTS.md", pointer)
    _write(root, path, '"""\ndef build_patch(): pass\n"""\n'
           "async def build_patch(): pass\n"
           "class Other:\n    def build_patch(self): pass\n"
           "def build_patch(*, builder_dir: dict[str, int] | None = None):\n"
           "    # A comment before the first statement.\n"
           "    (u' builder\\x5fdir ' r' cycle_assets ')\n"
           "    'language: <name>'\n")
    _compare(binary, root, "check_staging_contract", "first-statement-only", 1)
    _write(root, path, "def renamed():\n    pass\n")
    _compare(binary, root, "check_staging_contract", "missing-function", 1)


def _ui(binary: Path, root: Path) -> None:
    path = "resources/ui/strings.json"
    _write(root, path, """{
  "languages": ["en", "id"],
  "strings": {
    "welcome": {"en": "Hello {user}", "id": "Halo {user}", "platforms": ["android", "windows"]},
    "win": {"en": "Windows only", "id": "", "platforms": ["windows", "elsewhere"]},
    "echo": {"en": "Hello {user}", "id": "Berbeda {who}", "platforms": ["android"]}
  }
}
""")
    _write(root, KOTLIN / "StopCard.kt", 'const val WAIT = "Wait"\nconst val MISSING = "Missing"\n')
    _write(root, ANDROID / "python/android_bridge.py", 'WAIT = (\n    "Wrong "\n    "prefix"\n)\n')
    _write(root, KOTLIN / "Screen.kt", """ui("Hello " + "{user}")
show("New " + "literal")
show("tag")
UiText.text("New literal")
UiText.string(ctx, "welcome", "who" to value)
UiText.string(ctx, "win")
UiText.string(ctx, "missing")
""")
    for filename in WINDOWS_FILES:
        _write(root, f"app/{filename}", "")
    _write(root, "app/hok_patcher.py", """ui_text("welcome", other=value)
ui_text("echo", user=value)
raise PatchError("welcome")
raise PatchError("welcome", "win", who=value)
raise PatchError("missing")
raise PatchError("literal failure")
""")
    _compare(binary, root, "check_ui_strings", "catalog-and-call-site-failures", 1)
    _write(root, path, """{
  "top": 1,
  "top": 2,
  "strings": {
    "greeting": {
      "en": "Hello",
      "en": "Hello again",
      "id": "Halo"
    }
  }
}
""")
    _compare(binary, root, "check_ui_strings", "nested-duplicate-keys", 1)
    _write(root, path, '{"languages": ["id", "en"], "strings": {}}\n')
    _compare(binary, root, "check_ui_strings", "wrong-language-order", 1)


def _btree(binary: Path, games: list[Path], scratch: Path) -> None:
    from check_btree_split import KEYS_PER_PAGE, Shard, one_leaf_shard, record

    fixture = scratch / "fixture"
    package = fixture / "WXQ_Data/Package/builtin/0"
    package.mkdir(parents=True)
    one_leaf_shard(package / "0_0.db", [1, 2, 3])
    split = package / "0_2.db"
    one_leaf_shard(split, list(range(0, 2 * KEYS_PER_PAGE, 2)))
    shard = Shard(split)
    for key in range(1, 2 * KEYS_PER_PAGE, 2):
        shard.append_record(record(key), key)
    shard.save()
    malformed = package / "0_1.db"
    one_leaf_shard(malformed, [1, 2, 3])
    data = bytearray(malformed.read_bytes())
    # Give the page an incorrect self word and claim its logical address is free.
    data[0x1FF0:0x1FF4] = b"\0" * 4
    data[0x18:0x1C] = (0x1000).to_bytes(4, "little")
    malformed.write_bytes(data)
    for game, fixture_status in [(fixture, 1), *((path, None) for path in games)]:
        args = ["--game", str(game)]
        python = _run([sys.executable, "-B", str(ROOT / HERE / "check_btree_split.py"), *args],
                      ROOT, scratch)
        rust = _run([str(binary), *args], ROOT, scratch)
        expected = python[0] if fixture_status is None else fixture_status
        rust_cases, rust_game = rust[1].splitlines()[:3], rust[1].splitlines()[3:]
        if (python[0] != expected or rust[0] != expected or "Ran 3 tests" not in python[2]
            or not python[2].strip().endswith("OK") or rust[2]
            or len(rust_cases) != 3 or not all(line.startswith("PASS ") for line in rust_cases)
            or python[1].splitlines() != rust_game):
            raise AssertionError(f"check_btree_split/{game.name}\nPython {python!r}\nRust   {rust!r}")
        print(f"PASS check_btree_split/{game.name} (3 synthetic cases, matching shard report, exit {expected})")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("binary", type=Path)
    parser.add_argument("--btree", type=Path)
    parser.add_argument("--game", type=Path, action="append", default=[])
    args = parser.parse_args()
    if args.game and not args.btree:
        parser.error("--game requires --btree")
    binary = args.binary.resolve(strict=True)
    for check in SCRIPTS:
        _compare(binary, ROOT, check, "checkout", 0)
    for check, fixtures in zip(SCRIPTS, (_references, _staging, _ui), strict=True):
        with tempfile.TemporaryDirectory(prefix="hokace-research-") as name:
            root = Path(name)
            (root / HERE).mkdir(parents=True)
            shutil.copyfile(ROOT / HERE / f"{check}.py", root / HERE / f"{check}.py")
            fixtures(binary, root)
    if args.btree:
        with tempfile.TemporaryDirectory(prefix="hokace-btree-parity-") as name:
            _btree(args.btree.resolve(strict=True), [game.resolve(strict=True) for game in args.game], Path(name))


if __name__ == "__main__":
    main()
