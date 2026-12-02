//! Android staging attempts and checkpoint inspection and reuse.

use std::path::Path;
use std::{fs, io};

use serde_json::{Map, Value, json};

use super::{checkpoint_snapshot, final_manifest, removal, translation, verify_snapshot};
use crate::pristine_delta::{self, DELTA_NAME, STAGED_HASHES_NAME};
use crate::pyos::{self, Call, Layout};
use crate::run_artifacts as artifacts;
use crate::scan::{PyError, PyErrorDetail};

mod reset;
pub use reset::{clear_build, reset_attempt};
mod native_stage;
pub use native_stage::{MixedMeasurement, build_native};
mod storage;
pub use storage::{estimate_snapshot_build, removal_bytes};

const STAGE: &str = "staged";
const DELTA: &str = "pristine-delta.bin";
const HASHES: &str = "staged-hashes.json";
const SUMMARY: &str = "bridge-summary.json";
const METRICS: &str = "metrics.json";
const MANIFEST: &str = "final-manifest.json";
const PROVENANCE: &str = "reuse-provenance.json";

pub fn finalization_plan(result: &Path, remove: bool) -> Result<Value, PyError> {
    final_manifest::finalization_plan(result, remove)
}

/// Publish the kept records after the device coordinator verifies the installation.
pub fn keep_delta(result: &Path, keep: &Path) -> Result<Value, PyError> {
    let delta = pristine_delta::read(&result.join(DELTA))?;
    if pyos::exists(&result.join(SUMMARY))? {
        let remove = if pyos::exists(&result.join(artifacts::RECEIPT_NAME))? {
            let receipt = artifacts::verify_receipt(result, None, None, Some(STAGE))?;
            receipt["identity"]["request"]["action"] == "remove"
        } else {
            delta.info["removed"] == true
        };
        final_manifest::verify(result, remove)?;
    }
    let claim = final_manifest::redownload_done(result)?;
    let marker = keep.join(removal::REDOWNLOAD);
    let drop_marker =
        !claim.is_null() && pyos::is_file(&marker)? && artifacts::file_identity(&marker)? == claim;

    pristine_delta::record_staged_hashes(&keep.join(STAGED_HASHES_NAME), delta.staged_hashes())?;
    unlink_if_present(&keep.join(translation::RESTORE_REFUSED))?;
    let kept_delta = keep.join(DELTA_NAME);
    if delta.files.is_empty() {
        unlink_if_present(&kept_delta)?;
    } else {
        pristine_delta::write(&delta, &kept_delta)?;
    }
    if drop_marker && pyos::is_file(&marker)? && artifacts::file_identity(&marker)? == claim {
        unlink_if_present(&marker)?;
    }
    Ok(json!({"files": delta.files.len(), "bytes": delta.range_bytes()}))
}

fn unlink_if_present(path: &Path) -> Result<(), PyError> {
    match pyos::unlink(path) {
        Err(error) if error.class == "FileNotFoundError" => Ok(()),
        result => result,
    }
}

pub struct Inputs<'a> {
    pub engine: &'a Path,
    pub session: &'a Path,
    pub keep: Option<&'a Path>,
    pub apk: &'a Path,
    pub run_id: &'a str,
    pub identity: &'a Value,
}

pub struct Request<'a> {
    pub inputs: Inputs<'a>,
    pub apk_sha256: &'a str,
    pub language: &'a str,
    pub remove: bool,
}

pub trait Host {
    type Error: From<PyError>;

    fn damaged_delta(&self, error: PyError, cause: PyError) -> Self::Error;
    fn stage(
        &mut self,
        scratch: &Path,
        snapshot: &Value,
        delta: &Value,
    ) -> Result<Value, Self::Error>;
    fn elapsed(&mut self) -> Result<f64, Self::Error>;
}

fn refusal(message: &str) -> PyError {
    PyError::new("PatchError", message)
}

