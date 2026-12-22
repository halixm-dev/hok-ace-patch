//! Python entry point for the mobile pipeline: `build_device_patch.build_patch` on the Rust core,
//! with the runtime's in-place stager ported too (`unity_package_installer::RuntimeStager`).
//!
//! The run gives up the GIL and takes it back only to call `log`, so the GUI's thread keeps
//! running. The first exception `log` raises is kept and raised once the run returns; later lines
//! are dropped, as Python would have stopped at the first.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use hokace_core::apk_preparation::android as android_apk;
use hokace_core::build_device_patch::{Options, build_patch};
use hokace_core::catalog_supplement::Supplement;
use hokace_core::mobile_snapshot::build_checkpoint::MixedMeasurement;
use hokace_core::mobile_snapshot::mixed::cache;
use hokace_core::mobile_snapshot::{
    build_checkpoint, mixed, redownload, removal, scratch, translation,
};
use hokace_core::pristine_delta::{self, Delta, RebuildReport};
use hokace_core::scan::PyError;
use hokace_core::unity_package_installer::RuntimeStager;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict, PyType};
use serde_json::Value;

use crate::errors::python_error;

type MixedReport = (Vec<String>, Vec<(String, String)>);
type MixedHost = (PathBuf, Option<Py<PyAny>>);
static MIXED_CACHE: LazyLock<cache::Cache> = LazyLock::new(cache::Cache::default);

struct JavaSigner {
    object: Py<PyAny>,
    error: Option<PyErr>,
}

impl JavaSigner {
    fn call(&mut self, method: &str, payload: Option<&[u8]>) -> Result<Vec<u8>, PyError> {
        let result = Python::attach(|py| {
            let object = self.object.bind(py);
            let value = if let Some(data) = payload {
                object.call_method1(method, (PyBytes::new(py, data),))?
            } else {
                object.call_method0(method)?
            };
            let bytes = py.import("builtins")?.getattr("bytes")?.call1((value,))?;
            bytes.extract()
        });
        result.map_err(|error| {
            self.error.get_or_insert(error);
            PyError::new("RuntimeError", "Android APK signer failed")
        })
    }
}

impl android_apk::Signer for JavaSigner {
    fn certificate_der(&mut self) -> Result<Vec<u8>, PyError> {
        self.call("getCertificateDer", None)
    }

    fn public_key_der(&mut self) -> Result<Vec<u8>, PyError> {
        self.call("getPublicKeyDer", None)
    }

    fn sign(&mut self, data: &[u8]) -> Result<Vec<u8>, PyError> {
        self.call("sign", Some(data))
    }
}

fn run_android_signer(
    py: Python<'_>,
    signer: Py<PyAny>,
    operation: impl FnOnce(&mut JavaSigner) -> Result<Value, PyError> + Send,
) -> PyResult<String> {
    let mut signer = JavaSigner {
        object: signer,
        error: None,
    };
    let result = py.detach(|| operation(&mut signer));
    if let Some(error) = signer.error {
        return Err(error);
    }
    result
        .map(|value| value.to_string())
        .map_err(|error| bridge_error(py, error.into()))
}

#[pyfunction]
pub(crate) fn mobile_sign_with_java(
    py: Python<'_>,
    source: PathBuf,
    target: PathBuf,
    signer: Py<PyAny>,
) -> PyResult<String> {
    run_android_signer(py, signer, |signer| {
        android_apk::sign(&source, &target, signer)
    })
}

#[pyfunction]
pub(crate) fn mobile_prepare_game_apks(
    py: Python<'_>,
    engine: PathBuf,
    source: PathBuf,
    destination: PathBuf,
    signer: Py<PyAny>,
) -> PyResult<String> {
    run_android_signer(py, signer, |signer| {
        android_apk::prepare(&engine, &source, &destination, signer)
    })
}

fn confirm_mixed(
    inputs: &cache::Inputs<'_>,
    translated: &[String],
    report: &RebuildReport,
    measured: &mut Option<MixedMeasurement>,
) -> Result<mixed::Decision, PyError> {
    let (decision, stats) = MIXED_CACHE.decide(inputs, report, false)?;
    *measured = Some((stats, decision.restores, decision.copied_bytes));
    decision.confirm(translated, report)?;
    Ok(decision)
}

