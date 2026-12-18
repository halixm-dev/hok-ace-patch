"""Generate Flutter theme tokens, localized strings, font assets, and UI branding assets.

Sources: ``resources/ui``, ``resources/fonts``, and ``android/app/src/main/res/drawable-nodpi``
(two UI branding PNGs tracked under ``flutter/assets/branding/``).

Run from the project root:
    .venv\\Scripts\\python.exe rust\\generators\\flutter_ui.py
    .venv\\Scripts\\python.exe rust\\generators\\flutter_ui.py --check
"""
from __future__ import annotations

import argparse
import json
import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
THEME_PATH = ROOT / "resources" / "ui" / "theme.json"
STRINGS_PATH = ROOT / "resources" / "ui" / "strings.json"
FONTS_SRC = ROOT / "resources" / "fonts"
BRANDING_SRC = ROOT / "android" / "app" / "src" / "main" / "res" / "drawable-nodpi"

GENERATED_DIR = ROOT / "flutter" / "lib" / "src" / "generated"
TOKENS_OUT = GENERATED_DIR / "tokens.g.dart"
STRINGS_OUT = GENERATED_DIR / "strings.g.dart"
FONTS_OUT = ROOT / "flutter" / "assets" / "fonts"
BRANDING_OUT = ROOT / "flutter" / "assets" / "branding"

SKIP_FONTS = {"sub.ttf"}
BRANDING_FILES = (
    "hok_ace_logo_white.png",
    "honor_of_kings_ace_wordmark.png",
)
PLACEHOLDER_RE = re.compile(r"\{(\w+)\}")
DART_RESERVED = {
    "abstract", "as", "assert", "async", "await", "base", "break", "case", "catch", "class",
    "const", "continue", "covariant", "default", "deferred", "do", "dynamic", "else", "enum",
    "export", "extends", "extension", "external", "factory", "false", "final", "finally", "for",
    "function", "get", "hide", "if", "implements", "import", "in", "interface", "is", "late",
    "library", "mixin", "new", "null", "on", "operator", "part", "required", "rethrow", "return",
    "sealed", "set", "show", "static", "super", "switch", "sync", "this", "throw", "true", "try",
    "typedef", "var", "void", "when", "while", "with", "yield",
}


def _camel(name: str, *, allow_digit_prefix: bool = False) -> str:
    parts = [part for part in re.split(r"[-_]+", name) if part]
    if not parts:
        raise ValueError(f"Empty identifier: {name!r}")
    ident = parts[0].lower() + "".join(p[:1].upper() + p[1:] for p in parts[1:])
    if ident[0].isdigit():
        if not allow_digit_prefix:
            raise ValueError(f"Digit-leading identifier not allowed here: {name!r}")
        ident = "s" + ident
    if ident in DART_RESERVED:
        ident = f"{ident}Action"
    return ident


def _dart_str(value: str) -> str:
    escaped = (
        value.replace("\\", "\\\\")
        .replace("'", "\\'")
        .replace("$", "\\$")
        .replace("\r", "\\r")
        .replace("\n", "\\n")
        .replace("\t", "\\t")
    )
    return f"'{escaped}'"


def _px(value: str) -> float:
    text = str(value).strip()
    if text.endswith("px"):
        return float(text[:-2])
    return float(text)


def _hex_color(value: str) -> str:
    raw = value.strip().lstrip("#")
    if len(raw) == 6:
        return f"0xFF{raw.upper()}"
    if len(raw) == 8:
        return f"0x{raw.upper()}"
    raise ValueError(f"Unsupported color token: {value!r}")


def _font_weight(value: str | int) -> str:
    weight = int(value)
    if weight not in {100, 200, 300, 400, 500, 600, 700, 800, 900}:
        raise ValueError(f"Unsupported fontWeight: {value!r}")
    return f"FontWeight.w{weight}"


