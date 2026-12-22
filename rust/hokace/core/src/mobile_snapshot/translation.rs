//! Android translation inputs and pending output under an owned session.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io;
use std::path::Path;

use serde_json::{Map, Value, json};

use super::removal::{self, CLEAR_DATA};
use super::{mixed, package_files_at};
use crate::pristine_delta::{self, Layer, RebuildReport, decimal_key};
use crate::pyos::{self, Call, Layout};
use crate::run_artifacts;
use crate::scan::PyError;

const BUILTIN: &str = "game/WXQ_Data/Package/builtin";
pub(super) const RESTORE_REFUSED: &str = "restore-refused.json";

fn refuse(message: impl Into<String>) -> PyError {
    PyError::new("PatchError", message)
}

fn object(value: &Value) -> Result<&Map<String, Value>, PyError> {
    value
        .as_object()
        .ok_or_else(|| PyError::value("Expected an Android record object"))
}

fn strings(value: &Value) -> Result<Vec<&str>, PyError> {
    value
        .as_array()
        .ok_or_else(|| PyError::value("Expected an Android record list"))?
        .iter()
        .map(|value| {
            value
                .as_str()
                .ok_or_else(|| PyError::value("Expected an Android record string"))
        })
        .collect()
}

fn optional_strings<'a>(value: &'a Value, field: &str) -> Result<Vec<&'a str>, PyError> {
    value
        .get(field)
        .map(strings)
        .transpose()
        .map(Option::unwrap_or_default)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn link(source: &Path, dest: &Path, directory: bool) -> Result<(), PyError> {
    #[cfg(unix)]
    let result = {
        let _ = directory;
        std::os::unix::fs::symlink(source, dest)
    };
    #[cfg(windows)]
    let result = if directory {
        std::os::windows::fs::symlink_dir(source, dest)
    } else {
        std::os::windows::fs::symlink_file(source, dest)
    };
    result.map_err(|error| pyos::os_error(&error, Call::Win, &[source, dest]))
}

/// Refuse an occupied layout, then claim ownership before rebuilding or writing inputs.
pub fn own(session: &Path) -> Result<(), PyError> {
    for name in ["game", "normal.apk", "control.json"] {
        if pyos::exists(&session.join(name))? {
            return Err(refuse("Snapshot build requires a fresh session layout"));
        }
    }
    removal::own(session)
}

/// Check the update state and rebuild the kept pristine files into a private copy.
pub fn restore<E: From<PyError>>(
    session: &Path,
    keep: &Path,
    manifest: &Value,
    damaged: impl Fn(PyError, PyError) -> E,
    finish_mixed: impl FnOnce(&[String], &RebuildReport) -> Result<(Vec<String>, mixed::Taken), E>,
) -> Result<(Value, Option<Value>), E> {
    let snapshot = session.join("snapshot");
    let claim = removal::check_update(&snapshot, keep, manifest, &damaged)?;
    let known = pristine_delta::load_staged_hashes(&keep.join(pristine_delta::STAGED_HASHES_NAME));
    let translated = package_files_at(manifest, &known);
    let mut first = json!({"mode": "first", "rebuilt": [], "pristine": [], "sha256": {}});
    let delta = removal::read_kept_delta(keep).map_err(|cause| {
        if cause.class == "DeltaError" {
            damaged(removal::damaged_delta(&cause), cause)
        } else {
            cause.into()
        }
    })?;
    let Some(delta) = delta else {
        if !translated.is_empty() {
            return Err(refuse(format!(
                "This phone is already translated, and the patcher cannot rebuild its untranslated game files. {CLEAR_DATA}"
            )).into());
        }
        return Ok((first, claim));
    };
    let copy = session.join("pristine");
    if pyos::exists(&copy)? {
        return Err(refuse("Snapshot build requires a fresh session layout").into());
    }
    let required: HashSet<&str> = delta
        .files
        .iter()
        .map(|entry| entry.path.as_str())
        .chain(translated.iter().map(String::as_str))
        .filter_map(|name| name.split('/').next())
        .collect();
    super::require_materialized_packages(manifest, required)?;
    let packages = snapshot.join("packages");
    let report = pristine_delta::rebuild(&packages, &delta, &copy, None, &mut |_| {})?;
    let mut verdict = pristine_delta::layer_verdict(&translated, Some(&report), None);
    if verdict.kind == Layer::Stale {
        let _ = fs::remove_dir_all(&copy);
        first["stale"] = json!(report.unmatched.len());
        return Ok((first, claim));
    }
    let (replaced, taken) = if verdict.kind == Layer::Mixed {
        let decision = finish_mixed(&translated, &report)?;
        verdict =
            pristine_delta::layer_verdict(&translated, Some(&report), Some(&Default::default()));
        decision
    } else {
        (Vec::new(), mixed::Taken::new())
    };
    if verdict.kind == Layer::Uncovered {
        return Err(mixed::uncovered(&verdict.names).into());
    }
    let layer = mixed::restored_layer(manifest, &delta, &replaced, taken)?;
    let hashes: Map<_, _> = layer
        .hashes
        .into_iter()
        .map(|(path, hash)| (path, json!(hash)))
        .collect();
    let restored: Map<_, _> = layer
        .changed
        .into_iter()
        .map(|(package, files)| (package, json!(files)))
        .collect();
    Ok((
        {
            let mut v = json!({
            "mode": "rebuilt", "rebuilt": report.rebuilt, "pristine": report.pristine,
            "replaced": replaced, "sha256": hashes, "assets_restored": restored, "deleted": layer.deleted,
        });
            if delta.info.get("foreign_base").and_then(Value::as_bool) == Some(true) {
                v["foreign_base"] = json!(true);
            }
            v
        },
        claim,
    ))
}