fn publish_mixed(py: Python<'_>, measured: Option<MixedMeasurement>) -> PyResult<()> {
    if let Some((stats, restores, copied_bytes)) = measured {
        py.import("android_bridge")?
            .getattr("_record_native_mixed")?
            .call1((stats.json().to_string(), restores, copied_bytes))?;
    }
    Ok(())
}

#[pyfunction]
#[pyo3(signature = (engine, session, keep, plan_root, review))]
pub(crate) fn mobile_plan_redownload(
    py: Python<'_>,
    engine: PathBuf,
    session: PathBuf,
    keep: PathBuf,
    plan_root: Option<PathBuf>,
    review: bool,
) -> PyResult<String> {
    let mut measured = None;
    let result = py.detach(|| {
        let (summary, manifest) = redownload::plan(
            &engine,
            &session,
            &keep,
            plan_root.as_deref(),
            &MIXED_CACHE,
            &mut measured,
            BridgeError::CausedPatch,
        )?;
        if review {
            redownload::review(&summary, &manifest, &keep, BridgeError::CausedPatch)
        } else {
            Ok(summary)
        }
    });
    publish_mixed(py, measured)?;
    result
        .map(|result| result.to_string())
        .map_err(|error| bridge_error(py, error))
}

#[pyfunction]
pub(crate) fn mobile_redownload_evidence(py: Python<'_>, keep: PathBuf) -> PyResult<String> {
    py.detach(|| redownload::evidence(&keep, BridgeError::CausedPatch))
        .map(|result| result.to_string())
        .map_err(|error| bridge_error(py, error))
}

#[pyfunction]
#[pyo3(signature = (session, keep, plan_root))]
pub(crate) fn mobile_keep_redownload(
    py: Python<'_>,
    session: PathBuf,
    keep: PathBuf,
    plan_root: Option<PathBuf>,
) -> PyResult<String> {
    py.detach(|| redownload::remember(&session, &keep, plan_root.as_deref()))
        .map(|result| result.to_string())
        .map_err(|error| bridge_error(py, error.into()))
}

#[pyfunction]
pub(crate) fn mobile_own_translation(py: Python<'_>, session: PathBuf) -> PyResult<()> {
    py.detach(|| translation::own(&session))
        .map_err(|error| bridge_error(py, error.into()))
}

#[pyfunction]
pub(crate) fn mobile_restore_translation(
    py: Python<'_>,
    session: PathBuf,
    keep: PathBuf,
    manifest: &str,
    mixed_host: MixedHost,
) -> PyResult<(String, Option<String>)> {
    let manifest = parse_host_json(manifest)?;
    let (engine, fallback) = mixed_host;
    let inputs = cache::Inputs {
        engine: Some(&engine),
        session: &session,
        keep: &keep,
        manifest: Some(&manifest),
    };
    let mut measured = None;
    let result = py.detach(|| {
        translation::restore(
            &session,
            &keep,
            &manifest,
            BridgeError::CausedPatch,
            |translated, report| {
                let Some(finish_mixed) = fallback else {
                    let decision = confirm_mixed(&inputs, translated, report, &mut measured)?;
                    return Ok((decision.accepted, decision.taken));
                };
                Python::attach(|py| {
                    let unmatched = PyDict::new(py);
                    for (name, reason) in &report.unmatched {
                        unmatched.set_item(name, reason)?;
                    }
                    type PackageHashes = Vec<(String, Vec<(String, String)>)>;
                    let (replaced, taken): (Vec<String>, PackageHashes) = finish_mixed
                        .bind(py)
                        .call1((
                            translated.to_vec(),
                            &report.rebuilt,
                            &report.pristine,
                            unmatched,
                        ))?
                        .extract()?;
                    let taken = taken
                        .into_iter()
                        .map(|(package, files)| (package, files.into_iter().collect()))
                        .collect();
                    Ok((replaced, taken))
                })
            },
        )
    });
    publish_mixed(py, measured)?;
    result
        .map(|(restored, claim)| (restored.to_string(), claim.map(|record| record.to_string())))
        .map_err(|error| bridge_error(py, error))
}

