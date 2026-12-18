//! Counterpart to the runtime behavior checks in `tools/research/check_lua_edits.py`.
//!
//! Python-only module-split guards (`lupa` Lua 5.4 hook compilation, AST scraping of
//! `check_s2_lua.py`, and `hasattr(extra_text, ...)` checks) remain in Python.

use hokace_core::card_titles;
use hokace_core::catalog::CatalogData;
use hokace_core::extra_text;
use hokace_core::unity_text::{self, SerializedFile};

use super::CheckResult;

fn require(ok: bool, message: impl Into<String>) -> CheckResult<()> {
    if !ok {
        return Err(message.into().into());
    }
    Ok(())
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

fn test_unity_text_serialized_file_intact_for_card_titles() -> CheckResult<()> {
    let _ = card_titles::relayout;
    let _ = SerializedFile::rewrite;
    match SerializedFile::parse(b"too short") {
        Err(err) if err.class == unity_text::UNSUPPORTED_FILE => Ok(()),
        Err(err) => Err(format!("expected UnsupportedFile, got {err:?}").into()),
        Ok(_) => Err("SerializedFile::parse succeeded on too-short input".into()),
    }
}

fn test_rewrite_script_labels_edits_and_translations() -> CheckResult<()> {
    let mut catalog = CatalogData::default();
    catalog
        .unique
        .insert("通用".to_owned(), "General".to_owned());
    catalog
        .unique
        .insert("五连绝世无人能挡".to_owned(), "Penta Kill".to_owned());

    let label_src = "local x = { name = \"通用\" }\n".as_bytes();
    let label_out = extra_text::rewrite_script(0x9BD3_0F0D_F58B_1FBF, label_src, &catalog)
        .ok_or("rewrite_script returned None for label script")?;
    require(
        label_out == b"local x = { name = \"General\" }\n",
        "label script rewrite mismatch",
    )?;
    require(
        extra_text::rewrite_script(0x9BD3_0F0D_F58B_1FBF, &label_out, &catalog).is_none(),
        "label script rewrite should be idempotent",
    )?;

    let moment_src = b"local t = _HOKACE_MOMENT_TITLES[title] or title\n";
    let moment_out = extra_text::rewrite_script(0xCC55_DC21_3C5C_6913, moment_src, &catalog)
        .ok_or("rewrite_script returned None for moment titles script")?;
    let expected_decl =
        "local _HOKACE_MOMENT_TITLES = { [\"五连绝世无人能挡\"] = \"Penta Kill\", }".as_bytes();
    require(
        contains_bytes(&moment_out, expected_decl),
        "moment titles declaration missing from rewritten script",
    )?;
    require(
        extra_text::rewrite_script(0xCC55_DC21_3C5C_6913, &moment_out, &catalog).is_none(),
        "moment titles script rewrite should be idempotent",
    )
}

pub fn run() -> CheckResult<u8> {
    test_unity_text_serialized_file_intact_for_card_titles()?;
    test_rewrite_script_labels_edits_and_translations()?;
    println!(
        "check_lua_edits: 2/2 runtime checks passed (3 Python module/Lupa guards stay in Python)"
    );
    Ok(0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn check_lua_edits_passes() {
        assert_eq!(super::run().unwrap(), 0);
    }
}