/// Link the verified snapshot and restored files into the build layer and write its control record.
pub fn prepare(
    session: &Path,
    apk: &Path,
    apk_sha256: &str,
    manifest: &Value,
    restored: &Value,
) -> Result<(), PyError> {
    let builtin = session.join(BUILTIN);
    let snapshot = session.join("snapshot/packages");
    let copy = session.join("pristine");
    let hashes = object(&restored["sha256"])?;
    let deleted = optional_strings(restored, "deleted")?;
    let stored = super::stored_paths(manifest)?;
    let files = object(&manifest["files"])?;
    let mut required_packages: HashSet<&str> = hashes
        .keys()
        .filter_map(|name| name.split('/').next())
        .collect();
    for path in &stored {
        if let Some(pkg) = super::package_of_path(path)
            && pyos::is_ascii_decimal(pkg)
            && super::is_shard_file(path)
        {
            required_packages.insert(pkg);
        }
    }
    super::require_materialized_packages(manifest, required_packages)?;
    for name in hashes
        .keys()
        .map(String::as_str)
        .chain(deleted.iter().copied())
    {
        run_artifacts::relative_path(&json!(name))?;
    }
    pyos::mkdir(builtin.parent().expect("builtin has a parent"), false)?;
    if restored["mode"] == "rebuilt" {
        let replaced: HashSet<&str> = hashes
            .keys()
            .map(String::as_str)
            .chain(deleted.iter().copied())
            .collect();
        let touched: HashSet<_> = replaced
            .iter()
            .map(|name| name.split('/').next().unwrap_or_default())
            .collect();
        pyos::mkdir(&builtin, false)?;
        for entry in pyos::iterdir(&snapshot)? {
            let package = file_name(&entry);
            let target = builtin.join(&package);
            if !touched.contains(package.as_str()) {
                link(&entry, &target, pyos::is_dir(&entry)?)?;
                continue;
            }
            pyos::mkdir(&target, false)?;
            for item in pyos::iterdir(&entry)? {
                let name = format!("{package}/{}", file_name(&item));
                if !replaced.contains(name.as_str()) {
                    link(&item, &builtin.join(name), pyos::is_dir(&item)?)?;
                }
            }
        }
        for name in hashes.keys() {
            link(&copy.join(name), &builtin.join(name), false)?;
        }
    } else {
        link(&snapshot, &builtin, true)?;
    }
    link(apk, &session.join("normal.apk"), false)?;
    let mut sources: Map<_, _> = files
        .iter()
        .filter(|(name, _)| stored.contains(name.as_str()))
        .filter_map(|(name, entry)| {
            name.strip_prefix("packages/")
                .map(|name| (name.to_owned(), entry["sha256"].clone()))
        })
        .collect();
    sources.extend(hashes.clone());
    for name in deleted {
        sources.shift_remove(name);
    }
    let control = json!({"verified_source_files": sources, "apk": {"sha256": apk_sha256}});
    pyos::write_text(
        &session.join("control.json"),
        &pyos::dumps(&control, Layout::InlineAscii),
    )
}

pub(super) fn previous_refusals(path: &Path) -> HashSet<String> {
    let Ok(record) = pyos::read_json(path, false) else {
        return HashSet::new();
    };
    match record.get("packages") {
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| item.as_str().map(str::to_owned))
            .collect::<Option<_>>()
            .unwrap_or_default(),
        Some(Value::Object(items)) => items.keys().cloned().collect(),
        Some(Value::String(text)) => text.chars().map(|ch| ch.to_string()).collect(),
        _ => HashSet::new(),
    }
}