#[pyfunction]
pub(crate) fn mobile_prepare_translation(
    py: Python<'_>,
    session: PathBuf,
    apk: PathBuf,
    apk_sha256: &str,
    manifest: &str,
    restored: &str,
) -> PyResult<()> {
    let manifest = parse_host_json(manifest)?;
    let restored = parse_host_json(restored)?;
    py.detach(|| translation::prepare(&session, &apk, apk_sha256, &manifest, &restored))
        .map_err(|error| bridge_error(py, error.into()))
}

#[pyfunction]
pub(crate) fn mobile_finish_translation(
    py: Python<'_>,
    session: PathBuf,
    keep: PathBuf,
    stage: (&str, &str, &str),
    language: &str,
    made: &str,
) -> PyResult<String> {
    let (summary, restored, redownload_done) = stage;
    let summary = parse_host_json(summary)?;
    let restored = parse_host_json(restored)?;
    let redownload_done = parse_host_json(redownload_done)?;
    py.detach(|| {
        translation::finish(
            &session,
            &keep,
            summary,
            &restored,
            &redownload_done,
            language,
            made,
        )
    })
    .map(|summary| summary.to_string())
    .map_err(|error| bridge_error(py, error.into()))
}

#[pyfunction]
#[pyo3(signature = (session, catalog, supplement, trusted=None))]
pub(crate) fn mobile_build_scratch(
    py: Python<'_>,
    session: PathBuf,
    catalog: PathBuf,
    supplement: PathBuf,
    trusted: Option<PathBuf>,
) -> PyResult<String> {
    py.detach(|| scratch::build(&session, &catalog, &supplement, trusted.as_deref()))
        .map(|summary| summary.to_string())
        .map_err(|error| bridge_error(py, error.into()))
}

#[pyfunction]
pub(crate) fn mobile_fresh_checkpoint_delta(
    py: Python<'_>,
    session: PathBuf,
    summary: &str,
    language: &str,
) -> PyResult<()> {
    let summary = parse_host_json(summary)?;
    py.detach(|| scratch::fresh_checkpoint_delta(&session, &summary, language))
        .map_err(|error| bridge_error(py, error.into()))
}

#[pyfunction]
pub(crate) fn mobile_clear_mixed_cache() {
    MIXED_CACHE.clear();
}

#[pyfunction]
pub(crate) fn mobile_mixed_evidence(
    py: Python<'_>,
    engine: PathBuf,
    session: PathBuf,
    keep: PathBuf,
    manifest: &str,
) -> PyResult<(Option<String>, u64)> {
    let manifest = parse_host_json(manifest)?;
    Ok(py.detach(|| {
        let inputs = cache::Inputs {
            engine: Some(&engine),
            session: &session,
            keep: &keep,
            manifest: Some(&manifest),
        };
        let mut bytes = 0;
        let evidence = inputs.evidence(&mut bytes);
        (evidence.map(|record| record.to_string()), bytes)
    }))
}

fn mixed_report(report: MixedReport) -> PyResult<RebuildReport> {
    let (rebuilt, unmatched) = report;
    let unmatched = unmatched
        .into_iter()
        .map(|(name, state)| {
            let state = match state.as_str() {
                pristine_delta::MISSING => pristine_delta::MISSING,
                pristine_delta::CHANGED => pristine_delta::CHANGED,
                _ => return Err(PyValueError::new_err("Invalid mixed package state")),
            };
            Ok((name, state))
        })
        .collect::<PyResult<_>>()?;
    Ok(RebuildReport {
        rebuilt,
        unmatched,
        ..Default::default()
    })
}

