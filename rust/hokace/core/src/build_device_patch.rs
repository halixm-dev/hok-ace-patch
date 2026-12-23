//! `tools/build_device_patch.py` (`build_patch`, the staging summary contract) and
//! `tools/build_mobile_patch.py` (`synthetic_metadata_builder`): scan an updated Android install,
//! stage the catalog's tables in place, relocate what will not fit, port the textures, repair the card
//! dictionaries, append the prime-only content, and write `device_patch_summary.json`.
//!
//! The in-place stager (`wxq_patch.unity_package_installer.stage_unity_package` and
//! `capacity_report`) is the runtime's, a Wave 7 unit, so it is a [`Stager`] the caller supplies, as
//! the PC engine takes its `RunHost`. A stager failure carries what `attribute_failure` reads from
//! Python: the exception's class and text, whether it is a `RuntimeError`, and the `file_hash` local
//! of the stager frame it left.
//!
//! Held to `rust/harness/build_patch_tap.py`. `qts_relocate.BTREE_FALLBACKS` is read from the scan's
//! own report: the passes after it read the staged copies, whose trees always read.
//! `rebuild_prime_packages` is not here: `REBUILD_PACKAGES` is empty and the builder is not ported.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Instant;

use indexmap::IndexMap;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::catalog::{self, CatalogData};
use crate::catalog_supplement::{self, Supplement};
use crate::catalog_updates;
use crate::device_extensions::{
    self, exclude_extra_chunks, relocate_text, repair_card_dictionaries,
};
use crate::languages::{self, Language};
use crate::package_rebuild::{self, REBUILD_PACKAGES, Transform};
use crate::pyos::{self, Layout};
use crate::scan::{self, Package, PyError};
use crate::{extra_text, resource_tokens, terminology};

pub const RETRY_SCHEMA: i64 = 1;
/// A retry proof pre-routes tables only after this many independent baseline runs observed the
/// same key, the same failures and the same drops (`confirm_retry_proofs`).
pub const RETRY_PROOF_CONFIRMATIONS: i64 = 2;
pub const ERROR_TEXT_LIMIT: usize = 500;
const SLOT_ERROR: &str = "no safe insertion point for slot ";

/// A stager exception as Python raised it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageFailure {
    pub class: String,
    pub message: String,
    /// `isinstance(error, RuntimeError)`: only these the drop loop retries.
    pub runtime_error: bool,
    /// The `file_hash` local of the last `stage_unity_package` frame in the traceback.
    pub staging_hash: Option<u64>,
}

impl StageFailure {
    pub fn to_py(&self) -> PyError {
        PyError::new(static_class(&self.class), self.message.clone())
    }
}

fn static_class(class: &str) -> &'static str {
    match class {
        "RuntimeError" => "RuntimeError",
        "ValueError" => "ValueError",
        "KeyError" => "KeyError",
        "OSError" => "OSError",
        "FileNotFoundError" => "FileNotFoundError",
        "PermissionError" => "PermissionError",
        "TypeError" => "TypeError",
        "IndexError" => "IndexError",
        "AssertionError" => "AssertionError",
        other => Box::leak(other.to_owned().into_boxed_str()),
    }
}

/// One `stage_unity_package(game, replacements, output, source_package_dir=package.package_dir,
/// metadata_builder=synthetic_metadata_builder(package, ...), verify_all_unrelated=False,
/// global_donations=..., source_hashes=...)` call.
pub struct StageRequest<'a> {
    pub game: &'a Path,
    pub replacements: &'a Path,
    pub output: &'a Path,
    pub package: &'a Package,
    pub global_donations: bool,
    /// Each index and shard name to its scan fingerprint.
    pub source_hashes: &'a IndexMap<String, String>,
}

/// The runtime's in-place stager.
pub trait Stager {
    /// `stage_unity_package`: the stage report.
    fn stage(&mut self, request: &StageRequest) -> Result<Value, StageFailure>;
    /// `capacity_report(source_package_dir, replacement_dir)`.
    fn capacity_report(
        &mut self,
        package_dir: &Path,
        replacements: &Path,
    ) -> Result<Value, StageFailure>;
}

/// `build_patch`'s keyword arguments.
#[derive(Debug, Default, Clone)]
pub struct Options {
    pub fit_only_mode: bool,
    pub apk: Option<PathBuf>,
    pub builder_dir: Option<PathBuf>,
    pub cycle_assets: Vec<u64>,
    /// Fill and return `staging_metrics`.
    pub staging_metrics: bool,
    pub retry_proofs: Option<Value>,
}

/// What `build_patch` returns, and the `staging_metrics` it filled when asked.
#[derive(Debug)]
pub struct Built {
    pub summary: Value,
    pub metrics: Option<Value>,
}

/// The catalog as `engine_hooks`' `load_catalog` returns it, with its two log counts.
pub struct Loaded {
    pub catalog: CatalogData,
    pub terminology: IndexMap<&'static str, u64>,
    pub supplemented: u64,
}

fn text_error(message: String) -> PyError {
    PyError::new("ValueError", message)
}

/// `engine_hooks._load_catalog_hook`'s `load_catalog(folder)`: the supplement, the mode copies, the
/// language's glossary and the data-update catalog edits, in that order.
pub fn load_catalog(folder: &Path, supplement: &Supplement) -> Result<Loaded, PyError> {
    let path = folder.join("catalog.json.gz");
    let file = File::open(&path).map_err(|error| PyError::os(&error, &path))?;
    let mut text = String::new();
    flate2::read::MultiGzDecoder::new(std::io::BufReader::new(file))
        .read_to_string(&mut text)
        .map_err(|error| PyError::os(&error, &path))?;
    let mut data: Value = serde_json::from_str(&text)
        .map_err(|error| PyError::new("JSONDecodeError", error.to_string()))?;
    let language = languages::for_catalog(folder);
    let supplemented =
        catalog_supplement::apply(supplement, &mut data, language.code).map_err(text_error)?;
    catalog_updates::admit_tables(&mut data).map_err(text_error)?;
    let changed = terminology::apply(&mut data, language.terms())
        .map_err(|error| PyError::new("TypeError", error.0))?;
    catalog_updates::apply(&mut data, language.code).map_err(text_error)?;
    let mut catalog =
        CatalogData::from_value(&data).map_err(|error| PyError::new(error.class, error.message))?;
    if language.code == "id"
        && let Some(english_dir) = folder
            .parent()
            .map(|parent| parent.join(languages::ENGLISH.catalog))
            .filter(|dir| dir.join("catalog.json.gz").is_file())
    {
        let english = load_catalog(&english_dir, supplement)?;
        catalog.merge_english_bridge(&english.catalog);
    }
    Ok(Loaded {
        catalog,
        terminology: changed,
        supplemented,
    })
}

/// `path.glob("*.assets")` in the directory's own order.
fn assets_in(folder: &Path) -> Vec<PathBuf> {
    let Ok(reader) = fs::read_dir(folder) else {
        return Vec::new();
    };
    reader
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if cfg!(windows) {
                name.to_lowercase().ends_with(".assets")
            } else {
                name.ends_with(".assets")
            }
        })
        .map(|entry| entry.path())
        .collect()
}

fn stem_upper(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().to_uppercase())
        .unwrap_or_default()
}

/// `next(folder.glob(f"{name}.assets"), None)`.
fn asset_named(folder: &Path, name: &str) -> Option<PathBuf> {
    let path = folder.join(format!("{name}.assets"));
    if path.exists() {
        return Some(path);
    }
    assets_in(folder)
        .into_iter()
        .find(|p| stem_upper(p) == name.to_uppercase())
}

fn hex_or(text: &str) -> Option<u64> {
    u64::from_str_radix(text, 16).ok()
}

