//! Read-only Re-download inspection and publication of the exact review scope.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use super::build_checkpoint::{MixedMeasurement, delta_identity};
use super::mixed::{self, cache};
use super::{package_files_at, removal, verify_snapshot};
use crate::pristine_delta::{self as delta, Delta, RebuildReport, decimal_key};
use crate::pyos::{self, Layout};
use crate::run_artifacts::{file_identity, identity_key, read_record};
use crate::scan::{Package, PyError};
use crate::{broken_list, catalog, hand_card_titles, languages, mobile_graphics, qts_relocate};

const REFUSED: &str = "package-refused.json";
const RECORDS: [&str; 2] = [removal::REDOWNLOAD, "restore-refused.json"];
type Reasons = IndexMap<String, String>;

fn refusal(message: impl Into<String>) -> PyError {
    PyError::new("PatchError", message)
}

fn read_delta<E: From<PyError>>(
    keep: &Path,
    cause: &impl Fn(PyError, PyError) -> E,
) -> Result<Option<Delta>, E> {
    removal::read_kept_delta(keep).map_err(|error| {
        if error.class == "DeltaError" {
            cause(removal::damaged_delta(&error), error)
        } else {
            error.into()
        }
    })
}

fn measured_failures(inputs: &cache::Inputs<'_>, files: &Map<String, Value>) -> Option<Reasons> {
    let record = read_record(&inputs.session.join(REFUSED)).ok()?;
    let packages = record["packages"].as_object()?;
    if record.as_object()?.len() != 3
        || !(record["schema"].as_f64() == Some(1.0) || record["schema"].as_bool() == Some(true))
        || packages.is_empty()
    {
        return None;
    }
    let mut reasons = Reasons::new();
    for (name, reason) in packages {
        if !pyos::is_ascii_decimal(name)
            || (name.len() > 1 && name.starts_with('0'))
            || !files
                .keys()
                .any(|file| file.starts_with(&format!("packages/{name}/")))
        {
            return None;
        }
        reasons.insert(
            name.clone(),
            reason.as_str().filter(|text| !text.is_empty())?.into(),
        );
    }
    let mut bytes = 0;
    let evidence = inputs.evidence(&mut bytes)?;
    (record["evidence"].as_str()? == identity_key(&evidence).ok()?).then_some(reasons)
}

fn stuck_packages<E: From<PyError>>(
    session: &Path,
    keep: &Path,
    manifest: &Value,
    cause: &impl Fn(PyError, PyError) -> E,
) -> Result<Reasons, E> {
    super::require_stored_if_listed(manifest, "Watchdog/BrokenList.db")?;
    let path = session.join("snapshot/Watchdog/BrokenList.db");
    let listed = broken_list::read(&path).map_err(|error| PyError::os(&error, &path))?;
    if listed.assets.is_empty() {
        return Ok(Reasons::new());
    }
    let kept = read_delta(keep, cause)?;
    let known = delta::load_staged_hashes(&keep.join(delta::STAGED_HASHES_NAME));
    let translated = package_files_at(manifest, &known);
    let ours: HashSet<_> = kept
        .iter()
        .flat_map(|kept| kept.files.iter().map(|entry| &entry.path))
        .chain(&translated)
        .filter_map(|name| name.split('/').next())
        .collect();
    let mut stuck: Vec<_> = listed.assets.into_iter().collect();
    stuck.sort_by_key(|(name, _)| decimal_key(name));
    Ok(stuck
        .into_iter()
        .filter(|(name, _)| ours.contains(name.as_str()))
        .map(|(name, assets)| {
            (
                name,
                format!("{} assets the game could not patch", assets.len()),
            )
        })
        .collect())
}