#[pyfunction]
pub(crate) fn mobile_decide_mixed(
    py: Python<'_>,
    packages: PathBuf,
    target: PathBuf,
    delta_path: PathBuf,
    files: Vec<String>,
    report: MixedReport,
    text_refusals: Vec<String>,
) -> PyResult<String> {
    let report = mixed_report(report)?;
    py.detach(|| {
        let mut delta = pristine_delta::read(&delta_path)?;
        let files: std::collections::HashSet<_> = files.iter().map(String::as_str).collect();
        delta
            .files
            .retain(|entry| files.contains(entry.path.as_str()));
        mixed::decide(&packages, &target, &delta, &report, &text_refusals)
    })
    .map(|decision| decision.to_json().to_string())
    .map_err(|err| python_error(py, err))
}

#[pyfunction]
pub(crate) fn mobile_cached_mixed(
    py: Python<'_>,
    roots: (Option<PathBuf>, PathBuf, PathBuf),
    manifest: Option<&str>,
    report: (MixedReport, Vec<String>),
    re_download: bool,
) -> PyResult<(String, String)> {
    let (engine, session, keep) = roots;
    let manifest = manifest.map(parse_host_json).transpose()?;
    let mut rebuild = mixed_report(report.0)?;
    rebuild.pristine = report.1;
    py.detach(|| {
        let inputs = cache::Inputs {
            engine: engine.as_deref(),
            session: &session,
            keep: &keep,
            manifest: manifest.as_ref(),
        };
        MIXED_CACHE.decide(&inputs, &rebuild, re_download)
    })
    .map(|(decision, stats)| (decision.to_json().to_string(), stats.json().to_string()))
    .map_err(|error| bridge_error(py, error.into()))
}

enum BridgeError {
    Core(PyError),
    CausedPatch(PyError, PyError),
    Callback(PyErr),
}

impl From<PyError> for BridgeError {
    fn from(error: PyError) -> Self {
        Self::Core(error)
    }
}

impl From<PyErr> for BridgeError {
    fn from(error: PyErr) -> Self {
        Self::Callback(error)
    }
}

struct RemovalHost<'a> {
    fallback: Option<Py<PyAny>>,
    inputs: cache::Inputs<'a>,
    measured: Option<MixedMeasurement>,
    now: Py<PyAny>,
}

impl removal::Host for RemovalHost<'_> {
    type Error = BridgeError;

    fn damaged_delta(&self, error: PyError, cause: PyError) -> Self::Error {
        BridgeError::CausedPatch(error, cause)
    }

    fn finish_mixed(
        &mut self,
        translated: &[String],
        report: &RebuildReport,
        delta: &Delta,
    ) -> Result<removal::Restored, Self::Error> {
        let Some(finish_mixed) = &self.fallback else {
            let decision = confirm_mixed(&self.inputs, translated, report, &mut self.measured)?;
            let manifest = self.inputs.manifest.expect("verified removal manifest");
            return Ok(removal::Restored::from_mixed(
                manifest, delta, report, decision,
            )?);
        };
        Python::attach(|py| {
            let unmatched = PyDict::new(py);
            for (name, reason) in &report.unmatched {
                unmatched.set_item(name, reason)?;
            }
            let (files, hashes, already_pristine, deleted, asset_packages) = finish_mixed
                .bind(py)
                .call1((
                    translated.to_vec(),
                    &report.rebuilt,
                    &report.pristine,
                    unmatched,
                ))?
                .extract()?;
            Ok(removal::Restored {
                files,
                hashes,
                already_pristine,
                deleted,
                asset_packages,
                foreign_base: false,
            })
        })
    }

    fn now(&mut self) -> Result<String, Self::Error> {
        Ok(Python::attach(|py| self.now.bind(py).call0()?.extract())?)
    }
}

fn bridge_error(py: Python<'_>, error: BridgeError) -> PyErr {
    match error {
        BridgeError::Core(error) if error.class == "PatchError" => {
            named_error(py, "android_bridge", "PatchError", error.message)
        }
        BridgeError::Core(error) if error.class == "ArtifactError" => {
            named_error(py, "run_artifacts", "ArtifactError", error.message)
        }
        BridgeError::CausedPatch(error, cause) => {
            let error = named_error(py, "android_bridge", "PatchError", error.message);
            error.set_cause(py, Some(python_error(py, cause)));
            error
        }
        BridgeError::Core(error) => python_error(py, error),
        BridgeError::Callback(error) => error,
    }
}