/// `str(error)[:ERROR_TEXT_LIMIT]`.
fn clip(text: &str) -> String {
    text.chars().take(ERROR_TEXT_LIMIT).collect()
}

/// `(file hash, method)` for a stager failure. `method` is `slot-offset` (the slot holding the
/// reported offset), `slot-offset-unmatched` (no slot holds it), `traceback` (the asset the
/// stager was iterating) or None.
pub fn attribute_failure(
    error: &StageFailure,
    package: Option<&Package>,
) -> Result<(Option<u64>, Option<&'static str>), PyError> {
    if let (Some(offset), Some(package)) = (slot_error_offset(&error.message), package) {
        let slots = scan::build_slot_map(package, &mut Vec::new())?;
        for file_hash in extra_text::slot_order(package)? {
            let Some(chunks) = slots.get(&file_hash) else {
                continue;
            };
            for slot in chunks.values() {
                let start = u128::from(slot.slot.slot_offset);
                if start <= offset && offset < start + u128::from(slot.slot.slot_size) {
                    return Ok((Some(file_hash), Some("slot-offset")));
                }
            }
        }
        return Ok((None, Some("slot-offset-unmatched")));
    }
    Ok(match error.staging_hash {
        Some(hash) => (Some(hash), Some("traceback")),
        None => (None, None),
    })
}

/// `SLOT_ERROR.search(text)`: the first `no safe insertion point for slot <digits>`.
fn slot_error_offset(text: &str) -> Option<u128> {
    let mut rest = text;
    while let Some(at) = rest.find(SLOT_ERROR) {
        let tail = &rest[at + SLOT_ERROR.len()..];
        let digits: String = tail.chars().take_while(char::is_ascii_digit).collect();
        if !digits.is_empty() {
            return Some(digits.parse().unwrap_or(u128::MAX));
        }
        rest = &rest[at + 1..];
    }
    None
}

/// `failing_asset(error, package)`.
pub fn failing_asset(
    error: &StageFailure,
    package: Option<&Package>,
) -> Result<Option<u64>, PyError> {
    Ok(attribute_failure(error, package)?.0)
}

/// `_tree_size(root)`: `(files, bytes)` under <root>; (0, 0) when it is absent.
pub fn tree_size(root: &Path) -> (u64, u64) {
    let (mut files, mut size) = (0, 0);
    if !root.is_dir() {
        return (0, 0);
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(folder) = stack.pop() {
        let Ok(reader) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in reader.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                files += 1;
                size += meta.len();
            }
        }
    }
    (files, size)
}

fn seconds(started: Instant) -> Value {
    json!(started.elapsed().as_secs_f64())
}

/// `value == 1` in Python.
fn is_schema(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(n)) => n.as_i64() == Some(RETRY_SCHEMA) || n.as_f64() == Some(1.0),
        _ => false,
    }
}

fn truthy(value: Option<&Value>) -> bool {
    value.is_some_and(pyos::truthy)
}

/// `(package_id, loop, key)`, what a retry proof is grouped and found by.
type ProofKey = (String, String, String);

/// `confirm_retry_proofs(observations)`: the proofs several baseline runs agree on.
pub fn confirm_retry_proofs(observations: &[Value]) -> Value {
    let mut groups: BTreeMap<ProofKey, Vec<&Map<String, Value>>> = BTreeMap::new();
    for proof in observations {
        let Some(proof) = proof.as_object() else {
            continue;
        };
        if !is_schema(proof.get("schema"))
            || proof.get("outcome").and_then(Value::as_str) != Some("staged")
            || truthy(proof.get("prerouted"))
        {
            continue;
        }
        let part = |key: &str| proof.get(key).map(pyos::py_str).unwrap_or_default();
        groups
            .entry((part("package_id"), part("loop"), part("key")))
            .or_default()
            .push(proof);
    }
    let (mut proofs, mut conflicts) = (Vec::new(), Vec::new());
    for seen in groups.into_values() {
        let shapes: HashSet<String> = seen
            .iter()
            .map(|proof| {
                pyos::dumps(
                    &json!([proof.get("dropped"), proof.get("attributions")]),
                    Layout::Canonical,
                )
            })
            .collect();
        let first = seen[0];
        if shapes.len() != 1 {
            conflicts.push(json!({"package_id": first["package_id"], "loop": first["loop"], "key": first["key"],
                                  "observations": seen.len()}));
            continue;
        }
        proofs.push(
            json!({"schema": RETRY_SCHEMA, "package_id": first["package_id"], "loop": first["loop"],
                           "key": first["key"], "outcome": "staged", "dropped": first["dropped"],
                           "attributions": first["attributions"], "confirmations": seen.len()}),
        );
    }
    json!({"schema": RETRY_SCHEMA, "proofs": proofs, "conflicts": conflicts})
}

fn is_hash_name(text: &str) -> bool {
    text.len() == 16
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b))
}

/// `_RetryProofs`: exact-input retry proofs, keyed by the loop's inputs.
struct RetryProofs<'a> {
    producer_key: String,
    game: &'a Path,
    fingerprints: &'a IndexMap<String, String>,
    sources: HashMap<String, Map<String, Value>>,
    proofs: HashMap<(String, String, String), Vec<String>>,
}

impl<'a> RetryProofs<'a> {
    fn new(
        producer_key: String,
        proofs: &[Value],
        game: &'a Path,
        fingerprints: &'a IndexMap<String, String>,
    ) -> Self {
        let mut kept = HashMap::new();
        for proof in proofs {
            let Some(proof) = proof.as_object() else {
                continue;
            };
            let confirmations = match proof.get("confirmations") {
                Some(Value::Number(n)) if n.is_i64() || n.is_u64() => {
                    n.as_i64().unwrap_or(i64::MAX)
                }
                Some(Value::Bool(flag)) => i64::from(*flag),
                _ => continue,
            };
            let Some(dropped) = proof.get("dropped").and_then(Value::as_array) else {
                continue;
            };
            let names: Vec<String> = dropped
                .iter()
                .filter_map(|h| h.as_str().map(str::to_owned))
                .collect();
            if !is_schema(proof.get("schema"))
                || proof.get("outcome").and_then(Value::as_str) != Some("staged")
                || truthy(proof.get("prerouted"))
                || confirmations < RETRY_PROOF_CONFIRMATIONS
                || dropped.is_empty()
                || names.len() != dropped.len()
                || !names.iter().all(|h| is_hash_name(h))
                || names.iter().collect::<HashSet<_>>().len() != names.len()
            {
                continue;
            }
            let part = |key: &str| {
                proof
                    .get(key)
                    .map(pyos::py_str)
                    .unwrap_or_else(|| "None".to_owned())
            };
            kept.insert((part("package_id"), part("loop"), part("key")), names);
        }
        Self {
            producer_key,
            game,
            fingerprints,
            sources: HashMap::new(),
            proofs: kept,
        }
    }

    fn source(&mut self, package: &Package) -> Result<Map<String, Value>, PyError> {
        if let Some(cached) = self.sources.get(&package.package_id) {
            return Ok(cached.clone());
        }
        let mut cached = Map::new();
        for path in std::iter::once(&package.index_path).chain(&package.shard_paths) {
            let relative = pyos::relative_to(path, self.game)?;
            let fingerprint = self
                .fingerprints
                .get(&relative)
                .cloned()
                .unwrap_or_else(|| "None".to_owned());
            cached.insert(
                file_name(path),
                json!({"size": pyos::size(path)?, "sha256": pyos::sha256_file(path)?, "scan_fingerprint": fingerprint}),
            );
        }
        self.sources
            .insert(package.package_id.clone(), cached.clone());
        Ok(cached)
    }