fn mixed_packages<E: From<PyError>>(
    inputs: &cache::Inputs<'_>,
    manifest: &Value,
    decisions: &cache::Cache,
    measured: &mut Option<MixedMeasurement>,
    cause: &impl Fn(PyError, PyError) -> E,
) -> Result<Reasons, E> {
    let Some(kept) = read_delta(inputs.keep, cause)? else {
        let mut refused = super::translation::previous_refusals(&inputs.keep.join(RECORDS[1]))
            .into_iter()
            .filter(|name| {
                pyos::is_ascii_decimal(name)
                    && manifest["files"].as_object().is_some_and(|files| {
                        files
                            .keys()
                            .any(|file| file.starts_with(&format!("packages/{name}/")))
                    })
            })
            .collect::<Vec<_>>();
        refused.sort_by_key(|name| decimal_key(name));
        return Ok(refused
            .into_iter()
            .map(|name| (name, "another patcher translated this package".to_owned()))
            .collect());
    };
    let required: HashSet<&str> = kept
        .files
        .iter()
        .filter_map(|entry| entry.path.split('/').next())
        .collect();
    super::require_materialized_packages(manifest, required)?;
    let mut report = RebuildReport::default();
    for entry in &kept.files {
        let state = delta::classify(entry, &inputs.session.join("snapshot/packages"))?;
        match state {
            delta::MISSING | delta::CHANGED => {
                report.unmatched.insert(entry.path.clone(), state);
            }
            delta::REBUILT => report.rebuilt.push(entry.path.clone()),
            _ => report.pristine.push(entry.path.clone()),
        }
    }
    let known = delta::load_staged_hashes(&inputs.keep.join(delta::STAGED_HASHES_NAME));
    if report.complete() || package_files_at(manifest, &known).is_empty() {
        return Ok(Reasons::new());
    }
    let (decision, stats) = decisions.decide(inputs, &report, true)?;
    *measured = Some((stats, decision.restores, decision.copied_bytes));
    Ok(decision.refused)
}

pub(crate) fn graphics_candidates(engine: &Path) -> Result<HashSet<u64>, PyError> {
    let mut wanted: HashSet<_> = mobile_graphics::LABEL_ATLASES
        .iter()
        .map(|(hash, _)| *hash)
        .collect();
    let checked_catalog = |language| {
        let language = languages::get(language).expect("known language");
        let folder = engine.join(language.catalog);
        if !pyos::is_file(&folder.join("catalog.json.gz"))? {
            return Err(refusal(format!(
                "The {} catalog is missing from the engine",
                language.name
            )));
        }
        Ok(folder)
    };
    wanted.extend(
        hand_card_titles::load_card_edits(&checked_catalog("en")?)
            .map_err(|error| PyError::new(error.class, error.message))?
            .into_iter()
            .map(|(hash, _)| hash),
    );
    for language in ["en", "id"] {
        let catalog = catalog::load_catalog(&checked_catalog(language)?)
            .map_err(|error| PyError::new(error.class, error.message))?;
        wanted.extend(
            mobile_graphics::catalog_graphics(&catalog.graphics)
                .into_keys()
                .filter_map(|hash| u64::try_from(hash).ok()),
        );
    }
    Ok(wanted)
}

struct Inspection(PathBuf);

impl Inspection {
    fn create(session: &Path) -> Result<Self, PyError> {
        loop {
            let path = session.join(format!("redownload-inspection-{}", pyos::random_hex()));
            match create_directory(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.class == "FileExistsError" => continue,
                Err(error) => return Err(error),
            }
        }
    }
}

fn create_directory(path: &Path) -> Result<(), PyError> {
    fs::create_dir(path).map_err(|error| pyos::os_error(&error, pyos::Call::Win, &[path]))
}

fn plan_location(session: &Path, plan_root: Option<&Path>) -> Result<PathBuf, PyError> {
    let session = pyos::resolve(session);
    let Some(target) = plan_root.map(pyos::resolve) else {
        return Ok(session);
    };
    if !target.parent().is_some_and(|parent| {
        parent
            .file_name()
            .is_some_and(|name| name == "redownload-plans")
            && parent
                .parent()
                .is_some_and(|owner| pyos::same_path(owner, &session))
    }) {
        return Err(refusal(
            "A Re-download plan belongs in its own session folder",
        ));
    }
    Ok(target)
}