fn named_error(py: Python<'_>, module: &str, class: &str, message: String) -> PyErr {
    match py
        .import(module)
        .and_then(|module| module.getattr(class))
        .and_then(|class| class.cast_into::<PyType>().map_err(Into::into))
    {
        Ok(class) => PyErr::from_type(class, (message,)),
        Err(error) => error,
    }
}

/// Stage removal under the bridge's verified-input and exclusive-ownership checks.
#[pyfunction]
pub(crate) fn mobile_stage_removal(
    py: Python<'_>,
    session: PathBuf,
    keep: PathBuf,
    manifest: &str,
    mixed_host: MixedHost,
    now: Py<PyAny>,
) -> PyResult<String> {
    let manifest =
        serde_json::from_str(manifest).map_err(|error| PyValueError::new_err(error.to_string()))?;
    let (engine, fallback) = mixed_host;
    let inputs = cache::Inputs {
        engine: Some(&engine),
        session: &session,
        keep: &keep,
        manifest: Some(&manifest),
    };
    let mut host = RemovalHost {
        fallback,
        now,
        inputs,
        measured: None,
    };
    let result = py.detach(|| removal::stage(&session, &keep, &manifest, &mut host));
    publish_mixed(py, host.measured)?;
    result
        .map(|summary| summary.to_string())
        .map_err(|error| bridge_error(py, error))
}

struct CheckpointHost(Py<PyAny>);

fn parse_host_json(text: &str) -> PyResult<Value> {
    serde_json::from_str(text).map_err(|error| PyValueError::new_err(error.to_string()))
}

impl build_checkpoint::Host for CheckpointHost {
    type Error = BridgeError;

    fn damaged_delta(&self, error: PyError, cause: PyError) -> Self::Error {
        BridgeError::CausedPatch(error, cause)
    }

    fn stage(
        &mut self,
        scratch: &Path,
        snapshot: &Value,
        delta: &Value,
    ) -> Result<Value, Self::Error> {
        let encoded: String = Python::attach(|py| {
            self.0
                .bind(py)
                .call_method1(
                    "stage",
                    (
                        scratch.to_path_buf(),
                        snapshot.to_string(),
                        delta.to_string(),
                    ),
                )?
                .extract()
        })?;
        Ok(parse_host_json(&encoded)?)
    }

    fn elapsed(&mut self) -> Result<f64, Self::Error> {
        Ok(Python::attach(|py| {
            self.0.bind(py).call_method0("elapsed")?.extract()
        })?)
    }
}

#[pyfunction]
#[pyo3(signature = (paths, request, host=None, *, now=None))]
pub(crate) fn mobile_build_checkpoint(
    py: Python<'_>,
    paths: CheckpointPaths,
    request: (String, String, String, bool, String),
    host: Option<Py<PyAny>>,
    now: Option<Py<PyAny>>,
) -> PyResult<String> {
    let (engine, session, apk, keep) = paths;
    let (run_id, apk_sha256, language, remove, identity) = request;
    let identity = parse_host_json(&identity)?;
    let request = build_checkpoint::Request {
        inputs: build_checkpoint::Inputs {
            engine: &engine,
            session: &session,
            keep: keep.as_deref(),
            apk: &apk,
            run_id: &run_id,
            identity: &identity,
        },
        apk_sha256: &apk_sha256,
        language: &language,
        remove,
    };
    let mut measured = None;
    let result = match (host, now) {
        (Some(host), None) => {
            py.detach(|| build_checkpoint::build(&request, &mut CheckpointHost(host)))
        }
        (None, Some(now)) => py.detach(|| {
            build_checkpoint::build_native(
                &request,
                &MIXED_CACHE,
                || Ok(Python::attach(|py| now.bind(py).call0()?.extract())?),
                BridgeError::CausedPatch,
                &mut measured,
            )
        }),
        _ => {
            return Err(PyValueError::new_err(
                "Provide either the reference staging host or the local clock",
            ));
        }
    };
    publish_mixed(py, measured)?;
    result
        .map(|checkpoint| checkpoint.to_string())
        .map_err(|error| bridge_error(py, error))
}

