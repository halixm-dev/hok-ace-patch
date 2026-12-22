//! Python entry points for the PC edition's package metadata and native verification.

use crate::runtime::RuntimeCatalog;
use hokace_core::{
    catalog::CatalogData, native_verify, package_metadata, pc_catalog, scan, scan::PyError,
};
use hokace_qtsvfs::DllLoader;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict};
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
};

type Counts = Vec<(&'static str, usize)>;

#[pyclass(module = "hok_codecs")]
pub(crate) struct PcCatalogReader {
    reader: pc_catalog::Reader,
}

fn with_catalog_log<T: Send>(
    py: Python<'_>,
    log: &Py<PyAny>,
    operation: impl FnOnce(&mut dyn FnMut(String) -> Result<(), PyError>) -> Result<T, PyError> + Send,
) -> PyResult<T> {
    let mut callback_error = None;
    let result = py.detach(|| {
        operation(&mut |line| {
            Python::attach(|py| log.call1(py, (line,)))
                .map(|_| ())
                .map_err(|error| {
                    callback_error = Some(error);
                    PyError::new("RuntimeError", "PC catalog log callback failed")
                })
        })
    });
    match callback_error {
        Some(error) => Err(error),
        None => result.map_err(|error| python_error(py, error)),
    }
}

#[pymethods]
impl PcCatalogReader {
    #[new]
    fn new(game: PathBuf, follow_btree: bool) -> Self {
        Self {
            reader: pc_catalog::Reader::new(&game, follow_btree),
        }
    }

    fn read<'py>(
        &mut self,
        py: Python<'py>,
        package_id: &str,
        asset: u64,
        log: Py<PyAny>,
    ) -> PyResult<Option<Bound<'py, PyBytes>>> {
        with_catalog_log(py, &log, |log| self.reader.read(package_id, asset, log))
            .map(|raw| raw.map(|raw| PyBytes::new(py, &raw)))
    }

    fn holder(
        &mut self,
        py: Python<'_>,
        asset: u64,
        preferred: &str,
        log: Py<PyAny>,
    ) -> PyResult<Option<String>> {
        with_catalog_log(py, &log, |log| self.reader.holder(asset, preferred, log))
    }

    #[allow(clippy::too_many_arguments)]
    fn cached(
        &mut self,
        py: Python<'_>,
        stage: PathBuf,
        version: &str,
        language: &str,
        catalog: &str,
        cycle: Vec<String>,
        log: Py<PyAny>,
    ) -> PyResult<(bool, Option<String>)> {
        with_catalog_log(py, &log, |log| {
            self.reader
                .cached(&stage, version, language, catalog, &cycle, false, log)
        })
        .map(cache_answer)
    }

    #[getter]
    fn inputs(&self) -> Vec<(&str, &str)> {
        self.reader
            .inputs
            .iter()
            .map(|(name, hash)| (name.as_str(), hash.as_str()))
            .collect()
    }

    #[getter]
    fn locations(&self) -> Vec<(&str, &str)> {
        self.reader
            .locations
            .iter()
            .map(|(name, id)| (name.as_str(), id.as_str()))
            .collect()
    }
}

#[pyfunction]
#[allow(clippy::too_many_arguments)]
pub(crate) fn pc_catalog_build(
    py: Python<'_>,
    game: PathBuf,
    resources: PathBuf,
    work: PathBuf,
    version: &str,
    language: &str,
    previous: BTreeMap<String, String>,
    cycle_assets: Vec<u64>,
    follow_btree: bool,
    log: Py<PyAny>,
) -> PyResult<(PathBuf, String)> {
    let stage = with_catalog_log(py, &log, |log| {
        pc_catalog::build(
            &pc_catalog::BuildRequest {
                game: &game,
                resources: &resources,
                supplement: &resources.join("catalog_supplement"),
                work: &work,
                version,
                language,
                previous: &previous,
                cycle_assets: &cycle_assets,
                follow_btree,
                foreign_base: false,
            },
            log,
        )
    })?;
    let timings: Map<_, _> = stage
        .timings
        .into_iter()
        .map(|(name, elapsed)| (name.to_owned(), Value::from(elapsed)))
        .collect();
    let report = serde_json::json!({
        "language": stage.language, "cached": stage.cached, "patched": stage.patched,
        "skipped": stage.skipped, "timings": timings,
    });
    Ok((stage.catalog, report.to_string()))
}

#[pyclass(module = "hok_codecs", frozen)]
pub(crate) struct PcCatalogText {
    catalog: CatalogData,
}

#[pymethods]
impl PcCatalogText {
    #[new]
    fn new(unique: &Bound<'_, PyDict>) -> PyResult<Self> {
        let unique = unique
            .iter()
            .map(|(key, value)| Ok((key.extract()?, value.extract()?)))
            .collect::<PyResult<_>>()?;
        Ok(Self {
            catalog: CatalogData {
                unique,
                ..CatalogData::default()
            },
        })
    }

