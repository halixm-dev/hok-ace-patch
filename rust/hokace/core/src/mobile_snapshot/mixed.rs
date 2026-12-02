//! Mixed-package selection and asset restore for Android build and Re-download.

use std::fs::{self, File};
use std::io;
use std::path::Path;

use indexmap::IndexMap;
use serde_json::{Value, json};

use crate::asset_fingerprints;
use crate::pristine_delta::{self, Delta, Layer, RebuildReport};
use crate::pyos;
use crate::scan::PyError;

pub mod cache;

pub type Taken = IndexMap<String, IndexMap<String, String>>;

#[derive(Clone, Default)]
pub struct Decision {
    pub accepted: Vec<String>,
    pub taken: Taken,
    pub refused: IndexMap<String, String>,
    pub failed: Vec<String>,
    pub restores: u64,
    pub copied_bytes: u64,
}

impl Decision {
    /// Confirm that the mixed decision leaves a usable layer, with the bridge's refusal text.
    pub fn confirm(&self, translated: &[String], report: &RebuildReport) -> Result<(), PyError> {
        let verdict = pristine_delta::layer_verdict(translated, Some(report), Some(&self.refused));
        match verdict.kind {
            Layer::Changed => {
                let mut paths: Vec<_> = report.unmatched.iter().collect();
                paths.sort_by(|(a, _), (b, _)| a.cmp(b));
                let paths = paths
                    .iter()
                    .map(|(name, state)| format!("{name} ({state})"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let names = self
                    .refused
                    .keys()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(", ");
                let reasons = self
                    .refused
                    .iter()
                    .map(|(name, reason)| format!("package {name}: {reason}"))
                    .collect::<Vec<_>>()
                    .join("; ");
                Err(PyError::new(
                    "PatchError",
                    format!(
                        "A game update kept part of this patcher's translation: package {names}. Re-download those packages: the patcher deletes only their files, then open the game, let it download them to the login screen, close it, and patch again. The game files changed since the last patch (a game update or repair): {paths} ({reasons})."
                    ),
                ))
            }
            Layer::Uncovered => Err(uncovered(&verdict.names)),
            _ => Ok(()),
        }
    }

    pub fn to_json(&self) -> Value {
        let taken: serde_json::Map<String, Value> = self
            .taken
            .iter()
            .map(|(package, files)| {
                (
                    package.clone(),
                    Value::Object(
                        files
                            .iter()
                            .map(|(name, hash)| (name.clone(), Value::String(hash.clone())))
                            .collect(),
                    ),
                )
            })
            .collect();
        let refused: serde_json::Map<String, Value> = self
            .refused
            .iter()
            .map(|(package, reason)| (package.clone(), Value::String(reason.clone())))
            .collect();
        json!([
            self.accepted,
            taken,
            refused,
            self.failed,
            self.restores,
            self.copied_bytes
        ])
    }
}

pub(super) fn uncovered(names: &[String]) -> PyError {
    use super::removal::CLEAR_DATA;
    PyError::new(
        "PatchError",
        format!(
            "Translated game files the patcher has no record of: {}. {CLEAR_DATA}",
            names.join(", ")
        ),
    )
}

pub(super) struct RestoredLayer {
    pub hashes: IndexMap<String, String>,
    pub changed: IndexMap<String, Vec<String>>,
    pub deleted: Vec<String>,
}

/// Gather pristine hashes and the changed files returned by a successful mixed restore.
pub(super) fn restored_layer(
    manifest: &Value,
    delta: &Delta,
    replaced: &[String],
    taken: Taken,
) -> Result<RestoredLayer, PyError> {
    let (mut hashes, mut changed, mut deleted) = (IndexMap::new(), IndexMap::new(), Vec::new());
    for entry in &delta.files {
        if replaced.contains(&entry.path) {
            continue;
        }
        if let Some(hash) = &entry.pristine_sha256 {
            hashes.insert(entry.path.clone(), hash.clone());
        } else {
            deleted.push(entry.path.clone());
        }
    }
    for (package, files) in taken {
        let mut paths = Vec::new();
        for (name, hash) in files {
            let snapshot_name = format!("packages/{name}");
            let original = manifest["files"]
                .get(&snapshot_name)
                .ok_or_else(|| PyError::key(&snapshot_name))?
                .get("sha256")
                .ok_or_else(|| PyError::key("sha256"))?;
            if original.as_str() != Some(&hash) {
                paths.push(name.clone());
            }
            hashes.insert(name, hash);
        }
        changed.insert(package, paths);
    }
    Ok(RestoredLayer {
        hashes,
        changed,
        deleted,
    })
}

fn package_of(file: &str) -> &str {
    file.split('/').next().unwrap_or_default()
}

fn delta_error(reason: impl Into<String>) -> PyError {
    PyError::new("DeltaError", reason)
}

fn restore_package(
    packages: &Path,
    target: &Path,
    delta: &Delta,
    package: &str,
    decision: &mut Decision,
) -> Result<IndexMap<String, String>, PyError> {
    if delta
        .files
        .iter()
        .any(|entry| entry.created() && package_of(&entry.path) == package)
    {
        return Err(delta_error("the patch created one of its files"));
    }
    let recorded = delta
        .assets
        .as_ref()
        .and_then(|assets| assets.get(package))
        .ok_or_else(|| PyError::key(package))?;
    decision.restores += 1;
    let copy = target.join(package);
    let _ = pyos::rmtree(&copy);
    pyos::mkdir(&copy, false)?;
    let source = packages.join(package);
    for item in fs::read_dir(&source).map_err(|error| PyError::os(&error, &source))? {
        let item = item.map_err(|error| PyError::os(&error, &source))?;
        let path = item.path();
        if !pyos::is_file(&path)? {
            return Err(delta_error(format!(
                "{} is not a file",
                item.file_name().to_string_lossy()
            )));
        }
        let dest = copy.join(item.file_name());
        let mut input = File::open(&path).map_err(|error| PyError::os(&error, &path))?;
        let mut output = File::create(&dest).map_err(|error| PyError::os(&error, &dest))?;
        io::copy(&mut input, &mut output).map_err(|error| PyError::os(&error, &dest))?;
        decision.copied_bytes += fs::metadata(&path)
            .map_err(|error| PyError::os(&error, &path))?
            .len();
    }
    let bodies = delta
        .bodies
        .as_ref()
        .and_then(|bodies| bodies.get(package))
        .ok_or_else(|| PyError::key(package))?;
    pristine_delta::restore_assets(&copy, recorded, bodies)?;
    let current =
        asset_fingerprints::package_assets(&copy, Some(&recorded.keys().cloned().collect()))?;
    let left = recorded
        .iter()
        .filter(|(name, (_, staged))| {
            let fingerprint = current.get(*name).and_then(|value| value.as_deref());
            match fingerprint {
                Some(value) => staged.as_str() == Some(value),
                None => staged.is_null(),
            }
        })
        .count();
    if left != 0 {
        return Err(delta_error(format!(
            "{left} assets still translated after restore"
        )));
    }
    let mut paths = fs::read_dir(&copy)
        .and_then(|entries| {
            entries
                .map(|entry| entry.map(|item| item.path()))
                .collect::<std::io::Result<Vec<_>>>()
        })
        .map_err(|error| PyError::os(&error, &copy))?;
    if cfg!(windows) {
        paths.sort_by_key(|path| path.as_os_str().to_string_lossy().to_lowercase());
    } else {
        paths.sort();
    }
    paths
        .into_iter()
        .map(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            Ok((
                format!("{package}/{name}"),
                pristine_delta::sha256_file(&path)?,
            ))
        })
        .collect()
}

/// Restore carried-over translations into a private copy and report what still needs Re-download.
/// The caller supplies the earlier text-signal refusals in numeric package order.
pub fn decide(
    packages: &Path,
    target: &Path,
    delta: &Delta,
    report: &RebuildReport,
    text_refusals: &[String],
) -> Result<Decision, PyError> {
    let (accepted, mut restorable, refused) =
        pristine_delta::accept_replaced(packages, delta, report, None)?;
    let mut decision = Decision {
        accepted,
        taken: IndexMap::new(),
        refused,
        failed: Vec::new(),
        restores: 0,
        copied_bytes: 0,
    };
    for package in text_refusals {
        let before = decision.accepted.len();
        decision.accepted.retain(|file| package_of(file) != package);
        if restorable.shift_remove(package).is_some() || decision.accepted.len() != before {
            decision.refused.insert(
                package.clone(),
                "a build over it read translated text".into(),
            );
        }
    }
    for (package, reason) in restorable {
        match restore_package(packages, target, delta, &package, &mut decision) {
            Ok(hashes) => {
                decision.taken.insert(package, hashes);
            }
            Err(error) => {
                let _ = pyos::rmtree(&target.join(&package));
                decision.refused.insert(
                    package.clone(),
                    format!("{reason}, and restoring them failed ({})", error.message),
                );
                decision.failed.push(package);
            }
        }
    }
    Ok(decision)
}