pub(super) fn delta_identity<E: From<PyError>>(
    keep: Option<&Path>,
    damaged: impl Fn(PyError, PyError) -> E,
) -> Result<Value, E> {
    let Some(keep) = keep else {
        return Ok(Value::Null);
    };
    let present = removal::read_kept_delta(keep)
        .map_err(|cause| {
            if cause.class == "DeltaError" {
                damaged(removal::damaged_delta(&cause), cause)
            } else {
                cause.into()
            }
        })?
        .is_some();
    let files = pristine_delta::knowledge_identity(
        keep,
        &[
            DELTA_NAME,
            STAGED_HASHES_NAME,
            "restore-refused.json",
            removal::REDOWNLOAD,
        ],
    )?;
    Ok(json!({"files": files, "present": present}))
}

fn snapshot_files(snapshot: &Value) -> Value {
    let files = snapshot["files"]
        .as_object()
        .expect("verified snapshot files")
        .iter()
        .map(|(name, item)| {
            (
                name.clone(),
                json!({"size": item["bytes"], "sha256": item["sha256"]}),
            )
        })
        .collect();
    Value::Object(files)
}

pub struct IdentityEvidence<'a> {
    pub target: &'a str,
    pub request: &'a str,
    pub current_files: &'a str,
    pub readiness: &'a str,
    pub prepared_apks: &'a str,
    pub producer: &'a str,
}

fn decode_evidence(text: &str) -> Result<Value, PyError> {
    serde_json::from_str(text).map_err(|error| {
        let message = crate::pyjson::decode_error(text).unwrap_or_else(|| error.to_string());
        PyError::new("JSONDecodeError", message).with_detail(PyErrorDetail::Json(text.to_owned()))
    })
}

fn engine_key(engine: &Path) -> Result<String, PyError> {
    artifacts::identity_key(&artifacts::tree_manifest(engine, &[])?)
}

/// Bind a verified snapshot to the coordinator's independently measured inputs.
pub fn measure_identity<E: From<PyError>>(
    engine: &Path,
    session: &Path,
    normal_apk: &Path,
    keep: Option<&Path>,
    evidence: &IdentityEvidence<'_>,
    damaged: impl Fn(PyError, PyError) -> E,
) -> Result<Value, E> {
    let snapshot = verify_snapshot(&session.join("snapshot"))?;
    let files = snapshot_files(&snapshot);
    if files != decode_evidence(evidence.current_files)? {
        return Err(refusal("Snapshot differs from current measured game files").into());
    }
    let producer = decode_evidence(evidence.producer)?;
    if producer.is_null() {
        return Ok(json!({"reusable": false, "identity": null}));
    }
    let key = engine_key(engine)?;
    let field = pyos::subscript;
    if field(&producer, "kind")? != "android"
        || field(
            field(field(&producer, "components")?, "engine")?,
            "files_key",
        )? != key.as_str()
    {
        return Err(artifacts::artifact("Current engine differs from producer evidence").into());
    }
    let request = decode_evidence(evidence.request)?;
    let action = field(&request, "action")?;
    if action.is_array() || action.is_object() {
        return Err(PyError::new(
            "TypeError",
            format!("unhashable type: '{}'", pyos::type_name(action)),
        )
        .into());
    }
    if !matches!(action.as_str(), Some("translate" | "remove"))
        || pyos::truthy(field(&request, "options")?)
    {
        return Err(
            refusal("Bridge checkpoints require ordinary default translation or Remove").into(),
        );
    }
    let prepared = decode_evidence(evidence.prepared_apks)?;
    if !prepared.as_object().is_some_and(|value| !value.is_empty()) {
        return Err(
            refusal("Complete independently verified prepared APK evidence is required").into(),
        );
    }
    let identity = artifacts::make_input_identity(artifacts::Inputs {
        target: decode_evidence(evidence.target)?,
        request,
        game: json!({"files": files, "readiness": decode_evidence(evidence.readiness)?}),
        apks: json!({"normal": artifacts::file_identity(normal_apk)?, "prepared": prepared}),
        delta: delta_identity(keep, damaged)?,
        translation: json!({"engine_files_key": key}),
        producer,
    })?;
    Ok(json!({"reusable": true, "identity": identity}))
}

