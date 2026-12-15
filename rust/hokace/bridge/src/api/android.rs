//! Dart-facing Android host entry points (paths only, no large byte arrays).

use std::path::Path;

use hokace_core::{
    android_engine, apk_preparation, axml,
    facade::{PatchAction, ProgressStep},
    mobile_snapshot::build_checkpoint,
    patch_summary, pyos,
};

use super::types::{BridgeError, BridgePatchAction, BridgeProgressStep};

/// Run Android engine codec and catalog preflight checks against `engine_dir`.
pub fn android_preflight(engine_dir: String) -> Result<String, BridgeError> {
    android_engine::preflight_typed(Path::new(&engine_dir))
        .map(|report| report.to_string())
        .map_err(|refusal| BridgeError {
            code: refusal.code().to_owned(),
            keys: Vec::new(),
            values: Vec::new(),
            detail: refusal.message().to_owned(),
        })
}

/// Check whether an APK's `AndroidManifest.xml` has `android:debuggable="true"`.
pub fn android_manifest_debuggable(apk_path: String) -> Result<bool, BridgeError> {
    let manifest = apk_preparation::apk_manifest(Path::new(&apk_path))
        .map_err(|e| BridgeError::from_py_error(&e))?;
    axml::is_debuggable(&manifest).map_err(|e| BridgeError {
        code: "engine".to_owned(),
        keys: Vec::new(),
        values: Vec::new(),
        detail: e.to_string(),
    })
}

/// Estimate the storage bytes needed for a Remove operation from `session_dir` and `keep_dir`.
pub fn android_removal_bytes(
    session_dir: String,
    keep_dir: Option<String>,
) -> Result<u64, BridgeError> {
    let keep = keep_dir
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(Path::new);
    let bytes = build_checkpoint::removal_bytes(Path::new(&session_dir), keep)
        .map_err(|e| BridgeError::from_py_error(&e))?;
    u64::try_from(bytes).map_err(|_| BridgeError {
        code: "invalid_input".to_owned(),
        keys: Vec::new(),
        values: Vec::new(),
        detail: format!("removal_bytes out of u64 range: {bytes}"),
    })
}

/// Compute the finalization plan JSON for a staged `result_dir`.
pub fn android_finalization_plan(result_dir: String, remove: bool) -> Result<String, BridgeError> {
    build_checkpoint::finalization_plan(Path::new(&result_dir), remove)
        .map(|plan| pyos::dumps(&plan, pyos::Layout::InlineSorted))
        .map_err(|e| BridgeError::from_py_error(&e))
}

/// Compute the four summary counters (`text_tables`, `applied_textures`, `skipped_tables`,
/// `skipped_textures`) from a `device_patch_summary.json` string.
#[flutter_rust_bridge::frb(sync)]
pub fn android_result_counts(summary_json: String) -> Result<String, BridgeError> {
    let parsed: serde_json::Value =
        serde_json::from_str(&summary_json).map_err(|error| BridgeError {
            code: "invalid_input".to_owned(),
            keys: Vec::new(),
            values: Vec::new(),
            detail: error.to_string(),
        })?;
    patch_summary::result_counts(&parsed)
        .map(|counts| counts.to_string())
        .map_err(|e| BridgeError::from_py_error(&e))
}

/// Advance the typed progress step state machine for an Android patcher action.
#[flutter_rust_bridge::frb(sync)]
pub fn android_progress_transition(
    action: BridgePatchAction,
    current: Option<BridgeProgressStep>,
    candidate: Option<BridgeProgressStep>,
    root: bool,
) -> Option<BridgeProgressStep> {
    ProgressStep::transition(
        PatchAction::from(action),
        current.map(ProgressStep::from),
        candidate.map(ProgressStep::from),
        root,
    )
    .map(BridgeProgressStep::from)
}
