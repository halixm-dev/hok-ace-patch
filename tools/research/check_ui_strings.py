"""Check that both patchers show only strings the shared strings file holds, in both languages.

``resources/ui/strings.json`` is the one vocabulary of the Windows patcher and the Android patcher. This
reads the file and the patchers' sources as text (nothing is imported or built) and fails when:

- one object in the file holds the same key twice. ``json.loads`` keeps the last silently, while Android's
  ``org.json`` refuses the whole file, so every string on the phone is lost (2026-11-20);
- a key lacks English or Indonesian, names an unknown platform, or its two languages carry different
  ``{name}`` placeholders, or Android lookup texts share a value but resolve to different messages;
- the Android patcher shows a literal the file has no English for. Literals are taken from the calls that
  put text on screen (``ui``, ``text``, ``button``, ``eyebrow``, ``message``, ``show``, ``technicalButton``,
  ``UiText.text`` and ``UiText.progress``). A literal with no capital letter, digit or space is a tag or an
  action key, and a literal with a ``$`` template is composed of checked parts; both are skipped;
- either patcher looks a key up that the file lacks, or for another platform, or fills placeholders the
  string does not have: ``UiText.string(context, "key", "name" to value)`` and ``template(code, "key", ...)``
  on Android, ``ui_text("key", name=value)`` on Windows (the GUI and ``patcher_core``);
- a Windows ``PatchError(...)`` is raised with anything but keys: ``PatchError("key", "key", name=value)``
  joins its keys, so together they must have exactly the placeholders it fills.
- one of ``StopCard``'s refusal starts is not the start of the ``android_bridge.py`` constant of the same
  name: ③ matches the engine's refusal by that start, so a reworded copy silently drops its card.

Text that reaches the screen through a variable (worker progress lines, update-check results, installer
errors) is not seen here; ``AppUpdateCheckerTest`` and ``InterfaceProbeTest`` cover the ones that matter.

Run from the project root (the CI `checks` job runs it too):

    .venv\\Scripts\\python.exe tools\\research\\check_ui_strings.py

Exit code 0 means both patchers are on the file; otherwise one line per failure is printed. It imports
nothing from ``app/`` or ``tools/``, and nothing imports it.
"""
from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
STRINGS = ROOT / "resources" / "ui" / "strings.json"
ANDROID = ROOT / "android" / "app" / "src" / "main" / "java"
FLUTTER = ROOT / "flutter" / "lib"
STOP_CARD = ANDROID / "dev" / "halixm" / "hokacepatcher" / "StopCard.kt"
BRIDGE = ROOT / "android" / "app" / "src" / "main" / "python" / "android_bridge.py"
# The GUI and the device workflow (with its ADB client and pristine layer), whose dialogs and device hints
# reach the screen through the GUI, and the PC edition's workflow.
WINDOWS = (ROOT / "app" / "hok_patcher.py", ROOT / "app" / "hok_gui.py", ROOT / "app" / "patcher_cli.py",
           ROOT / "app" / "patcher_controllers.py", ROOT / "app" / "patcher_core.py", ROOT / "app" / "adb_device.py",
           ROOT / "app" / "adb_driver.py",
           ROOT / "app" / "pristine_layer.py",
           ROOT / "app" / "apk_preparation.py",
           ROOT / "app" / "game_data_pull.py",
           ROOT / "app" / "translation_payload.py",
           ROOT / "app" / "recover_s2_update.py",
           ROOT / "app" / "pc_edition.py")

LANGUAGES = ("en", "id")
PLATFORMS = {"android", "windows"}
PLACEHOLDER = re.compile(r"\{(\w+)\}")
# A Kotlin string literal without templates or nested quotes.
LITERAL = re.compile(r'"((?:[^"\\$]|\\.)*)"')
ANDROID_SINKS = re.compile(r"(?<![\w.])(?:ui|text|button|eyebrow|message|show|technicalButton)\(|"
                           r"\bUiText\.(?:text|progress)\(")
ANDROID_LOOKUPS = re.compile(r"\b(?:UiText\.string|string|template)\(\s*[^,()]+,\s*\"(\w+)\"")
WINDOWS_LOOKUPS = re.compile(r"\bui_text\(\s*[\"'](\w+)[\"']")
WINDOWS_ERRORS = re.compile(r"(?<!class )\bPatchError\(")
DART_SINKS = re.compile(r"(?<![\w.])(?:Text|Tooltip|Semantics)\(")
DART_LOOKUPS = re.compile(r"\.lookup\(\s*['\"](\w+)['\"]")
DART_SKIP_DIRS = {"generated", "rust"}