    fn script<'py>(
        &self,
        py: Python<'py>,
        asset: u64,
        source: &[u8],
    ) -> Option<Bound<'py, PyBytes>> {
        py.detach(|| hokace_core::extra_text::rewrite_script(asset, source, &self.catalog))
            .map(|data| PyBytes::new(py, &data))
    }

    fn config<'py>(
        &self,
        py: Python<'py>,
        asset: u64,
        source: &[u8],
        language: &str,
        log: &Bound<'py, PyAny>,
    ) -> PyResult<Option<Bound<'py, PyBytes>>> {
        let language = hokace_core::languages::get(language).map_err(PyValueError::new_err)?;
        let mut callback_error = None;
        let result = hokace_core::extra_text::rewrite_config(
            asset,
            source,
            &self.catalog,
            &mut |line| {
                if callback_error.is_none() {
                    callback_error = log.call1((line,)).err();
                }
            },
            Some(language.resource_terms),
        );
        if let Some(error) = callback_error {
            return Err(error);
        }
        result
            .map(|data| data.map(|data| PyBytes::new(py, &data)))
            .map_err(|error| python_error(py, error))
    }
}

#[pyfunction]
pub(crate) fn pc_catalog_render_atlas<'py>(
    py: Python<'py>,
    source: &[u8],
    table: &[u8],
    bundle: PathBuf,
    entry: &str,
    dimensions: (i64, i64),
    title: bool,
) -> PyResult<Option<Bound<'py, PyBytes>>> {
    use hokace_core::mobile_graphics;

    let entry: mobile_graphics::Graphic =
        serde_json::from_str(entry).map_err(|error| PyValueError::new_err(error.to_string()))?;
    let result = py
        .detach(|| pc_catalog::render_atlas(source, table, &bundle, &entry, dimensions, title))
        .map_err(|error| python_error(py, error))?;
    Ok(result.map(|data| PyBytes::new(py, &data)))
}

#[pyfunction]
#[pyo3(signature = (source, texture, bundle, codec="rgba32"))]
pub(crate) fn pc_catalog_render_label<'py>(
    py: Python<'py>,
    source: &[u8],
    texture: &str,
    bundle: PathBuf,
    codec: &str,
) -> PyResult<Option<Bound<'py, PyBytes>>> {
    let result = py
        .detach(|| hokace_core::mobile_graphics::label_texture(source, texture, &bundle, codec))
        .map_err(|error| python_error(py, error))?;
    Ok(result.map(|data| PyBytes::new(py, &data)))
}

struct WorkflowCallback(Py<PyAny>);

impl hokace_core::pc_edition::workflow::Host for WorkflowCallback {
    type Error = PyErr;

    fn call(&mut self, operation: &str, argument: Value) -> PyResult<Value> {
        Python::attach(|py| {
            let result: String = self
                .0
                .call1(py, (operation, argument.to_string()))?
                .extract(py)?;
            serde_json::from_str(&result).map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }
}

#[pyfunction]
pub(crate) fn pc_workflow(
    py: Python<'_>,
    action: &str,
    language: &str,
    quick: bool,
    callback: Py<PyAny>,
) -> PyResult<String> {
    use hokace_core::pc_edition::workflow::{self, Failure};
    use serde_json::json;

    let result = py.detach(move || {
        let mut host = WorkflowCallback(callback);
        match action {
            "status" => workflow::check(&mut host, quick),
            "install" => workflow::install(&mut host, language),
            "restore" => workflow::restore(&mut host),
            _ => Err(Failure::Host(PyValueError::new_err(
                "unknown PC workflow action",
            ))),
        }
    });
    let answer = match result {
        Ok(value) => json!({"ok": value}),
        Err(Failure::Host(error)) => return Err(error),
        Err(Failure::Repair(key)) => json!({"repair": key}),
        Err(Failure::Install(detail)) => json!({"failed": detail}),
    };
    Ok(answer.to_string())
}

#[pyfunction]
pub(crate) fn pc_catalog_redrawn_hash(
    py: Python<'_>,
    source: &[u8],
    payload: &[u8],
    ranges: Vec<[usize; 2]>,
) -> String {
    py.detach(|| hokace_core::pc_catalog::redrawn_hash(source, payload, &ranges))
}

#[pyfunction]
pub(crate) fn pc_catalog_cache_candidate(
    py: Python<'_>,
    stage: PathBuf,
    version: &str,
    language: &str,
    catalog: &str,
    cycle: Vec<String>,
) -> (bool, Option<String>) {
    cache_answer(py.detach(|| {
        pc_catalog::cache_candidate(&stage, version, language, catalog, &cycle, false)
    }))
}

fn cache_answer(candidate: pc_catalog::CacheCandidate) -> (bool, Option<String>) {
    match candidate {
        pc_catalog::CacheCandidate::Miss => (false, None),
        pc_catalog::CacheCandidate::Reference => (true, None),
        pc_catalog::CacheCandidate::Check(text) => (false, Some(text)),
    }
}

#[pyfunction]
pub(crate) fn pc_catalog_stamps<'py>(
    py: Python<'py>,
    game: PathBuf,
    package_ids: Vec<String>,
) -> PyResult<Bound<'py, PyDict>> {
    let stamps = py
        .detach(|| hokace_core::pc_catalog::package_stamps(&game, &package_ids))
        .map_err(|error| python_error(py, error))?;
    let result = PyDict::new(py);
    for (name, (size, nanos)) in stamps {
        result.set_item(
            name,
            pyo3::types::PyList::new(
                py,
                [
                    size.into_pyobject(py)?.into_any(),
                    nanos.into_pyobject(py)?.into_any(),
                ],
            )?,
        )?;
    }
    Ok(result)
}