type CheckpointPaths = (PathBuf, PathBuf, PathBuf, Option<PathBuf>);

#[pyfunction]
pub(crate) fn mobile_engine_preflight(py: Python<'_>, engine: PathBuf) -> PyResult<String> {
    py.detach(|| hokace_core::android_engine::preflight(&engine))
        .map(|report| report.to_string())
        .map_err(|error| bridge_error(py, error.into()))
}

#[pyfunction]
pub(crate) fn mobile_checkpoint_identity(
    py: Python<'_>,
    paths: CheckpointPaths,
    evidence: (String, String, String, String, String, String),
) -> PyResult<String> {
    let (engine, session, apk, keep) = paths;
    let (target, request, current_files, readiness, prepared_apks, producer) = evidence;
    let evidence = build_checkpoint::IdentityEvidence {
        target: &target,
        request: &request,
        current_files: &current_files,
        readiness: &readiness,
        prepared_apks: &prepared_apks,
        producer: &producer,
    };
    py.detach(|| {
        build_checkpoint::measure_identity(
            &engine,
            &session,
            &apk,
            keep.as_deref(),
            &evidence,
            BridgeError::CausedPatch,
        )
    })
    .map(|record| record.to_string())
    .map_err(|error| bridge_error(py, error))
}

#[pyfunction]
pub(crate) fn mobile_keep_delta(
    py: Python<'_>,
    result: PathBuf,
    keep: PathBuf,
) -> PyResult<String> {
    py.detach(|| build_checkpoint::keep_delta(&result, &keep))
        .map(|record| record.to_string())
        .map_err(|error| bridge_error(py, error.into()))
}

#[pyfunction]
pub(crate) fn mobile_snapshot_checkpoint(
    py: Python<'_>,
    session: PathBuf,
    run_id: &str,
    identity: &str,
    publish: bool,
) -> PyResult<String> {
    let identity = parse_host_json(identity)?;
    let snapshot = session.join("snapshot");
    py.detach(|| {
        hokace_core::mobile_snapshot::checkpoint_snapshot(&snapshot, &identity, run_id, publish)
    })
    .map(|(receipt, _)| receipt.to_string())
    .map_err(|error| bridge_error(py, error.into()))
}

#[pyfunction]
pub(crate) fn mobile_begin_snapshot_attempt(
    py: Python<'_>,
    session: PathBuf,
    run_id: &str,
) -> PyResult<String> {
    py.detach(|| build_checkpoint::begin_snapshot_attempt(&session, run_id))
        .map(|attempt| attempt.to_string())
        .map_err(|error| bridge_error(py, error.into()))
}

#[pyfunction]
pub(crate) fn mobile_reset_checkpoint_attempt(
    py: Python<'_>,
    session: PathBuf,
    run_id: &str,
    attempt_id: &str,
    stage: &str,
) -> PyResult<&'static str> {
    py.detach(|| build_checkpoint::reset_attempt(&session, run_id, attempt_id, stage))
        .map(|()| "{}")
        .map_err(|error| bridge_error(py, error.into()))
}

