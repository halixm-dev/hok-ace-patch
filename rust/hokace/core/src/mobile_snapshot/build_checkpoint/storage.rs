//! Storage estimates before an Android checkpoint may create its build attempt.

use std::path::Path;

use serde_json::{Value, json};

use crate::{
    build_storage, languages,
    mobile_snapshot::{read_manifest, removal},
    pyos,
    scan::PyError,
};

use super::refusal;

fn kept_copy_bytes(keep: Option<&Path>, manifest: &Value) -> Result<i128, PyError> {
    let delta = keep
        .map(removal::read_kept_delta)
        .transpose()
        .map_err(|error| {
            if error.class == "DeltaError" {
                removal::damaged_delta(&error)
            } else {
                error
            }
        })?
        .flatten();
    build_storage::pristine_copy_bytes(delta.as_ref(), Some(manifest))
}

/// Measure how much space is needed to build from the retained snapshot.
pub fn estimate_snapshot_build(
    engine: &Path,
    session: &Path,
    apk: &Path,
    language: &str,
    keep: Option<&Path>,
) -> Result<Value, PyError> {
    let language =
        languages::get(language).map_err(|message| PyError::new("PatchError", message))?;
    let catalog = engine.join(language.catalog);
    if !pyos::is_file(&catalog.join("catalog.json.gz"))? {
        return Err(refusal(&format!(
            "The {} catalog is missing from the engine",
            language.name
        )));
    }
    let snapshot = session.join("snapshot");
    let manifest = read_manifest(&snapshot)?;
    let packages = snapshot.join("packages");
    removal::refuse_unfinished_download(&packages, &manifest)?;
    let copy = kept_copy_bytes(keep, &manifest)?;
    build_storage::estimate(
        &packages,
        &catalog,
        apk,
        &manifest,
        Some(session),
        &json!(u64::try_from(copy).ok()),
    )
}

/// Measure only the pristine files needed for Remove.
pub fn removal_bytes(session: &Path, keep: Option<&Path>) -> Result<i128, PyError> {
    let manifest = read_manifest(&session.join("snapshot"))?;
    kept_copy_bytes(keep, &manifest)
}
