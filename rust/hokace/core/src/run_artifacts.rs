//! `tools/run_artifacts.py`: content identities and commit-last receipts for immutable, exclusively
//! owned attempts.
//!
//! Held to `rust/harness/artifacts_tap.py`. Every refusal keeps Python's class and text
//! (`ArtifactError` and the `OSError` family). Two parts stay with the Python, measured apart:
//! `windows_producer_identity` hashes the Python process (its interpreter, import roots and mapped
//! DLLs), which the Rust app replaces with its own producer kind (MAP.md, Wave 6), and
//! `replace_file` renames with `std::fs::rename`, then flushes the target, where Python asks
//! `MoveFileExW` for `MOVEFILE_WRITE_THROUGH` (the workspace forbids `unsafe`).

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::de::{self, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value};
use sha2::{Digest, Sha256};

use crate::pyos::{self, Call};
use crate::scan::PyError;

pub const SCHEMA: u64 = 1;
pub const RECEIPT_NAME: &str = "build-receipt.json";
pub const MAX_JSON: usize = 16 * 1024 * 1024;
pub const MAX_FILES: usize = 100_000;
pub const MAX_INTEGER: u64 = (1 << 53) - 1;
pub const STAGES: [&str; 5] = ["prepared", "snapshot", "pristine", "staged", "installed"];
pub const REFERENCES: [&str; 3] = ["summary", "delta", "manifest"];
const OWNER: &str = "attempt-owner.json";
const SUMMARY: &str = "device_patch_summary.json";