def _arguments(source: str, start: int) -> str:
    """The text between the parenthesis that opens at <start> - 1 and the one that closes it."""
    depth, index, quoted = 1, start, False
    while index < len(source) and depth:
        char = source[index]
        if quoted:
            if char == "\\":
                index += 1
            elif char == '"':
                quoted = False
        elif char == '"':
            quoted = True
        elif char == "(":
            depth += 1
        elif char == ")":
            depth -= 1
        index += 1
    return source[start:index - 1]


def _unescape(literal: str) -> str:
    return re.sub(r"\\(.)", lambda match: {"n": "\n", "t": "\t"}.get(match.group(1), match.group(1)), literal)


def _shown(literal: str) -> bool:
    return bool(literal) and (" " in literal or bool(re.search(r"[A-Z0-9]", literal)))


def _check_file(strings: dict) -> list[str]:
    failures = []
    # Android resolves both displayed English and stable worker messages by exact text.
    seen: dict[str, str] = {}
    for key, entry in strings.items():
        if "android" in entry.get("platforms", []):
            for lookup in (entry.get("en", ""), entry.get("source")):
                if lookup is None:
                    continue
                other = seen.setdefault(lookup, key)
                if other != key and any(strings[other].get(code) != entry.get(code) for code in LANGUAGES):
                    failures.append(f"{key}: same Android lookup as {other} but different display text")
        for language in LANGUAGES:
            if not entry.get(language):
                failures.append(f"{key}: no {language}")
        unknown = set(entry.get("platforms", [])) - PLATFORMS
        if unknown or not entry.get("platforms"):
            failures.append(f"{key}: platforms {sorted(unknown) or 'missing'}")
        names = [set(PLACEHOLDER.findall(entry.get(language, ""))) for language in LANGUAGES]
        if names[0] != names[1]:
            failures.append(f"{key}: placeholders differ, en {sorted(names[0])}, id {sorted(names[1])}")
    return failures


def _check_lookup(strings: dict, platform: str, where: str, key: str, filled: set[str]) -> list[str]:
    entry = strings.get(key)
    if entry is None:
        return [f"{where}: key {key!r} is not in the strings file"]
    failures = []
    if platform not in entry.get("platforms", []):
        failures.append(f"{where}: key {key!r} is not marked for {platform}")
    wanted = set(PLACEHOLDER.findall(entry["en"]))
    if filled != wanted:
        failures.append(f"{where}: key {key!r} fills {sorted(filled)}, the string has {sorted(wanted)}")
    return failures


def _check_android(strings: dict) -> list[str]:
    english = {text for entry in strings.values() if "android" in entry.get("platforms", [])
               for text in (entry["en"], entry.get("source"))}
    failures = []
    for path in sorted(ANDROID.rglob("*.kt")):
        source = path.read_text(encoding="utf-8")
        name = path.relative_to(ROOT).as_posix()
        for match in ANDROID_SINKS.finditer(source):
            # Join "a " + "b" across lines before reading the literals.
            arguments = re.sub(r'(?<!\\)"\s*\+\s*"', "", _arguments(source, match.end()))
            for literal in LITERAL.findall(arguments):
                text = _unescape(literal)
                if _shown(text) and text not in english:
                    line = source.count("\n", 0, match.start()) + 1
                    failures.append(f"{name}:{line}: {text!r} is not in the strings file")
        for match in ANDROID_LOOKUPS.finditer(source):
            call = _arguments(source, source.index("(", match.start()) + 1)
            filled = set(re.findall(r'"(\w+)"\s+to\b', call))
            line = source.count("\n", 0, match.start()) + 1
            failures += _check_lookup(strings, "android", f"{name}:{line}", match.group(1), filled)
    return sorted(set(failures))


def _check_windows(strings: dict) -> list[str]:
    failures = []
    for path in WINDOWS:
        source = path.read_text(encoding="utf-8")
        name = path.relative_to(ROOT).as_posix()
        for match in WINDOWS_LOOKUPS.finditer(source):
            call = _arguments(source, source.index("(", match.start()) + 1)
            filled = set(re.findall(r"\b(\w+)\s*=", call))
            line = source.count("\n", 0, match.start()) + 1
            failures += _check_lookup(strings, "windows", f"{name}:{line}", match.group(1), filled)
        for match in WINDOWS_ERRORS.finditer(source):
            failures += _check_error(strings, f"{name}:{source.count(chr(10), 0, match.start()) + 1}",
                                     _arguments(source, match.end()))
    return failures