def _render_tokens(theme: dict) -> str:
    colors: dict[str, str] = theme["colors"]
    typography: dict[str, dict] = theme["typography"]
    rounded: dict[str, str] = theme["rounded"]
    spacing: dict[str, str] = theme["spacing"]

    lines = [
        "// GENERATED CODE - DO NOT MODIFY BY HAND.",
        "// Source: resources/ui/theme.json (ADR-018)",
        "// Regenerate: .venv\\Scripts\\python.exe rust\\generators\\flutter_ui.py",
        "",
        "import 'package:flutter/material.dart';",
        "",
        "abstract final class AceColors {",
    ]
    for key, value in colors.items():
        lines.append(f"  static const Color {_camel(key)} = Color({_hex_color(value)});")
    lines.extend(["}", "", "abstract final class AceRadius {"])
    for key, value in rounded.items():
        lines.append(f"  static const double {_camel(key)} = {_px(value):.1f};")
    lines.extend(["}", "", "abstract final class AceSpace {"])
    for key, value in spacing.items():
        lines.append(f"  static const double {_camel(key)} = {_px(value):.1f};")
    lines.extend(["}", "", "abstract final class AceType {"])
    for key, spec in typography.items():
        font_size = _px(spec["fontSize"])
        family = _dart_str(spec["fontFamily"])
        weight = _font_weight(spec["fontWeight"])
        extra = ""
        if "letterSpacing" in spec:
            ls_raw = str(spec["letterSpacing"]).strip()
            if ls_raw.endswith("em"):
                ls_px = float(ls_raw[:-2]) * font_size
            else:
                ls_px = float(ls_raw)
            extra = f"\n    letterSpacing: {ls_px:.4g},"
        lines.extend([
            f"  static const TextStyle {_camel(key)} = TextStyle(",
            f"    fontFamily: {family},",
            f"    fontWeight: {weight},",
            f"    fontSize: {font_size:.1f},{extra}",
            "  );",
        ])
    lines.extend([
        "}",
        "",
        "ThemeData aceTheme() {",
        "  const scheme = ColorScheme.light(",
        "    primary: AceColors.panelBottom,",
        "    onPrimary: AceColors.onPanel,",
        "    secondary: AceColors.accentGold,",
        "    onSecondary: AceColors.ink,",
        "    surface: AceColors.surface,",
        "    onSurface: AceColors.ink,",
        "    surfaceContainerHighest: AceColors.card,",
        "    onSurfaceVariant: AceColors.textMuted,",
        "    outline: AceColors.outline,",
        "    outlineVariant: AceColors.cardEdge,",
        "    error: AceColors.error,",
        "    onError: AceColors.onPanel,",
        "  );",
        "  return ThemeData(",
        "    useMaterial3: true,",
        "    colorScheme: scheme,",
        "    scaffoldBackgroundColor: AceColors.pageTop,",
        "    textTheme: const TextTheme(",
        "      displaySmall: AceType.title,",
        "      headlineSmall: AceType.heading,",
        "      bodyMedium: AceType.body,",
        "      labelMedium: AceType.label,",
        "      labelLarge: AceType.button,",
        "    ).apply(bodyColor: AceColors.ink, displayColor: AceColors.ink),",
        "    cardTheme: CardThemeData(",
        "      color: AceColors.card,",
        "      elevation: 0,",
        "      shape: RoundedRectangleBorder(",
        "        borderRadius: BorderRadius.circular(AceRadius.card),",
        "        side: const BorderSide(color: AceColors.cardEdge),",
        "      ),",
        "    ),",
        "    filledButtonTheme: FilledButtonThemeData(",
        "      style: FilledButton.styleFrom(",
        "        backgroundColor: AceColors.panelBottom,",
        "        foregroundColor: AceColors.onPanel,",
        "        disabledBackgroundColor: AceColors.disabledFill,",
        "        disabledForegroundColor: AceColors.disabledText,",
        "        textStyle: AceType.button,",
        "        minimumSize: const Size(0, 48),",
        "        shape: RoundedRectangleBorder(",
        "          borderRadius: BorderRadius.circular(AceRadius.button),",
        "        ),",
        "      ),",
        "    ),",
        "    outlinedButtonTheme: OutlinedButtonThemeData(",
        "      style: OutlinedButton.styleFrom(",
        "        backgroundColor: AceColors.surface,",
        "        foregroundColor: AceColors.ink,",
        "        side: const BorderSide(color: AceColors.outline),",
        "        textStyle: AceType.button,",
        "        minimumSize: const Size(0, 48),",
        "        shape: RoundedRectangleBorder(",
        "          borderRadius: BorderRadius.circular(AceRadius.button),",
        "        ),",
        "      ),",
        "    ),",
        "  );",
        "}",
        "",
    ])
    return "\n".join(lines)


