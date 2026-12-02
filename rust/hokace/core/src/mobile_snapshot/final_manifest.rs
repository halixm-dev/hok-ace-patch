//! Verify Android staging output before publishing a reusable receipt.

use std::{collections::HashSet, fs, path::Path, sync::LazyLock};

use regex::Regex;
use serde_json::{Map, Value, json};

use crate::{
    pristine_delta,
    pyos::{self, Call, Layout},
    run_artifacts::{artifact, is_hash, keys_are, read_record, relative_path, tree_manifest},
    scan::PyError,
};

const DELTA: &str = "pristine-delta.bin";
const SUMMARY: &str = "bridge-summary.json";
const MANIFEST: &str = "final-manifest.json";
const REPORT_KEYS: &[&str] = &[
    "status",
    "package_id",
    "replacement_count",
    "verified_unrelated_assets",
    "batch_builder_invocations",
    "position_reference_updates",
    "position_reference_insertions",
    "slot_donation_updates",
    "assets",
    "files",
];

static METADATA: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\Apackage([0-9]+)_metadata_[a-z0-9_]{8}\z").unwrap());
static STAGE_REPORT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\Apackage([0-9]+)_stage_manifest\.json\z").unwrap());

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn shard_name(package: &str, name: &str) -> bool {
    let Some(suffix) = name
        .strip_prefix(package)
        .and_then(|rest| rest.strip_suffix(".db"))
    else {
        return false;
    };
    suffix.is_empty() || suffix.strip_prefix('_').is_some_and(digits)
}

fn nonnegative_fields(value: &Value, names: &[&str]) -> bool {
    names.iter().all(|&name| value[name].as_u64().is_some())
}

fn verify_stage_report(path: &Path, package: &str, actual: &Value) -> Result<(), PyError> {
    let report = read_record(path)?;
    let fields = report.as_object().expect("read_record returns an object");
    let native = fields.get("native_verification");
    if fields.len() != REPORT_KEYS.len() + usize::from(native.is_some())
        || !REPORT_KEYS.iter().all(|key| fields.contains_key(*key))
        || report["status"] != "verified"
        || report["package_id"] != package
        || !nonnegative_fields(
            &report,
            &[
                "replacement_count",
                "verified_unrelated_assets",
                "batch_builder_invocations",
            ],
        )
        || ![
            "position_reference_updates",
            "position_reference_insertions",
            "slot_donation_updates",
        ]
        .iter()
        .all(|&key| report[key].is_array())
        || native.is_some_and(|value| !value.is_object())
    {
        return Err(artifact("Invalid runtime stage report"));
    }
    let (Some(assets), Some(files)) = (report["assets"].as_array(), report["files"].as_array())
    else {
        return Err(artifact("Invalid runtime stage report"));
    };
    if report["replacement_count"].as_u64() != Some(assets.len() as u64) {
        return Err(artifact("Invalid runtime stage report"));
    }
    let mut seen = HashSet::new();
    for item in assets {
        if !keys_are(item, &["hash", "raw_size", "raw_sha256", "chunks"])
            || !item["hash"].as_str().is_some_and(|hash| {
                hash.len() == 16
                    && hash
                        .bytes()
                        .all(|byte| matches!(byte, b'0'..=b'9' | b'A'..=b'F'))
                    && seen.insert(hash)
            })
            || !is_hash(&item["raw_sha256"])
            || !nonnegative_fields(item, &["raw_size", "chunks"])
        {
            return Err(artifact("Invalid runtime stage asset report"));
        }
    }
    seen.clear();
    for item in files {
        if !keys_are(item, &["name", "source_sha256", "staged_sha256"])
            || !item["name"].as_str().is_some_and(|name| {
                shard_name(package, name)
                    && actual.get(format!("{package}/{name}")).is_some()
                    && seen.insert(name)
            })
            || !is_hash(&item["source_sha256"])
            || !is_hash(&item["staged_sha256"])
        {
            return Err(artifact("Invalid runtime stage file report"));
        }
    }
    if files.is_empty() {
        return Err(artifact("Empty runtime stage file report"));
    }
    Ok(())
}

fn children(path: &Path) -> Result<Vec<fs::DirEntry>, PyError> {
    fs::read_dir(path)
        .and_then(Iterator::collect)
        .map_err(|error| pyos::os_error(&error, Call::Win, &[path]))
}