    fn key(
        &mut self,
        package: &Package,
        loop_dir: &Path,
        loop_name: &str,
        donations: bool,
    ) -> Result<String, PyError> {
        let mut paths = assets_in(loop_dir);
        pyos::sort_paths(&mut paths, false);
        let mut replacements = Map::new();
        for path in paths {
            replacements.insert(
                file_name(&path).to_uppercase(),
                json!({"size": pyos::size(&path)?, "sha256": pyos::sha256_file(&path)?}),
            );
        }
        let identity = json!({
            "schema": RETRY_SCHEMA,
            "producer": self.producer_key,
            "package_id": package.package_id,
            "loop": loop_name,
            "stager": {"global_donations": donations, "verify_all_unrelated": false},
            "source": self.source(package)?,
            "replacements": replacements,
        });
        let encoded = pyos::dumps(&identity, Layout::CompactSorted);
        Ok(hex(&Sha256::digest(encoded.as_bytes())))
    }

    fn lookup(&self, package_id: &str, loop_name: &str, key: &str) -> Option<Vec<String>> {
        self.proofs
            .get(&(package_id.to_owned(), loop_name.to_owned(), key.to_owned()))
            .cloned()
    }
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

type Attempt<'s> = dyn FnMut(&Path) -> Result<Value, StageFailure> + 's;

/// What one `_retry_loop` call needs besides the attempt.
struct Loop<'p> {
    package: &'p Package,
    name: &'static str,
    donations: bool,
    raise_unattributed: bool,
}

type LoopResult = (Option<Value>, Vec<String>, Option<StageFailure>);

/// `_retry_loop`: stage <loop_dir>, dropping the attributed failing table and retrying until it
/// stages. Returns `(report, dropped, unattributed error)` and, when measuring, the loop record.
#[allow(clippy::too_many_arguments)]
fn retry_loop(
    spec: &Loop,
    loop_dir: &Path,
    source_dir: &Path,
    attempt: &mut Attempt,
    output: &Path,
    log: &mut dyn FnMut(String),
    proofs: &mut Option<RetryProofs>,
    record: Option<&mut Map<String, Value>>,
) -> Result<LoopResult, PyError> {
    let package = spec.package;
    let measuring = record.is_some();
    let mut dropped: Vec<String> = Vec::new();
    let mut attributions: Vec<Value> = Vec::new();
    let mut attempts: Vec<Map<String, Value>> = Vec::new();
    let mut key: Option<String> = None;
    let mut key_seconds = json!(0.0);
    let mut prerouted = Value::Null;
    let mut preroute_outcome = Value::Null;
    let mut outcome = Value::Null;
    let mut proof = Value::Null;
    if let Some(proofs) = proofs.as_mut() {
        let started = Instant::now();
        key = Some(proofs.key(package, loop_dir, spec.name, spec.donations)?);
        key_seconds = seconds(started);
    }
    let output_copy = output.join(&package.package_id);
    let mut run =
        |prerouted: bool, attempts: &mut Vec<Map<String, Value>>| -> Result<Value, StageFailure> {
            let started = Instant::now();
            if measuring {
                let (files, size) = tree_size(loop_dir);
                let mut entry = Map::new();
                for (k, v) in [
                    ("index", json!(attempts.len() + 1)),
                    ("prerouted", json!(prerouted)),
                    ("replacement_files", json!(files)),
                    ("replacement_bytes", json!(size)),
                    ("outcome", json!("failed")),
                    ("error_type", Value::Null),
                    ("error", Value::Null),
                    ("attributed", Value::Null),
                    ("attribution", Value::Null),
                ] {
                    entry.insert(k.to_owned(), v);
                }
                attempts.push(entry);
            }
            let result = attempt(loop_dir);
            if measuring {
                let entry = attempts.last_mut().expect("the attempt's entry");
                match &result {
                    Ok(_) => {
                        entry.insert("outcome".into(), json!("staged"));
                    }
                    Err(error) => {
                        entry.insert("error_type".into(), json!(error.class));
                        entry.insert("error".into(), json!(clip(&error.message)));
                    }
                }
                entry.insert("seconds".into(), seconds(started));
                let (files, size) = tree_size(&output_copy);
                entry.insert("output_files".into(), json!(files));
                entry.insert("output_bytes".into(), json!(size));
            }
            result
        };

    let finish = |record: Option<&mut Map<String, Value>>,
                  key: &Option<String>,
                  key_seconds: Value,
                  prerouted: Value,
                  preroute_outcome: Value,
                  attempts: Vec<Map<String, Value>>,
                  outcome: Value,
                  dropped: &[String],
                  proof: Value| {
        if let Some(record) = record {
            for (k, v) in [
                ("loop", json!(spec.name)),
                ("key", json!(key)),
                ("key_seconds", key_seconds),
                ("prerouted", prerouted),
                ("preroute_outcome", preroute_outcome),
                (
                    "attempts",
                    Value::Array(attempts.into_iter().map(Value::Object).collect()),
                ),
                ("outcome", outcome),
                ("dropped", json!(dropped)),
                ("proof", proof),
            ] {
                record.insert(k.to_owned(), v);
            }
        }
    };

    let planned = match (proofs.as_ref(), key.as_ref()) {
        (Some(proofs), Some(key)) => proofs.lookup(&package.package_id, spec.name, key),
        _ => None,
    };
    if let Some(planned) = planned {
        let victims: Vec<Option<PathBuf>> = planned
            .iter()
            .map(|name| asset_named(loop_dir, name))
            .collect();
        if victims.iter().any(Option::is_none) {
            log(format!(
                "package {}: a {} retry proof names a table this plan lacks; not used",
                package.package_id, spec.name
            ));
        } else if output_copy.exists() {
            log(format!(
                "package {}: an output copy already exists; {} retry proof not used",
                package.package_id, spec.name
            ));
        } else {
            let victims: Vec<PathBuf> = victims.into_iter().flatten().collect();
            let names: Vec<String> = victims.iter().map(|v| file_name(v)).collect();
            for victim in &victims {
                pyos::unlink(victim)?;
            }
            if measuring {
                prerouted = json!(planned);
            }
            match run(true, &mut attempts) {
                Err(error) => {
                    log(format!(
                        "package {}: {} staging with {} proven drops failed ({}); retrying the baseline loop from the full plan",
                        package.package_id,
                        spec.name,
                        names.len(),
                        error.message
                    ));
                    let _ = fs::remove_dir_all(&output_copy);
                    for name in &names {
                        device_extensions::copy2(&source_dir.join(name), &loop_dir.join(name))?;
                    }
                    if measuring {
                        preroute_outcome = json!("fell-back");
                    }
                }
                Ok(report) => {
                    dropped.extend(planned.iter().cloned());
                    log(format!(
                        "package {}: {} tables left to relocation by a confirmed {} retry proof",
                        package.package_id,
                        planned.len(),
                        spec.name
                    ));
                    if measuring {
                        preroute_outcome = json!("staged");
                        outcome = json!("staged");
                    }
                    finish(
                        record,
                        &key,
                        key_seconds,
                        prerouted,
                        preroute_outcome,
                        attempts,
                        outcome,
                        &dropped,
                        proof,
                    );
                    return Ok((Some(report), dropped, None));
                }
            }
        }
    }

    let mut report = None;
    // Guarded on a non-empty set: a package whose every asset was dropped has nothing left to
    // stage, and looping again would never succeed.
    while !assets_in(loop_dir).is_empty() {
        match run(false, &mut attempts) {
            Ok(staged) => {
                report = Some(staged);
                break;
            }
            Err(error) if error.runtime_error => {
                let (file_hash, method) = attribute_failure(&error, Some(package))?;
                let victim =
                    file_hash.and_then(|hash| asset_named(loop_dir, &format!("{hash:016X}")));
                if let Some(entry) = attempts.last_mut() {
                    entry.insert(
                        "attributed".into(),
                        json!(file_hash.map(|h| format!("{h:016X}"))),
                    );
                    let attribution = if victim.is_some() {
                        json!(method)
                    } else {
                        json!(method.map(|m| format!("{m}-absent")))
                    };
                    entry.insert("attribution".into(), attribution);
                }
                let Some(victim) = victim else {
                    if spec.raise_unattributed {
                        return Err(error.to_py());
                    }
                    let outcome = json!("unattributed-fallback");
                    finish(
                        record,
                        &key,
                        key_seconds,
                        prerouted,
                        preroute_outcome,
                        attempts,
                        outcome,
                        &dropped,
                        proof,
                    );
                    return Ok((None, dropped, Some(error)));
                };
                pyos::unlink(&victim)?;
                let name = format!("{:016X}", file_hash.expect("an attributed hash"));
                dropped.push(name.clone());
                attributions.push(
                    json!({"hash": name, "method": method, "error_type": error.class,
                                         "error": clip(&error.message)}),
                );
            }
            Err(error) => return Err(error.to_py()),
        }
    }
    outcome = json!(if report.is_some() { "staged" } else { "empty" });
    if report.is_some() && key.is_some() && !dropped.is_empty() {
        proof = json!({"schema": RETRY_SCHEMA, "package_id": package.package_id, "loop": spec.name,
                       "key": key, "outcome": "staged", "prerouted": false,
                       "dropped": dropped, "attributions": attributions});
    }
    finish(
        record,
        &key,
        key_seconds,
        prerouted,
        preroute_outcome,
        attempts,
        outcome,
        &dropped,
        proof,
    );
    Ok((report, dropped, None))
}