fn foreign_packages_from_summary(summary: &Value) -> Vec<String> {
    let mut pkgs: HashSet<String> = HashSet::new();
    if let Some(items) = summary.get("foreign_packages").and_then(Value::as_array) {
        for item in items {
            if let Some(name) = item.as_str()
                && pyos::is_ascii_decimal(name)
            {
                pkgs.insert(name.to_owned());
            }
        }
    }
    if pkgs.is_empty()
        && let Some(items) = summary.get("packages").and_then(Value::as_array)
    {
        let bridged = summary
            .get("counts")
            .and_then(|c| c.get("bridged_from_english"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        for item in items {
            let Some(pkg_id) = item.get("package_id").and_then(Value::as_str) else {
                continue;
            };
            if !pyos::is_ascii_decimal(pkg_id) {
                continue;
            }
            let replacement_count = item
                .get("stage_report")
                .and_then(|r| r.get("replacement_count"))
                .and_then(Value::as_u64);
            if replacement_count == Some(0) || bridged > 0 {
                pkgs.insert(pkg_id.to_owned());
            }
        }
    }
    if pkgs.is_empty() {
        pkgs.insert("1".to_owned());
    }
    let mut out: Vec<String> = pkgs.into_iter().collect();
    out.sort_by_key(|name| decimal_key(name));
    out
}

fn finish_text_check(
    keep: &Path,
    summary: &Value,
    restored: &Value,
    packages: &[&str],
    replaced: &[&str],
    foreign_reason: &mut Option<String>,
) -> Result<(), PyError> {
    if (!replaced.is_empty() || !packages.is_empty())
        && let Some(reason) = pristine_delta::text_not_pristine(summary)?
    {
        if !packages.is_empty() {
            let suspects: HashSet<_> = packages
                .iter()
                .copied()
                .chain(
                    replaced
                        .iter()
                        .map(|name| name.split('/').next().unwrap_or_default()),
                )
                .collect();
            let marker = keep.join(RESTORE_REFUSED);
            let mut named = previous_refusals(&marker);
            named.extend(suspects.iter().map(|name| (*name).to_owned()));
            let mut named: Vec<_> = named.into_iter().collect();
            if let Some(name) = named.iter().find(|name| !pyos::is_ascii_decimal(name)) {
                return Err(PyError::value(format!(
                    "invalid literal for int() with base 10: {}",
                    crate::catalog::py_repr(name)
                )));
            }
            named.sort_by_key(|name| decimal_key(name));
            let marker_json = pyos::dumps(&json!({"packages": named}), Layout::InlineAscii);
            pristine_delta::write_atomic(&marker, marker_json.as_bytes())?;
            let mut suspects: Vec<_> = suspects.into_iter().collect();
            suspects.sort_by_key(|name| decimal_key(name));
            return Err(refuse(format!(
                "A game update kept part of this patcher's translation: package {}. Re-download those packages: the patcher deletes only their files, then open the game, let it download them to the login screen, close it, and patch again. The patcher wrote the original bytes back into package {}, but the build still read translated text ({reason}).",
                suspects.join(", "),
                packages.join(", ")
            )));
        }
        return Err(refuse(format!(
            "The game update left some of this patcher's translation in the files it changed ({reason}), so the patcher cannot rebuild the untranslated files. {CLEAR_DATA}"
        )));
    }
    if restored["mode"] == "first" {
        if let Some(reason) = pristine_delta::foreign_translation_signal(summary)? {
            let pkgs = foreign_packages_from_summary(summary);
            pyos::mkdir(keep, true)?;
            let marker = keep.join(RESTORE_REFUSED);
            let marker_json = pyos::dumps(&json!({"packages": pkgs}), Layout::InlineAscii);
            pristine_delta::write_atomic(&marker, marker_json.as_bytes())?;
            return Err(refuse(format!(
                "A game update kept part of this patcher's translation: package {}. Re-download those packages: the patcher deletes only their files, then open the game, let it download them to the login screen, close it, and patch again. Another patcher translated those packages ({reason}).",
                pkgs.join(", ")
            )));
        }
        *foreign_reason = None;
        return Ok(());
    }
    Ok(())
}

/// Publish final scratch hashes and the pending delta after validating the staged text.
pub fn finish(
    session: &Path,
    keep: &Path,
    mut summary: Value,
    restored: &Value,
    redownload_done: &Value,
    language: &str,
    made: &str,
) -> Result<Value, PyError> {
    let assets = restored.get("assets_restored").map(object).transpose()?;
    let mut packages: Vec<_> = assets
        .into_iter()
        .flat_map(|items| items.keys().map(String::as_str))
        .collect();
    packages.sort_by_key(|name| decimal_key(name));
    let replaced = optional_strings(restored, "replaced")?;
    let mut foreign_reason = None;
    finish_text_check(keep, &summary, restored, &packages, &replaced, &mut foreign_reason)?;
    let carried_foreign = restored
        .get("foreign_base")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let output = session.join("out");
    let hash_path = session.join("staged-hashes.json");
    let initial = pyos::read_json(&hash_path, false)?;
    let mut hashes = object(&initial)?.clone();
    let rebuilt = strings(&restored["rebuilt"])?;
    let mut carry = rebuilt.clone();
    for files in assets.into_iter().flat_map(Map::values) {
        carry.extend(strings(files)?);
    }
    carry.retain(|name| !hashes.contains_key(*name));
    for name in &carry {
        run_artifacts::relative_path(&json!(name))?;
        let target = output.join(name);
        let source = session.join("pristine").join(name);
        pyos::mkdir(target.parent().expect("staged file has a parent"), true)?;
        let mut reader = File::open(&source).map_err(|error| PyError::os(&error, &source))?;
        let mut writer = fs::File::create(&target).map_err(|error| PyError::os(&error, &target))?;
        io::copy(&mut reader, &mut writer).map_err(|error| PyError::os(&error, &target))?;
        let hash = restored["sha256"]
            .get(*name)
            .ok_or_else(|| PyError::key(name))?;
        hashes.insert((*name).to_owned(), hash.clone());
    }
    pyos::write_text(
        &hash_path,
        &pyos::dumps(&Value::Object(hashes), Layout::Indent2),
    )?;
    let language = summary
        .get("language")
        .cloned()
        .unwrap_or_else(|| json!(language));
    let delta = pristine_delta::make(
        &session.join(BUILTIN),
        &output,
        Some({
            let mut delta_info = json!({"patcher": "android", "language": language, "made": made});
            if let Some(reason) = foreign_reason {
                summary["foreign_base"] = json!(true);
                summary["foreign_reason"] = json!(reason);
                delta_info["foreign_base"] = json!(true);
                delta_info["foreign_reason"] = json!(reason);
            } else if carried_foreign {
                summary["foreign_base"] = json!(true);
                delta_info["foreign_base"] = json!(true);
            }
            delta_info
        }),
        true,
    )?;
    pristine_delta::write(&delta, &session.join("pristine-delta.bin"))?;
    summary["pristine"] = json!({
        "mode": restored["mode"], "rebuilt": rebuilt.len(),
        "already_pristine": strings(&restored["pristine"])?.len(), "restored": carry,
        "delta_bytes": delta.range_bytes(), "stale": restored.get("stale").cloned().unwrap_or_else(|| json!(0)),
        "replaced": replaced, "assets_restored": packages,
    });
    if !redownload_done.is_null() {
        summary["redownload_done"] = redownload_done.clone();
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finish_text_check_refuses_foreign_base_on_first_install_and_records_packages() {
        let keep = std::env::temp_dir().join(format!(
            "hokace-mobile-foreign-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&keep);
        fs::create_dir_all(&keep).unwrap();
        let restored = json!({"mode": "first"});
        let already_translated = json!({
            "counts": {"tables": 2},
            "text_skipped": [],
            "packages": [],
            "foreign_packages": ["2", "10"]
        });
        let mut reason = None;
        let err = finish_text_check(&keep, &already_translated, &restored, &[], &[], &mut reason)
            .unwrap_err();
        assert!(err
            .message
            .starts_with("A game update kept part of this patcher's translation: package 2, 10."));
        let recorded = previous_refusals(&keep.join(RESTORE_REFUSED));
        assert!(recorded.contains("2"));
        assert!(recorded.contains("10"));
        assert!(!recorded.contains("1"));

        let bridged = json!({
            "counts": {"tables": 2, "bridged_from_english": 4},
            "text_skipped": [],
            "packages": [{"package_id": "1", "mode": "full", "stage_report": {"replacement_count": 2}}]
        });
        let mut bridged_reason = None;
        let err = finish_text_check(&keep, &bridged, &restored, &[], &[], &mut bridged_reason)
            .unwrap_err();
        assert!(err
            .message
            .starts_with("A game update kept part of this patcher's translation: package 1."));
        let _ = fs::remove_dir_all(&keep);
    }

    #[test]
    fn finish_text_check_still_refuses_mixed_game_update() {
        let keep = std::env::temp_dir().join(format!(
            "hokace-mobile-mixed-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&keep);
        fs::create_dir_all(&keep).unwrap();
        let restored = json!({"mode": "rebuilt"});
        let summary = json!({
            "counts": {"tables": 2},
            "text_skipped": [],
            "packages": []
        });
        let mut reason = None;
        let err = finish_text_check(&keep, &summary, &restored, &[], &["1/1_0.db"], &mut reason)
            .unwrap_err();
        assert!(err.message.contains("game update left some of this patcher's translation"));

        let err = finish_text_check(&keep, &summary, &restored, &["1"], &[], &mut reason)
            .unwrap_err();
        assert!(err.message.contains("A game update kept part of this patcher's translation"));
        assert!(keep.join(RESTORE_REFUSED).is_file());
        let _ = fs::remove_dir_all(&keep);
    }
}
