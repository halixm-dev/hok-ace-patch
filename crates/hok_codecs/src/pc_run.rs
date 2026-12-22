//! The Windows PC transaction engine and its callbacks into the Python patcher.

use crate::pc::python_error;
use hokace_core::{
    package_metadata,
    pc_edition::{
        engine::{self, Engine},
        job::{self, Request},
    },
    run::{self, RunHost, RunPlan, RunScan},
    scan::PyError,
    unity_package_installer::stage_official_pc,
};
use hokace_qtsvfs::DllLoader;
use indexmap::IndexMap;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyModule};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

#[pyfunction]
#[pyo3(signature = (action, game, work, resources, supplement, version, language, log, *, quick=false, cycle_assets=Vec::new(), follow_btree=false))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn pc_job_native(
    py: Python<'_>,
    action: &str,
    game: PathBuf,
    work: PathBuf,
    resources: PathBuf,
    supplement: PathBuf,
    version: &str,
    language: &str,
    log: &Bound<'_, PyAny>,
    quick: bool,
    cycle_assets: Vec<u64>,
    follow_btree: bool,
) -> PyResult<String> {
    let mut log_error = None;
    let result = job::run(
        &Request {
            action,
            game: &game,
            work: &work,
            resources: &resources,
            supplement: &supplement,
            version,
            language,
            quick,
            cycle_assets: &cycle_assets,
            follow_btree,
        },
        DllLoader,
        &mut |line| {
            log.call1((line,)).map(|_| ()).map_err(|error| {
                log_error = Some(error);
                PyError::new("RuntimeError", "PC job log callback failed")
            })
        },
    );
    if let Some(error) = log_error {
        return Err(error);
    }
    match result {
        Ok(report) => Ok(json!({"ok": report}).to_string()),
        Err(job::Error::User { keys, values }) => {
            Ok(json!({"keys": keys, "values": values}).to_string())
        }
        Err(job::Error::Core(error)) => Err(python_error(py, error)),
    }
}

#[pyfunction]
pub(crate) fn pc_receipt_root(receipts: PathBuf, game: PathBuf) -> PathBuf {
    engine::receipt_root(&receipts, &game)
}

#[pyfunction]
pub(crate) fn pc_pending_recovery(
    py: Python<'_>,
    receipts: PathBuf,
    game: PathBuf,
) -> PyResult<bool> {
    engine::pending_recovery(&receipts, &game).map_err(|error| python_error(py, error))
}

#[pyfunction]
pub(crate) fn pc_recover_pending(
    py: Python<'_>,
    receipts: PathBuf,
    game: PathBuf,
) -> PyResult<bool> {
    engine::recover_pending(&receipts, &game).map_err(|error| python_error(py, error))
}

#[pyfunction]
#[pyo3(signature = (action, game, assets, work, receipts, supplement, log, *, follow_btree=false))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn pc_run_native<'py>(
    py: Python<'py>,
    action: &str,
    game: PathBuf,
    assets: PathBuf,
    work: PathBuf,
    receipts: PathBuf,
    supplement: PathBuf,
    log: &Bound<'py, PyAny>,
    follow_btree: bool,
) -> PyResult<Bound<'py, PyAny>> {
    let mut log_error = None;
    let report = run::run(
        action,
        &game,
        &assets,
        &work,
        &mut Engine {
            loader: DllLoader,
            receipts: &receipts,
            supplement: &supplement,
            follow_btree,
            log: &mut |line| {
                log.call1((line,)).map(|_| ()).map_err(|error| {
                    log_error = Some(error);
                    PyError::new("RuntimeError", "PC engine log callback failed")
                })
            },
        },
    );
    if let Some(error) = log_error {
        return Err(error);
    }
    let report = report.map_err(|error| python_error(py, error))?;
    py.import("json")?
        .call_method1("loads", (Value::Object(report).to_string(),))
}

struct PythonHost<'py> {
    runtime: Bound<'py, PyModule>,
    json: Bound<'py, PyModule>,
    preserve_launcher_list: bool,
    native_workflow: bool,
    callback_error: Option<PyErr>,
}

type StagingPlan<'py> = (Bound<'py, PyAny>, PathBuf, Bound<'py, PyAny>);

impl PythonHost<'_> {
    fn capture<T>(&mut self, result: PyResult<T>) -> Result<T, PyError> {
        result.map_err(|error| {
            // The core propagates callback failures. Keep Python's original exception and attributes.
            self.callback_error = Some(error);
            PyError::new("RuntimeError", "PC engine callback failed")
        })
    }

    fn value(&self, object: &Bound<'_, PyAny>) -> PyResult<Value> {
        let text: String = self.json.call_method1("dumps", (object,))?.extract()?;
        serde_json::from_str(&text).map_err(|error| PyValueError::new_err(error.to_string()))
    }
}