pub(crate) fn artifact(message: impl Into<String>) -> PyError {
    PyError::new("ArtifactError", message)
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn is_hash(value: &Value) -> bool {
    value.as_str().is_some_and(|text| {
        text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

/// `type(value) is int` (a JSON number without a fraction; never a bool).
fn int_of(value: &Value) -> Option<i128> {
    match value {
        Value::Number(n) if !n.is_f64() => {
            n.as_i64().map(i128::from).or(n.as_u64().map(i128::from))
        }
        _ => None,
    }
}

pub(crate) fn keys_are(value: &Value, keys: &[&str]) -> bool {
    value
        .as_object()
        .is_some_and(|map| map.len() == keys.len() && keys.iter().all(|k| map.contains_key(*k)))
}

/// The class `x in {set}` raises for an unhashable JSON value.
fn hashable(value: Option<&Value>) -> Result<(), PyError> {
    match value {
        Some(Value::Array(_)) => Err(PyError::new("TypeError", "unhashable type: 'list'")),
        Some(Value::Object(_)) => Err(PyError::new("TypeError", "unhashable type: 'dict'")),
        _ => Ok(()),
    }
}

fn one_of(value: Option<&Value>, allowed: &[&str]) -> Result<bool, PyError> {
    hashable(value)?;
    Ok(value
        .and_then(Value::as_str)
        .is_some_and(|text| allowed.contains(&text)))
}

fn canonical_check(value: &Value, depth: usize) -> Result<(), PyError> {
    if depth > 32 {
        return Err(artifact("Identity nesting exceeds limit"));
    }
    match value {
        Value::Null | Value::Bool(_) | Value::String(_) => Ok(()),
        Value::Number(_)
            if int_of(value).is_some_and(|n| n.unsigned_abs() <= u128::from(MAX_INTEGER)) =>
        {
            Ok(())
        }
        Value::Array(items) => items
            .iter()
            .try_for_each(|item| canonical_check(item, depth + 1)),
        Value::Object(map) => {
            for (key, item) in map {
                if !key.is_ascii() {
                    return Err(artifact("Identity keys must be ASCII"));
                }
                canonical_check(item, depth + 1)?;
            }
            Ok(())
        }
        Value::Number(_) => Err(artifact(
            "Identity supports only JSON objects, lists, strings, integers, bool and null",
        )),
    }
}

/// `canonical_bytes(value)`: UTF-8, ASCII keys sorted, no floats or extra whitespace.
pub fn canonical_bytes(value: &Value) -> Result<Vec<u8>, PyError> {
    canonical_check(value, 0)?;
    let data = pyos::dumps(value, pyos::Layout::Canonical).into_bytes();
    if data.len() > MAX_JSON {
        return Err(artifact("Identity exceeds byte limit"));
    }
    Ok(data)
}

/// `identity_key(identity)`.
pub fn identity_key(identity: &Value) -> Result<String, PyError> {
    let mut wrapper = Map::new();
    wrapper.insert("schema".into(), SCHEMA.into());
    wrapper.insert("identity".into(), identity.clone());
    Ok(hex(&Sha256::digest(canonical_bytes(&Value::Object(
        wrapper,
    ))?)))
}

/// A JSON value read the way `json.loads(..., object_pairs_hook=_pairs)` does: a duplicate key
/// refuses the record.
struct Strict(Value);

impl<'de> serde::Deserialize<'de> for Strict {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(StrictVisitor).map(Strict)
    }
}

struct StrictVisitor;

impl<'de> Visitor<'de> for StrictVisitor {
    type Value = Value;

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("JSON")
    }
    fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
        Ok(Value::Bool(v))
    }
    fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_u64<E>(self, v: u64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Value, E> {
        Number::from_f64(v)
            .map(Value::Number)
            .ok_or_else(|| E::custom("non-finite"))
    }
    fn visit_str<E>(self, v: &str) -> Result<Value, E> {
        Ok(Value::String(v.to_owned()))
    }
    fn visit_string<E>(self, v: String) -> Result<Value, E> {
        Ok(Value::String(v))
    }
    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut out = Vec::new();
        while let Some(Strict(item)) = seq.next_element()? {
            out.push(item);
        }
        Ok(Value::Array(out))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut out = Map::new();
        while let Some((key, Strict(item))) = map.next_entry::<String, Strict>()? {
            if out.contains_key(&key) {
                return Err(de::Error::custom("Duplicate JSON key"));
            }
            out.insert(key, item);
        }
        Ok(Value::Object(out))
    }
}

#[cfg(windows)]
pub(crate) fn link_count(path: &Path) -> std::io::Result<u64> {
    use std::os::windows::fs::OpenOptionsExt;
    // FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS: `lstat` of the entry itself.
    // A metadata-only handle can inspect the link count even when a worker owns the file.
    let file = OpenOptions::new()
        .access_mode(0)
        .custom_flags(0x0020_0000 | 0x0200_0000)
        .open(path)?;
    Ok(winapi_util::file::information(&file)?.number_of_links())
}

#[cfg(unix)]
pub(crate) fn link_count(path: &Path) -> std::io::Result<u64> {
    use std::os::unix::fs::MetadataExt;
    Ok(fs::symlink_metadata(path)?.nlink())
}

pub(crate) fn single_link(path: &Path) -> Result<bool, PyError> {
    link_count(path)
        .map(|n| n == 1)
        .map_err(|e| pyos::os_error(&e, Call::Win, &[path]))
}

/// Parse a bounded strict JSON object, rejecting duplicate keys, floats, out-of-range integers,
/// nesting deeper than 32 levels, trailing bytes, and non-object roots.
pub fn parse_strict_json(bytes: &[u8]) -> Result<Value, PyError> {
    if bytes.len() > MAX_JSON {
        return Err(artifact("Record exceeds byte limit"));
    }
    let parsed = std::str::from_utf8(bytes)
        .ok()
        .and_then(|text| {
            // `json.loads` skips surrounding whitespace only; serde agrees.
            let mut reader = serde_json::Deserializer::from_str(text);
            let value = <Strict as serde::Deserialize>::deserialize(&mut reader).ok()?;
            reader.end().ok()?;
            Some(value.0)
        })
        .filter(|value| canonical_check(value, 0).is_ok() && canonical_bytes(value).is_ok());
    let Some(result) = parsed else {
        return Err(artifact("Invalid JSON record"));
    };
    if !result.is_object() {
        return Err(artifact("Record must be an object"));
    }
    Ok(result)
}

/// `read_record(path)`: the bounded strict JSON reader.
pub fn read_record(path: &Path) -> Result<Value, PyError> {
    safe_file(path, false)?;
    if !single_link(path)? {
        return Err(artifact("Hard-linked records are not immutable"));
    }
    let mut data = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_JSON as u64 + 1).read_to_end(&mut data))
        .map_err(|e| pyos::os_error(&e, Call::Crt, &[path]))?;
    parse_strict_json(&data)
}

const RESERVED: [&str; 23] = [
    "CON", "PRN", "AUX", "NUL", "CLOCK$", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
    "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// `relative_path(name)`: portable, normalized relative paths.
pub fn relative_path(name: &Value) -> Result<&str, PyError> {
    let Some(text) = name
        .as_str()
        .filter(|t| t.chars().count() <= 1024 && t.is_ascii())
    else {
        return Err(artifact("Invalid artifact path"));
    };
    for part in text.split('/') {
        let unsafe_char = part.bytes().any(|b| {
            matches!(
                b,
                b'\\' | b':' | 0..=0x1f | b'<' | b'>' | b'"' | b'|' | b'?' | b'*'
            )
        });
        let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
        if part.is_empty()
            || part == "."
            || part == ".."
            || part.ends_with(['.', ' '])
            || unsafe_char
            || RESERVED.contains(&stem.as_str())
        {
            return Err(artifact("Unsafe artifact path"));
        }
    }
    Ok(text)
}

fn absolute(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    }
}