#[pyfunction]
pub(crate) fn mobile_clear_build(py: Python<'_>, session: PathBuf) -> PyResult<&'static str> {
    py.detach(|| build_checkpoint::clear_build(&session))
        .map(|()| "{}")
        .map_err(|error| bridge_error(py, error.into()))
}

#[pyfunction]
pub(crate) fn mobile_inspect_build_checkpoint(
    py: Python<'_>,
    paths: CheckpointPaths,
    run_id: &str,
    attempt_id: &str,
    identity: &str,
) -> PyResult<String> {
    let (engine, session, apk, keep) = paths;
    let identity = parse_host_json(identity)?;
    let inputs = build_checkpoint::Inputs {
        engine: &engine,
        session: &session,
        keep: keep.as_deref(),
        apk: &apk,
        run_id,
        identity: &identity,
    };
    py.detach(|| build_checkpoint::inspect(&inputs, attempt_id, BridgeError::CausedPatch))
        .map(|checkpoint| checkpoint.to_string())
        .map_err(|error| bridge_error(py, error))
}

#[pyfunction]
pub(crate) fn mobile_copy_completed_checkpoint(
    py: Python<'_>,
    paths: CheckpointPaths,
    run_id: &str,
    identity: &str,
    prior: PathBuf,
    completion_sha256: &str,
) -> PyResult<String> {
    let (engine, session, apk, keep) = paths;
    let identity = parse_host_json(identity)?;
    let inputs = build_checkpoint::Inputs {
        engine: &engine,
        session: &session,
        keep: keep.as_deref(),
        apk: &apk,
        run_id,
        identity: &identity,
    };
    py.detach(|| {
        build_checkpoint::copy_completed(
            &inputs,
            &prior,
            completion_sha256,
            BridgeError::CausedPatch,
        )
    })
    .map(|checkpoint| checkpoint.to_string())
    .map_err(|error| bridge_error(py, error))
}

#[pyfunction]
pub(crate) fn mobile_finalization_plan(
    py: Python<'_>,
    result: PathBuf,
    remove: bool,
) -> PyResult<String> {
    py.detach(|| build_checkpoint::finalization_plan(&result, remove))
        .map(|plan| hokace_core::pyos::dumps(&plan, hokace_core::pyos::Layout::InlineSorted))
        .map_err(|error| bridge_error(py, error.into()))
}

#[pyfunction]
pub(crate) fn mobile_result_counts(py: Python<'_>, summary: &str) -> PyResult<String> {
    let summary = serde_json::from_str(summary).map_err(|error| {
        python_error(
            py,
            hokace_core::scan::PyError {
                class: "JSONDecodeError",
                message: error.to_string(),
                detail: Some(Box::new(hokace_core::scan::PyErrorDetail::Json(
                    summary.to_owned(),
                ))),
            },
        )
    })?;
    hokace_core::patch_summary::result_counts(&summary)
        .map(|counts| counts.to_string())
        .map_err(|error| python_error(py, error))
}

#[pyfunction]
pub(crate) fn mobile_extract_snapshot_stream(
    py: Python<'_>,
    stream: Py<PyAny>,
    destination: PathBuf,
    maximum_bytes: i64,
) -> PyResult<String> {
    struct Reader<'a> {
        stream: Py<PyAny>,
        failure: &'a mut Option<PyErr>,
    }

    impl std::io::Read for Reader<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            Python::attach(|py| {
                let result = self
                    .stream
                    .bind(py)
                    .call_method1("read", (buffer.len(),))
                    .and_then(|value| {
                        let bytes = value.cast::<PyBytes>()?.as_bytes();
                        if bytes.len() > buffer.len() {
                            return Err(PyValueError::new_err(
                                "Snapshot reader returned too many bytes",
                            ));
                        }
                        buffer[..bytes.len()].copy_from_slice(bytes);
                        Ok(bytes.len())
                    });
                result.map_err(|error| {
                    *self.failure = Some(error);
                    std::io::Error::other("Snapshot stream read failed")
                })
            })
        }
    }

    let mut failure = None;
    let result = py.detach(|| {
        hokace_core::mobile_snapshot::extract_snapshot_stream(
            Reader {
                stream,
                failure: &mut failure,
            },
            &destination,
            maximum_bytes.try_into().unwrap_or_default(),
        )
    });
    if let Some(error) = failure {
        return Err(error);
    }
    result
        .map(|result| result.to_string())
        .map_err(|error| python_error(py, error))
}

#[pyfunction]
pub(crate) fn mobile_extract_snapshot(
    py: Python<'_>,
    archive: PathBuf,
    destination: PathBuf,
    maximum_bytes: i64,
) -> PyResult<String> {
    py.detach(|| {
        hokace_core::mobile_snapshot::extract_snapshot_file(
            &archive,
            &destination,
            maximum_bytes.try_into().unwrap_or_default(),
        )
    })
    .map(|result| result.to_string())
    .map_err(|error| python_error(py, error))
}

#[pyfunction]
pub(crate) fn mobile_unfinished_packages(
    py: Python<'_>,
    packages: PathBuf,
) -> PyResult<Vec<String>> {
    py.detach(|| hokace_core::mobile_snapshot::unfinished_packages(&packages))
        .map_err(|error| python_error(py, error))
}