def _check_error(strings: dict, where: str, call: str) -> list[str]:
    """A PatchError raised as one or more keys, then the values of their placeholders."""
    positional = re.split(r"\b\w+\s*=", call, maxsplit=1)[0]
    keys = re.findall(r"[\"'](\w+)[\"']", positional)
    if not keys or re.sub(r"[\"']\w+[\"']|[\s,]", "", positional):
        return [f"{where}: PatchError is raised with text, not keys from the strings file"]
    failures, wanted = [], set()
    for key in keys:
        entry = strings.get(key)
        if entry is None:
            failures.append(f"{where}: key {key!r} is not in the strings file")
            continue
        if "windows" not in entry.get("platforms", []):
            failures.append(f"{where}: key {key!r} is not marked for windows")
        wanted |= set(PLACEHOLDER.findall(entry["en"]))
    filled = set(re.findall(r"\b(\w+)\s*=", call))
    if not failures and filled != wanted:
        failures.append(f"{where}: PatchError{tuple(keys)} fills {sorted(filled)}, the strings have {sorted(wanted)}")
    return failures


def _check_flutter(strings: dict) -> list[str]:
    if not FLUTTER.is_dir():
        return []
    failures = []
    for path in sorted(FLUTTER.rglob("*.dart")):
        rel = path.relative_to(FLUTTER)
        if set(rel.parts[:-1]) & DART_SKIP_DIRS:
            continue
        source = path.read_text(encoding="utf-8")
        name = path.relative_to(ROOT).as_posix()
        for match in DART_LOOKUPS.finditer(source):
            call = _arguments(source, source.index("(", match.start()) + 1)
            filled = set(re.findall(r"['\"](\w+)['\"]\s*:", call))
            line = source.count("\n", 0, match.start()) + 1
            key = match.group(1)
            entry = strings.get(key)
            if entry is None:
                failures.append(f"{name}:{line}: key {key!r} is not in the strings file")
                continue
            wanted = set(PLACEHOLDER.findall(entry["en"]))
            if filled != wanted:
                failures.append(f"{name}:{line}: key {key!r} fills {sorted(filled)}, the string has {sorted(wanted)}")
        for match in DART_SINKS.finditer(source):
            arguments = _arguments(source, match.end())
            for quote_match in re.finditer(r"'((?:\\.|[^'\\])*)'|\"((?:\\.|[^\"\\])*)\"", arguments):
                raw = quote_match.group(1) if quote_match.group(1) is not None else quote_match.group(2)
                if "$" in raw:
                    continue
                text = _unescape(raw)
                if _shown(text):
                    line = source.count("\n", 0, match.start()) + 1
                    failures.append(f"{name}:{line}: literal {text!r} is hardcoded instead of using AceStrings")
    return sorted(set(failures))


def _check_refusals() -> list[str]:
    """Each ``const val`` in ``StopCard`` starts the bridge constant of the same name."""
    literal = r'"((?:[^"\\]|\\.)*)"'
    kotlin = dict(re.findall(r"const val (\w+) = " + literal, STOP_CARD.read_text(encoding="utf-8")))
    bridge = BRIDGE.read_text(encoding="utf-8")
    failures = []
    for name, text in kotlin.items():
        # A bridge constant is one literal, or adjacent literals in parentheses.
        match = re.search(rf"^{name} = (\(.*?\)$|{literal}$)", bridge, re.M | re.S)
        if match is None:
            failures.append(f"StopCard.{name}: android_bridge.py has no {name}")
            continue
        value = "".join(re.findall(literal, match.group(1)))
        if not value.startswith(_unescape(text)):
            failures.append(f"StopCard.{name}: {text!r} does not start android_bridge.{name} {value!r}")
    if not kotlin:
        failures.append("StopCard.kt: no refusal constants found")
    return failures


def _load(text: str) -> tuple[dict, list[str]]:
    """The parsed file, and one failure per key repeated within one object."""
    repeated: list[str] = []

    def pairs(items: list[tuple[str, object]]) -> dict:
        seen: set[str] = set()
        for key, _ in items:
            if key in seen:
                repeated.append(key)
            seen.add(key)
        return dict(items)

    data = json.loads(text, object_pairs_hook=pairs)
    failures = []
    for key in dict.fromkeys(repeated):
        lines = [str(n) for n, line in enumerate(text.splitlines(), 1) if line.lstrip().startswith(f'"{key}":')]
        failures.append(f"strings.json: key {key!r} appears more than once in one object (lines {', '.join(lines)})")
    return data, failures


def main() -> int:
    data, repeated = _load(STRINGS.read_text(encoding="utf-8"))
    if repeated:
        for failure in repeated:
            print(failure)
        return 1
    if list(data.get("languages", [])) != list(LANGUAGES):
        print(f"strings.json: languages are {data.get('languages')}, expected {list(LANGUAGES)}")
        return 1
    strings = data["strings"]
    failures = (
        _check_file(strings)
        + _check_android(strings)
        + _check_windows(strings)
        + _check_flutter(strings)
        + _check_refusals()
    )
    for failure in failures:
        print(failure)
    if not failures:
        print(f"OK: {len(strings)} strings, each in {' and '.join(LANGUAGES)}; both patchers resolve to them; the stop card's refusal starts match the bridge.")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