/// `safe_file(path, directory=...)`: no link or reparse point on the way, and the right kind.
pub fn safe_file(path: &Path, directory: bool) -> Result<(), PyError> {
    let full = absolute(path);
    let mut chain: Vec<&Path> = full.ancestors().collect();
    chain.reverse();
    for parent in chain {
        let info =
            fs::symlink_metadata(parent).map_err(|e| pyos::os_error(&e, Call::Win, &[parent]))?;
        #[cfg(windows)]
        let reparse = {
            use std::os::windows::fs::MetadataExt;
            info.file_attributes() & 0x400 != 0
        };
        #[cfg(not(windows))]
        let reparse = false;
        if info.file_type().is_symlink() || reparse {
            return Err(artifact("Links/reparse points are not reusable"));
        }
    }
    let info = fs::metadata(path).map_err(|e| pyos::os_error(&e, Call::Win, &[path]))?;
    if !(if directory {
        info.is_dir()
    } else {
        info.is_file()
    }) {
        return Err(artifact("Expected a regular artifact"));
    }
    Ok(())
}

/// `file_identity(path)`: `{"size", "sha256"}` of the bytes read.
pub fn file_identity(path: &Path) -> Result<Value, PyError> {
    safe_file(path, false)?;
    let mut file = File::open(path).map_err(|e| pyos::os_error(&e, Call::Crt, &[path]))?;
    let mut digest = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    let mut size = 0u64;
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|e| pyos::os_error(&e, Call::Crt, &[path]))?;
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
        size += read as u64;
    }
    if size > MAX_INTEGER {
        return Err(artifact("Artifact exceeds size limit"));
    }
    let mut out = Map::new();
    out.insert("size".into(), size.into());
    out.insert("sha256".into(), Value::String(hex(&digest.finalize())));
    Ok(Value::Object(out))
}

/// `validate_manifest(manifest)`.
pub fn validate_manifest(manifest: &Value) -> Result<(), PyError> {
    let Some(map) = manifest.as_object().filter(|m| m.len() <= MAX_FILES) else {
        return Err(artifact("Invalid manifest"));
    };
    let mut seen = HashSet::new();
    for (name, item) in map {
        relative_path(&Value::String(name.clone()))?;
        if !seen.insert(name.to_lowercase()) {
            return Err(artifact("Conflicting artifact paths"));
        }
        let size_ok =
            int_of(&item["size"]).is_some_and(|n| (0..=i128::from(MAX_INTEGER)).contains(&n));
        if !keys_are(item, &["size", "sha256"]) || !size_ok || !is_hash(&item["sha256"]) {
            return Err(artifact("Invalid artifact identity"));
        }
    }
    Ok(())
}

fn walk(
    root: &Path,
    directory: &Path,
    exclude: &HashSet<&str>,
    out: &mut Vec<(String, Value)>,
) -> Result<(), PyError> {
    // `os.walk` ignores a folder it cannot list.
    let Ok(listing) = fs::read_dir(directory) else {
        return Ok(());
    };
    let (mut dirs, mut files) = (Vec::new(), Vec::new());
    for entry in listing.flatten() {
        let path = entry.path();
        // `DirEntry.is_dir()` follows a link to classify it.
        if fs::metadata(&path).is_ok_and(|m| m.is_dir()) {
            dirs.push(path);
        } else {
            files.push(path);
        }
    }
    for path in &dirs {
        safe_file(path, true)?;
    }
    for path in files {
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        if exclude.contains(relative.as_str()) {
            safe_file(&path, false)?;
            continue;
        }
        relative_path(&Value::String(relative.clone()))?;
        if !single_link(&path)? {
            return Err(artifact("Hard-linked artifacts are not immutable"));
        }
        out.push((relative, file_identity(&path)?));
        if out.len() > MAX_FILES {
            return Err(artifact("Too many artifacts"));
        }
    }
    for path in dirs {
        if !fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
            walk(root, &path, exclude, out)?;
        }
    }
    Ok(())
}

/// `tree_manifest(root, exclude=...)`: the exact recursive file set, sorted.
pub fn tree_manifest(root: &Path, exclude: &[&str]) -> Result<Value, PyError> {
    safe_file(root, true)?;
    let exclude: HashSet<&str> = exclude.iter().copied().collect();
    let mut found = Vec::new();
    walk(root, root, &exclude, &mut found)?;
    found.sort_by(|a, b| a.0.cmp(&b.0));
    let manifest = Value::Object(found.into_iter().collect());
    validate_manifest(&manifest)?;
    Ok(manifest)
}

/// `verify_manifest(root, manifest, exclude=...)`.
pub fn verify_manifest(root: &Path, manifest: &Value, exclude: &[&str]) -> Result<(), PyError> {
    validate_manifest(manifest)?;
    if &tree_manifest(root, exclude)? != manifest {
        return Err(artifact("Artifact file set or bytes differ"));
    }
    Ok(())
}

