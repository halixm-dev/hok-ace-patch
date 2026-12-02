//! `tools/patch_summary.py`: the table and texture counters both workflows show beside a run.
//!
//! Held to `rust/harness/summary_tap.py`. A summary's counts are JSON ints; a missing
//! `stage_report` or `replacement_count` raises `KeyError` as the Python does.

use serde_json::{Value, json};

use crate::scan::PyError;

fn int(value: Option<&Value>) -> i64 {
    match value {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
        Some(Value::Bool(b)) => i64::from(*b),
        _ => 0,
    }
}

fn need<'a>(value: &'a Value, key: &str) -> Result<&'a Value, PyError> {
    value.get(key).ok_or_else(|| PyError::key(key))
}

fn list<'a>(summary: &'a Value, key: &str) -> &'a [Value] {
    summary
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// `count_translated(summary)`: (text tables, textures) written by `build_patch`.
pub fn count_translated(summary: &Value) -> Result<(i64, i64), PyError> {
    let (mut text, mut images) = (0, 0);
    for package in list(summary, "packages") {
        let count = int(Some(need(
            need(package, "stage_report")?,
            "replacement_count",
        )?));
        match package.get("mode").and_then(Value::as_str) {
            Some("graphics") => images += count,
            Some("rebuilt" | "added-from-apk") => {
                let textures = int(package.get("textures"));
                images += textures;
                text += count - textures;
            }
            _ => text += count,
        }
    }
    Ok((text, images))
}

/// `count_untranslated_graphics(summary)`.
pub fn count_untranslated_graphics(summary: &Value) -> i64 {
    list(summary, "graphics_skipped")
        .iter()
        .map(|e| int(e.get("skipped_count")))
        .sum::<i64>()
        + list(summary, "append_skipped")
            .iter()
            .map(|e| int(e.get("textures")))
            .sum::<i64>()
}

/// `count_untranslated_text(summary)`.
pub fn count_untranslated_text(summary: &Value) -> i64 {
    list(summary, "text_skipped")
        .iter()
        .map(|e| int(e.get("dropped_count")))
        .sum::<i64>()
        + list(summary, "append_skipped")
            .iter()
            .map(|e| int(e.get("assets")) - int(e.get("textures")))
            .sum::<i64>()
}

/// Counts shown by the Android coordinator after staging.
pub fn result_counts(summary: &Value) -> Result<Value, PyError> {
    let (tables, textures) = count_translated(summary)?;
    Ok(json!({
        "text_tables": tables,
        "applied_textures": textures,
        "skipped_tables": count_untranslated_text(summary),
        "skipped_textures": count_untranslated_graphics(summary),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebuilt_packages_split_their_count() {
        let summary = json!({"packages": [
            {"mode": "full", "stage_report": {"replacement_count": 4}},
            {"mode": "rebuilt", "textures": 1, "stage_report": {"replacement_count": 3}},
            {"mode": "graphics", "stage_report": {"replacement_count": 2}},
        ], "append_skipped": [{"assets": 5, "textures": 2}], "text_skipped": [{"dropped_count": 1}]});
        assert_eq!(count_translated(&summary).unwrap(), (6, 3));
        assert_eq!(count_untranslated_graphics(&summary), 2);
        assert_eq!(count_untranslated_text(&summary), 4);
    }
}