#[pyfunction]
pub(crate) fn pc_catalog_write_stage(
    py: Python<'_>,
    stage: PathBuf,
    bundle: PathBuf,
    english: PathBuf,
    catalog_json: &str,
    overrides: BTreeMap<String, Vec<u8>>,
    record_json: &str,
) -> PyResult<(usize, usize)> {
    py.detach(|| {
        hokace_core::pc_catalog::write_stage(
            &stage,
            &bundle,
            &english,
            catalog_json,
            &overrides,
            record_json,
        )
    })
    .map_err(|error| python_error(py, error))
}

#[pyfunction]
pub(crate) fn pc_catalog_block_runs(py: Python<'_>, old: &[u8], new: &[u8]) -> Vec<Vec<usize>> {
    py.detach(|| {
        hokace_core::pc_catalog::block_runs(old, new)
            .into_iter()
            .map(Vec::from)
            .collect()
    })
}

#[pyfunction]
pub(crate) fn pc_catalog_entry_payload<'py>(
    py: Python<'py>,
    source: &[u8],
    result: &[u8],
    ranges: Option<Vec<[usize; 2]>>,
) -> (Bound<'py, PyBytes>, [String; 3]) {
    let (payload, hashes) =
        py.detach(|| hokace_core::pc_catalog::entry_payload(source, result, ranges.as_deref()));
    (PyBytes::new(py, &payload), hashes)
}

#[pyfunction]
pub(crate) fn pc_blocking_processes(names: Vec<String>) -> Vec<String> {
    hokace_core::pc_edition::blocking_processes(names)
}

#[pyfunction]
pub(crate) fn pc_running_processes(py: Python<'_>) -> PyResult<Vec<String>> {
    py.detach(hokace_core::pc_edition::windows_host::running_processes)
        .map_err(PyErr::from)
}

#[pyfunction]
pub(crate) fn pc_discover_installed_games(py: Python<'_>) -> PyResult<Vec<PathBuf>> {
    py.detach(hokace_core::pc_edition::windows_host::discover_installed_games)
        .map_err(|error| python_error(py, error))
}

#[pyfunction]
pub(crate) fn pc_game_id(resolved_path: &str) -> String {
    hokace_core::pc_edition::game_id(resolved_path)
}

#[pyfunction]
pub(crate) fn pc_launcher_config_values(py: Python<'_>, folder: PathBuf) -> Option<Vec<String>> {
    py.detach(|| hokace_core::pc_edition::launcher_config_values(&folder))
}

#[pyfunction]
pub(crate) fn pc_discover_game_roots(
    py: Python<'_>,
    paths: Vec<PathBuf>,
) -> PyResult<Vec<PathBuf>> {
    py.detach(|| hokace_core::pc_edition::discover_game_roots(paths))
        .map_err(|error| python_error(py, error))
}

#[pyfunction]
pub(crate) fn pc_resolve_game_root(py: Python<'_>, path: PathBuf) -> PyResult<Option<PathBuf>> {
    py.detach(|| hokace_core::pc_edition::resolve_game_root(&path))
        .map_err(|error| python_error(py, error))
}

#[pyfunction]
pub(crate) fn pc_write_json(py: Python<'_>, path: PathBuf, text: &str) -> PyResult<()> {
    py.detach(|| hokace_core::pc_edition::write_json(&path, text))
        .map_err(|error| python_error(py, error))
}

#[pyfunction]
pub(crate) fn pc_read_state(py: Python<'_>, path: PathBuf) -> (bool, Option<String>) {
    py.detach(|| hokace_core::pc_edition::read_state(&path))
}