impl Drop for Inspection {
    fn drop(&mut self) {
        let _ = pyos::rmtree(&self.0);
    }
}

fn inspect_package(
    packages: &Path,
    target_parent: &Path,
    keep: &Path,
    name: &str,
    opened: &Package,
    wanted: &HashSet<u64>,
    kept: &mut Option<Option<Delta>>,
) -> Result<Option<String>, PyError> {
    let source = packages.join(name);
    let mut failures = qts_relocate::unreachable_slots(opened, wanted)?;
    if failures.is_empty() {
        return Ok(None);
    }
    if kept.is_none() {
        *kept = Some(read_delta::<PyError>(keep, &|error, _| error)?);
    }
    if let Some(kept) = kept.as_ref().and_then(Option::as_ref) {
        let mut local = Delta {
            files: kept
                .files
                .iter()
                .filter(|entry| entry.path.split('/').next() == Some(name))
                .cloned()
                .collect(),
            info: Value::Null,
            assets: None,
            bodies: None,
        };
        if !local.files.is_empty() {
            local.assets = kept.assets.as_ref().map(|assets| {
                assets
                    .get(name)
                    .map(|value| IndexMap::from([(name.into(), value.clone())]))
                    .unwrap_or_default()
            });
            local.bodies = kept.bodies.as_ref().map(|bodies| {
                bodies
                    .get(name)
                    .map(|value| IndexMap::from([(name.into(), value.clone())]))
                    .unwrap_or_default()
            });
            let target = Inspection::create(target_parent)?;
            let copy = target.0.join(name);
            pyos::copytree(&source, &copy, false)?;
            let report = delta::rebuild(packages, &local, &target.0, None, &mut |_| {})?;
            if !report.complete() {
                let decision = mixed::decide(
                    packages,
                    &target.0,
                    &local,
                    &report,
                    &cache::text_refusals(keep)?,
                )?;
                if !decision.refused.is_empty() {
                    return decision
                        .refused
                        .get(name)
                        .cloned()
                        .map(Some)
                        .ok_or_else(|| PyError::key(name));
                }
            }
            failures = qts_relocate::unreachable_slots(&Package::open(&copy)?, wanted)?;
        }
    }
    Ok(failures.first().map(|(shard, key, offset)| {
        format!(
            "{}; {} unreachable texture chunks",
            qts_relocate::unreachable(shard, *key, *offset).message,
            failures.len()
        )
    }))
}