fn payload_hashes(output: &Path) -> Result<Map<String, Value>, PyError> {
    // Validate the entire tree, including reports excluded from the payload.
    let actual = tree_manifest(output, &[])?;
    let mut payload = Map::new();
    for entry in children(output)? {
        let path = entry.path();
        let file_name = entry.file_name();
        let name = file_name.to_string_lossy();
        if digits(&name) && path.is_dir() {
            let files = children(&path)?;
            if files.is_empty() || files.iter().any(|child| !child.path().is_file()) {
                return Err(artifact("Empty or nested staged package output"));
            }
            let prefix = format!("{name}/");
            for (file, identity) in actual.as_object().expect("tree_manifest returns an object") {
                if file.starts_with(&prefix) {
                    payload.insert(file.clone(), identity["sha256"].clone());
                }
            }
            continue;
        }
        if name == "device_patch_summary.json" && path.is_file() {
            continue;
        }
        if let Some(captures) = METADATA.captures(&name)
            && path.is_dir()
        {
            if !children(&path)?.is_empty() || !output.join(&captures[1]).is_dir() {
                return Err(artifact(
                    "Runtime metadata directory is nonempty or orphaned",
                ));
            }
            continue;
        }
        let report = STAGE_REPORT.captures(&name);
        let package = if name == "unity19_stage_manifest.json" {
            Some("19")
        } else {
            report
                .as_ref()
                .and_then(|caps| caps.get(1))
                .map(|m| m.as_str())
        };
        let Some(package) = package.filter(|_| path.is_file()) else {
            return Err(artifact(format!("Unknown staged output: {name}")));
        };
        if name == "package19_stage_manifest.json" || !output.join(package).is_dir() {
            return Err(artifact("Runtime stage report package differs"));
        }
        verify_stage_report(&path, package, &actual)?;
    }
    Ok(payload)
}

fn declared(value: &Value) -> Result<HashSet<&str>, PyError> {
    let values = value
        .as_array()
        .filter(|items| items.iter().all(Value::is_string))
        .ok_or_else(|| artifact("Invalid declared output list"))?;
    let mut names = HashSet::new();
    for value in values {
        if !names.insert(relative_path(value)?) {
            return Err(artifact("Duplicate declared output"));
        }
    }
    Ok(names)
}

fn validate(
    result: &Path,
    remove: bool,
    publishing: bool,
) -> Result<pristine_delta::Delta, PyError> {
    let hashes = read_record(&result.join("staged-hashes.json"))?;
    let hashes = hashes.as_object().expect("read_record returns an object");
    let summary = read_record(&result.join(SUMMARY))?;
    let empty = json!({});
    let pristine = summary.get("pristine").unwrap_or(&empty);
    if !pristine.is_object() {
        return Err(artifact("Invalid bridge pristine summary"));
    }
    let empty = json!([]);
    let restored = declared(pristine.get("restored").unwrap_or(&empty))?;
    if restored.iter().any(|name| !hashes.contains_key(*name)) {
        return Err(artifact("Declared restored output is missing"));
    }
    if remove && declared(&summary["removed"])? != hashes.keys().map(String::as_str).collect() {
        return Err(artifact(
            "Remove output differs from declared removed files",
        ));
    }
    if payload_hashes(&result.join("out"))? != *hashes {
        return Err(artifact(if publishing {
            "Final staged hashes omit or differ from output"
        } else {
            "Final staged output changed"
        }));
    }
    let delta = pristine_delta::read(&result.join(DELTA))?;
    if remove {
        if !delta.files.is_empty() {
            return Err(artifact(if publishing {
                "Remove delta is not empty"
            } else {
                "Final session delta differs"
            }));
        }
    } else {
        let staged: Map<String, Value> = delta
            .files
            .iter()
            .map(|entry| (entry.path.clone(), json!(entry.staged_sha256)))
            .collect();
        if staged != *hashes {
            return Err(artifact(if publishing {
                "Session delta does not describe the full staged output"
            } else {
                "Final session delta differs"
            }));
        }
    }
    Ok(delta)
}

pub(super) fn verify(result: &Path, remove: bool) -> Result<(), PyError> {
    validate(result, remove, false).map(drop)
}

pub(super) fn redownload_done(result: &Path) -> Result<Value, PyError> {
    let summary = result.join(SUMMARY);
    if !pyos::exists(&summary)? || pyos::exists(&result.join("reuse-provenance.json"))? {
        return Ok(Value::Null);
    }
    let claim = read_record(&summary)?["redownload_done"].clone();
    if !claim.is_null()
        && (!keys_are(&claim, &["size", "sha256"])
            || claim["size"].as_u64().is_none()
            || !is_hash(&claim["sha256"]))
    {
        return Err(artifact("Invalid Re-download record claim"));
    }
    Ok(claim)
}

pub(super) fn finalization_plan(result: &Path, remove: bool) -> Result<Value, PyError> {
    let delta = validate(result, remove, false)?;
    let digest = pyos::sha256_file(&result.join(DELTA))?;
    let mut hashes: Vec<_> = delta.staged_hashes().into_iter().collect();
    hashes.sort();
    let claim = redownload_done(result)?;
    Ok(json!({
        "schema": 1, "remove": remove, "files": delta.files.len(), "bytes": delta.range_bytes(),
        "delta_sha256": digest, "staged_hashes": hashes, "redownload_done": claim
    }))
}

pub(super) fn write(result: &Path, remove: bool) -> Result<(), PyError> {
    validate(result, remove, true)?;
    let Value::Object(mut files) = tree_manifest(result, &[])? else {
        unreachable!("tree_manifest returns an object");
    };
    files.shift_remove(SUMMARY);
    files.shift_remove(MANIFEST);
    if !remove {
        files.shift_remove(DELTA);
    }
    pyos::write_text(
        &result.join(MANIFEST),
        &pyos::dumps(&json!({"schema": 1, "files": files}), Layout::InlineSorted),
    )
}