fn evidence(item: &Value) -> Result<(), PyError> {
    if keys_are(item, &["size", "sha256"]) {
        let mut wrapped = Map::new();
        wrapped.insert("evidence".into(), item.clone());
        return validate_manifest(&Value::Object(wrapped));
    }
    if keys_are(item, &["manifest_key", "files"]) {
        let files_ok = int_of(&item["files"]).is_some_and(|n| (0..=MAX_FILES as i128).contains(&n));
        if !is_hash(&item["manifest_key"]) || !files_ok {
            return Err(artifact("Invalid producer tree evidence"));
        }
        return Ok(());
    }
    if keys_are(item, &["manifest_sha256", "files_key"]) {
        if !item.as_object().is_some_and(|m| m.values().all(is_hash)) {
            return Err(artifact("Invalid engine evidence"));
        }
        return Ok(());
    }
    // `item == {"packaged_in_apks": True}`: Python's True also equals 1 and 1.0.
    if keys_are(item, &["packaged_in_apks"])
        && match &item["packaged_in_apks"] {
            Value::Bool(b) => *b,
            Value::Number(n) => n.as_f64() == Some(1.0),
            _ => false,
        }
    {
        return Ok(());
    }
    match item {
        Value::Object(map) => map.values().try_for_each(evidence),
        Value::Array(items) => items.iter().try_for_each(evidence),
        _ => Err(artifact("Producer evidence must identify actual bytes")),
    }
}

/// Refuse a producer identity that does not name every part of the app that built a checkpoint.
pub fn check_producer(value: &Value) -> Result<(), PyError> {
    let incomplete = || artifact("Complete producer identity is unavailable; reuse disabled");
    let Some(map) = value.as_object() else {
        return Err(incomplete());
    };
    let schema_ok = map.get("schema").and_then(int_of) == Some(i128::from(SCHEMA));
    if !schema_ok || map.get("complete") != Some(&Value::Bool(true)) {
        return Err(incomplete());
    }
    if !one_of(
        map.get("kind"),
        &["windows-source", "windows-frozen", "android"],
    )? {
        return Err(incomplete());
    }
    let Some(components) = map
        .get("components")
        .and_then(Value::as_object)
        .filter(|c| !c.is_empty())
    else {
        return Err(incomplete());
    };
    let kind = map["kind"].as_str().unwrap_or_default();
    let required: &[&str] = match kind {
        "windows-source" => &[
            "app",
            "tools",
            "resources",
            "python",
            "dependencies",
            "native",
            "executable",
        ],
        "windows-frozen" => &["executable", "bundle", "native"],
        _ => &["installed_apks", "engine", "native", "abi"],
    };
    if !required.iter().all(|name| components.contains_key(*name)) {
        return Err(artifact("Incomplete producer components"));
    }
    if kind.starts_with("windows-") {
        let executable = components.get("executable").cloned().unwrap_or(Value::Null);
        let mut wrapped = Map::new();
        wrapped.insert("executable".into(), executable.clone());
        validate_manifest(&Value::Object(wrapped))?;
        if int_of(&executable["size"]) == Some(0) {
            return Err(artifact("Empty executable identity"));
        }
        let trees: &[&str] = if kind == "windows-source" {
            &["app", "tools", "resources", "python"]
        } else {
            &["bundle"]
        };
        for name in trees {
            let item = &components[*name];
            if !keys_are(item, &["manifest_key", "files"]) || !pyos::truthy(&item["files"]) {
                return Err(artifact("Missing executable tree evidence"));
            }
        }
    } else {
        validate_manifest(&components["installed_apks"])?;
        let apks = components["installed_apks"].as_object().expect("validated");
        if apks.is_empty() || apks.values().any(|item| int_of(&item["size"]) == Some(0)) {
            return Err(artifact("Missing installed patcher APK bytes"));
        }
        if !keys_are(&components["engine"], &["manifest_sha256", "files_key"]) {
            return Err(artifact("Missing engine evidence"));
        }
    }
    for (name, component) in components {
        if name == "abi" {
            let ok = component.as_array().is_some_and(|items| {
                !items.is_empty()
                    && items
                        .iter()
                        .all(|i| i.as_str().is_some_and(|s| !s.is_empty()))
            });
            if !ok {
                return Err(artifact("Missing ABI evidence"));
            }
        } else {
            evidence(component)?;
        }
    }
    if !components.get("native").is_some_and(pyos::truthy) && kind != "android" {
        return Err(artifact("Missing native dependency evidence"));
    }
    canonical_bytes(value)?;
    Ok(())
}

/// Python's `str.strip()` leaves something.
fn has_text(text: &str) -> bool {
    text.chars()
        .any(|c| !(c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)))
}