fn check_identity(
    inputs: &Inputs<'_>,
    snapshot: &Value,
    apk: &Value,
    delta: &Value,
) -> Result<(), PyError> {
    let identity = inputs.identity;
    artifacts::check_input(identity)?;
    if identity["game"]["files"] != snapshot_files(snapshot) {
        return Err(artifacts::artifact("Snapshot source identity changed"));
    }
    let engine = engine_key(inputs.engine)?;
    if identity["producer"]["kind"] != "android"
        || identity["producer"]["components"]["engine"]["files_key"] != engine
        || identity["translation"] != json!({"engine_files_key": engine})
    {
        return Err(artifacts::artifact("Engine identity changed"));
    }
    let normal = identity["apks"]
        .as_object()
        .ok_or_else(|| PyError::new("TypeError", "'NoneType' object is not subscriptable"))?
        .get("normal")
        .ok_or_else(|| PyError::key("normal"))?;
    if normal != apk {
        return Err(artifacts::artifact("Pinned normal APK changed"));
    }
    if &identity["delta"] != delta {
        return Err(artifacts::artifact("Kept pristine delta identity changed"));
    }
    let saved = &identity["request"];
    if !matches!(saved["action"].as_str(), Some("translate" | "remove"))
        || pyos::truthy(&saved["options"])
    {
        return Err(artifacts::artifact("Unsupported checkpoint action/options"));
    }
    Ok(())
}

fn create_dir(path: &Path) -> Result<(), PyError> {
    fs::create_dir(path).map_err(|error| pyos::os_error(&error, Call::Win, &[path]))
}

pub fn begin_snapshot_attempt(session: &Path, run_id: &str) -> Result<Value, PyError> {
    let parent = session.join("snapshot-attempts");
    pyos::mkdir(&parent, true)?;
    let attempt = artifacts::create_attempt(&parent, run_id, "snapshot")?;
    Ok(json!({
        "attempt": attempt.file_name().and_then(|name| name.to_str()),
        "destination": pyos::path_value(&attempt.join("snapshot"))
    }))
}

fn result_record(attempt: &Path, result: &Path, summary: Value, receipt: Value) -> Value {
    json!({
        "attempt": attempt.file_name().and_then(|name| name.to_str()),
        "result_root": result, "output_root": result.join("out"),
        "hashes_path": result.join(HASHES), "delta_path": result.join(DELTA),
        "summary": summary, "receipt": receipt, "reusable": !receipt.is_null()
    })
}

fn publish(result: &Path, inputs: &Inputs<'_>, remove: bool) -> Result<Value, PyError> {
    let references = json!({
        "summary": SUMMARY, "manifest": MANIFEST, "delta": if remove { None } else { Some(DELTA) }
    });
    artifacts::publish_receipt(
        result,
        inputs.identity,
        inputs.run_id,
        STAGE,
        Some(&references),
        None,
        None,
    )
}

fn link_snapshot(source: &Path, link: &Path) -> Result<(), PyError> {
    #[cfg(unix)]
    use std::os::unix::fs::symlink as symlink_dir;
    #[cfg(windows)]
    use std::os::windows::fs::symlink_dir;
    symlink_dir(source, link).map_err(|error| pyos::os_error(&error, Call::Win, &[source, link]))
}