#[pyfunction]
pub(crate) fn pc_install_receipts(
    py: Python<'_>,
    folder: PathBuf,
) -> PyResult<Option<Vec<String>>> {
    py.detach(|| hokace_core::pc_edition::install_receipts(&folder))
        .map_err(|error| python_error(py, error))
}

#[pyfunction]
pub(crate) fn pc_file_digest(py: Python<'_>, path: PathBuf) -> PyResult<Option<String>> {
    py.detach(|| hokace_core::pc_edition::file_digest(&path))
        .map_err(|error| python_error(py, error))
}

#[pyfunction]
pub(crate) fn pc_title_changed(py: Python<'_>, path: PathBuf) -> PyResult<bool> {
    py.detach(|| hokace_core::pc_edition::title_changed(&path))
        .map_err(|error| python_error(py, error))
}

#[pyfunction]
pub(crate) fn pc_classify(
    has_state: bool,
    has_files: bool,
    any_same: bool,
    any_changed: bool,
    title_changed: &Bound<'_, PyAny>,
) -> PyResult<&'static str> {
    hokace_core::pc_edition::classify(has_state, has_files, any_same, any_changed, || {
        title_changed.call0()?.extract()
    })
}
type ScanPlan = (PathBuf, PathBuf, Vec<(u64, Counts)>);
type ScanResult = (
    Vec<ScanPlan>,
    Vec<(String, String)>,
    Counts,
    Vec<(String, Option<String>, String)>,
    Vec<(String, String)>,
);

#[pyfunction]
pub(crate) fn pc_scan(
    py: Python<'_>,
    game: PathBuf,
    assets: PathBuf,
    work: PathBuf,
    text: &RuntimeCatalog,
    metadata: (HashSet<i128>, String),
    options: (bool, bool),
) -> Option<ScanResult> {
    py.detach(|| {
        let (known, graphics) = metadata;
        let graphics: Vec<(i128, Map<String, Value>)> = serde_json::from_str(&graphics).ok()?;
        let catalog = CatalogData {
            known,
            graphics: graphics.into_iter().collect(),
            ..CatalogData::default()
        };
        let (materialize, follow_btree) = options;
        let report = scan::scan_with_slots(
            &game,
            &assets,
            &catalog,
            &text.catalog,
            &work,
            materialize,
            follow_btree,
        )
        .ok()?;
        Some((
            report
                .plans
                .into_iter()
                .map(|plan| (plan.package.package_dir, plan.replacements, plan.per_asset))
                .collect(),
            report.fingerprints.into_iter().collect(),
            report.total.into_iter().collect(),
            report
                .skipped
                .into_iter()
                .map(|skip| (skip.package, skip.asset, skip.reason))
                .collect(),
            report.fallbacks,
        ))
    })
}

pub(crate) use crate::errors::python_error;

fn report(py: Python<'_>, result: Result<Value, PyError>) -> PyResult<Bound<'_, PyAny>> {
    let value = result.map_err(|error| python_error(py, error))?;
    py.import("json")?
        .call_method1("loads", (value.to_string(),))
}

#[pyfunction]
pub(crate) fn pc_query_package_hash(
    py: Python<'_>,
    game: PathBuf,
    package_dir: PathBuf,
) -> PyResult<u64> {
    // The DLL calls share process state. The query also changes the current directory temporarily.
    package_metadata::query_package_hash(&mut DllLoader, &game, &package_dir)
        .map_err(|error| python_error(py, error))
}

#[pyfunction]
pub(crate) fn pc_stage_package_hash_metadata_batch<'py>(
    py: Python<'py>,
    game: PathBuf,
    package_hashes: &Bound<'py, PyDict>,
    output: PathBuf,
) -> PyResult<Bound<'py, PyAny>> {
    let encoded: String = py
        .import("json")?
        .call_method1("dumps", (package_hashes,))?
        .extract()?;
    let hashes =
        serde_json::from_str(&encoded).map_err(|error| PyValueError::new_err(error.to_string()))?;
    report(
        py,
        py.detach(|| package_metadata::stage_package_hash_metadata_batch(&game, &hashes, &output)),
    )
}

#[pyfunction]
#[pyo3(signature = (game, source, staged, replacements, work, *, verify_all_unrelated=true))]
pub(crate) fn pc_verify_staged_package(
    py: Python<'_>,
    game: PathBuf,
    source: PathBuf,
    staged: PathBuf,
    replacements: BTreeMap<u64, Vec<u8>>,
    work: PathBuf,
    verify_all_unrelated: bool,
) -> PyResult<Bound<'_, PyAny>> {
    report(
        py,
        native_verify::verify_staged_package(
            &mut DllLoader,
            &game,
            &source,
            &staged,
            &replacements,
            &work,
            verify_all_unrelated,
        ),
    )
}