/// `_input(value)`: an input identity of schema 1, or the reason it is not one.
pub fn check_input(value: &Value) -> Result<(), PyError> {
    let keys = [
        "schema",
        "target",
        "request",
        "game",
        "apks",
        "delta",
        "translation",
        "producer",
    ];
    if !keys_are(value, &keys) || int_of(&value["schema"]) != Some(i128::from(SCHEMA)) {
        return Err(artifact("Unknown input identity schema"));
    }
    for name in ["target", "request", "game", "translation"] {
        if !value[name].as_object().is_some_and(|m| !m.is_empty()) {
            return Err(artifact(format!("Missing identity component: {name}")));
        }
    }
    let target = value["target"].as_object().expect("checked");
    if !["package", "android_user", "device", "provider"]
        .iter()
        .all(|k| target.contains_key(*k))
    {
        return Err(artifact("Incomplete target binding"));
    }
    for name in ["package", "device", "provider"] {
        if !target[name].as_str().is_some_and(has_text) {
            return Err(artifact("Invalid target binding"));
        }
    }
    if !int_of(&target["android_user"]).is_some_and(|n| (0..=i128::from(MAX_INTEGER)).contains(&n))
    {
        return Err(artifact("Invalid Android user binding"));
    }
    let request = &value["request"];
    if !one_of(
        request.get("action"),
        &["translate", "remove", "first_setup", "redownload"],
    )? || !one_of(request.get("language"), &["en", "id"])?
        || !request.get("options").is_some_and(Value::is_object)
    {
        return Err(artifact("Incomplete request identity"));
    }
    if value["game"].get("readiness").is_none() {
        return Err(artifact("Missing readiness evidence"));
    }
    validate_manifest(value["game"].get("files").unwrap_or(&Value::Null))?;
    for name in ["apks", "delta"] {
        if !value[name].is_null() && !value[name].as_object().is_some_and(|m| !m.is_empty()) {
            return Err(artifact(format!("Invalid optional input: {name}")));
        }
    }
    check_producer(&value["producer"])?;
    canonical_bytes(value)?;
    Ok(())
}

/// The parts of `make_input_identity`, by name.
pub struct Inputs {
    pub target: Value,
    pub request: Value,
    pub game: Value,
    pub apks: Value,
    pub delta: Value,
    pub translation: Value,
    pub producer: Value,
}

/// `make_input_identity(...)`: only semantic inputs.
pub fn make_input_identity(inputs: Inputs) -> Result<Value, PyError> {
    let mut map = Map::new();
    map.insert("schema".into(), SCHEMA.into());
    map.insert("target".into(), inputs.target);
    map.insert("request".into(), inputs.request);
    map.insert("game".into(), inputs.game);
    map.insert("apks".into(), inputs.apks);
    map.insert("delta".into(), inputs.delta);
    map.insert("translation".into(), inputs.translation);
    map.insert("producer".into(), inputs.producer);
    let value = Value::Object(map);
    check_input(&value)?;
    Ok(value)
}

/// `installed_state_key(identity, files=..., installed=..., delta=...)`.
pub fn installed_state_key(
    identity: &Value,
    files: &Value,
    installed: &Value,
    delta: &Value,
) -> Result<String, PyError> {
    check_input(identity)?;
    validate_manifest(files)?;
    if !installed.as_object().is_some_and(|m| !m.is_empty()) || !delta.is_object() {
        return Err(artifact("Incomplete installed state"));
    }
    let game: Map<String, Value> = identity["game"]
        .as_object()
        .expect("checked")
        .iter()
        .filter(|(name, _)| *name != "files")
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let mut map = Map::new();
    map.insert("schema".into(), 1.into());
    for name in ["target", "request", "translation", "producer"] {
        map.insert(name.into(), identity[name].clone());
    }
    map.insert("game_evidence".into(), Value::Object(game));
    map.insert("files".into(), files.clone());
    map.insert("installed".into(), installed.clone());
    map.insert("delta".into(), delta.clone());
    identity_key(&Value::Object(map))
}