/// Build the review scope from a verified session. Game files are never written.
pub fn plan<E: From<PyError>>(
    engine: &Path,
    session: &Path,
    keep: &Path,
    plan_root: Option<&Path>,
    decisions: &cache::Cache,
    measured: &mut Option<MixedMeasurement>,
    cause: impl Fn(PyError, PyError) -> E,
) -> Result<(Value, Value), E> {
    let session = &pyos::resolve(session);
    let engine = &pyos::resolve(engine);
    let keep = &pyos::resolve(keep);
    let manifest = verify_snapshot(&pyos::resolve(&session.join("snapshot")))?;
    let target = plan_location(session, plan_root)?;
    if plan_root.is_some() {
        pyos::mkdir(target.parent().expect("validated plan location"), true)?;
        create_directory(&target)?;
    }
    let output = target.join("out");
    let hashes_path = target.join("staged-hashes.json");
    if pyos::exists(&output)? || pyos::exists(&hashes_path)? {
        return Err(refusal("Re-download requires a fresh session layout").into());
    }
    let files = manifest["files"].as_object().expect("verified snapshot");
    let inputs = cache::Inputs {
        engine: Some(engine),
        session,
        keep,
        manifest: Some(&manifest),
    };
    let mut named = measured_failures(&inputs, files).unwrap_or_default();
    named.extend(stuck_packages(session, keep, &manifest, &cause)?);
    let mut packages = mixed_packages(&inputs, &manifest, decisions, measured, &cause)?;
    packages.extend(named);
    super::require_materialized_packages(&manifest, packages.keys().map(String::as_str))?;
    let wanted = graphics_candidates(engine)?;
    let mut candidates: Vec<_> = files
        .keys()
        .filter_map(|path| {
            let name = path.strip_prefix("packages/")?.split('/').next()?;
            (pyos::is_ascii_decimal(name) && !packages.contains_key(name)).then_some(name)
        })
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    candidates.sort_by_key(|name| (decimal_key(name), *name));
    // Materialization of candidate shards is checked only when a package's index hits wanted keys.
    let stored = super::stored_paths(&manifest)?;
    let mut kept = None;
    let source = session.join("snapshot/packages");
    for name in candidates {
        let index = format!("packages/{name}/{name}.db");
        if files.contains_key(&index) && !stored.contains(&index) {
            return Err(refusal(format!("Snapshot is missing required file: {index}")).into());
        }
        let opened = Package::open(&source.join(name)).map_err(|error| {
            cause(
                refusal(format!(
                    "Re-download inspection could not finish package {name}: {}",
                    error.message
                )),
                error,
            )
        })?;
        if !opened.entries.keys().any(|key| wanted.contains(key)) {
            continue;
        }
        super::require_materialized_packages(&manifest, [name])?;
        let reason = inspect_package(&source, session, keep, name, &opened, &wanted, &mut kept)
            .map_err(|error| {
                cause(
                    refusal(format!(
                        "Re-download inspection could not finish package {name}: {}",
                        error.message
                    )),
                    error,
                )
            })?;
        if let Some(reason) = reason {
            packages.insert(name.into(), reason);
        }
    }
    if packages.is_empty() {
        let message = "No game files hold a translation the patcher cannot rebuild, so there is nothing to re-download. Open the game, let it finish its update, close it, then patch again.".to_owned();
        return Err(refusal(message.clone())
            .with_detail(crate::scan::PyErrorDetail::Refusal(
                crate::facade::Refusal::NothingToRedownload { message },
            ))
            .into());
    }
    let mut hashes = Map::new();
    for (path, entry) in files {
        if let Some((name, file)) = path
            .strip_prefix("packages/")
            .and_then(|path| path.split_once('/'))
            && !file.contains('/')
            && packages.contains_key(name)
        {
            hashes.insert(format!("{name}/{file}"), entry["sha256"].clone());
        }
    }
    let mut names: Vec<_> = hashes.keys().collect();
    names.sort_by_key(|name| {
        (
            decimal_key(name.split('/').next().unwrap_or_default()),
            *name,
        )
    });
    let packages: Map<_, _> = packages
        .into_iter()
        .map(|(name, reason)| (name, json!(reason)))
        .collect();
    let summary = json!({"redownload": names, "packages": packages});
    create_directory(&output)?;
    pyos::write_text(
        &output.join("device_patch_summary.json"),
        &pyos::dumps(&summary, Layout::Indent2),
    )?;
    pyos::write_text(
        &hashes_path,
        &pyos::dumps(&Value::Object(hashes), Layout::Indent2),
    )?;
    Ok((summary, manifest))
}

pub fn evidence<E: From<PyError>>(
    keep: &Path,
    cause: impl Fn(PyError, PyError) -> E,
) -> Result<Value, E> {
    let delta = delta_identity(Some(keep), cause)?;
    let mut records = Map::new();
    for name in RECORDS {
        let path = keep.join(name);
        let identity = if pyos::is_file(&path)? {
            file_identity(&path)?
        } else {
            Value::Null
        };
        records.insert(name.into(), identity);
    }
    Ok(json!({"delta": delta, "records": records}))
}

