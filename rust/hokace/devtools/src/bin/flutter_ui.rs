//! Generate the Flutter theme tokens, localized strings, font assets and UI branding assets.
//!
//! Sources: `resources/ui`, `resources/fonts` and `resources/ui/branding`. `--check` fails when a
//! generated file is missing or stale, without writing. The fixed Dart code lives in `src/dart/`.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{Map, Value};

type Outcome<T> = Result<T, String>;

const REGENERATE: &str = "// Regenerate: cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-devtools --bin flutter_ui";
const GENERATED: &str = "flutter/lib/src/generated";
const FONTS: &str = "flutter/assets/fonts";
const BRANDING: &str = "flutter/assets/branding";

const SKIP_FONTS: &[&str] = &["sub.ttf"];
const BRANDING_FILES: &[&str] = &["hok_ace_logo_white.png", "honor_of_kings_ace_wordmark.png"];
const DART_RESERVED: &[&str] = &[
    "abstract",
    "as",
    "assert",
    "async",
    "await",
    "base",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "covariant",
    "default",
    "deferred",
    "do",
    "dynamic",
    "else",
    "enum",
    "export",
    "extends",
    "extension",
    "external",
    "factory",
    "false",
    "final",
    "finally",
    "for",
    "function",
    "get",
    "hide",
    "if",
    "implements",
    "import",
    "in",
    "interface",
    "is",
    "late",
    "library",
    "mixin",
    "new",
    "null",
    "on",
    "operator",
    "part",
    "required",
    "rethrow",
    "return",
    "sealed",
    "set",
    "show",
    "static",
    "super",
    "switch",
    "sync",
    "this",
    "throw",
    "true",
    "try",
    "typedef",
    "var",
    "void",
    "when",
    "while",
    "with",
    "yield",
];

/// A Dart identifier for a `snake-or_kebab` name. Only string keys may start with a digit.
fn camel(name: &str, allow_digit_prefix: bool) -> Outcome<String> {
    let mut parts = name.split(['-', '_']).filter(|part| !part.is_empty());
    let mut ident = parts
        .next()
        .ok_or_else(|| format!("Empty identifier: {name:?}"))?
        .to_lowercase();
    for part in parts {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            ident.extend(first.to_uppercase());
            ident.push_str(chars.as_str());
        }
    }
    if ident.starts_with(|c: char| c.is_ascii_digit()) {
        if !allow_digit_prefix {
            return Err(format!(
                "Digit-leading identifier not allowed here: {name:?}"
            ));
        }
        ident.insert(0, 's');
    }
    if DART_RESERVED.contains(&ident.as_str()) {
        ident.push_str("Action");
    }
    Ok(ident)
}

fn dart_str(value: &str) -> String {
    let escaped = value
        .replace('\\', "\\\\")
        .replace('\'', "\\'")
        .replace('$', "\\$")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
        .replace('\t', "\\t");
    format!("'{escaped}'")
}

/// A token's text, whether the JSON holds a string or a number.
fn scalar(value: &Value) -> Outcome<String> {
    match value {
        Value::String(text) => Ok(text.trim().to_owned()),
        Value::Number(number) => Ok(number.to_string()),
        other => Err(format!("Unsupported token: {other}")),
    }
}

fn number(text: &str) -> Outcome<f64> {
    text.trim()
        .parse()
        .map_err(|_| format!("Unsupported number: {text:?}"))
}

fn px(value: &Value) -> Outcome<f64> {
    let text = scalar(value)?;
    number(text.strip_suffix("px").unwrap_or(&text))
}

/// Up to four significant digits without trailing zeros (C's `%.4g` for the sizes used here).
fn four_digits(value: f64) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    let scientific = format!("{value:.3e}");
    let exponent: i32 = scientific
        .split_once('e')
        .and_then(|(_, exponent)| exponent.parse().ok())
        .unwrap_or(0);
    let decimals = usize::try_from(3 - exponent).unwrap_or(0);
    let text = format!("{value:.decimals$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text
    }
}

fn hex_color(value: &Value) -> Outcome<String> {
    let text = scalar(value)?;
    let raw = text.trim_start_matches('#').to_uppercase();
    match raw.len() {
        6 => Ok(format!("0xFF{raw}")),
        8 => Ok(format!("0x{raw}")),
        _ => Err(format!("Unsupported color token: {text:?}")),
    }
}

fn font_weight(value: &Value) -> Outcome<String> {
    let text = scalar(value)?;
    match text.parse::<u32>() {
        Ok(weight) if weight % 100 == 0 && (100..=900).contains(&weight) => {
            Ok(format!("FontWeight.w{weight}"))
        }
        _ => Err(format!("Unsupported fontWeight: {text:?}")),
    }
}

fn object<'a>(value: &'a Value, key: &str) -> Outcome<&'a Map<String, Value>> {
    value[key]
        .as_object()
        .ok_or_else(|| format!("missing object {key:?}"))
}