fn stage_references(
    root: &Path,
    stage: &str,
    identity: &Value,
    references: &Value,
    artifacts: &Value,
) -> Result<(), PyError> {
    if !keys_are(references, &REFERENCES) {
        return Err(artifact(
            "References must explicitly name summary, delta and manifest",
        ));
    }
    let listed = artifacts.as_object().expect("validated");
    let mut names = Vec::new();
    for name in references.as_object().expect("checked").values() {
        if !name.is_null() {
            if !listed.contains_key(relative_path(name)?) {
                return Err(artifact("Missing referenced artifact"));
            }
            names.push(name.as_str().expect("checked").to_owned());
        }
    }
    if names.iter().collect::<HashSet<_>>().len() != names.len() {
        return Err(artifact("Artifact metadata roles must be distinct"));
    }
    if stage != "staged" {
        return Ok(());
    }
    if references["summary"].is_null() || references["manifest"].is_null() {
        return Err(artifact(
            "Staged receipt requires summary and complete output manifest",
        ));
    }
    let remove = identity["request"]["action"] == "remove";
    if references["delta"].is_null() != remove {
        return Err(artifact(
            "Staged delta must be present for translation and explicitly absent for Remove",
        ));
    }
    read_record(&root.join(references["summary"].as_str().expect("checked")))?;
    let manifest = read_record(&root.join(references["manifest"].as_str().expect("checked")))?;
    if !keys_are(&manifest, &["schema", "files"])
        || int_of(&manifest["schema"]) != Some(i128::from(SCHEMA))
    {
        return Err(artifact("Unknown final output manifest"));
    }
    validate_manifest(&manifest["files"])?;
    let expected: Map<String, Value> = listed
        .iter()
        .filter(|(name, _)| !names.contains(name) && name.as_str() != OWNER)
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    if manifest["files"] != Value::Object(expected.clone()) || (!remove && expected.is_empty()) {
        return Err(artifact("Incomplete final output manifest"));
    }
    if !remove && int_of(&listed[references["delta"].as_str().expect("checked")]["size"]) == Some(0)
    {
        return Err(artifact("Missing staged delta bytes"));
    }
    Ok(())
}

/// `sync_file(path)`: flush one existing regular file; Windows needs a handle with write access.
pub fn sync_file(path: &Path) -> Result<(), PyError> {
    let mut options = OpenOptions::new();
    options.read(true);
    if cfg!(windows) {
        options.write(true);
    }
    let file = options
        .open(path)
        .map_err(|e| pyos::os_error(&e, Call::Crt, &[path]))?;
    file.sync_all()
        .map_err(|e| pyos::os_error(&e, Call::Crt, &[path]))
}

/// `sync_directory(root)`: nothing on Windows.
pub fn sync_directory(root: &Path) -> Result<(), PyError> {
    #[cfg(unix)]
    File::open(root)
        .and_then(|d| d.sync_all())
        .map_err(|e| pyos::os_error(&e, Call::Crt, &[root]))?;
    let _ = root;
    Ok(())
}

/// `replace_file(source, target)`: an all-or-nothing replace, retried while a scanner holds the
/// fresh file (access denied, sharing violation).
pub fn replace_file(source: &Path, target: &Path) -> Result<(), PyError> {
    let mut delay = std::time::Duration::from_millis(5);
    for attempt in 0..20 {
        match fs::rename(source, target) {
            Ok(()) => break,
            Err(error)
                if cfg!(windows)
                    && matches!(error.raw_os_error(), Some(5 | 32))
                    && attempt < 19 =>
            {
                std::thread::sleep(delay);
                delay = (delay * 2).min(std::time::Duration::from_millis(250));
            }
            Err(error) => return Err(pyos::os_error(&error, Call::Win, &[source, target])),
        }
    }
    if cfg!(windows) {
        sync_file(target)?;
    }
    sync_directory(target.parent().unwrap_or(Path::new(".")))
}

fn uuid4() -> String {
    let hex = pyos::random_hex();
    let variant = ['8', '9', 'a', 'b'][usize::from(hex.as_bytes()[16]) % 4];
    format!(
        "{}-{}-4{}-{}{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[13..16],
        variant,
        &hex[17..20],
        &hex[20..32]
    )
}

fn stage_ok(stage: &str, run_id: &str) -> bool {
    STAGES.contains(&stage) && (1..=128).contains(&run_id.chars().count())
}

fn write_new(path: &Path, data: &[u8]) -> Result<(), PyError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| pyos::os_error(&e, Call::Crt, &[path]))?;
    file.write_all(data)
        .map_err(|e| pyos::os_error(&e, Call::Crt, &[path]))?;
    file.sync_all()
        .map_err(|e| pyos::os_error(&e, Call::Crt, &[path]))
}

/// `create_attempt(parent, run_id=..., stage=...)`: a fresh owned directory.
pub fn create_attempt(parent: &Path, run_id: &str, stage: &str) -> Result<PathBuf, PyError> {
    if !stage_ok(stage, run_id) {
        return Err(artifact("Invalid attempt owner"));
    }
    safe_file(parent, true)?;
    let path = parent.join(uuid4());
    fs::create_dir(&path).map_err(|e| pyos::os_error(&e, Call::Win, &[&path]))?;
    let mut owner = Map::new();
    owner.insert("schema".into(), SCHEMA.into());
    owner.insert("run_id".into(), Value::String(run_id.to_owned()));
    owner.insert("stage".into(), Value::String(stage.to_owned()));
    write_new(&path.join(OWNER), &canonical_bytes(&Value::Object(owner))?)?;
    sync_directory(&path)?;
    sync_directory(parent)?;
    Ok(path)
}