#[pyfunction]
pub(crate) fn mobile_verify_snapshot(py: Python<'_>, destination: PathBuf) -> PyResult<String> {
    py.detach(|| hokace_core::mobile_snapshot::verify_snapshot(&destination))
        .map(|result| result.to_string())
        .map_err(|error| python_error(py, error))
}

#[pyfunction]
#[pyo3(signature = (packages, catalog, apk, manifest, scratch, pristine_copy_bytes))]
pub(crate) fn mobile_storage_estimate(
    py: Python<'_>,
    packages: PathBuf,
    catalog: PathBuf,
    apk: PathBuf,
    manifest: &str,
    scratch: Option<PathBuf>,
    pristine_copy_bytes: &str,
) -> PyResult<String> {
    let parse = |text: &str| {
        serde_json::from_str(text).map_err(|error| PyValueError::new_err(error.to_string()))
    };
    let manifest = parse(manifest)?;
    let pristine_copy_bytes = parse(pristine_copy_bytes)?;
    py.detach(|| {
        hokace_core::build_storage::estimate(
            &packages,
            &catalog,
            &apk,
            &manifest,
            scratch.as_deref(),
            &pristine_copy_bytes,
        )
    })
    .map(|result| result.to_string())
    .map_err(|error| python_error(py, error))
}

#[pyfunction]
#[pyo3(signature = (delta_path, manifest=None))]
pub(crate) fn mobile_pristine_copy_bytes(
    py: Python<'_>,
    delta_path: PathBuf,
    manifest: Option<&str>,
) -> PyResult<i128> {
    let manifest = manifest
        .map(serde_json::from_str)
        .transpose()
        .map_err(|error| PyValueError::new_err(error.to_string()))?;
    py.detach(|| {
        let delta = hokace_core::pristine_delta::read(&delta_path)?;
        hokace_core::build_storage::pristine_copy_bytes(Some(&delta), manifest.as_ref())
    })
    .map_err(|error| python_error(py, error))
}

/// `build_patch(...)` -> `(summary JSON, staging_metrics JSON or None)`.
#[pyfunction]
#[pyo3(signature = (game, catalog, work, output, supplement, log, fit_only_mode=false, apk=None,
                    builder_dir=None, cycle_assets=Vec::new(), staging_metrics=false,
                    retry_proofs=None))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn mobile_build_patch(
    py: Python<'_>,
    game: PathBuf,
    catalog: PathBuf,
    work: PathBuf,
    output: PathBuf,
    supplement: PathBuf,
    log: Py<PyAny>,
    fit_only_mode: bool,
    apk: Option<PathBuf>,
    builder_dir: Option<PathBuf>,
    cycle_assets: Vec<u64>,
    staging_metrics: bool,
    retry_proofs: Option<String>,
) -> PyResult<(String, Option<String>)> {
    let retry_proofs = match retry_proofs {
        Some(text) => Some(
            serde_json::from_str(&text)
                .map_err(|error| PyValueError::new_err(format!("retry proofs: {error}")))?,
        ),
        None => None,
    };
    let options = Options {
        fit_only_mode,
        apk,
        builder_dir,
        cycle_assets,
        staging_metrics,
        retry_proofs,
    };
    let supplement = Supplement::load(&supplement).map_err(PyValueError::new_err)?;
    let mut callback_error: Option<PyErr> = None;
    let result = py.detach(|| {
        let mut emit = |line: String| {
            if callback_error.is_none() {
                Python::attach(|py| {
                    if let Err(error) = log.call1(py, (line,)) {
                        callback_error = Some(error);
                    }
                });
            }
        };
        build_patch(
            &game,
            &catalog,
            &work,
            &output,
            &options,
            &supplement,
            &mut RuntimeStager,
            &mut emit,
        )
    });
    if let Some(error) = callback_error {
        return Err(error);
    }
    let built = result.map_err(|error| python_error(py, error))?;
    Ok((
        built.summary.to_string(),
        built.metrics.map(|metrics| metrics.to_string()),
    ))
}