/// The run's state the per-package staging shares.
struct Run<'r> {
    game: &'r Path,
    work: &'r Path,
    output: &'r Path,
    fingerprints: &'r IndexMap<String, String>,
    fit_only_mode: bool,
}

/// `fit_only(package, replacements)`: the capacity report and a copy of what it does not block.
pub(crate) fn fit_only(
    work: &Path,
    stager: &mut dyn Stager,
    package: &Package,
    replacements: &Path,
) -> Result<(Map<String, Value>, PathBuf), PyError> {
    let summary = stager
        .capacity_report(&package.package_dir, replacements)
        .map_err(|error| error.to_py())?;
    let allowed: HashSet<String> = summary
        .get("assets")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter(|item| item.get("status").and_then(Value::as_str) != Some("blocked"))
                .filter_map(|item| item.get("hash").map(pyos::py_str))
                .collect()
        })
        .unwrap_or_default();
    let target = work.join("fit-replacements").join(&package.package_id);
    if target.exists() {
        pyos::rmtree(&target)?;
    }
    pyos::mkdir(&target, false)?;
    for path in assets_in(replacements) {
        if allowed.contains(&stem_upper(&path)) {
            device_extensions::copy2(&path, &target.join(file_name(&path)))?;
        }
    }
    let Value::Object(summary) = summary else {
        return Err(PyError::new(
            "TypeError",
            "capacity_report did not return a dict",
        ));
    };
    Ok((summary, target))
}

pub(crate) fn source_hashes(
    game: &Path,
    fingerprints: &IndexMap<String, String>,
    package: &Package,
) -> Result<IndexMap<String, String>, PyError> {
    let mut hashes = IndexMap::new();
    for path in std::iter::once(&package.index_path).chain(&package.shard_paths) {
        let relative = pyos::relative_to(path, game)?;
        let fingerprint = fingerprints
            .get(&relative)
            .ok_or_else(|| PyError::key(&relative))?;
        hashes.insert(file_name(path), fingerprint.clone());
    }
    Ok(hashes)
}

type StageResult = (Option<Value>, &'static str, Option<Map<String, Value>>);

/// `_stage_package`: the full loop, then fit-only when that fails.
#[allow(clippy::too_many_arguments)]
fn stage_package(
    run: &Run,
    stager: &mut dyn Stager,
    package: &Package,
    replacements: &Path,
    log: &mut dyn FnMut(String),
    proofs: &mut Option<RetryProofs>,
    mut record: Option<&mut Map<String, Value>>,
) -> Result<StageResult, PyError> {
    let hashes = source_hashes(run.game, run.fingerprints, package)?;
    let mut fit_summary = None;
    let mut report = None;
    let mut mode = "full";
    let mut loops: Vec<Value> = Vec::new();
    let mut copies: Vec<Value> = record
        .as_ref()
        .and_then(|r| r.get("copies"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let measuring = record.is_some();
    let hashes = &hashes;
    let attempt = |donations: bool| {
        move |stager: &mut dyn Stager, directory: &Path| {
            stager.stage(&StageRequest {
                game: run.game,
                replacements: directory,
                output: run.output,
                package,
                global_donations: donations,
                source_hashes: hashes,
            })
        }
    };
    if !run.fit_only_mode {
        let full = run.work.join("full-replacements").join(&package.package_id);
        if full.exists() {
            pyos::rmtree(&full)?;
        }
        let started = Instant::now();
        pyos::copytree(replacements, &full, false)?;
        if measuring {
            let (files, size) = tree_size(&full);
            copies.push(json!({"kind": "full-replacements", "files": files, "bytes": size, "seconds": seconds(started)}));
        }
        let mut loop_record = Map::new();
        let stage_full = attempt(true);
        let (staged, full_dropped, error) = retry_loop(
            &Loop {
                package,
                name: "full",
                donations: true,
                raise_unattributed: false,
            },
            &full,
            replacements,
            &mut |directory| stage_full(stager, directory),
            run.output,
            log,
            proofs,
            measuring.then_some(&mut loop_record),
        )?;
        if measuring {
            loops.push(Value::Object(loop_record));
        }
        report = staged;
        if let Some(error) = error {
            log(format!(
                "package {}: full staging failed ({}); retrying fit-only",
                package.package_id, error.message
            ));
            mode = "fit-only";
        }
        if mode == "full" {
            let mut summary = Map::new();
            summary.insert("dropped_while_staging".into(), json!(full_dropped));
            fit_summary = Some(summary);
            log(format!(
                "package {}: dropped {} assets in full mode",
                package.package_id,
                full_dropped.len()
            ));
        }
    }
    if run.fit_only_mode || mode == "fit-only" {
        mode = "fit-only";
        let started = Instant::now();
        let (mut summary, fit_replacements) = fit_only(run.work, stager, package, replacements)?;
        if measuring {
            let (files, size) = tree_size(&fit_replacements);
            copies.push(
                json!({"kind": "fit-replacements", "files": files, "bytes": size,
                               "seconds": seconds(started), "includes": "capacity_report"}),
            );
        }
        let mut loop_record = Map::new();
        let stage_fit = attempt(false);
        let (staged, dropped, _error) = retry_loop(
            &Loop {
                package,
                name: "fit-only",
                donations: false,
                raise_unattributed: true,
            },
            &fit_replacements,
            replacements,
            &mut |directory| stage_fit(stager, directory),
            run.output,
            log,
            proofs,
            measuring.then_some(&mut loop_record),
        )?;
        if measuring {
            loops.push(Value::Object(loop_record));
        }
        report = staged;
        log(format!(
            "package {}: dropped {} assets that competed for slack",
            package.package_id,
            dropped.len()
        ));
        summary.insert("dropped_while_staging".into(), json!(dropped));
        fit_summary = Some(summary);
    }
    if let Some(record) = record.as_mut() {
        record.insert("copies".into(), Value::Array(copies));
        record.insert("loops".into(), Value::Array(loops));
    }
    Ok((report, mode, fit_summary))
}

/// `_retry_totals(metrics)`: the per-attempt staging metrics summed across every package.
pub fn retry_totals(packages: &[Value]) -> Value {
    let mut ints: IndexMap<&str, i64> = IndexMap::new();
    let mut floats: IndexMap<&str, f64> = IndexMap::new();
    let order = [
        ("packages", false),
        ("attempts", false),
        ("failed_attempts", false),
        ("prerouted_attempts", false),
        ("stage_seconds", true),
        ("failed_stage_seconds", true),
        ("attempt_output_bytes", false),
        ("failed_attempt_output_bytes", false),
        ("replacement_copy_files", false),
        ("replacement_copy_bytes", false),
        ("replacement_copy_seconds", true),
        ("key_seconds", true),
        ("prerouted_tables", false),
        ("preroute_fallbacks", false),
        ("relocated_tables", false),
        ("relocate_seconds", true),
    ];
    for (name, float) in order {
        if float {
            floats.insert(name, 0.0);
        } else {
            ints.insert(name, 0);
        }
    }
    let int = |v: &Value| v.as_i64().unwrap_or(0);
    let float = |v: &Value| v.as_f64().unwrap_or(0.0);
    for package in packages {
        *ints.get_mut("packages").unwrap() += 1;
        for copy in package
            .get("copies")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            *ints.get_mut("replacement_copy_files").unwrap() += int(&copy["files"]);
            *ints.get_mut("replacement_copy_bytes").unwrap() += int(&copy["bytes"]);
            *floats.get_mut("replacement_copy_seconds").unwrap() += float(&copy["seconds"]);
        }
        for each in package
            .get("loops")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            *floats.get_mut("key_seconds").unwrap() += each.get("key_seconds").map_or(0.0, float);
            match each.get("preroute_outcome").and_then(Value::as_str) {
                Some("fell-back") => *ints.get_mut("preroute_fallbacks").unwrap() += 1,
                Some("staged") => {
                    *ints.get_mut("prerouted_tables").unwrap() +=
                        each["prerouted"].as_array().map_or(0, |a| a.len() as i64);
                }
                _ => {}
            }
            for attempt in each
                .get("attempts")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                *ints.get_mut("attempts").unwrap() += 1;
                *floats.get_mut("stage_seconds").unwrap() += float(&attempt["seconds"]);
                *ints.get_mut("attempt_output_bytes").unwrap() += int(&attempt["output_bytes"]);
                *ints.get_mut("prerouted_attempts").unwrap() +=
                    i64::from(attempt["prerouted"] == json!(true));
                if attempt["outcome"] != json!("staged") {
                    *ints.get_mut("failed_attempts").unwrap() += 1;
                    *floats.get_mut("failed_stage_seconds").unwrap() += float(&attempt["seconds"]);
                    *ints.get_mut("failed_attempt_output_bytes").unwrap() +=
                        int(&attempt["output_bytes"]);
                }
            }
        }
        if let Some(relocation) = package.get("relocation").filter(|r| pyos::truthy(r)) {
            *ints.get_mut("relocated_tables").unwrap() += relocation["written"]
                .as_array()
                .map_or(0, |a| a.len() as i64);
            *floats.get_mut("relocate_seconds").unwrap() += float(&relocation["seconds"]);
        }
    }
    let mut totals = Map::new();
    for (name, float) in order {
        totals.insert(
            name.to_owned(),
            if float {
                json!(floats[name])
            } else {
                json!(ints[name])
            },
        );
    }
    Value::Object(totals)
}

