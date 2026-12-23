//! Check the shared vocabulary and its Kotlin, Python, and Flutter/Dart call sites.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use fancy_regex::Regex as Lookaround;
use hokace_core::{catalog::py_repr, pystr::is_space};
use regex::Regex;
use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

use super::{CheckResult, lines, read};

const ANDROID: &str = "android/app/src/main/java";
const FLUTTER: &str = "flutter/lib";
const DART_SKIP_DIRS: &[&str] = &["generated", "rust"];
const STOP_CARD: &str = "dev/halixm/hokacepatcher/StopCard.kt";
const BRIDGE: &str = "android/app/src/main/python/android_bridge.py";
const WINDOWS: &[&str] = &[
    "app/hok_patcher.py",
    "app/hok_gui.py",
    "app/patcher_cli.py",
    "app/patcher_controllers.py",
    "app/patcher_core.py",
    "app/adb_device.py",
    "app/adb_driver.py",
    "app/pristine_layer.py",
    "app/apk_preparation.py",
    "app/game_data_pull.py",
    "app/translation_payload.py",
    "app/recover_s2_update.py",
    "app/pc_edition.py",
];
const LANGUAGES: [&str; 2] = ["en", "id"];
const PLATFORMS: [&str; 2] = ["android", "windows"];
const LITERAL: &str = r#""((?:[^"\\]|\\.)*)""#;

macro_rules! pattern {
    ($engine:ty, $text:expr) => {{
        static PATTERN: LazyLock<$engine> = LazyLock::new(|| {
            let text: &str = $text;
            // Python's \w is alphanumerics plus underscore.
            <$engine>::new(
                &text
                    .replace(r"\w", r"[\p{L}\p{N}_]")
                    .replace(r"\s", r"[\s\x1c-\x1f]"),
            )
            .expect("static source pattern")
        });
        &*PATTERN
    }};
}

fn names<'a>(pattern: &Regex, source: &'a str) -> BTreeSet<&'a str> {
    pattern
        .captures_iter(source)
        .filter_map(|capture| capture.get(1).map(|m| m.as_str()))
        .collect()
}

fn placeholders(text: &str) -> BTreeSet<&str> {
    names(pattern!(Regex, r"\{(\w+)\}"), text)
}

