//! Process-local reuse of mixed-package decisions measured against unchanged inputs.

use std::fs::{self, Metadata};
use std::io;
use std::path::Path;
use std::sync::Mutex;

use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use super::{Decision, decide};
use crate::pristine_delta::{self, RebuildReport, decimal_key};
use crate::pyos;
use crate::run_artifacts::identity_key;
use crate::scan::PyError;

const LIMIT: usize = 4;
const RECORDS: [&str; 4] = [
    pristine_delta::DELTA_NAME,
    pristine_delta::STAGED_HASHES_NAME,
    "restore-refused.json",
    "redownload.json",
];

fn linked(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.is_symlink()
}

fn measure(path: &Path, bytes: &mut u64) -> Result<Value, PyError> {
    let info = match fs::symlink_metadata(path) {
        Ok(info) => info,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Value::Null),
        Err(error) => return Err(PyError::os(&error, path)),
    };
    if linked(&info) || !info.is_file() {
        return Err(PyError::value("Expected an unlinked regular file"));
    }
    let hash = pristine_delta::sha256_file(path)?;
    let size = fs::metadata(path)
        .map_err(|error| PyError::os(&error, path))?
        .len();
    *bytes += size;
    Ok(json!({"size": size, "sha256": hash}))
}

fn engine_files(
    engine: &Path,
    directory: &Path,
    files: &mut Map<String, Value>,
    bytes: &mut u64,
) -> Result<(), PyError> {
    let mut entries = pyos::iterdir(directory)?;
    entries.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    let mut children = Vec::new();
    for path in entries {
        let info = fs::symlink_metadata(&path).map_err(|error| PyError::os(&error, &path))?;
        if path.file_name().is_some_and(|name| name == "__pycache__")
            && (info.is_dir() || (linked(&info) && path.is_dir()))
        {
            continue;
        }
        if linked(&info) {
            return Err(PyError::value("Unexpected engine link"));
        }
        if info.is_dir() {
            children.push(path);
        } else {
            let name = path.strip_prefix(engine).expect("engine child");
            let name = name
                .to_str()
                .ok_or_else(|| PyError::value("Invalid engine path"))?;
            let identity = measure(&path, bytes)?;
            if identity.is_null() {
                return Err(PyError::value("Engine file disappeared"));
            }
            files.insert(name.replace(std::path::MAIN_SEPARATOR, "/"), identity);
        }
    }
    for child in children {
        engine_files(engine, &child, files, bytes)?;
    }
    Ok(())
}

/// Inputs used by the decision cache and the measured relocation failure marker.
pub struct Inputs<'a> {
    pub engine: Option<&'a Path>,
    pub session: &'a Path,
    pub keep: &'a Path,
    pub manifest: Option<&'a Value>,
}

impl Inputs<'_> {
    pub fn evidence(&self, bytes: &mut u64) -> Option<Value> {
        let engine = self.engine?;
        let files = self.manifest?.get("files")?;
        let snapshot = self.session.join("snapshot");
        fs::canonicalize(&snapshot).ok()?;
        let snapshot = pyos::resolve(&snapshot);
        let mut records = Map::new();
        for name in RECORDS {
            records.insert(name.into(), measure(&self.keep.join(name), bytes).ok()?);
        }
        let mut engine_records = Map::new();
        engine_files(engine, engine, &mut engine_records, bytes).ok()?;
        let mut evidence = json!({
            "schema": 1, "snapshot": snapshot.to_str()?, "files": files, "records": records,
            "engine": {"root": engine.to_str()?, "files": engine_records},
        });
        if let Some(stored) = self.manifest?.get("stored") {
            evidence["stored"] = stored.clone();
        }
        Some(evidence)
    }
}

fn proof(evidence: &Value, report: &RebuildReport) -> Option<String> {
    let (mut rebuilt, mut pristine) = (report.rebuilt.clone(), report.pristine.clone());
    rebuilt.sort();
    pristine.sort();
    let unmatched: Map<_, _> = report
        .unmatched
        .iter()
        .map(|(name, state)| (name.clone(), json!(state)))
        .collect();
    let mut record = evidence.clone();
    record["report"] = json!({"rebuilt": rebuilt, "pristine": pristine, "unmatched": unmatched});
    identity_key(&record).ok()
}