/// Create a private staging attempt and publish its receipt only after a second input audit.
pub fn build<H: Host>(request: &Request<'_>, host: &mut H) -> Result<Value, H::Error> {
    let inputs = &request.inputs;
    let snapshot = inputs.session.join("snapshot");
    let identified = !inputs.identity.is_null();
    let snapshot_before = if identified {
        checkpoint_snapshot(&snapshot, inputs.identity, inputs.run_id, false)?.1
    } else {
        verify_snapshot(&snapshot)?
    };
    let delta_before =
        delta_identity(inputs.keep, |error, cause| host.damaged_delta(error, cause))?;
    let apk_before = artifacts::file_identity(inputs.apk)?;
    if identified {
        check_identity(inputs, &snapshot_before, &apk_before, &delta_before)?;
        let action = if request.remove {
            "remove"
        } else {
            "translate"
        };
        let saved = &inputs.identity["request"];
        if saved["action"] != action || saved["language"] != request.language {
            return Err(refusal("Build action/language differs from saved inputs").into());
        }
    }
    if apk_before["sha256"] != request.apk_sha256 {
        return Err(refusal("Pinned normal APK differs").into());
    }
    let parent = inputs.session.join("build-attempts");
    pyos::mkdir(&parent, true)?;
    let attempt = artifacts::create_attempt(&parent, inputs.run_id, STAGE)?;
    let scratch = attempt.join("scratch");
    create_dir(&scratch)?;
    link_snapshot(&snapshot, &scratch.join("snapshot"))?;
    let summary = host.stage(&scratch, &snapshot_before, &delta_before)?;

    let result = attempt.join("result");
    create_dir(&result)?;
    pyos::replace(&scratch.join("out"), &result.join("out"))?;
    for name in [HASHES, DELTA, METRICS] {
        let source = scratch.join(name);
        if pyos::exists(&source)? {
            pyos::replace(&source, &result.join(name))?;
        }
    }
    pyos::write_text(
        &result.join(SUMMARY),
        &pyos::dumps(&summary, Layout::Indent2),
    )?;
    let metrics = json!({"elapsed_seconds": host.elapsed()?});
    pyos::write_text(
        &result.join(METRICS),
        &pyos::dumps(&metrics, Layout::Inline),
    )?;
    final_manifest::write(&result, request.remove)?;

    let snapshot_after = verify_snapshot(&snapshot)?;
    let delta_after = delta_identity(inputs.keep, |error, cause| host.damaged_delta(error, cause))?;
    let apk_after = artifacts::file_identity(inputs.apk)?;
    if snapshot_before != snapshot_after || delta_before != delta_after || apk_before != apk_after {
        return Err(refusal("Snapshot, kept delta or pinned APK changed during build").into());
    }
    let mut receipt = Value::Null;
    if identified {
        check_identity(inputs, &snapshot_after, &apk_after, &delta_after)?;
        let hashes = artifacts::read_record(&result.join(HASHES))?;
        if pyos::truthy(&hashes) || request.remove {
            receipt = publish(&result, inputs, request.remove)?;
        }
    }
    Ok(result_record(&attempt, &result, summary, receipt))
}

fn audit<E: From<PyError>>(
    inputs: &Inputs<'_>,
    damaged: fn(PyError, PyError) -> E,
) -> Result<(), E> {
    let snapshot = verify_snapshot(&inputs.session.join("snapshot"))?;
    let apk = artifacts::file_identity(inputs.apk)?;
    let delta = delta_identity(inputs.keep, damaged)?;
    Ok(check_identity(inputs, &snapshot, &apk, &delta)?)
}

/// Verify a completed attempt against the current inputs and return its existing output.
pub fn inspect<E: From<PyError>>(
    inputs: &Inputs<'_>,
    attempt_id: &str,
    damaged: fn(PyError, PyError) -> E,
) -> Result<Value, E> {
    audit(inputs, damaged)?;
    checkpoint_snapshot(
        &inputs.session.join("snapshot"),
        inputs.identity,
        inputs.run_id,
        false,
    )?;
    let attempt = owned_attempt(inputs.session, attempt_id, inputs.run_id, STAGE)?;
    let result = attempt.join("result");
    let receipt = artifacts::verify_receipt(&result, Some(inputs.identity), None, Some(STAGE))?;
    if receipt["run_id"] != inputs.run_id {
        return Err(refusal("Build receipt owner differs").into());
    }
    final_manifest::verify(&result, inputs.identity["request"]["action"] == "remove")?;
    let summary = artifacts::read_record(&result.join(SUMMARY))?;
    Ok(result_record(&attempt, &result, summary, receipt))
}

fn owned_attempt(
    session: &Path,
    attempt_id: &str,
    run_id: &str,
    stage: &str,
) -> Result<std::path::PathBuf, PyError> {
    if !crate::patch_session::is_uuid(&json!(attempt_id)) {
        let hex = attempt_id
            .replace("urn:", "")
            .replace("uuid:", "")
            .trim_matches(['{', '}'])
            .replace('-', "");
        if hex.chars().count() != 32 {
            return Err(PyError::value("badly formed hexadecimal UUID string"));
        }
        if !hex.chars().all(|digit| digit.is_ascii_hexdigit()) {
            return Err(PyError::value(&format!(
                "invalid literal for int() with base 16: {}",
                crate::catalog::py_repr(&hex)
            )));
        }
        return Err(artifacts::artifact("Invalid attempt id"));
    }
    let parent = if stage == STAGE {
        "build-attempts"
    } else {
        "snapshot-attempts"
    };
    let attempt = session.join(parent).join(attempt_id);
    let owner = artifacts::read_record(&attempt.join("attempt-owner.json"))?;
    if owner != json!({"schema": 1, "run_id": run_id, "stage": stage}) {
        return Err(artifacts::artifact("Attempt owner differs"));
    }
    Ok(attempt)
}