def _render_strings(data: dict) -> str:
    strings: dict[str, dict] = data["strings"]
    lines = [
        "// GENERATED CODE - DO NOT MODIFY BY HAND.",
        "// Source: resources/ui/strings.json (ADR-018)",
        "// Regenerate: .venv\\Scripts\\python.exe rust\\generators\\flutter_ui.py",
        "",
        "enum AceLocale {",
        "  en('en'),",
        "  id('id');",
        "",
        "  const AceLocale(this.code);",
        "  final String code;",
        "",
        "  static AceLocale fromCode(String code) =>",
        "      code == 'id' ? AceLocale.id : AceLocale.en;",
        "}",
        "",
        "class AceStrings {",
        "  const AceStrings(this.locale);",
        "",
        "  final AceLocale locale;",
        "",
        "  String lookup(String key, [Map<String, String> values = const {}]) {",
        "    final entry = _table[key];",
        "    if (entry == null) {",
        "      return key;",
        "    }",
        "    var text = entry[locale] ?? entry[AceLocale.en] ?? key;",
        "    for (final pair in values.entries) {",
        "      text = text.replaceAll('{${pair.key}}', pair.value);",
        "    }",
        "    return text;",
        "  }",
        "",
        "  String formatError(",
        "    List<String> keys,",
        "    Map<String, String> values,",
        "    String fallbackDetail,",
        "  ) {",
        "    if (keys.isEmpty) {",
        "      return fallbackDetail;",
        "    }",
        "    return keys.map((key) => lookup(key, values)).join('\\n\\n');",
        "  }",
        "",
    ]

    seen_idents: dict[str, str] = {}
    for key in strings:
        ident = _camel(key, allow_digit_prefix=True)
        if ident in seen_idents:
            raise ValueError(f"Identifier collision: {key!r} and {seen_idents[ident]!r} -> {ident!r}")
        seen_idents[ident] = key
        placeholders = sorted(set(PLACEHOLDER_RE.findall(strings[key]["en"])))
        if not placeholders:
            lines.append(f"  String get {ident} => lookup({_dart_str(key)});")
        else:
            params = ", ".join(f"required String {_camel(p)}" for p in placeholders)
            mapping = ", ".join(f"{_dart_str(p)}: {_camel(p)}" for p in placeholders)
            lines.append(
                f"  String {ident}({{{params}}}) => lookup({_dart_str(key)}, {{{mapping}}});"
            )

    lines.extend(["", "  static const Map<String, Map<AceLocale, String>> _table = {"])
    for key, entry in strings.items():
        en = _dart_str(entry["en"])
        id_text = _dart_str(entry["id"])
        lines.append(f"    {_dart_str(key)}: {{AceLocale.en: {en}, AceLocale.id: {id_text}}},")
    lines.extend(["  };", "}", ""])
    return "\n".join(lines)


def _font_files() -> list[Path]:
    return sorted(
        path for path in FONTS_SRC.iterdir()
        if path.is_file() and path.name not in SKIP_FONTS and path.suffix.lower() in {".ttf", ".txt"}
    )


def _branding_files() -> list[Path]:
    files: list[Path] = []
    for name in BRANDING_FILES:
        src = BRANDING_SRC / name
        if not src.is_file():
            raise FileNotFoundError(f"Missing branding asset: {src.relative_to(ROOT).as_posix()}")
        files.append(src)
    return files


def _write_or_check(check_only: bool) -> int:
    theme = json.loads(THEME_PATH.read_text(encoding="utf-8"))
    strings = json.loads(STRINGS_PATH.read_text(encoding="utf-8"))

    targets: list[tuple[Path, bytes]] = [
        (TOKENS_OUT, _render_tokens(theme).encode("utf-8")),
        (STRINGS_OUT, _render_strings(strings).encode("utf-8")),
    ]
    font_files = _font_files()
    branding_files = _branding_files()
    for src in font_files:
        targets.append((FONTS_OUT / src.name, src.read_bytes()))
    for src in branding_files:
        targets.append((BRANDING_OUT / src.name, src.read_bytes()))

    if check_only:
        stale: list[str] = []
        for path, expected in targets:
            if not path.is_file() or path.read_bytes() != expected:
                stale.append(path.relative_to(ROOT).as_posix())
        if stale:
            print("Stale or missing generated Flutter UI files:", file=sys.stderr)
            for item in stale:
                print(f"  {item}", file=sys.stderr)
            return 1
        print(
            f"OK: {len(targets)} generated Flutter UI files match "
            "resources/ui, resources/fonts, and android/app/src/main/res/drawable-nodpi."
        )
        return 0

    for path, content in targets:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)

    # Remove any unexpected stale font or branding files from output dirs.
    expected_fonts = {src.name for src in font_files}
    if FONTS_OUT.is_dir():
        for existing in FONTS_OUT.iterdir():
            if existing.is_file() and existing.name not in expected_fonts:
                existing.unlink()
    expected_branding = {src.name for src in branding_files}
    if BRANDING_OUT.is_dir():
        for existing in BRANDING_OUT.iterdir():
            if existing.is_file() and existing.name not in expected_branding:
                existing.unlink()

    print(
        f"Generated {TOKENS_OUT.relative_to(ROOT)}, {STRINGS_OUT.relative_to(ROOT)}, "
        f"{len(expected_fonts)} font/license assets, and {len(expected_branding)} branding assets."
    )
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="Verify generated files are current without writing.")
    args = parser.parse_args()
    return _write_or_check(args.check)


if __name__ == "__main__":
    sys.exit(main())