/// Where `publish_receipt` stops when a failpoint fires; the probes' hook, never authorization.
pub type Failpoint<'a> = &'a mut dyn FnMut(&str) -> Result<(), PyError>;

fn summary_only(artifacts: &Value) -> bool {
    let map = artifacts.as_object().expect("validated");
    map.is_empty() || map.keys().all(|name| name == SUMMARY || name == OWNER)
}

/// `publish_receipt(root, identity=..., run_id=..., stage=..., references=..., expected_artifacts=...,
/// failpoint=...)`: verify every output byte, flush, then publish the commit marker last.
pub fn publish_receipt(
    root: &Path,
    identity: &Value,
    run_id: &str,
    stage: &str,
    references: Option<&Value>,
    expected_artifacts: Option<&Value>,
    failpoint: Option<Failpoint>,
) -> Result<Value, PyError> {
    check_input(identity)?;
    if !stage_ok(stage, run_id) {
        return Err(artifact("Invalid receipt owner/stage"));
    }
    let references = match references {
        Some(value) if pyos::truthy(value) => value.clone(),
        _ => {
            let mut sorted: Vec<&str> = REFERENCES.to_vec();
            sorted.sort_unstable();
            Value::Object(
                sorted
                    .into_iter()
                    .map(|n| (n.to_owned(), Value::Null))
                    .collect(),
            )
        }
    };
    if !keys_are(&references, &REFERENCES) {
        return Err(artifact(
            "References must explicitly name summary, delta and manifest",
        ));
    }
    let artifacts = tree_manifest(root, &[RECEIPT_NAME])?;
    if expected_artifacts.is_some_and(|expected| expected != &artifacts) {
        return Err(artifact("Artifact file set or bytes differ from expected"));
    }
    if summary_only(&artifacts) {
        return Err(artifact(
            "Summary/owner alone is not an artifact checkpoint",
        ));
    }
    stage_references(root, stage, identity, &references, &artifacts)?;
    let mut record = Map::new();
    record.insert("schema".into(), SCHEMA.into());
    record.insert("committed".into(), Value::Bool(true));
    record.insert("run_id".into(), Value::String(run_id.to_owned()));
    record.insert("stage".into(), Value::String(stage.to_owned()));
    record.insert("input_key".into(), Value::String(identity_key(identity)?));
    record.insert(
        "producer_key".into(),
        Value::String(identity_key(&identity["producer"])?),
    );
    record.insert("identity".into(), identity.clone());
    record.insert("artifacts".into(), artifacts.clone());
    record.insert("references".into(), references);
    let expected_record = Value::Object(record);
    let payload = canonical_bytes(&expected_record)?;
    let mut nothing = |_: &str| Ok(());
    let hit: Failpoint = failpoint.unwrap_or(&mut nothing);
    hit("artifacts_verified")?;
    for name in artifacts.as_object().expect("validated").keys() {
        sync_file(&root.join(name))?;
    }
    hit("artifacts_synced")?;
    let temp_name = format!(".{RECEIPT_NAME}.{}.tmp", uuid4());
    let temp = root.join(&temp_name);
    write_new(&temp, &payload)?;
    hit("receipt_synced")?;
    verify_manifest(root, &artifacts, &[RECEIPT_NAME, &temp_name])?;
    replace_file(&temp, &root.join(RECEIPT_NAME))?;
    hit("receipt_committed")?;
    let verified = verify_receipt_with(root, Some(identity), None, Some(stage), false)?;
    if verified != expected_record {
        return Err(artifact("Receipt read-back differs"));
    }
    hit("receipt_read_back")?;
    Ok(verified)
}