fn copy_file(source: &Path, target: &Path) -> Result<(), PyError> {
    let mut source_file =
        fs::File::open(source).map_err(|error| pyos::os_error(&error, Call::Crt, &[source]))?;
    let mut output = fs::File::create_new(target)
        .map_err(|error| pyos::os_error(&error, Call::Crt, &[target]))?;
    io::copy(&mut source_file, &mut output)
        .and_then(|_| output.sync_all())
        .map_err(|error| pyos::os_error(&error, Call::Crt, &[target]))?;
    Ok(())
}

/// Copy audited files under a new owner and publish only after verifying the copy and both inputs.
pub fn copy_completed<E: From<PyError>>(
    inputs: &Inputs<'_>,
    prior: &Path,
    completion_sha256: &str,
    damaged: fn(PyError, PyError) -> E,
) -> Result<Value, E> {
    audit(inputs, damaged)?;
    let previous = artifacts::verify_receipt(prior, None, None, Some(STAGE))?;
    let old = &previous["identity"];
    let identity = inputs.identity;
    for name in ["target", "request", "translation", "producer"] {
        if old[name] != identity[name] {
            return Err(
                artifacts::artifact(&format!("Completed build inputs changed: {name}")).into(),
            );
        }
    }
    let readiness = |record: &Value| -> Map<String, Value> {
        record["game"]
            .as_object()
            .expect("validated game identity")
            .iter()
            .filter(|(key, _)| key.as_str() != "files")
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    };
    if readiness(old) != readiness(identity) {
        return Err(artifacts::artifact("Completed build readiness evidence changed").into());
    }
    if old["apks"]["normal"] != artifacts::file_identity(inputs.apk)? {
        return Err(artifacts::artifact("Completed build prime APK changed").into());
    }
    let old_session = prior.ancestors().nth(3).unwrap_or(prior);
    if snapshot_files(&verify_snapshot(&old_session.join("snapshot"))?) != old["game"]["files"] {
        return Err(artifacts::artifact("Completed build original source changed").into());
    }
    let remove = identity["request"]["action"] == "remove";
    final_manifest::verify(prior, remove)?;

    let parent = inputs.session.join("build-attempts");
    pyos::mkdir(&parent, true)?;
    let attempt = artifacts::create_attempt(&parent, inputs.run_id, STAGE)?;
    let result = attempt.join("result");
    create_dir(&result)?;
    for (name, expected) in previous["artifacts"]
        .as_object()
        .expect("verified artifact manifest")
    {
        if matches!(name.as_str(), MANIFEST | PROVENANCE) {
            continue;
        }
        let target = result.join(name);
        pyos::mkdir(target.parent().expect("artifact parent"), true)?;
        copy_file(&prior.join(name), &target)?;
        if artifacts::file_identity(&target)? != *expected {
            return Err(artifacts::artifact("Completed build artifact changed during copy").into());
        }
    }
    let summary_identity = &previous["artifacts"][SUMMARY];
    let provenance = json!({
        "schema": 1, "kind": "completed-install-output-copy", "run_id": previous["run_id"],
        "input_key": previous["input_key"], "completion_sha256": completion_sha256,
        "summary": {"size": summary_identity["size"], "sha256": summary_identity["sha256"]}
    });
    pyos::write_text(
        &result.join(PROVENANCE),
        &pyos::dumps(&provenance, Layout::Inline),
    )?;
    final_manifest::write(&result, remove)?;
    audit(inputs, damaged)?;
    let prior_after = artifacts::verify_receipt(
        prior,
        None,
        Some(&artifacts::identity_key(old)?),
        Some(STAGE),
    )?;
    if prior_after != previous {
        return Err(artifacts::artifact("Completed build receipt changed during copy").into());
    }
    let receipt = publish(&result, inputs, remove)?;
    let summary = artifacts::read_record(&result.join(SUMMARY))?;
    Ok(result_record(&attempt, &result, summary, receipt))
}
