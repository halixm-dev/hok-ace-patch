//! Check the staging summary contract without importing the staging pipeline.

use std::path::Path;

use hokace_core::{catalog::py_repr, pystr::is_space};

use super::{CheckResult, lines, read};

const RUST_STAGING: &str = "rust/hokace/core/src/build_device_patch.rs";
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

pub fn run(root: &Path) -> CheckResult<u8> {
    let rust_doc = rust_doc_comment(&read(&root.join(RUST_STAGING))?)
        .ok_or_else(|| format!("{RUST_STAGING}: no pub fn build_patch"))?;
    let mut failures = Vec::new();
    check_contract(&rust_doc, "rust build_patch doc comment", &mut failures);
    let instructions = read(&root.join("AGENTS.md"))?;
    for phrase in CONTRACT_ONLY {
        if instructions.contains(phrase) {
            failures.push(format!(
                "AGENTS.md: restates the contract ({})",
                py_repr(phrase)
            ));
        }
    }
    if !lines(&instructions).any(|line| RUST_POINTER.iter().all(|part| line.contains(part))) {
        failures.push(
            "AGENTS.md: no pointer naming `rust/hokace/core/src/build_device_patch.rs` and `build_patch`"
                .into(),
        );
    }
    for failure in &failures {
        println!("{failure}");
    }
    if failures.is_empty() {
        println!("staging contract is in the doc comment; AGENTS.md points to it");
        Ok(0)
    } else {
        println!("{} failure(s)", failures.len());
        Ok(1)
    }
}