pub(in crate::mobile_snapshot) fn text_refusals(keep: &Path) -> Result<Vec<String>, PyError> {
    let mut names: Vec<_> = super::super::translation::previous_refusals(&keep.join(RECORDS[2]))
        .into_iter()
        .collect();
    if let Some(name) = names.iter().find(|name| !pyos::is_ascii_decimal(name)) {
        return Err(PyError::value(format!(
            "invalid literal for int() with base 10: {}",
            crate::catalog::py_repr(name)
        )));
    }
    names.sort_by_key(|name| decimal_key(name));
    Ok(names)
}

#[derive(Clone)]
struct Entry {
    proof: String,
    accepted: Vec<String>,
    refused: IndexMap<String, String>,
}

#[derive(Default)]
pub struct Cache(Mutex<IndexMap<String, Entry>>);

#[derive(Default)]
pub struct Stats {
    pub computed: u64,
    pub reused: u64,
    pub invalidated: u64,
    pub recorded: u64,
    pub unproven: u64,
    pub proof_bytes: u64,
    pub decide_seconds: f64,
}

impl Stats {
    pub fn json(&self) -> Value {
        json!({"computed": self.computed, "reused": self.reused, "invalidated": self.invalidated,
               "recorded": self.recorded, "unproven": self.unproven, "proof_bytes": self.proof_bytes,
               "decide_seconds": self.decide_seconds})
    }
}

impl Cache {
    pub fn clear(&self) {
        self.0.lock().expect("decision cache poisoned").clear();
    }

    /// A build can reuse only a refusal. A Re-download plan can reuse any proved decision.
    pub fn decide(
        &self,
        inputs: &Inputs<'_>,
        report: &RebuildReport,
        re_download: bool,
    ) -> Result<(Decision, Stats), PyError> {
        let mut stats = Stats::default();
        let before = inputs.evidence(&mut stats.proof_bytes);
        let key = before
            .as_ref()
            .and_then(|record| Some((record["snapshot"].as_str()?, proof(record, report)?)));
        if let Some((snapshot, proof)) = &key {
            let mut cache = self.0.lock().expect("decision cache poisoned");
            if let Some(kept) = cache.get(*snapshot) {
                if &kept.proof != proof {
                    cache.shift_remove(*snapshot);
                    stats.invalidated += 1;
                } else if re_download || !kept.refused.is_empty() {
                    stats.reused += 1;
                    return Ok((
                        Decision {
                            accepted: kept.accepted.clone(),
                            refused: kept.refused.clone(),
                            ..Default::default()
                        },
                        stats,
                    ));
                }
            }
        }
        let target = inputs.session.join(if re_download {
            "restore-trial"
        } else {
            "pristine"
        });
        let started = std::time::Instant::now();
        let decision = (|| {
            let delta = pristine_delta::read(&inputs.keep.join(pristine_delta::DELTA_NAME))?;
            if let Some(manifest) = inputs.manifest {
                let required: std::collections::HashSet<&str> = delta
                    .files
                    .iter()
                    .map(|entry| entry.path.as_str())
                    .chain(report.unmatched.keys().map(String::as_str))
                    .filter_map(|name| name.split('/').next())
                    .collect();
                super::super::require_materialized_packages(manifest, required)?;
            }
            let refusals = text_refusals(inputs.keep)?;
            decide(
                &inputs.session.join("snapshot/packages"),
                &target,
                &delta,
                report,
                &refusals,
            )
        })();
        stats.decide_seconds = started.elapsed().as_secs_f64();
        if re_download {
            let _ = pyos::rmtree(&target);
        }
        let decision = decision?;
        stats.computed = 1;
        if let Some((snapshot, proof)) = key
            && inputs.evidence(&mut stats.proof_bytes) == before
            && decision.failed.is_empty()
        {
            let mut cache = self.0.lock().expect("decision cache poisoned");
            cache.shift_remove(snapshot);
            cache.insert(
                snapshot.to_owned(),
                Entry {
                    proof,
                    accepted: decision.accepted.clone(),
                    refused: decision.refused.clone(),
                },
            );
            if cache.len() > LIMIT {
                cache.shift_remove_index(0);
            }
            stats.recorded = 1;
        } else {
            stats.unproven = 1;
        }
        Ok((decision, stats))
    }
}