/// The scanner's census as `build_patch` adjusts it: `Counter` keys in their first-set order.
pub type Counts = IndexMap<String, i64>;

/// `_scan_text(game, catalog, work)`: the scan, with the census of uncatalogued tables that
/// translate nothing taken out, so they never reach the pristine-layer check. Tables that do
/// translate stay counted here and go through `drop_uncatalogued_tables`.
pub fn scan_text(
    game: &Path,
    catalog_dir: &Path,
    catalog: &CatalogData,
    text: &crate::translation::Catalog,
    work: &Path,
) -> Result<(scan::ScanReport, Counts), PyError> {
    let report = scan::scan(game, catalog_dir, catalog, text, work, true)?;
    let mut counts: Counts = report
        .total
        .iter()
        .map(|(k, v)| ((*k).to_owned(), *v as i64))
        .collect();
    exclude_uncatalogued_noop(&mut counts, &report.uncatalogued_noop);
    Ok((report, counts))
}

/// `for key, count in uncatalogued.items(): counts[key] -= count`.
fn exclude_uncatalogued_noop(counts: &mut Counts, noop: &IndexMap<&'static str, usize>) {
    for (&key, &count) in noop {
        if count != 0 {
            *counts.entry(key.to_owned()).or_insert(0) -= count as i64;
        }
    }
}

/// `_drop_uncatalogued_tables(plans, catalog, counts, log)`: drop the replacements for tables the
/// catalog has no record for, and take the census down with them.
pub fn drop_uncatalogued_tables(
    plans: Vec<scan::Plan>,
    catalog: &CatalogData,
    counts: &mut Counts,
    log: &mut dyn FnMut(String),
) -> Result<Vec<scan::Plan>, PyError> {
    let mut kept = Vec::new();
    let mut dropped = 0;
    for plan in plans {
        let mut paths = assets_in(&plan.replacements);
        pyos::sort_paths(&mut paths, false);
        for path in paths {
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let file_hash = i128::from_str_radix(&stem, 16).map_err(|_| {
                PyError::value(format!(
                    "invalid literal for int() with base 16: {}",
                    catalog::py_repr(&stem)
                ))
            })?;
            if catalog.known.contains(&file_hash) {
                continue;
            }
            let seen: HashMap<&str, i64> = plan
                .per_asset
                .iter()
                .find(|(hash, _)| i128::from(*hash) == file_hash)
                .map(|(_, counts)| counts.iter().map(|(k, v)| (*k, *v as i64)).collect())
                .unwrap_or_default();
            *counts.entry("tables".to_owned()).or_insert(0) -= 1;
            if let Some(bridged) = seen.get("bridged_from_english").copied().filter(|&n| n > 0) {
                let next = counts.get("bridged_from_english").copied().unwrap_or(0) - bridged;
                if next > 0 {
                    counts.insert("bridged_from_english".to_owned(), next);
                } else {
                    counts.shift_remove("bridged_from_english");
                }
            }
            for key in ["records", "translated", "unknown"] {
                let value =
                    counts.get(key).copied().unwrap_or(0) - seen.get(key).copied().unwrap_or(0);
                counts.insert(key.to_owned(), value);
            }
            pyos::unlink(&path)?;
            dropped += 1;
            log(format!(
                "package {}: {file_hash:016X} is a table the catalog has no record for ({} of its strings it could translate); left Chinese, it needs an extra_text cycle",
                plan.package.package_id,
                seen.get("translated").copied().unwrap_or(0)
            ));
        }
        if assets_in(&plan.replacements).is_empty() {
            log(format!(
                "package {}: every table it planned sits outside the catalog; skipped",
                plan.package.package_id
            ));
        } else {
            kept.push(plan);
        }
    }
    if dropped != 0 {
        log(format!(
            "{dropped} tables outside the catalog left unstaged"
        ));
    }
    Ok(kept)
}

/// One asset `stage_unity_package` hands its metadata builder: its hash, `len(asset["raw"])` and
/// `len(asset["fit"]["chunks"])`.
#[derive(Debug, Clone)]
pub struct MetadataAsset {
    pub file_hash: u64,
    pub raw_len: u32,
    pub chunk_count: u32,
}

/// One asset's `{"descriptor", "official_chunks"}`; each chunk is `(id, hash1, header_flags)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Metadata {
    pub descriptor: Vec<u8>,
    pub chunks: Vec<(u32, u64, u32)>,
}