impl RunHost for PythonHost<'_> {
    type Replacements = PathBuf;

    fn receipt_root(&mut self, game: &Path) -> Result<PathBuf, PyError> {
        let result = self
            .runtime
            .call_method1("receipt_root", (game,))
            .and_then(|path| path.extract());
        self.capture(result)
    }

    fn preserve_launcher_list(&self) -> bool {
        self.preserve_launcher_list
    }

    fn assert_game_stopped(&mut self) -> Result<(), PyError> {
        let result = self
            .runtime
            .call_method0("_assert_game_stopped")
            .map(|_| ());
        self.capture(result)
    }

    fn scan(
        &mut self,
        game: &Path,
        assets: &Path,
        work: &Path,
        materialize: bool,
    ) -> Result<RunScan<PathBuf>, PyError> {
        let result = (|| {
            let options = PyDict::new(self.runtime.py());
            options.set_item("materialize", materialize)?;
            let result = self
                .runtime
                .call_method("scan", (game, assets, work), Some(&options))?;
            let (plans, fingerprints, counts, skipped): (
                Vec<StagingPlan<'_>>,
                Bound<'_, PyDict>,
                Bound<'_, PyAny>,
                Bound<'_, PyAny>,
            ) = result.extract()?;
            let plans = plans
                .into_iter()
                .map(|(package, replacements, _)| {
                    Ok(RunPlan {
                        package_id: package.getattr("package_id")?.extract()?,
                        package_dir: package.getattr("package_dir")?.extract()?,
                        index_path: package.getattr("index_path")?.extract()?,
                        shard_paths: package.getattr("shard_paths")?.extract()?,
                        replacements,
                    })
                })
                .collect::<PyResult<_>>()?;
            let fingerprints = fingerprints
                .iter()
                .map(|(key, value)| Ok((key.extract()?, value.extract()?)))
                .collect::<PyResult<_>>()?;
            let counts = self.value(&counts)?;
            let counts = counts
                .as_object()
                .cloned()
                .ok_or_else(|| PyValueError::new_err("PC scan counts must be an object"))?;
            Ok(RunScan {
                plans,
                fingerprints,
                counts,
                skipped: self.value(&skipped)?,
                foreign_packages: Vec::new(),
            })
        })();
        self.capture(result)
    }

    fn stage_unity_package(
        &mut self,
        game: &Path,
        replacements: &PathBuf,
        stage: &Path,
        source_package_dir: &Path,
        source_hashes: &IndexMap<String, String>,
    ) -> Result<Value, PyError> {
        if self.native_workflow {
            return stage_official_pc(
                &mut DllLoader,
                game,
                replacements,
                stage,
                source_package_dir,
                source_hashes,
            );
        }
        let result = (|| {
            let hashes = PyDict::new(self.runtime.py());
            for (path, hash) in source_hashes {
                hashes.set_item(path, hash)?;
            }
            let options = PyDict::new(self.runtime.py());
            options.set_item("source_package_dir", source_package_dir)?;
            options.set_item("global_donations", true)?;
            options.set_item("verify_all_unrelated", false)?;
            options.set_item("source_hashes", hashes)?;
            let answer = self.runtime.call_method(
                "stage_unity_package",
                (game, replacements, stage),
                Some(&options),
            )?;
            self.value(&answer)
        })();
        self.capture(result)
    }

    fn query_package_hash(
        &mut self,
        game: &Path,
        package_dir: &Path,
        work: &Path,
    ) -> Result<Value, PyError> {
        if self.native_workflow {
            return package_metadata::query_package_hash_in(
                &mut DllLoader,
                game,
                package_dir,
                work,
            )
            .map(Value::from);
        }
        let result = self
            .runtime
            .call_method1("query_package_hash", (game, package_dir))
            .and_then(|hash| self.value(&hash));
        self.capture(result)
    }

    fn stage_package_hash_metadata_batch(
        &mut self,
        game: &Path,
        package_hashes: &Map<String, Value>,
        output: &Path,
    ) -> Result<Value, PyError> {
        if self.native_workflow {
            return package_metadata::stage_package_hash_metadata_batch(
                game,
                package_hashes,
                output,
            );
        }
        let result = (|| {
            let hashes = self.json.call_method1(
                "loads",
                (Value::Object(package_hashes.clone()).to_string(),),
            )?;
            let answer = self
                .runtime
                .call_method1("stage_package_hash_metadata_batch", (game, hashes, output))?;
            self.value(&answer)
        })();
        self.capture(result)
    }
}

#[pyfunction]
#[pyo3(signature = (action, game, assets, work, *, preserve_launcher_list=true))]
pub(crate) fn pc_run<'py>(
    py: Python<'py>,
    action: &str,
    game: PathBuf,
    assets: PathBuf,
    work: PathBuf,
    preserve_launcher_list: bool,
) -> PyResult<Bound<'py, PyAny>> {
    let mut host = PythonHost {
        runtime: py.import("wxq_patch.adaptive")?,
        json: py.import("json")?,
        preserve_launcher_list,
        native_workflow: std::env::var("HOK_PC_WORKFLOW").as_deref() == Ok("native"),
        callback_error: None,
    };
    // PC jobs are child processes. Keep the GIL while callbacks use the game's DLLs and CWD.
    let report = run::run(action, &game, &assets, &work, &mut host).map_err(|error| {
        host.callback_error
            .take()
            .unwrap_or_else(|| python_error(py, error))
    })?;
    host.json
        .call_method1("loads", (Value::Object(report).to_string(),))
}