/// Keep the completed plan's package list so subsequent builds can wait for their downloads.
pub fn remember(session: &Path, keep: &Path, plan_root: Option<&Path>) -> Result<Value, PyError> {
    let source = plan_location(session, plan_root)?;
    let summary = pyos::read_json(&source.join("out/device_patch_summary.json"), false)?;
    let listed = pyos::subscript(&summary, "packages")?;
    let packages = pyos::iterate(listed)?;
    let mut names = Vec::with_capacity(packages.len());
    for package in &packages {
        let name = package
            .as_str()
            .ok_or_else(|| PyError::value("Invalid Re-download package"))?;
        if !pyos::is_ascii_decimal(name) {
            return Err(PyError::value(format!(
                "invalid literal for int() with base 10: {}",
                catalog::py_repr(name)
            )));
        }
        names.push(name);
    }
    names.sort_by_key(|name| decimal_key(name));
    pyos::mkdir(keep, true)?;
    let path = keep.join(removal::REDOWNLOAD);
    let marker = pyos::dumps(&json!({"packages": names}), Layout::Inline);
    delta::write_atomic(&path, marker.as_bytes())?;
    match pyos::unlink(&keep.join(RECORDS[1])) {
        Ok(()) => (),
        Err(error) if error.class == "FileNotFoundError" => (),
        Err(error) => return Err(error),
    }
    Ok(json!({"packages": names.len(), "record": file_identity(&path)?}))
}

pub fn review<E: From<PyError>>(
    summary: &Value,
    manifest: &Value,
    keep: &Path,
    cause: impl Fn(PyError, PyError) -> E,
) -> Result<Value, E> {
    let entries = manifest["files"].as_object().expect("verified snapshot");
    let identity = |entry: &Value| json!({"sha256": entry["sha256"], "bytes": entry["bytes"]});
    let files: Map<_, _> = summary["redownload"]
        .as_array()
        .expect("plan files")
        .iter()
        .map(|name| {
            let name = format!("packages/{}", name.as_str().expect("plan file name"));
            let entry = identity(&entries[&name]);
            (name, entry)
        })
        .collect();
    let mut paths: Vec<_> = entries
        .keys()
        .filter(|path| path.starts_with("Watchdog/"))
        .collect();
    paths.sort();
    let watchdog: Map<_, _> = paths
        .into_iter()
        .map(|path| (path.clone(), identity(&entries[path])))
        .collect();
    let kept = evidence(keep, cause)?;
    Ok(
        json!({"packages": summary["packages"], "files": files, "watchdog": watchdog,
              "delta": kept["delta"], "records": kept["records"]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_packages_surfaces_restore_refused_without_delta() {
        let base = std::env::temp_dir().join(format!(
            "hokace-redownload-foreign-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let session = base.join("session");
        let keep = base.join("keep");
        fs::create_dir_all(&session).unwrap();
        fs::create_dir_all(&keep).unwrap();
        fs::write(
            keep.join("restore-refused.json"),
            r#"{"packages":["10","2","99","bad"]}"#,
        )
        .unwrap();

        let manifest = json!({
            "files": {
                "packages/1/1.db": {"sha256": "aa", "bytes": 1},
                "packages/2/2.db": {"sha256": "bb", "bytes": 2},
                "packages/10/10.db": {"sha256": "cc", "bytes": 3}
            }
        });
        let inputs = cache::Inputs {
            engine: None,
            session: &session,
            keep: &keep,
            manifest: Some(&manifest),
        };
        let mut measured = None;
        let reasons = mixed_packages(
            &inputs,
            &manifest,
            &cache::Cache::default(),
            &mut measured,
            &|e, _| e,
        )
        .unwrap();
        let keys: Vec<&str> = reasons.keys().map(String::as_str).collect();
        assert_eq!(keys, vec!["2", "10"]);
        assert_eq!(
            reasons.get("2").map(String::as_str),
            Some("another patcher translated this package")
        );
        let _ = fs::remove_dir_all(&base);
    }
}