/// `build_mobile_patch.synthetic_metadata_builder(source_package, game_dir, assets, build_root)`:
/// QtsVFS lookup keys for an offline Android package rebuild. Existing chunk keys stay; a new
/// chunk gets a key derived from the asset and chunk number, unique in the package.
pub fn synthetic_metadata_builder(
    package: &Package,
    assets: &[MetadataAsset],
) -> Result<IndexMap<u64, Metadata>, PyError> {
    let slot_map = scan::build_slot_map(package, &mut Vec::new())?;
    synthetic_metadata_with_slots(package, &slot_map, assets)
}

pub(crate) fn synthetic_metadata_with_slots(
    package: &Package,
    slot_map: &crate::unity_package_installer::SlotMap,
    assets: &[MetadataAsset],
) -> Result<IndexMap<u64, Metadata>, PyError> {
    let mut used: HashSet<u64> = slot_map
        .values()
        .flat_map(|c| c.values().map(|s| s.slot.hash1))
        .collect();
    let mut reports = IndexMap::new();
    let mut index =
        File::open(&package.index_path).map_err(|e| PyError::os(&e, &package.index_path))?;
    for asset in assets {
        let file_hash = asset.file_hash;
        let entry = package
            .entries
            .get(&file_hash)
            .ok_or_else(|| PyError::new("KeyError", file_hash.to_string()))?;
        index
            .seek(SeekFrom::Start(entry.entry_offset + 28))
            .map_err(|e| PyError::os(&e, &package.index_path))?;
        let mut descriptor = Vec::with_capacity(32);
        (&mut index)
            .take(32)
            .read_to_end(&mut descriptor)
            .map_err(|e| PyError::os(&e, &package.index_path))?;
        if descriptor.len() != 32 {
            return Err(PyError::new(
                "RuntimeError",
                format!("truncated descriptor for {file_hash:016X}"),
            ));
        }
        descriptor[16..20].copy_from_slice(&asset.raw_len.to_le_bytes());
        let original = slot_map
            .get(&file_hash)
            .ok_or_else(|| PyError::new("KeyError", file_hash.to_string()))?;
        let mut chunks = Vec::new();
        for chunk_id in 0..asset.chunk_count {
            let (hash1, flags) = if let Some(slot) = original.get(&chunk_id) {
                (slot.slot.hash1, slot.slot.header_flags)
            } else {
                let mut nonce = 0u64;
                let hash1 = loop {
                    let material = format!("hok-ace-mobile:{file_hash:016X}:{chunk_id}:{nonce}");
                    let digest = Sha256::digest(material.as_bytes());
                    let hash1 = u64::from_le_bytes(digest[..8].try_into().expect("eight bytes"));
                    if hash1 != 0 && !used.contains(&hash1) {
                        break hash1;
                    }
                    nonce += 1;
                };
                used.insert(hash1);
                (hash1, 16)
            };
            chunks.push((chunk_id, hash1, flags));
        }
        reports.insert(file_hash, Metadata { descriptor, chunks });
    }
    Ok(reports)
}