fn text<'a>(value: &'a Value, key: &str) -> Outcome<&'a str> {
    value[key]
        .as_str()
        .ok_or_else(|| format!("missing text {key:?}"))
}

/// The fixed Dart code, with LF endings however git checked it out.
fn dart(source: &str) -> String {
    source.replace("\r\n", "\n")
}

fn header(source: &str) -> String {
    format!(
        "// GENERATED CODE - DO NOT MODIFY BY HAND.\n// Source: {source} (ADR-018)\n{REGENERATE}\n\n"
    )
}

fn render_tokens(theme: &Value) -> Outcome<String> {
    let mut out = header("resources/ui/theme.json");
    out.push_str("import 'package:flutter/material.dart';\n\nabstract final class AceColors {\n");
    for (key, value) in object(theme, "colors")? {
        let (name, color) = (camel(key, false)?, hex_color(value)?);
        out.push_str(&format!("  static const Color {name} = Color({color});\n"));
    }
    for (class, key) in [("AceRadius", "rounded"), ("AceSpace", "spacing")] {
        out.push_str(&format!("}}\n\nabstract final class {class} {{\n"));
        for (key, value) in object(theme, key)? {
            let (name, size) = (camel(key, false)?, px(value)?);
            out.push_str(&format!("  static const double {name} = {size:.1};\n"));
        }
    }
    out.push_str("}\n\nabstract final class AceType {\n");
    for (key, spec) in object(theme, "typography")? {
        let font_size = px(&spec["fontSize"])?;
        let name = camel(key, false)?;
        let family = dart_str(text(spec, "fontFamily")?);
        let weight = font_weight(&spec["fontWeight"])?;
        out.push_str(&format!(
            "  static const TextStyle {name} = TextStyle(\n    fontFamily: {family},\n    \
             fontWeight: {weight},\n    fontSize: {font_size:.1},\n"
        ));
        if let Some(spacing) = spec.get("letterSpacing") {
            let spacing = scalar(spacing)?;
            let size = match spacing.strip_suffix("em") {
                Some(em) => number(em)? * font_size,
                None => number(&spacing)?,
            };
            out.push_str(&format!("    letterSpacing: {},\n", four_digits(size)));
        }
        out.push_str("  );\n");
    }
    out.push_str("}\n\n");
    out.push_str(&dart(include_str!("../dart/ace_theme.dart")));
    Ok(out)
}

/// The distinct `{word}` names in a string, sorted.
fn placeholders(text: &str) -> BTreeSet<&str> {
    text.match_indices('{')
        .filter_map(|(at, _)| {
            let rest = &text[at + 1..];
            let name = &rest[..rest.find('}')?];
            let word = |c: char| c.is_alphanumeric() || c == '_';
            (!name.is_empty() && name.chars().all(word)).then_some(name)
        })
        .collect()
}

fn render_strings(data: &Value) -> Outcome<String> {
    let strings = object(data, "strings")?;
    let mut out = header("resources/ui/strings.json");
    out.push_str(&dart(include_str!("../dart/ace_strings.dart")));

    let mut seen: HashMap<String, &str> = HashMap::new();
    for (key, entry) in strings {
        let ident = camel(key, true)?;
        if let Some(other) = seen.insert(ident.clone(), key) {
            return Err(format!(
                "Identifier collision: {key:?} and {other:?} -> {ident:?}"
            ));
        }
        let quoted = dart_str(key);
        let names = placeholders(text(entry, "en")?);
        if names.is_empty() {
            out.push_str(&format!("  String get {ident} => lookup({quoted});\n"));
            continue;
        }
        let (mut params, mut mapping) = (Vec::new(), Vec::new());
        for name in names {
            let param = camel(name, false)?;
            params.push(format!("required String {param}"));
            mapping.push(format!("{}: {param}", dart_str(name)));
        }
        out.push_str(&format!(
            "  String {ident}({{{}}}) => lookup({quoted}, {{{}}});\n",
            params.join(", "),
            mapping.join(", ")
        ));
    }

    out.push_str("\n  static const Map<String, Map<AceLocale, String>> _table = {\n");
    for (key, entry) in strings {
        out.push_str(&format!(
            "    {}: {{AceLocale.en: {}, AceLocale.id: {}}},\n",
            dart_str(key),
            dart_str(text(entry, "en")?),
            dart_str(text(entry, "id")?)
        ));
    }
    out.push_str("  };\n}\n");
    Ok(out)
}