fn verify_inner(
    root: &Path,
    identity: Option<&Value>,
    input_key: Option<&str>,
    stage: Option<&str>,
    verify_artifacts: bool,
) -> Result<Value, PyError> {
    let record = read_record(&root.join(RECEIPT_NAME))?;
    let keys = [
        "schema",
        "committed",
        "run_id",
        "stage",
        "input_key",
        "producer_key",
        "identity",
        "artifacts",
        "references",
    ];
    let run_ok = record["run_id"]
        .as_str()
        .is_some_and(|r| (1..=128).contains(&r.chars().count()));
    if !keys_are(&record, &keys)
        || int_of(&record["schema"]) != Some(i128::from(SCHEMA))
        || record["committed"] != Value::Bool(true)
        || !one_of(Some(&record["stage"]), &STAGES)?
        || !run_ok
    {
        return Err(artifact("Unknown/incomplete receipt"));
    }
    let saved = &record["identity"];
    check_input(saved)?;
    if record["input_key"] != Value::String(identity_key(saved)?)
        || record["producer_key"] != Value::String(identity_key(&saved["producer"])?)
    {
        return Err(artifact("Receipt identity mismatch"));
    }
    if let Some(identity) = identity {
        check_input(identity)?;
        if record["input_key"] != Value::String(identity_key(identity)?) {
            return Err(artifact("Inputs changed"));
        }
    }
    if input_key.is_some_and(|key| record["input_key"] != key) {
        return Err(artifact("Input key changed"));
    }
    if stage.is_some_and(|stage| record["stage"] != stage) {
        return Err(artifact("Stage changed"));
    }
    let references = &record["references"];
    if !keys_are(references, &REFERENCES) {
        return Err(artifact("Invalid artifact references"));
    }
    validate_manifest(&record["artifacts"])?;
    if summary_only(&record["artifacts"]) {
        return Err(artifact(
            "Summary/owner alone is not an artifact checkpoint",
        ));
    }
    if record["artifacts"]
        .as_object()
        .expect("validated")
        .contains_key(RECEIPT_NAME)
    {
        return Err(artifact("Receipt cannot include itself"));
    }
    stage_references(
        root,
        record["stage"].as_str().expect("checked"),
        saved,
        references,
        &record["artifacts"],
    )?;
    if verify_artifacts {
        verify_manifest(root, &record["artifacts"], &[RECEIPT_NAME])?;
    }
    Ok(record)
}

/// The `OSError` family and the other classes `verify_receipt` reads as a malformed receipt.
fn malformed(class: &str) -> bool {
    matches!(
        class,
        "OSError"
            | "FileNotFoundError"
            | "PermissionError"
            | "FileExistsError"
            | "IsADirectoryError"
            | "NotADirectoryError"
            | "BlockingIOError"
            | "InterruptedError"
            | "TimeoutError"
            | "ValueError"
            | "TypeError"
            | "KeyError"
            | "AttributeError"
            | "UnicodeDecodeError"
            | "JSONDecodeError"
    )
}

fn verify_receipt_with(
    root: &Path,
    identity: Option<&Value>,
    input_key: Option<&str>,
    stage: Option<&str>,
    verify_artifacts: bool,
) -> Result<Value, PyError> {
    verify_inner(root, identity, input_key, stage, verify_artifacts).map_err(|error| {
        if error.class != "ArtifactError" && malformed(error.class) {
            artifact("Missing or malformed artifact receipt")
        } else {
            error
        }
    })
}

/// `verify_receipt(root, identity=..., input_key=..., stage=...)`: every malformed or missing proof
/// raises `ArtifactError`.
pub fn verify_receipt(
    root: &Path,
    identity: Option<&Value>,
    input_key: Option<&str>,
    stage: Option<&str>,
) -> Result<Value, PyError> {
    verify_receipt_with(root, identity, input_key, stage, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn canonical_sorts_keys_and_keeps_unicode() {
        let value = json!({"b": [1, "\u{4e2d}"], "a": {"d": null, "c": true}});
        assert_eq!(
            String::from_utf8(canonical_bytes(&value).unwrap()).unwrap(),
            "{\"a\":{\"c\":true,\"d\":null},\"b\":[1,\"\u{4e2d}\"]}"
        );
        assert!(canonical_bytes(&json!(1.5)).is_err());
        assert!(canonical_bytes(&json!({"\u{e9}": 1})).is_err());
    }

    #[test]
    fn unsafe_paths_refuse() {
        for name in ["", "a//b", "../x", "a/.", "con.txt", "a:b", "x ", "LPT9"] {
            assert!(relative_path(&json!(name)).is_err(), "{name}");
        }
        assert_eq!(relative_path(&json!("1/1_0.db")).unwrap(), "1/1_0.db");
    }

    #[test]
    fn shared_vectors_match_canonical_paths_and_strict_json() {
        const VECTORS_JSON: &str =
            include_str!("../../../../tools/research/fixtures/run_artifacts/vectors.json");
        let vectors: Value = serde_json::from_str(VECTORS_JSON).expect("parse vectors.json");

        for entry in vectors["canonical"].as_array().expect("canonical array") {
            let expected = entry["canonical"].as_str().expect("canonical str");
            let actual = String::from_utf8(
                canonical_bytes(&entry["value"]).expect("canonical_bytes"),
            )
            .expect("utf8");
            assert_eq!(actual, expected);
            assert_eq!(
                identity_key(&entry["value"]).expect("identity_key"),
                entry["key"].as_str().expect("key str")
            );
        }

        for path in vectors["invalid_paths"]
            .as_array()
            .expect("invalid_paths array")
        {
            assert!(relative_path(path).is_err(), "expected refusal for {path}");
        }

        for raw in vectors["invalid_json"]
            .as_array()
            .expect("invalid_json array")
        {
            let text = raw.as_str().expect("invalid_json str");
            assert!(
                parse_strict_json(text.as_bytes()).is_err(),
                "expected strict JSON refusal for {text}"
            );
        }
    }
}