/// `build_patch(game, catalog, work, output, ...)`: scan <game>, stage translated packages into
/// `<output>/<id>/` and return the summary.
///
/// This doc comment is the canonical staging summary contract: change it in the same edit as the
/// code it describes. Both the CLI and the app call this entry.
///
/// The text pass stages **the catalog's tables** (`catalog.known`) and nothing else: uncatalogued
/// tables belong to a device cycle rather than to a normal run, and uncatalogued tables that
/// generate no replacement are excluded from the census so they cannot trigger the pristine-layer
/// check.
///
/// - `catalog` decides the language. `languages.for_catalog` reads it from the directory name
///   (`catalog` -> English, `catalog_id` -> Indonesian, anything else -> English), and the run logs
///   `language: <name>`. A catalog that ships only some catalog edits borrows the rest from the
///   English one beside it. Nothing else names the language, so a caller picks one with
///   `languages.catalog_dir(resources, code)` and passes that path.
/// - Legacy Python callers import `wxq_patch` from whatever runtime directory the caller already
///   put on `sys.path` (never adding paths itself, which lets a frozen exe run it).
/// - `cycle_assets` is a device cycle's one variable: the candidate queue's assets
///   (`extra_text.CANDIDATE_ASSETS`) this run enables on top of the allowlist,
///   `extra_text.SAFE_ASSETS`. Empty on a normal run. It must reach **both** paths that can
///   translate such an asset — `extra_text.plan_package` and `package_rebuild.make_transform` —
///   because the extra-text pass skips packages a rebuild replaced whole. Both paths rewrite an
///   enabled asset through `extra_text.rewrite_config`. The lineup bins go through
///   `lineup_codes.rewrite_bin` and reseal fields 1 and 4 via `config_bin.reseal`, expanding
///   resource tokens per string before the seal; a run that does not enable a lineup bin leaves it
///   byte-identical. `--cycle-asset` accepts only hashes on `extra_text.CANDIDATE_ASSETS`.
/// - Before scanning, the pipeline installs the B-tree slot map (`engine_hooks.install_btree_slot_map()`),
///   so a re-run reads live chunks rather than superseded copies of relocated ones; unreadable
///   shards fall back to the stock slot map and are logged (`qts_relocate.BTREE_FALLBACKS`).
/// - It returns the exact payload written to `output/device_patch_summary.json`: `language`,
///   `counts`, `skipped_count`, `fit_only`, `packages`, `text_skipped`, `graphics_skipped`,
///   `append_skipped`, and `cycle_assets` — each `packages` entry carrying `package_id`, `mode`,
///   `source_package`, `fit_summary`, and `stage_report` (callers read
///   `stage_report["replacement_count"]`).
/// - `apk` and `builder_dir` make the game's prime data layer (baked into the APK) reachable.
///   Given both, `package_rebuild.rebuild_prime_packages` re-lays out packages in
///   `REBUILD_PACKAGES` whole before the in-place loop runs, and `package_rebuild.add_prime_only`
///   appends prime-only catalog assets into the override layer's copy of every other package
///   afterwards. `REBUILD_PACKAGES` is empty, so on a normal run only the append runs and every
///   package takes the in-place path first; rebuild is the only caller of `QtsVFS.dll`. Append is
///   gated on the APK rather than the builder. Given no APK, prime-only content stays Chinese,
///   keeping `--selftest` and the offline CLI usable without it.
/// - Only packages that actually staged appear in `packages`; packages with nothing left that fits
///   are logged and removed from `output/`.
/// - A texture package whose every texture was skipped writes no directory and is reported in
///   `graphics_skipped` (`package_id`, `mode`, `skipped_count`, `considered_count`, `skipped`),
///   read by `count_untranslated_graphics`.
/// - Tables dropped during staging and not subsequently written by `relocate_text` are reported in
///   `text_skipped` (`package_id`, `mode`, `considered_count`, `dropped_count`, `dropped`), read
///   by `count_untranslated_text`.
/// - `mode` is `full`, `fit-only`, `rebuilt`, `added-from-apk`, `relocated-text`, `graphics`, or
///   `extra-text`. A `graphics` entry's `replacement_count` counts textures; `rebuilt` and
///   `added-from-apk` entries carry `textures` and `assets` (plus `translated_downloaded` and
///   `added_from_apk` on `rebuilt`) so `count_translated` classifies both kinds accurately.
/// - A package or share the append pass could not add is reported in `append_skipped`
///   (`package_id`, `mode: added-from-apk`, `reason`, `assets`, `textures`).
/// - Pass order after in-place text staging and `relocate_text`:
///   `device_extensions.extend_graphics`, then `extra_text.extend_text`, then
///   `repair_card_dictionaries`, and finally (when an APK is given)
///   `package_rebuild.add_prime_only`.
#[allow(clippy::too_many_arguments)]
pub fn build_patch(
    game: &Path,
    catalog_dir: &Path,
    work: &Path,
    output: &Path,
    options: &Options,
    supplement: &Supplement,
    stager: &mut dyn Stager,
    log: &mut dyn FnMut(String),
) -> Result<Built, PyError> {
    let language: &Language = languages::for_catalog(catalog_dir);
    log(format!(
        "language: {} ({})",
        language.name,
        file_name(catalog_dir)
    ));
    pyos::mkdir(work, true)?;
    pyos::mkdir(output, true)?;

    let loaded = load_catalog(catalog_dir, supplement)?;
    if loaded.supplemented != 0 {
        log(format!(
            "catalog supplement: {} strings the game added after the catalog was built",
            loaded.supplemented
        ));
    }
    if !loaded.terminology.is_empty() {
        let mut terms: Vec<(&&str, &u64)> = loaded.terminology.iter().collect();
        terms.sort();
        let parts: Vec<String> = terms
            .into_iter()
            .map(|(term, count)| {
                format!(
                    "{count} catalog strings now read {}",
                    catalog::py_repr(term)
                )
            })
            .collect();
        log(format!("glossary: {}", parts.join(", ")));
    }
    let catalog = &loaded.catalog;
    let mut packages: Vec<Value> = Vec::new();
    let graphics_skipped_rebuilt: Vec<Value> = Vec::new();
    let mut transform: Option<Transform> = None;
    match &options.apk {
        None => log(
            "no APK given: text and textures that exist only in the APK stay Chinese".to_owned(),
        ),
        Some(_) => {
            transform = Some(Transform::new(catalog, catalog_dir, &options.cycle_assets));
            if options.builder_dir.is_none() {
                log("no QtsVFS builder given: no package is laid out whole; the append covers the rest".to_owned());
                if !REBUILD_PACKAGES.is_empty() {
                    log(format!(
                        "  {REBUILD_PACKAGES:?} is named in REBUILD_PACKAGES but cannot be rebuilt without it, so their prime-only content stays Chinese"
                    ));
                }
            }
            // With `REBUILD_PACKAGES` empty no builder is loaded and no package is rebuilt.
        }
    }
    let rebuilt: HashSet<String> = HashSet::new();

    let text = catalog.text_view();
    let (report, mut counts) = scan_text(game, catalog_dir, catalog, &text, &work.join("scan"))?;
    let skipped_count = report.skipped.len();
    let fingerprints = report.fingerprints;
    let fallbacks = report.fallbacks;
    let foreign_packages = report.foreign_packages;
    let plans = drop_uncatalogued_tables(report.plans, catalog, &mut counts, log)?;
    let folders: Vec<PathBuf> = plans.iter().map(|plan| plan.replacements.clone()).collect();
    resource_tokens::expand_staged(
        &folders,
        &mut |line: &str| log(line.to_owned()),
        language.resource_terms,
    )?;

    let run = Run {
        game,
        work,
        output,
        fingerprints: &fingerprints,
        fit_only_mode: options.fit_only_mode,
    };
    let mut text_skipped: Vec<Value> = Vec::new();
    let mut pending_text: Vec<(String, Vec<String>, &'static str, HashSet<String>)> = Vec::new();
    let mut dropped_text: Vec<(usize, Vec<(u64, PathBuf)>)> = Vec::new();

    let mut proofs: Option<RetryProofs> = None;
    if let Some(retry) = &options.retry_proofs {
        let producer = retry
            .as_object()
            .and_then(|r| r.get("producer_key"))
            .and_then(Value::as_str);
        match producer {
            Some(key) if key.len() == 64 && key.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) => {
                let listed: Vec<Value> = retry
                    .get("proofs")
                    .filter(|p| pyos::truthy(p))
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let made = RetryProofs::new(key.to_owned(), &listed, game, &fingerprints);
                log(format!("retry proofs: {} confirmed for this producer", made.proofs.len()));
                proofs = Some(made);
            }
            _ => log("retry proofs ignored: no valid producer key; every package keeps the baseline retry loop".to_owned()),
        }
    }
    let mut records: Vec<Map<String, Value>> = Vec::new();
    let mut record_of: HashMap<String, usize> = HashMap::new();

    for (at, plan) in plans.iter().enumerate() {
        let package = &plan.package;
        if rebuilt.contains(&package.package_id) {
            continue;
        }
        let all_replacements = &plan.replacements;
        let mut planned: Vec<String> = assets_in(all_replacements)
            .iter()
            .map(|p| stem_upper(p))
            .collect();
        planned.sort();
        let started = Instant::now();
        let (replacements, excluded) = exclude_extra_chunks(package, all_replacements, work, log)?;
        let mut record = None;
        if options.staging_metrics {
            let (files, size) = tree_size(&replacements);
            let mut excluded = excluded.clone();
            excluded.sort();
            let mut map = Map::new();
            map.insert("package_id".into(), json!(package.package_id));
            map.insert("planned_count".into(), json!(planned.len()));
            map.insert("excluded_extra_chunks".into(), json!(excluded));
            map.insert(
                "copies".into(),
                json!([{"kind": "safe-replacements", "files": files, "bytes": size, "seconds": seconds(started)}]),
            );
            record = Some(map);
        }
        let (staged, mode, fit_summary) = stage_package(
            &run,
            stager,
            package,
            &replacements,
            log,
            &mut proofs,
            record.as_mut(),
        )?;
        if let Some(mut map) = record {
            map.insert("mode".into(), json!(mode));
            map.insert("staged".into(), json!(staged.is_some()));
            record_of.insert(package.package_id.clone(), records.len());
            records.push(map);
        }
        match &staged {
            None => {
                let _ = fs::remove_dir_all(output.join(&package.package_id));
                log(format!(
                    "package {}: nothing left that fits in place",
                    package.package_id
                ));
            }
            Some(report) => {
                packages.push(json!({
                    "package_id": package.package_id,
                    "mode": mode,
                    "source_package": scan::python_path(&package.package_dir).display().to_string(),
                    "fit_summary": fit_summary.clone().map(Value::Object),
                    "stage_report": report,
                }));
                log(format!(
                    "package {}: {mode} {} ({} assets)",
                    package.package_id,
                    pyos::py_str(&report["status"]),
                    pyos::py_str(&report["replacement_count"])
                ));
            }
        }
        let staged_dir = work
            .join(if mode == "full" {
                "full-replacements"
            } else {
                "fit-replacements"
            })
            .join(&package.package_id);
        let staged_hashes: HashSet<String> = if staged.is_some() {
            assets_in(&staged_dir)
                .iter()
                .map(|p| stem_upper(p))
                .collect()
        } else {
            HashSet::new()
        };
        let dropped: Vec<(u64, PathBuf)> = assets_in(all_replacements)
            .into_iter()
            .filter(|p| !staged_hashes.contains(&stem_upper(p)))
            .filter_map(|p| hex_or(&p.file_stem()?.to_string_lossy()).map(|h| (h, p)))
            .collect();
        // A later duplicate key replaces an earlier one in place, as the dict comprehension does.
        let mut unique: IndexMap<u64, PathBuf> = IndexMap::new();
        for (hash, path) in dropped {
            unique.insert(hash, path);
        }
        pending_text.push((package.package_id.clone(), planned, mode, staged_hashes));
        dropped_text.push((at, unique.into_iter().collect()));
    }

    let mut relocated: HashMap<String, HashSet<String>> = HashMap::new();
    for (at, dropped) in &dropped_text {
        if dropped.is_empty() {
            continue;
        }
        let package = &plans[*at].package;
        let started = Instant::now();
        let (written, refused_text) = relocate_text(package, output, dropped, log)?;
        if let Some(&index) = record_of.get(&package.package_id) {
            let mut offered: Vec<String> =
                dropped.iter().map(|(h, _)| format!("{h:016X}")).collect();
            offered.sort();
            let (mut w, mut r) = (written.clone(), refused_text.clone());
            w.sort();
            r.sort();
            records[index].insert(
                "relocation".into(),
                json!({"offered": offered, "written": w, "refused": r, "seconds": seconds(started)}),
            );
        }
        if written.is_empty() {
            continue;
        }
        relocated
            .entry(package.package_id.clone())
            .or_default()
            .extend(written.iter().cloned());
        packages.push(json!({"package_id": package.package_id, "mode": "relocated-text",
                             "stage_report": {"status": "relocated", "replacement_count": written.len()}}));
    }

    for (package_id, planned, mode, staged_hashes) in &pending_text {
        let empty = HashSet::new();
        let moved = relocated.get(package_id).unwrap_or(&empty);
        let missing: Vec<String> = planned
            .iter()
            .filter(|h| !staged_hashes.contains(*h) && !moved.contains(*h))
            .cloned()
            .collect();
        if !missing.is_empty() {
            text_skipped.push(
                json!({"package_id": package_id, "mode": mode, "considered_count": planned.len(),
                                     "dropped_count": missing.len(), "dropped": missing}),
            );
            log(format!(
                "package {package_id}: {} of {} translated tables are not in the staged package and stay in Chinese",
                missing.len(),
                planned.len()
            ));
        }
        if let Some(&index) = record_of.get(package_id) {
            records[index].insert("not_applied".into(), json!(missing));
        }
    }
    let metrics = options.staging_metrics.then(|| {
        let listed: Vec<Value> = records.into_iter().map(Value::Object).collect();
        let totals = retry_totals(&listed);
        json!({"schema": RETRY_SCHEMA, "retry_proofs_enabled": proofs.is_some(), "packages": listed, "totals": totals})
    });

    let mut candidates = options.cycle_assets.clone();
    candidates.sort_unstable();
    candidates.dedup();
    let (graphics, graphics_skipped_extra) = device_extensions::extend_graphics(
        game,
        catalog,
        catalog_dir,
        output,
        log,
        &rebuilt,
        &candidates,
    )?;
    packages.extend(graphics);
    let mut graphics_skipped = graphics_skipped_rebuilt;
    graphics_skipped.extend(graphics_skipped_extra);

    let (repaired, repair_skipped) =
        repair_card_dictionaries(game, catalog, output, log, &rebuilt)?;
    packages.extend(repaired);
    text_skipped.extend(repair_skipped);

    let mut append_skipped = Vec::new();
    if let (Some(transform), Some(apk)) = (transform.as_mut(), &options.apk) {
        let (appended, skipped) =
            package_rebuild::add_prime_only(game, apk, transform, work, output, &rebuilt, log)?;
        packages.extend(appended);
        append_skipped = skipped;
    }

    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for (shard, reason) in fallbacks {
        seen.insert(shard, reason);
    }
    for (shard, reason) in seen {
        log(format!(
            "{}: B-tree did not read ({reason}); slots taken from the stock scanner, which can be stale if this shard was relocated before",
            file_name(Path::new(&shard))
        ));
    }

    let counts_value: Map<String, Value> =
        counts.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
    let mut summary = json!({
        "language": language.code,
        "counts": counts_value,
        "skipped_count": skipped_count,
        "fit_only": options.fit_only_mode,
        "packages": packages,
        "text_skipped": text_skipped,
        "graphics_skipped": graphics_skipped,
        "append_skipped": append_skipped,
        "cycle_assets": candidates.iter().map(|h| format!("{h:016X}")).collect::<Vec<_>>(),
    });
    if !foreign_packages.is_empty() {
        summary["foreign_packages"] = json!(foreign_packages);
    }
    pyos::write_text(
        &output.join("device_patch_summary.json"),
        &pyos::dumps(&summary, Layout::Indent2),
    )?;
    log(pyos::dumps(&summary["counts"], Layout::Indent2));
    Ok(Built { summary, metrics })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_error_reads_the_first_offset() {
        assert_eq!(
            slot_error_offset("x no safe insertion point for slot 1234 y"),
            Some(1234)
        );
        assert_eq!(
            slot_error_offset("no safe insertion point for slot x"),
            None
        );
    }

    #[test]
    fn scan_excludes_only_uncatalogued_noop_tables() {
        // `check_pristine_delta.py`'s case: table 1 translates, table 2 is already English, and
        // table 3, outside the catalog, has six unknown records and translates nothing.
        let mut counts: Counts = [
            ("tables", 3),
            ("records", 9),
            ("translated", 1),
            ("unknown", 6),
            ("already_english", 2),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect();
        let noop: IndexMap<&'static str, usize> = [
            ("records", 6),
            ("unknown", 6),
            ("translated", 0),
            ("tables", 1),
        ]
        .into();
        exclude_uncatalogued_noop(&mut counts, &noop);
        let expected: Counts = [
            ("tables", 2),
            ("records", 3),
            ("translated", 1),
            ("unknown", 0),
            ("already_english", 2),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect();
        assert_eq!(counts, expected);
        assert_eq!(
            counts.keys().collect::<Vec<_>>(),
            expected.keys().collect::<Vec<_>>()
        );

        let mut none_translated: Counts =
            [("tables".to_owned(), 1), ("unknown".to_owned(), 6)].into();
        exclude_uncatalogued_noop(
            &mut none_translated,
            &[("unknown", 6), ("translated", 0), ("tables", 1)].into(),
        );
        assert!(!none_translated.contains_key("translated"));
    }

    #[test]
    fn confirm_groups_agreeing_proofs() {
        let proof = json!({"schema": 1, "outcome": "staged", "prerouted": false, "package_id": "1",
                           "loop": "full", "key": "k", "dropped": ["0000000000000001"], "attributions": []});
        let confirmed = confirm_retry_proofs(&[proof.clone(), proof]);
        assert_eq!(confirmed["proofs"][0]["confirmations"], json!(2));
    }

    #[test]
    fn load_catalog_merges_english_bridge_for_indonesian() {
        use flate2::{Compression, write::GzEncoder};
        use std::io::Write;

        let root = std::env::temp_dir().join(format!(
            "hokace-id-bridge-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let en_dir = root.join("catalog");
        let id_dir = root.join("catalog_id");
        fs::create_dir_all(&en_dir).unwrap();
        fs::create_dir_all(&id_dir).unwrap();

        let write_gz = |dir: &Path, body: Value| {
            let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
            encoder
                .write_all(serde_json::to_string(&body).unwrap().as_bytes())
                .unwrap();
            fs::write(dir.join("catalog.json.gz"), encoder.finish().unwrap()).unwrap();
        };
        let supp_dir = root.join("supplement");
        fs::create_dir_all(&supp_dir).unwrap();
        fs::write(supp_dir.join("texts.json"), "[]").unwrap();
        fs::write(supp_dir.join("leaderboards.json"), "[]").unwrap();
        let supplement = Supplement::load(&supp_dir).unwrap();
        write_gz(
            &en_dir,
            json!({
                "schema": 1,
                "unique": {"你好": "Hello", "开始": "Start"},
                "contextual": [],
                "table_hashes": ["0000000000000001"],
                "graphics": []
            }),
        );
        write_gz(
            &id_dir,
            json!({
                "schema": 1,
                "unique": {"你好": "Halo", "开始": "Mulai"},
                "contextual": [],
                "table_hashes": ["0000000000000001"],
                "graphics": []
            }),
        );

        let loaded_id = load_catalog(&id_dir, &supplement).unwrap();
        assert_eq!(
            loaded_id.catalog.english_bridge.get("Hello"),
            Some(&("Halo".to_owned(), "你好".to_owned()))
        );
        assert_eq!(
            loaded_id.catalog.english_bridge.get("Start"),
            Some(&("Mulai".to_owned(), "开始".to_owned()))
        );

        let loaded_en = load_catalog(&en_dir, &supplement).unwrap();
        assert!(loaded_en.catalog.english_bridge.is_empty());

        let _ = fs::remove_dir_all(&root);
    }
}