fn list_repr<'a>(items: impl IntoIterator<Item = &'a str>) -> String {
    format!(
        "[{}]",
        items
            .into_iter()
            .map(py_repr)
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn platforms(entry: &Value) -> impl Iterator<Item = &str> {
    entry["platforms"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

fn check_file(strings: &Map<String, Value>) -> Vec<String> {
    let mut failures = Vec::new();
    let mut seen = std::collections::HashMap::new();
    for (key, entry) in strings {
        if platforms(entry).any(|platform| platform == "android") {
            let other = *seen
                .entry(entry["en"].as_str().unwrap_or_default())
                .or_insert(key);
            if other != key
                && LANGUAGES
                    .iter()
                    .any(|&code| strings[other].get(code) != entry.get(code))
            {
                failures.push(format!(
                    "{key}: same Android lookup as {other} but different display text"
                ));
            }
            if let Some(source) = entry.get("source").and_then(Value::as_str) {
                let other_src = *seen.entry(source).or_insert(key);
                if other_src != key
                    && LANGUAGES
                        .iter()
                        .any(|&code| strings[other_src].get(code) != entry.get(code))
                {
                    failures.push(format!(
                        "{key}: same Android lookup as {other_src} but different display text"
                    ));
                }
            }
        }
        for lang in LANGUAGES {
            if entry[lang].as_str().is_none_or(str::is_empty) {
                failures.push(format!("{key}: no {lang}"));
            }
        }
        let unknown: BTreeSet<_> = platforms(entry)
            .filter(|p| !PLATFORMS.contains(p))
            .collect();
        if !unknown.is_empty() {
            failures.push(format!("{key}: platforms {}", list_repr(unknown)));
        } else if platforms(entry).next().is_none() {
            failures.push(format!("{key}: platforms missing"));
        }
        let [en, id] = LANGUAGES.map(|lang| placeholders(entry[lang].as_str().unwrap_or_default()));
        if en != id {
            failures.push(format!(
                "{key}: placeholders differ, en {}, id {}",
                list_repr(en),
                list_repr(id)
            ));
        }
    }
    failures
}

fn arguments(source: &str, start: usize) -> &str {
    let mut depth = 1;
    let mut quoted = false;
    let mut chars = source[start..].char_indices();
    let mut end = start;
    while let Some((index, ch)) = chars.next() {
        end = start + index;
        if quoted {
            if ch == '\\' {
                chars.next();
            } else if ch == '"' {
                quoted = false;
            }
        } else {
            match ch {
                '"' => quoted = true,
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    &source[start..end]
}

fn unescape(literal: &str) -> String {
    pattern!(Regex, r"\\(.)")
        .replace_all(literal, |capture: &regex::Captures<'_>| match &capture[1] {
            "n" => "\n".to_owned(),
            "t" => "\t".to_owned(),
            ch => ch.to_owned(),
        })
        .into_owned()
}

fn location(name: &str, source: &str, offset: usize) -> String {
    let line = source.as_bytes()[..offset]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
        + 1;
    format!("{name}:{line}")
}

fn relative(root: &Path, path: &Path) -> CheckResult<String> {
    Ok(path
        .strip_prefix(root)?
        .to_str()
        .ok_or("source path is not UTF-8")?
        .replace('\\', "/"))
}

fn check_lookup(
    strings: &Map<String, Value>,
    platform: &str,
    location: &str,
    key: &str,
    filled: BTreeSet<&str>,
    failures: &mut Vec<String>,
) -> CheckResult<()> {
    let Some(entry) = strings.get(key) else {
        failures.push(format!(
            "{location}: key {} is not in the strings file",
            py_repr(key)
        ));
        return Ok(());
    };
    if !platforms(entry).any(|p| p == platform) {
        failures.push(format!(
            "{location}: key {} is not marked for {platform}",
            py_repr(key)
        ));
    }
    let wanted = placeholders(english(entry, key)?);
    if filled != wanted {
        failures.push(format!(
            "{location}: key {} fills {}, the string has {}",
            py_repr(key),
            list_repr(filled),
            list_repr(wanted)
        ));
    }
    Ok(())
}

fn english<'a>(entry: &'a Value, key: &str) -> CheckResult<&'a str> {
    entry["en"]
        .as_str()
        .ok_or_else(|| format!("KeyError: {}", py_repr(key)).into())
}

fn kotlin_files(folder: &Path, paths: &mut Vec<PathBuf>) -> std::io::Result<()> {
    if !folder.is_dir() {
        return Ok(());
    }
    for child in std::fs::read_dir(folder)? {
        let child = child?;
        let path = child.path();
        if child.file_type()?.is_dir() {
            kotlin_files(&path, paths)?;
        } else if path.extension().is_some_and(|ext| ext == "kt") {
            paths.push(path);
        }
    }
    Ok(())
}

fn check_android(root: &Path, strings: &Map<String, Value>) -> CheckResult<Vec<String>> {
    let mut known = BTreeSet::new();
    for (key, entry) in strings {
        if platforms(entry).any(|p| p == "android") {
            known.insert(english(entry, key)?);
            if let Some(source) = entry.get("source").and_then(Value::as_str) {
                known.insert(source);
            }
        }
    }
    let sinks = pattern!(
        Lookaround,
        r"(?<![\p{L}\p{N}_.])(?:ui|text|button|eyebrow|message|show|technicalButton)\(|\bUiText\.(?:text|progress)\("
    );
    let join = pattern!(Lookaround, r#"(?<!\\)"\s*\+\s*""#);
    let literal = pattern!(Regex, r#""((?:[^"\\$]|\\.)*)""#);
    let lookups = pattern!(
        Regex,
        r#"\b(?:UiText\.string|string|template)\(\s*[^,()]+,\s*"(\w+)""#
    );
    let filled = pattern!(Regex, r#""(\w+)"\s+to\b"#);
    let mut failures = Vec::new();
    let mut paths = Vec::new();
    kotlin_files(&root.join(ANDROID), &mut paths)?;
    for path in paths {
        let source = read(&path)?;
        let name = relative(root, &path)?;
        for sink in sinks.find_iter(&source) {
            let sink = sink?;
            let call = join.replace_all(arguments(&source, sink.end()), "");
            for capture in literal.captures_iter(&call) {
                let text = unescape(&capture[1]);
                let shown = text
                    .bytes()
                    .any(|c| c == b' ' || c.is_ascii_uppercase() || c.is_ascii_digit());
                if shown && !known.contains(text.as_str()) {
                    let location = location(&name, &source, sink.start());
                    failures.push(format!(
                        "{location}: {} is not in the strings file",
                        py_repr(&text)
                    ));
                }
            }
        }
        for capture in lookups.captures_iter(&source) {
            let Some(matched) = capture.get(0) else {
                continue;
            };
            let start = matched.start()
                + matched
                    .as_str()
                    .find('(')
                    .ok_or("lookup had no opening parenthesis")?
                + 1;
            let location = location(&name, &source, matched.start());
            check_lookup(
                strings,
                "android",
                &location,
                &capture[1],
                names(filled, arguments(&source, start)),
                &mut failures,
            )?;
        }
    }
    failures.sort_unstable();
    failures.dedup();
    Ok(failures)
}

fn check_error(
    strings: &Map<String, Value>,
    location: &str,
    call: &str,
    assignments: &Regex,
    failures: &mut Vec<String>,
) -> CheckResult<()> {
    let positional = assignments.find(call).map_or(call, |m| &call[..m.start()]);
    let key_pattern = pattern!(Regex, r#"["'](\w+)["']"#);
    let keys: Vec<_> = key_pattern
        .captures_iter(positional)
        .filter_map(|capture| capture.get(1).map(|m| m.as_str()))
        .collect();
    if keys.is_empty()
        || !key_pattern
            .replace_all(positional, "")
            .chars()
            .all(|c| is_space(c) || c == ',')
    {
        failures.push(format!(
            "{location}: PatchError is raised with text, not keys from the strings file"
        ));
        return Ok(());
    }
    let mut wanted = BTreeSet::new();
    let before = failures.len();
    for key in &keys {
        let Some(entry) = strings.get(*key) else {
            failures.push(format!(
                "{location}: key {} is not in the strings file",
                py_repr(key)
            ));
            continue;
        };
        if !platforms(entry).any(|p| p == "windows") {
            failures.push(format!(
                "{location}: key {} is not marked for windows",
                py_repr(key)
            ));
        }
        wanted.extend(placeholders(english(entry, key)?));
    }
    let filled = names(assignments, call);
    if failures.len() == before && filled != wanted {
        let keys = match keys.as_slice() {
            [key] => format!("{},", py_repr(key)),
            keys => keys
                .iter()
                .map(|key| py_repr(key))
                .collect::<Vec<_>>()
                .join(", "),
        };
        failures.push(format!(
            "{location}: PatchError({keys}) fills {}, the strings have {}",
            list_repr(filled),
            list_repr(wanted)
        ));
    }
    Ok(())
}

fn check_windows(root: &Path, strings: &Map<String, Value>) -> CheckResult<Vec<String>> {
    let lookups = pattern!(Regex, r#"\bui_text\(\s*["'](\w+)["']"#);
    let errors = pattern!(Lookaround, r"(?<!class )\bPatchError\(");
    let assignments = pattern!(Regex, r"\b(\w+)\s*=");
    let mut failures = Vec::new();
    for name in WINDOWS {
        let source = read(&root.join(name))?;
        for capture in lookups.captures_iter(&source) {
            let Some(matched) = capture.get(0) else {
                continue;
            };
            let location = location(name, &source, matched.start());
            let call = arguments(&source, matched.start() + "ui_text(".len());
            check_lookup(
                strings,
                "windows",
                &location,
                &capture[1],
                names(assignments, call),
                &mut failures,
            )?;
        }
        for matched in errors.find_iter(&source) {
            let matched = matched?;
            let location = location(name, &source, matched.start());
            check_error(
                strings,
                &location,
                arguments(&source, matched.end()),
                assignments,
                &mut failures,
            )?;
        }
    }
    Ok(failures)
}

fn dart_files(folder: &Path, paths: &mut Vec<PathBuf>) -> std::io::Result<()> {
    if !folder.is_dir() {
        return Ok(());
    }
    for child in std::fs::read_dir(folder)? {
        let child = child?;
        let path = child.path();
        if child.file_type()?.is_dir() {
            if child
                .file_name()
                .to_str()
                .is_some_and(|name| DART_SKIP_DIRS.contains(&name))
            {
                continue;
            }
            dart_files(&path, paths)?;
        } else if path.extension().is_some_and(|ext| ext == "dart") {
            paths.push(path);
        }
    }
    Ok(())
}

fn check_flutter(root: &Path, strings: &Map<String, Value>) -> CheckResult<Vec<String>> {
    let flutter = root.join(FLUTTER);
    if !flutter.is_dir() {
        return Ok(Vec::new());
    }
    let lookups = pattern!(Regex, r#"\.lookup\(\s*['"](\w+)['"]"#);
    let filled = pattern!(Regex, r#"['"](\w+)['"]\s*:"#);
    let sinks = pattern!(
        Lookaround,
        r"(?<![\p{L}\p{N}_.])(?:Text|Tooltip|Semantics)\("
    );
    let quotes = pattern!(Regex, r#"'((?:\\.|[^'\\])*)'|"((?:\\.|[^"\\])*)""#);
    let mut paths = Vec::new();
    dart_files(&flutter, &mut paths)?;
    paths.sort();
    let mut failures = Vec::new();
    for path in paths {
        let source = read(&path)?;
        let name = relative(root, &path)?;
        for capture in lookups.captures_iter(&source) {
            let Some(matched) = capture.get(0) else {
                continue;
            };
            let start = matched.start()
                + matched
                    .as_str()
                    .find('(')
                    .ok_or("lookup had no opening parenthesis")?
                + 1;
            let call = arguments(&source, start);
            let provided = names(filled, call);
            let where_at = location(&name, &source, matched.start());
            let key = &capture[1];
            let Some(entry) = strings.get(key) else {
                failures.push(format!(
                    "{where_at}: key {} is not in the strings file",
                    py_repr(key)
                ));
                continue;
            };
            let wanted = placeholders(english(entry, key)?);
            if provided != wanted {
                failures.push(format!(
                    "{where_at}: key {} fills {}, the string has {}",
                    py_repr(key),
                    list_repr(provided),
                    list_repr(wanted)
                ));
            }
        }
        for sink in sinks.find_iter(&source) {
            let sink = sink?;
            let call = arguments(&source, sink.end());
            for quote in quotes.captures_iter(call) {
                let raw = quote
                    .get(1)
                    .or_else(|| quote.get(2))
                    .map(|m| m.as_str())
                    .unwrap_or_default();
                if raw.contains('$') {
                    continue;
                }
                let text = unescape(raw);
                let shown = text
                    .bytes()
                    .any(|c| c == b' ' || c.is_ascii_uppercase() || c.is_ascii_digit());
                if shown {
                    let where_at = location(&name, &source, sink.start());
                    failures.push(format!(
                        "{where_at}: literal {} is hardcoded instead of using AceStrings",
                        py_repr(&text)
                    ));
                }
            }
        }
    }
    failures.sort_unstable();
    failures.dedup();
    Ok(failures)
}

fn check_refusals(root: &Path) -> CheckResult<Vec<String>> {
    let kotlin = read(&root.join(ANDROID).join(STOP_CARD))?;
    let bridge = read(&root.join(BRIDGE))?;
    let constants = pattern!(
        Regex,
        concat!(r"const val (\w+) = ", r#""((?:[^"\\]|\\.)*)""#)
    );
    let literals = pattern!(Regex, LITERAL);
    let mut starts = indexmap::IndexMap::new();
    for capture in constants.captures_iter(&kotlin) {
        starts.insert(capture[1].to_owned(), capture[2].to_owned());
    }
    let mut failures = Vec::new();
    for (name, text) in &starts {
        let constant = Regex::new(&format!(
            r"(?ms)^{} = (\(.*?\)$|{LITERAL}$)",
            regex::escape(name)
        ))?;
        let Some(capture) = constant.captures(&bridge) else {
            failures.push(format!("StopCard.{name}: android_bridge.py has no {name}"));
            continue;
        };
        let value = literals
            .captures_iter(&capture[1])
            .map(|c| c[1].to_owned())
            .collect::<String>();
        if !value.starts_with(&unescape(text)) {
            failures.push(format!(
                "StopCard.{name}: {} does not start android_bridge.{name} {}",
                py_repr(text),
                py_repr(&value)
            ));
        }
    }
    if starts.is_empty() {
        failures.push("StopCard.kt: no refusal constants found".into());
    }
    Ok(failures)
}

// Read each object in its original order with the last value winning, while reporting
// repeated keys in the order in which Python's object_pairs_hook sees them.
struct Document<'a>(&'a mut indexmap::IndexSet<String>);

impl<'de> DeserializeSeed<'de> for Document<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, parser: D) -> Result<Value, D::Error> {
        parser.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Document<'_> {
    type Value = Value;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut fields: A) -> Result<Value, A::Error> {
        let mut object = Map::new();
        let mut repeats = Vec::new();
        while let Some(key) = fields.next_key::<String>()? {
            let value = fields.next_value_seed(Document(self.0))?;
            if object.insert(key.clone(), value).is_some() {
                repeats.push(key);
            }
        }
        self.0.extend(repeats);
        Ok(Value::Object(object))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut elements: A) -> Result<Value, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = elements.next_element_seed(Document(self.0))? {
            items.push(item);
        }
        Ok(Value::Array(items))
    }

    fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Value, E> {
        Ok(Value::from(value))
    }
    fn visit_bool<E: serde::de::Error>(self, value: bool) -> Result<Value, E> {
        Ok(Value::from(value))
    }
    fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<Value, E> {
        Ok(Value::from(value))
    }
    fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<Value, E> {
        Ok(Value::from(value))
    }
    fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<Value, E> {
        Ok(Value::from(value))
    }
    fn visit_unit<E: serde::de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct TempRoot(PathBuf);

    impl TempRoot {
        fn new(label: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "hokace-ui-strings-{label}-{}",
                hokace_core::pyos::random_hex()
            ));
            std::fs::create_dir_all(&root).expect("create temp root");
            Self(root)
        }

        fn write(&self, rel: &str, content: &str) {
            let path = self.0.join(rel);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("create dirs");
            std::fs::write(path, content).expect("write file");
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn sample_strings() -> Map<String, Value> {
        json!({
            "greeting": {
                "en": "Hello {name}",
                "id": "Halo {name}",
                "platforms": ["android", "windows"]
            },
            "plain_label": {
                "en": "Continue",
                "id": "Lanjutkan",
                "platforms": ["windows"]
            }
        })
        .as_object()
        .expect("strings map")
        .clone()
    }

    #[test]
    fn check_flutter_valid_unknown_placeholders_and_hardcoded_literals() {
        let strings = sample_strings();
        let root = TempRoot::new("flutter");
        root.write(
            "flutter/lib/ui/valid.dart",
            r#"
            final a = strings.lookup('greeting', {'name': user});
            final b = strings.lookup("plain_label");
            final c = Text('$a');
            final d = Semantics(label: 'tag_only', child: Tooltip(message: b));
            "#,
        );
        root.write(
            "flutter/lib/generated/ignored.dart",
            "final bad = strings.lookup('missing_in_generated'); final t = Text('Hardcoded');",
        );
        root.write(
            "flutter/lib/rust/ignored.dart",
            "final bad = strings.lookup('missing_in_rust');",
        );
        assert!(
            check_flutter(&root.0, &strings).expect("check valid").is_empty(),
            "valid Dart file and skipped directories should pass"
        );

        root.write(
            "flutter/lib/ui/broken.dart",
            r#"
            final u = strings.lookup('no_such_key');
            final m = strings.lookup('greeting');
            final e = strings.lookup('greeting', {'name': user, 'extra': 1});
            final h = Text('Hardcoded Label');
            "#,
        );
        let failures = check_flutter(&root.0, &strings).expect("check broken");
        assert_eq!(failures.len(), 4, "unexpected failures: {failures:?}");
        assert!(failures.iter().any(|f| {
            f.contains("flutter/lib/ui/broken.dart:2:")
                && f.contains("key 'no_such_key' is not in the strings file")
        }));
        assert!(failures.iter().any(|f| {
            f.contains("flutter/lib/ui/broken.dart:3:")
                && f.contains("key 'greeting' fills [], the string has ['name']")
        }));
        assert!(failures.iter().any(|f| {
            f.contains("flutter/lib/ui/broken.dart:4:")
                && f.contains("key 'greeting' fills ['extra', 'name'], the string has ['name']")
        }));
        assert!(failures.iter().any(|f| {
            f.contains("flutter/lib/ui/broken.dart:5:")
                && f.contains("literal 'Hardcoded Label' is hardcoded instead of using AceStrings")
        }));
    }
}

pub fn run(root: &Path) -> CheckResult<u8> {
    let text = read(&root.join("resources/ui/strings.json"))?;
    let mut parser = serde_json::Deserializer::from_str(&text);
    let mut repeats = indexmap::IndexSet::new();
    let data = Document(&mut repeats).deserialize(&mut parser)?;
    parser.end()?;
    if !repeats.is_empty() {
        for key in repeats {
            let prefix = format!("\"{key}\":");
            let lines = lines(&text)
                .enumerate()
                .filter(|(_, line)| line.trim_start_matches(is_space).starts_with(&prefix))
                .map(|(index, _)| (index + 1).to_string())
                .collect::<Vec<_>>()
                .join(", ");
            println!(
                "strings.json: key {} appears more than once in one object (lines {lines})",
                py_repr(&key)
            );
        }
        return Ok(1);
    }
    let raw_languages = data["languages"].as_array();
    if !raw_languages.is_some_and(|values| values.iter().map(Value::as_str).eq(LANGUAGES.map(Some)))
    {
        let languages = match data.get("languages") {
            Some(Value::Array(values)) => {
                let values: Vec<_> = values
                    .iter()
                    .map(|value| value.as_str().map_or_else(|| value.to_string(), py_repr))
                    .collect();
                format!("[{}]", values.join(", "))
            }
            Some(Value::String(value)) => py_repr(value),
            Some(value) => value.to_string(),
            None => "None".into(),
        };
        println!(
            "strings.json: languages are {languages}, expected {}",
            list_repr(LANGUAGES)
        );
        return Ok(1);
    }
    let strings = data["strings"]
        .as_object()
        .ok_or("strings.json: missing strings object")?;
    let mut failures = check_file(strings);
    failures.extend(check_android(root, strings)?);
    failures.extend(check_windows(root, strings)?);
    failures.extend(check_flutter(root, strings)?);
    failures.extend(check_refusals(root)?);
    for failure in &failures {
        println!("{failure}");
    }
    if failures.is_empty() {
        println!(
            "OK: {} strings, each in en and id; both patchers resolve to them; the stop card's refusal starts match the bridge.",
            strings.len()
        );
        Ok(0)
    } else {
        Ok(1)
    }
}
