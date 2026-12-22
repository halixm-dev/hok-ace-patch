//! Android removal staging over an exclusively owned, verified snapshot.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use super::{mixed, package_files_at, unfinished_packages};
use crate::broken_list;
use crate::pristine_delta::{self, Delta, Layer, RebuildReport, decimal_key};
use crate::pyos::{self, Layout};
use crate::run_artifacts;
use crate::scan::PyError;

const PRISTINE: &str = "pristine";
const SESSION_DELTA: &str = "pristine-delta.bin";
const HASHES: &str = "staged-hashes.json";
pub(super) const REDOWNLOAD: &str = "redownload.json";
pub(super) const CLEAR_DATA: &str = "Clear the game's data (Android Settings > Apps > the game > Storage > Clear data), open the game and let it download again to the login screen, close it, then patch again.";
pub(super) const OTHER_PATCHER: &str =
    "If the Windows patcher patched this phone last, patch it with that patcher instead.";

/// The portion of a mixed-package decision that removal needs.
#[derive(Default)]
pub struct Restored {
    pub files: Vec<String>,
    pub hashes: HashMap<String, String>,
    pub already_pristine: usize,
    pub deleted: bool,
    pub asset_packages: Vec<String>,
    pub foreign_base: bool,
}

impl Restored {
    pub fn from_mixed(
        manifest: &Value,
        delta: &Delta,
        report: &RebuildReport,
        decision: mixed::Decision,
    ) -> Result<Self, PyError> {
        let layer = mixed::restored_layer(manifest, delta, &decision.accepted, decision.taken)?;
        let mut asset_packages: Vec<_> = layer.changed.keys().cloned().collect();
        asset_packages.sort_by_key(|package| decimal_key(package));
        let mut files = report.rebuilt.clone();
        files.extend(layer.changed.into_values().flatten());
        Ok(Self {
            files,
            hashes: layer.hashes.into_iter().collect(),
            already_pristine: report.pristine.len(),
            deleted: !layer.deleted.is_empty(),
            asset_packages,
            foreign_base: delta
                .info
                .get("foreign_base")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }
}

/// Host capabilities for the owned removal attempt.
pub trait Host {
    type Error: From<PyError>;

    fn damaged_delta(&self, error: PyError, cause: PyError) -> Self::Error;
    fn finish_mixed(
        &mut self,
        translated: &[String],
        report: &RebuildReport,
        delta: &Delta,
    ) -> Result<Restored, Self::Error>;
    fn now(&mut self) -> Result<String, Self::Error>;
}

fn refusal(message: impl Into<String>) -> PyError {
    PyError::new("PatchError", message)
}

pub(super) fn damaged_delta(cause: &PyError) -> PyError {
    refusal(format!(
        "The patcher's record of the untranslated game files is damaged ({}). {CLEAR_DATA}",
        cause.message
    ))
}

pub(super) fn read_kept_delta(keep: &Path) -> Result<Option<Delta>, PyError> {
    let path = keep.join(pristine_delta::DELTA_NAME);
    pyos::is_file(&path)?
        .then(|| pristine_delta::read(&path))
        .transpose()
}

fn redownload_claim(marker: &Path, manifest: &Value) -> Result<Option<Value>, PyError> {
    if !pyos::is_file(marker)? {
        return Ok(None);
    }
    let before = run_artifacts::file_identity(marker)?;
    let record = pyos::read_json(marker, false)?;
    let packages = record
        .get("packages")
        .ok_or_else(|| PyError::key("packages"))?;
    let packages = match packages {
        Value::Array(items) => items.clone(),
        Value::Object(items) => items.keys().map(|name| json!(name)).collect(),
        Value::String(text) => text
            .chars()
            .map(|letter| json!(letter.to_string()))
            .collect(),
        _ => {
            return Err(PyError::new(
                "TypeError",
                format!("'{}' object is not iterable", pyos::type_name(packages)),
            ));
        }
    };
    let files = manifest["files"]
        .as_object()
        .ok_or_else(|| run_artifacts::artifact("Invalid snapshot manifest"))?;
    let mut waiting = Vec::new();
    for package in &packages {
        let prefix = format!("packages/{}/", pyos::py_str(package));
        if !files
            .keys()
            .any(|name| name.starts_with(&prefix) && name.ends_with(".db"))
        {
            let name = package.as_str().ok_or_else(|| {
                PyError::new(
                    "TypeError",
                    format!(
                        "sequence item {}: expected str instance, {} found",
                        waiting.len(),
                        pyos::type_name(package)
                    ),
                )
            })?;
            waiting.push(name);
        }
    }
    if !waiting.is_empty() {
        return Err(refusal(format!(
            "The game has not downloaded the re-downloaded files yet: package {}. Open the game, let it finish the update to the login screen, close it, then patch again.",
            waiting.join(", ")
        )));
    }
    if run_artifacts::file_identity(marker)? != before {
        return Err(refusal(
            "The kept Re-download record changed while it was read",
        ));
    }
    Ok(Some(before))
}

pub(super) fn refuse_unfinished_download(
    packages: &Path,
    manifest: &Value,
) -> Result<(), PyError> {
    let files = manifest.get("files").and_then(Value::as_object);
    let unfinished: Vec<String> = unfinished_packages(packages)?
        .into_iter()
        .filter(|name| {
            !files.is_some_and(|map| map.contains_key(&format!("packages/{name}/{name}.db")))
        })
        .collect();
    if !unfinished.is_empty() {
        return Err(refusal(format!(
            "The game was still downloading game files: package {}. Open the game, let it finish downloading to the login screen, close it, then patch again.",
            unfinished.join(", ")
        )));
    }
    Ok(())
}

pub fn check_update<E: From<PyError>>(
    snapshot: &Path,
    keep: &Path,
    manifest: &Value,
    damaged: impl FnOnce(PyError, PyError) -> E,
) -> Result<Option<Value>, E> {
    refuse_unfinished_download(&snapshot.join("packages"), manifest)?;
    let claim = redownload_claim(&keep.join(REDOWNLOAD), manifest)?;
    super::require_stored_if_listed(manifest, "Watchdog/BrokenList.db")?;
    let path = snapshot.join("Watchdog/BrokenList.db");
    let listed = broken_list::read(&path).map_err(|error| PyError::os(&error, &path))?;
    if listed.assets.is_empty() {
        return Ok(claim);
    }
    let delta = read_kept_delta(keep).map_err(|cause| {
        if cause.class == "DeltaError" {
            damaged(damaged_delta(&cause), cause)
        } else {
            cause.into()
        }
    })?;
    let known = pristine_delta::load_staged_hashes(&keep.join(pristine_delta::STAGED_HASHES_NAME));
    let translated = package_files_at(manifest, &known);
    let ours: HashSet<_> = translated
        .iter()
        .map(String::as_str)
        .chain(
            delta
                .iter()
                .flat_map(|delta| delta.files.iter().map(|entry| entry.path.as_str())),
        )
        .map(|name| name.split('/').next().unwrap_or_default())
        .collect();
    let mut stuck: Vec<_> = listed
        .assets
        .iter()
        .filter(|(package, _)| ours.contains(package.as_str()))
        .collect();
    stuck.sort_by_key(|(package, _)| package.parse::<u64>().expect("Watchdog package is numeric"));
    if !stuck.is_empty() {
        let named = stuck
            .iter()
            .map(|(package, assets)| format!("{package} ({} assets)", assets.len()))
            .collect::<Vec<_>>()
            .join(", ");
        return Err(refusal(format!(
            "The game's update stopped on translated files: package {named}. Re-download the damaged files: the patcher deletes only those packages, then open the game, let it finish the update to the login screen, close it, and patch again."
        )).into());
    }
    Ok(claim)
}

pub(super) fn own(session: &Path) -> Result<(), PyError> {
    let marker = session.join("build-owner.json");
    if pyos::exists(&marker)? {
        return Err(refusal("An earlier build attempt requires explicit reset"));
    }
    for name in [
        "game",
        "out",
        "work",
        PRISTINE,
        "normal.apk",
        "control.json",
        HASHES,
        SESSION_DELTA,
    ] {
        if pyos::lexists(&session.join(name))? {
            return Err(refusal(
                "Build products already exist without this attempt ownership",
            ));
        }
    }
    let session = pyos::dumps(&pyos::path_value(session), Layout::Compact);
    let owner = format!(r#"{{"schema": 1, "session": {session}, "kind": "bridge-build"}}"#);
    pristine_delta::write_atomic(&marker, owner.as_bytes())
}

fn no_translation() -> PyError {
    refusal(format!(
        "This patcher has no record of a translation on this phone, so there is nothing to remove. {OTHER_PATCHER}"
    ))
}

fn restore<H: Host>(
    session: &Path,
    keep: &Path,
    manifest: &Value,
    host: &mut H,
) -> Result<Restored, H::Error> {
    let known = pristine_delta::load_staged_hashes(&keep.join(pristine_delta::STAGED_HASHES_NAME));
    let path = keep.join(pristine_delta::DELTA_NAME);
    if !pyos::is_file(&path)? {
        if !package_files_at(manifest, &known).is_empty() {
            return Err(refusal(format!(
                "This phone is already translated, and the patcher cannot rebuild its untranslated game files. {CLEAR_DATA}"
            )).into());
        }
        return Err(no_translation().into());
    }
    let delta = pristine_delta::read(&path)
        .map_err(|cause| host.damaged_delta(damaged_delta(&cause), cause))?;
    let copy = session.join(PRISTINE);
    if pyos::exists(&copy)? {
        return Err(refusal("Snapshot build requires a fresh session layout").into());
    }
    let translated = package_files_at(manifest, &known);
    let required: HashSet<&str> = delta
        .files
        .iter()
        .map(|entry| entry.path.as_str())
        .chain(translated.iter().map(String::as_str))
        .filter_map(|name| name.split('/').next())
        .collect();
    super::require_materialized_packages(manifest, required)?;
    let report = pristine_delta::rebuild(
        &session.join("snapshot/packages"),
        &delta,
        &copy,
        None,
        &mut |_| {},
    )?;
    let verdict = pristine_delta::layer_verdict(&translated, Some(&report), None);
    match verdict.kind {
        Layer::Stale => {
            let _ = fs::remove_dir_all(&copy);
            Err(no_translation().into())
        }
        Layer::Mixed => host.finish_mixed(&translated, &report, &delta),
        Layer::Uncovered => Err(mixed::uncovered(&verdict.names).into()),
        _ => Ok(Restored {
            files: report.rebuilt,
            hashes: delta
                .files
                .iter()
                .filter_map(|entry| Some((entry.path.clone(), entry.pristine_sha256.clone()?)))
                .collect(),
            already_pristine: report.pristine.len(),
            deleted: delta.files.iter().any(pristine_delta::FileEntry::created),
            asset_packages: Vec::new(),
            foreign_base: delta
                .info
                .get("foreign_base")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }),
    }
}

/// Stage pristine output and an empty pending delta. The snapshot and kept records are read-only.
pub fn stage<H: Host>(
    session: &Path,
    keep: &Path,
    manifest: &Value,
    host: &mut H,
) -> Result<Value, H::Error> {
    let output = session.join("out");
    let hash_path = session.join(HASHES);
    if pyos::exists(&output)? || pyos::exists(&hash_path)? {
        return Err(refusal("Removal requires a fresh session layout").into());
    }
    own(session)?;
    let redownload_done =
        check_update(&session.join("snapshot"), keep, manifest, |error, cause| {
            host.damaged_delta(error, cause)
        })?;
    let restored = restore(session, keep, manifest, host)?;
    if restored.deleted {
        return Err(refusal("Removing a package file the patch created is not supported").into());
    }
    if restored.files.is_empty() {
        return Err(refusal(
            "The game files are already untranslated; there is nothing to remove.",
        )
        .into());
    }
    let mut hashes = serde_json::Map::new();
    for name in &restored.files {
        let target = output.join(name);
        if let Some(parent) = target.parent() {
            pyos::mkdir(parent, true)?;
        }
        pyos::replace(&session.join(PRISTINE).join(name), &target)?;
        let hash = restored
            .hashes
            .get(name)
            .ok_or_else(|| PyError::key(name))?;
        hashes.insert(name.clone(), json!(hash));
    }
    let mut removed: Vec<_> = hashes.keys().cloned().collect();
    removed.sort();
    let mut summary = json!({
        "language": null, "counts": {}, "skipped_count": 0, "fit_only": false, "packages": [],
        "text_skipped": [], "graphics_skipped": [], "append_skipped": [], "cycle_assets": [],
        "removed": removed
    });
    pyos::write_text(
        &output.join("device_patch_summary.json"),
        &{
            if restored.foreign_base {
                summary["foreign_base"] = json!(true);
            }
            pyos::dumps(&summary, Layout::Indent2)
        },
    )?;
    pyos::write_text(
        &hash_path,
        &pyos::dumps(&Value::Object(hashes), Layout::Indent2),
    )?;
    let delta = Delta {
        files: Vec::new(),
        info: json!({"patcher": "android", "removed": true, "made": host.now()?}),
        assets: None,
        bodies: None,
    };
    pristine_delta::write(&delta, &session.join(SESSION_DELTA))?;
    summary["pristine"] = json!({
        "mode": "removed", "rebuilt": removed.len(), "already_pristine": restored.already_pristine,
        "restored": removed, "assets_restored": restored.asset_packages
    });
    if let Some(claim) = redownload_done {
        summary["redownload_done"] = claim;
    }
    Ok(summary)
}
