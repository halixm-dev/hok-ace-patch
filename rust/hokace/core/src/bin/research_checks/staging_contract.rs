//! Check the staging summary contract without importing the staging pipeline.

use std::path::Path;

use hokace_core::{catalog::py_repr, pystr::is_space};
use regex::Regex;

use super::{CheckResult, lines, read};

const RUST_STAGING: &str = "rust/hokace/core/src/build_device_patch.rs";
const STAGING: &str = "tools/build_device_patch.py";
const RUST_POINTER: &[&str] = &["`rust/hokace/core/src/build_device_patch.rs`", "`build_patch`"];

fn rust_doc_comment(source: &str) -> Option<String> {
    let all_lines: Vec<&str> = lines(source).collect();
    let fn_index = all_lines
        .iter()
        .position(|line| line.trim_start().starts_with("pub fn build_patch("))?;
    let mut index = fn_index;
    while index > 0 {
        let trimmed = all_lines[index - 1].trim();
        if trimmed.starts_with("#[") {
            index -= 1;
        } else if !trimmed.starts_with("//") && trimmed.ends_with(']') {
            let mut probe = index;
            let mut depth = 0isize;
            let mut matched = false;
            while probe > 0 {
                probe -= 1;
                let line = all_lines[probe].trim();
                for ch in line.chars() {
                    match ch {
                        ']' => depth += 1,
                        '[' => depth -= 1,
                        _ => {}
                    }
                }
                if depth <= 0 {
                    if depth == 0 && line.starts_with("#[") {
                        index = probe;
                        matched = true;
                    }
                    break;
                }
            }
            if !matched {
                break;
            }
        } else {
            break;
        }
    }
    let mut doc_lines = Vec::new();
    while index > 0 {
        let trimmed = all_lines[index - 1].trim_start();
        if let Some(rest) = trimmed.strip_prefix("///") {
            doc_lines.push(rest.strip_prefix(' ').unwrap_or(rest));
            index -= 1;
        } else {
            break;
        }
    }
    doc_lines.reverse();
    Some(doc_lines.join("\n"))
}