fn read(path: &Path) -> Outcome<Vec<u8>> {
    fs::read(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn read_json(path: &Path) -> Outcome<Value> {
    serde_json::from_slice(&read(path)?).map_err(|error| format!("{}: {error}", path.display()))
}

fn files_in(dir: &Path) -> Outcome<Vec<(String, PathBuf)>> {
    let failed = |error: std::io::Error| format!("{}: {error}", dir.display());
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).map_err(failed)? {
        let path = entry.map_err(failed)?.path();
        if path.is_file()
            && let Some(name) = path.file_name().and_then(|name| name.to_str())
        {
            files.push((name.to_owned(), path.clone()));
        }
    }
    files.sort();
    Ok(files)
}

/// Every generated file, as its path from the repository root and its content.
fn targets(root: &Path) -> Outcome<Vec<(String, Vec<u8>)>> {
    let ui = root.join("resources/ui");
    let mut targets = vec![
        (
            format!("{GENERATED}/tokens.g.dart"),
            render_tokens(&read_json(&ui.join("theme.json"))?)?.into_bytes(),
        ),
        (
            format!("{GENERATED}/strings.g.dart"),
            render_strings(&read_json(&ui.join("strings.json"))?)?.into_bytes(),
        ),
    ];
    for (name, path) in files_in(&root.join("resources/fonts"))? {
        let lower = name.to_lowercase();
        if !SKIP_FONTS.contains(&name.as_str())
            && (lower.ends_with(".ttf") || lower.ends_with(".txt"))
        {
            targets.push((format!("{FONTS}/{name}"), read(&path)?));
        }
    }
    for name in BRANDING_FILES {
        let content = read(&ui.join("branding").join(name))?;
        targets.push((format!("{BRANDING}/{name}"), content));
    }
    Ok(targets)
}

fn check(root: &Path, targets: &[(String, Vec<u8>)]) -> Outcome<()> {
    let stale: Vec<_> = targets
        .iter()
        .filter(|(path, content)| fs::read(root.join(path)).ok().as_ref() != Some(content))
        .map(|(path, _)| format!("\n  {path}"))
        .collect();
    if !stale.is_empty() {
        return Err(format!(
            "Stale or missing generated Flutter UI files:{}",
            stale.concat()
        ));
    }
    println!(
        "OK: {} generated Flutter UI files match resources/ui, resources/fonts, and resources/ui/branding.",
        targets.len()
    );
    Ok(())
}

fn write(root: &Path, targets: &[(String, Vec<u8>)]) -> Outcome<()> {
    for (path, content) in targets {
        let path = root.join(path);
        let failed = |error: std::io::Error| format!("{}: {error}", path.display());
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(failed)?;
        }
        fs::write(&path, content).map_err(failed)?;
    }
    // The font and branding folders hold generated copies only: drop the ones with no source.
    for dir in [FONTS, BRANDING] {
        for (name, path) in files_in(&root.join(dir))? {
            let expected = format!("{dir}/{name}");
            if !targets.iter().any(|(target, _)| *target == expected) {
                fs::remove_file(&path).map_err(|error| format!("{expected}: {error}"))?;
            }
        }
    }
    println!("Generated {} Flutter UI files.", targets.len());
    Ok(())
}

fn run() -> Outcome<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let check_only = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => false,
        ["--check"] => true,
        _ => return Err("Usage: flutter_ui [--check]".to_owned()),
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let targets = targets(&root)?;
    if check_only {
        check(&root, &targets)
    } else {
        write(&root, &targets)
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn identifiers_are_camel_case_and_never_reserved() {
        assert_eq!(camel("panel-bottom", false).unwrap(), "panelBottom");
        assert_eq!(
            camel("forget_wireless_pairing", true).unwrap(),
            "forgetWirelessPairing"
        );
        assert_eq!(camel("continue", true).unwrap(), "continueAction");
        assert_eq!(camel("2_steps", true).unwrap(), "s2Steps");
        assert!(camel("2-steps", false).is_err());
        assert!(camel("--", true).is_err());
    }

    #[test]
    fn dart_strings_escape_quotes_interpolation_and_newlines() {
        assert_eq!(dart_str("It's $5\\\n"), "'It\\'s \\$5\\\\\\n'");
    }

    #[test]
    fn token_values_format_as_before() {
        assert_eq!(four_digits(0.48), "0.48");
        assert_eq!(four_digits(0.01 * 13.0), "0.13");
        assert_eq!(four_digits(-0.123_456), "-0.1235");
        assert_eq!(four_digits(12.0), "12");
        assert_eq!(hex_color(&json!("#a1b2c3")).unwrap(), "0xFFA1B2C3");
        assert!(hex_color(&json!("#abc")).is_err());
        assert_eq!(font_weight(&json!("700")).unwrap(), "FontWeight.w700");
        assert!(font_weight(&json!(750)).is_err());
    }

    #[test]
    fn placeholders_are_distinct_and_sorted() {
        let names: Vec<_> = placeholders("{b} of {a}, {b} {not one} {}")
            .into_iter()
            .collect();
        assert_eq!(names, ["a", "b"]);
    }

    #[test]
    fn colliding_string_keys_are_refused() {
        let entry = json!({"en": "x", "id": "x"});
        let data = json!({"strings": {"a_b": entry, "a-b": entry}});
        assert!(render_strings(&data).unwrap_err().contains("collision"));
    }
}