fn check_contract(doc: &str, label: &str, failures: &mut Vec<String>) {
    let normalized = doc
        .split(is_space)
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    for (topic, names) in CONTRACT {
        for name in *names {
            if !normalized.contains(name) {
                failures.push(format!(
                    "{label}: {topic}: does not name {}",
                    py_repr(name)
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_doc_comment_extracts_doc_above_attributes() {
        let src = r#"
// regular comment
/// First line `builder_dir`
/// Second line `cycle_assets`
#[allow(clippy::too_many_arguments)]
pub fn build_patch() {}
"#;
        let doc = rust_doc_comment(src).expect("should find build_patch");
        assert_eq!(doc, "First line `builder_dir`\nSecond line `cycle_assets`");
    }

    #[test]
    fn rust_doc_comment_skips_multiline_attributes() {
        let src = r#"
/// First line `builder_dir`
/// Second line `cycle_assets`
#[allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
)]
#[inline]
pub fn build_patch() {}
"#;
        let doc = rust_doc_comment(src).expect("should find build_patch");
        assert_eq!(doc, "First line `builder_dir`\nSecond line `cycle_assets`");
    }

    #[test]
    fn rust_doc_comment_missing_fn_returns_none() {
        assert!(rust_doc_comment("fn other() {}").is_none());
    }

    #[test]
    fn check_contract_reports_missing_terms() {
        let mut found = Vec::new();
        check_contract(
            "only builder_dir",
            "rust build_patch doc comment",
            &mut found,
        );
        assert!(found.iter().any(|f| {
            f.contains("rust build_patch doc comment: parameters: does not name 'cycle_assets'")
        }));
    }
}
const CONTRACT: &[(&str, &[&str])] = &[
    ("parameters", &["builder_dir", "cycle_assets"]),
    (
        "language",
        &[
            "languages.for_catalog",
            "languages.catalog_dir",
            "language: <name>",
        ],
    ),
    (
        "summary fields",
        &[
            "device_patch_summary.json",
            "counts",
            "skipped_count",
            "fit_only",
            "packages",
            "text_skipped",
            "graphics_skipped",
            "append_skipped",
        ],
    ),
    (
        "package entry",
        &[
            "package_id",
            "source_package",
            "fit_summary",
            "stage_report",
            "replacement_count",
        ],
    ),
    (
        "modes",
        &[
            "`full`",
            "`fit-only`",
            "`rebuilt`",
            "`added-from-apk`",
            "`relocated-text`",
            "`graphics`",
            "`extra-text`",
        ],
    ),
    (
        "rebuilt and appended entries",
        &[
            "textures",
            "assets",
            "translated_downloaded",
            "added_from_apk",
        ],
    ),
    (
        "skipped lists",
        &["considered_count", "dropped_count", "dropped", "reason"],
    ),
    (
        "counters",
        &[
            "count_translated",
            "count_untranslated_graphics",
            "count_untranslated_text",
        ],
    ),
    (
        "pass order",
        &[
            "engine_hooks.install_btree_slot_map()",
            "package_rebuild.rebuild_prime_packages",
            "relocate_text",
            "device_extensions.extend_graphics",
            "extra_text.extend_text",
            "repair_card_dictionaries",
            "package_rebuild.add_prime_only",
        ],
    ),
    (
        "gating",
        &[
            "REBUILD_PACKAGES",
            "QtsVFS.dll",
            "--selftest",
            "wxq_patch",
            "sys.path",
        ],
    ),
    (
        "device cycle",
        &[
            "extra_text.plan_package",
            "package_rebuild.make_transform",
            "--cycle-asset",
            "extra_text.CANDIDATE_ASSETS",
            "extra_text.SAFE_ASSETS",
            "extra_text.rewrite_config",
            "lineup_codes.rewrite_bin",
            "config_bin.reseal",
        ],
    ),
];
const CONTRACT_ONLY: &[&str] = &[
    "### `build_patch` contract",
    "`text_skipped` (`package_id`",
    "`graphics_skipped` (`package_id`",
    "`append_skipped` (`package_id`",
    "translated_downloaded",
    "`mode` is `full`",
];
const POINTER: &[&str] = &[
    "`tools/build_device_patch.py`",
    "`build_patch`",
    "docstring",
];

// Consume strings and comments as single tokens so fake definitions inside them are invisible.
// This recognizes the source form of a docstring. Syntax validation belongs to Python's build.
fn docstring(source: &str) -> CheckResult<Option<String>> {
    let lexer = Regex::new(
        r#"(?s)(?P<string>(?i:[rubf]{0,2})(?:"""(?:\\.|[^\\])*?"""|'''(?:\\.|[^\\])*?'''|"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'))|#[^\n]*|\\\n|[ \t\x0c]+|\n|[\p{L}\p{N}_]+|."#,
    )?;
    let mut tokens = lexer.captures_iter(source).filter_map(|capture| {
        let token = capture.get(0)?;
        let text = token.as_str();
        (!text.starts_with([' ', '\t', '\x0c', '#']) && text != "\\\n").then_some((
            token.start(),
            text,
            capture.name("string").is_some(),
        ))
    });
    let mut previous = "";
    while let Some((start, token, _)) = tokens.next() {
        let column_zero = start == 0 || source.as_bytes()[start - 1] == b'\n';
        if token != "def" || !column_zero || previous == "async" {
            previous = token;
            continue;
        }
        if !matches!(tokens.next(), Some((_, "build_patch", _))) {
            continue;
        }
        let mut depth = 0usize;
        for (_, token, _) in tokens.by_ref() {
            match token {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => depth = depth.saturating_sub(1),
                ":" if depth == 0 => break,
                _ => {}
            }
        }
        let mut doc = String::new();
        let mut started = false;
        for (_, token, string) in tokens {
            match token {
                "\n" if !started || depth > 0 => {}
                "\n" | ";" if depth == 0 => break,
                "(" if !started => depth += 1,
                ")" if started && depth > 0 => depth -= 1,
                _ if string => {
                    let Some(value) = string_value(token)? else {
                        return Ok(Some(String::new()));
                    };
                    started = true;
                    doc.push_str(&value);
                }
                _ => return Ok(Some(String::new())),
            }
        }
        return Ok(Some(doc));
    }
    Ok(None)
}

fn string_value(token: &str) -> CheckResult<Option<String>> {
    let quote = token.find(['"', '\'']).ok_or("string token has no quote")?;
    let prefix = token[..quote].to_ascii_lowercase();
    if !matches!(prefix.as_str(), "" | "r" | "u") {
        return Ok(None);
    }
    let literal = &token[quote..];
    let quotes = if literal.starts_with("\"\"\"") || literal.starts_with("'''") {
        3
    } else {
        1
    };
    let body = &literal[quotes..literal.len() - quotes];
    if prefix == "r" {
        return Ok(Some(body.to_owned()));
    }
    let mut out = String::new();
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('\n') => {}
            Some('a') => out.push('\x07'),
            Some('b') => out.push('\x08'),
            Some('f') => out.push('\x0c'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('v') => out.push('\x0b'),
            Some(c @ ('\'' | '"' | '\\')) => out.push(c),
            Some(c @ ('x' | 'u' | 'U')) => {
                let len = match c {
                    'x' => 2,
                    'u' => 4,
                    _ => 8,
                };
                let digits: String = chars.by_ref().take(len).collect();
                let decoded = if digits.len() == len {
                    u32::from_str_radix(&digits, 16)
                        .ok()
                        .and_then(char::from_u32)
                } else {
                    None
                };
                out.push(decoded.ok_or("invalid hex escape in build_patch docstring")?);
            }
            Some(c @ '0'..='7') => {
                let mut value = c as u32 - '0' as u32;
                for _ in 0..2 {
                    if let Some(digit) = chars.next_if(|c| matches!(c, '0'..='7')) {
                        value = value * 8 + digit as u32 - '0' as u32;
                    }
                }
                out.push(
                    char::from_u32(value).ok_or("invalid octal escape in build_patch docstring")?,
                );
            }
            Some(c) => {
                out.push('\\');
                out.push(c);
            }
            None => out.push('\\'),
        }
    }
    Ok(Some(out))
}

pub fn run(root: &Path) -> CheckResult<u8> {
    let rust_doc = rust_doc_comment(&read(&root.join(RUST_STAGING))?)
        .ok_or_else(|| format!("{RUST_STAGING}: no pub fn build_patch"))?;
    let python_path = root.join(STAGING);
    let doc = if python_path.is_file() {
        Some(docstring(&read(&python_path)?)?.ok_or_else(|| {
            let path: std::path::PathBuf = STAGING.split('/').collect();
            format!("{}: no build_patch function", path.display())
        })?)
    } else {
        None
    };
    let mut failures = Vec::new();
    check_contract(&rust_doc, "rust build_patch doc comment", &mut failures);
    if let Some(doc) = doc {
        check_contract(&doc, "build_patch docstring", &mut failures);
    }
    let instructions = read(&root.join("AGENTS.md"))?;
    for phrase in CONTRACT_ONLY {
        if instructions.contains(phrase) {
            failures.push(format!(
                "AGENTS.md: restates the contract ({})",
                py_repr(phrase)
            ));
        }
    }
    if !lines(&instructions).any(|line| {
        POINTER.iter().all(|part| line.contains(part))
            || RUST_POINTER.iter().all(|part| line.contains(part))
    }) {
        failures.push("AGENTS.md: no pointer naming `tools/build_device_patch.py`, `build_patch` and its docstring".into());
    }
    for failure in &failures {
        println!("{failure}");
    }
    if failures.is_empty() {
        println!("staging contract is in the docstring; AGENTS.md points to it");
        Ok(0)
    } else {
        println!("{} failure(s)", failures.len());
        Ok(1)
    }
}
