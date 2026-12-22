//! `tools/pristine_delta.py`: keep the pristine bytes an install overwrote, and rebuild the pristine
//! layer from them.
//!
//! Held to `rust/harness/delta_tap.py`. `encode` gives Python's bytes (the compact ASCII JSON header and
//! zlib's level-6 stream); every refusal keeps its class and text: `DeltaError`, and the `KeyError`,
//! `TypeError` or `struct.error` the Python lets through.

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::asset_fingerprints as af;
use crate::catalog::py_repr;
use crate::pyos::{self, Layout};
use crate::pyzlib;
use crate::qts_relocate::{Shard, assign};
use crate::run_artifacts;
use crate::scan::{self, Package, PyError};

pub const SCHEMA: u64 = 1;
pub const MAGIC: &[u8] = b"HOKACE-PRISTINE-DELTA\n";
pub const BLOCK_SIZE: usize = 4096;
pub const SUB_BLOCK_SIZE: usize = 64;
pub const COALESCE_GAP: u64 = 256;
pub const READ_SIZE: usize = 256 * BLOCK_SIZE;
pub const RAW_LENGTH_AT: usize = 44;
pub const TOKEN_START: usize = 52;
pub const TOKEN_END: usize = 68;
pub const CHUNK_SIZE_AFTER_HEAD: usize = 24;
pub const DELTA_NAME: &str = "delta.bin";
pub const STAGED_HASHES_NAME: &str = "staged-hashes.json";

/// Identify the kept files in the caller's checkpoint, recording explicit absence.
pub fn knowledge_identity(keep: &Path, names: &[&str]) -> Result<Value, PyError> {
    let mut files = Map::new();
    for &name in names {
        let path = keep.join(name);
        let identity = if pyos::exists(&path)? {
            run_artifacts::file_identity(&path)?
        } else {
            Value::Null
        };
        files.insert(name.into(), identity);
    }
    Ok(Value::Object(files))
}

pub const REBUILT: &str = "rebuilt";
pub const ALREADY_PRISTINE: &str = "pristine";
pub const MISSING: &str = "missing";
pub const CHANGED: &str = "changed";

fn delta_error(message: impl Into<String>) -> PyError {
    PyError::new("DeltaError", message)
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn sha256(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

/// One package file an install wrote. `pristine_sha256` is None for a file the install created.
#[derive(Debug, Clone, PartialEq)]
pub struct FileEntry {
    pub path: String,
    pub pristine_size: u64,
    pub pristine_sha256: Option<String>,
    pub staged_size: u64,
    pub staged_sha256: String,
    pub ranges: Vec<(u64, Vec<u8>)>,
}

impl FileEntry {
    pub fn created(&self) -> bool {
        self.pristine_sha256.is_none()
    }
}

/// One modified asset's pristine bytes as stored: its index record and every chunk, in chunk-id order.
#[derive(Debug, Clone, PartialEq)]
pub struct AssetBody {
    pub record: Vec<u8>,
    pub head_size: i64,
    pub chunks: Vec<(u64, Vec<u8>)>,
}

impl AssetBody {
    pub fn stored_bytes(&self) -> u64 {
        (self.record.len() + self.chunks.iter().map(|(_, p)| p.len()).sum::<usize>()) as u64
    }
}

/// `{package id: {asset hash: [pristine SHA-256 or None, staged SHA-256]}}`, kept as read.
pub type Assets = IndexMap<String, IndexMap<String, (Value, Value)>>;
pub type Bodies = IndexMap<String, IndexMap<String, AssetBody>>;

#[derive(Debug, Clone, PartialEq)]
pub struct Delta {
    pub files: Vec<FileEntry>,
    pub info: Value,
    pub assets: Option<Assets>,
    pub bodies: Option<Bodies>,
}

impl Delta {
    pub fn entry(&self, path: &str) -> Option<&FileEntry> {
        self.files.iter().find(|item| item.path == path)
    }

    pub fn range_bytes(&self) -> u64 {
        self.files
            .iter()
            .flat_map(|f| &f.ranges)
            .map(|(_, d)| d.len() as u64)
            .sum()
    }

    pub fn kept_body_bytes(&self) -> u64 {
        self.bodies
            .iter()
            .flat_map(|b| b.values())
            .flat_map(|k| k.values())
            .map(AssetBody::stored_bytes)
            .sum()
    }

    pub fn package_body_bytes(&self, package: &str) -> u64 {
        self.bodies
            .as_ref()
            .and_then(|b| b.get(package))
            .map_or(0, |kept| kept.values().map(AssetBody::stored_bytes).sum())
    }

    /// The hashes only an install writes; a file staged unchanged is still at its pristine hash.
    pub fn staged_hashes(&self) -> HashSet<String> {
        self.files
            .iter()
            .filter(|item| Some(&item.staged_sha256) != item.pristine_sha256.as_ref())
            .map(|item| item.staged_sha256.clone())
            .collect()
    }
}

/// Per file the delta names: rebuilt from staged, already pristine, or matching neither.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RebuildReport {
    pub rebuilt: Vec<String>,
    pub pristine: Vec<String>,
    pub unmatched: IndexMap<String, &'static str>,
}

impl RebuildReport {
    pub fn complete(&self) -> bool {
        self.unmatched.is_empty()
    }
}

pub fn sha256_file(path: &Path) -> Result<String, PyError> {
    pyos::sha256_file(path)
}

fn file_size(path: &Path) -> Result<u64, PyError> {
    pyos::size(path)
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `int(text)` for a decimal name, as a sort key.
pub(crate) fn decimal_key(text: &str) -> (usize, String) {
    let digits = text.trim_start_matches('0');
    (digits.len(), digits.to_owned())
}

/// `package_files(directory)`: every `<package id>/<file>.db`, as delta paths, in a stable order.
pub fn package_files(directory: &Path) -> Result<Vec<String>, PyError> {
    let mut found = Vec::new();
    for package in pyos::iterdir(directory)? {
        let id = name_of(&package);
        if pyos::is_dir(&package)? && pyos::is_ascii_decimal(&id) {
            for path in pyos::iterdir(&package)? {
                let name = name_of(&path);
                // `path.suffix == ".db"`: a bare `.db` has no suffix.
                if pyos::is_file(&path)? && name.len() > 3 && name.ends_with(".db") {
                    found.push(format!("{id}/{name}"));
                }
            }
        }
    }
    found.sort_by_key(|name| {
        (
            decimal_key(name.split('/').next().unwrap_or("")),
            name.clone(),
        )
    });
    Ok(found)
}

/// `data[start:end]` with the slice's clamping.
fn cut(data: &[u8], start: usize, end: usize) -> &[u8] {
    let start = start.min(data.len());
    &data[start..end.clamp(start, data.len())]
}

fn read_up_to(file: &mut File, size: usize, path: &Path) -> Result<Vec<u8>, PyError> {
    let mut out = Vec::with_capacity(size);
    Read::by_ref(file)
        .take(size as u64)
        .read_to_end(&mut out)
        .map_err(|error| PyError::os(&error, path))?;
    Ok(out)
}

/// The `(start, end)` ranges `changed_ranges` finds, and the pristine and staged SHA-256.
pub type Changed = (Vec<(u64, u64)>, String, String);

/// `changed_ranges(pristine_path, staged_path)`: the pristine ranges the staged file overwrote, and
/// both files' SHA-256.
pub fn changed_ranges(pristine_path: &Path, staged_path: &Path) -> Result<Changed, PyError> {
    let mut pristine_hash = Sha256::new();
    let mut staged_hash = Sha256::new();
    let mut changed: Vec<(u64, u64)> = Vec::new();
    let mut offset = 0u64;
    let mut pristine_file =
        File::open(pristine_path).map_err(|e| PyError::os(&e, pristine_path))?;
    let mut staged_file = File::open(staged_path).map_err(|e| PyError::os(&e, staged_path))?;
    loop {
        let pristine = read_up_to(&mut pristine_file, READ_SIZE, pristine_path)?;
        let staged = read_up_to(&mut staged_file, READ_SIZE, staged_path)?;
        pristine_hash.update(&pristine);
        staged_hash.update(&staged);
        if pristine.is_empty() && staged.is_empty() {
            break;
        }
        if !pristine.is_empty() && pristine.as_slice() != cut(&staged, 0, pristine.len()) {
            for start in (0..pristine.len()).step_by(BLOCK_SIZE) {
                let block = cut(&pristine, start, start + BLOCK_SIZE);
                let other = cut(&staged, start, start + block.len());
                if block != other {
                    for sub in (0..block.len()).step_by(SUB_BLOCK_SIZE) {
                        let end = (sub + SUB_BLOCK_SIZE).min(block.len());
                        if block[sub..end] != *cut(other, sub, end) {
                            let base = offset + start as u64;
                            changed.push((base + sub as u64, base + end as u64));
                        }
                    }
                }
            }
        }
        offset += pristine.len() as u64;
    }
    let mut merged: Vec<(u64, u64)> = Vec::new();
    for (start, end) in changed {
        match merged.last_mut() {
            Some(last) if (start as i128) - (last.1 as i128) < COALESCE_GAP as i128 => last.1 = end,
            _ => merged.push((start, end)),
        }
    }
    Ok((
        merged,
        hex(&pristine_hash.finalize()),
        hex(&staged_hash.finalize()),
    ))
}

fn read_range(path: &Path, start: u64, length: u64) -> Result<Vec<u8>, PyError> {
    let mut file = File::open(path).map_err(|e| PyError::os(&e, path))?;
    file.seek(SeekFrom::Start(start))
        .map_err(|e| PyError::os(&e, path))?;
    read_up_to(&mut file, length as usize, path)
}

/// `make(pristine_dir, staged_dir, info=..., fingerprint=...)`.
pub fn make(
    pristine_dir: &Path,
    staged_dir: &Path,
    info: Option<Value>,
    fingerprint: bool,
) -> Result<Delta, PyError> {
    let mut entries = Vec::new();
    for name in package_files(staged_dir)? {
        let staged = staged_dir.join(&name);
        let pristine = pristine_dir.join(&name);
        if !pyos::is_file(&pristine)? {
            entries.push(FileEntry {
                path: name,
                pristine_size: 0,
                pristine_sha256: None,
                staged_size: file_size(&staged)?,
                staged_sha256: sha256_file(&staged)?,
                ranges: Vec::new(),
            });
            continue;
        }
        let (spans, pristine_sha, staged_sha) = changed_ranges(&pristine, &staged)?;
        let mut ranges = Vec::new();
        for (start, end) in spans {
            ranges.push((start, read_range(&pristine, start, end - start)?));
        }
        entries.push(FileEntry {
            path: name,
            pristine_size: file_size(&pristine)?,
            pristine_sha256: Some(pristine_sha),
            staged_size: file_size(&staged)?,
            staged_sha256: staged_sha,
            ranges,
        });
    }
    let (mut assets, mut bodies) = (None, None);
    if fingerprint {
        let (mut found, mut kept_all): (Assets, Bodies) = (IndexMap::new(), IndexMap::new());
        let mut packages: Vec<String> = entries
            .iter()
            .map(|e| e.path.split('/').next().unwrap_or("").to_owned())
            .collect();
        packages.sort_by_key(|p| decimal_key(p));
        packages.dedup();
        for package in packages {
            let attempt = (|| {
                let changed =
                    af::changed_assets(&pristine_dir.join(&package), &staged_dir.join(&package))?;
                let modified: HashSet<String> = changed
                    .iter()
                    .filter(|(_, (before, _))| before.is_some())
                    .map(|(n, _)| n.clone())
                    .collect();
                let kept = if modified.is_empty() {
                    IndexMap::new()
                } else {
                    af::asset_bodies(&pristine_dir.join(&package), &modified)?
                };
                Ok::<_, PyError>((changed, kept))
            })();
            let (changed, kept) = match attempt {
                Ok(done) => done,
                Err(error) if error.class == "UnreadablePackage" => continue,
                Err(error) => return Err(error),
            };
            found.insert(
                package.clone(),
                changed
                    .into_iter()
                    .map(|(name, (before, after))| {
                        (
                            name,
                            (
                                before.map_or(Value::Null, Value::String),
                                Value::String(after),
                            ),
                        )
                    })
                    .collect(),
            );
            let mut sorted: Vec<_> = kept.into_iter().collect();
            sorted.sort_by(|a, b| a.0.cmp(&b.0));
            kept_all.insert(
                package,
                sorted
                    .into_iter()
                    .map(|(name, (record, head, chunks))| {
                        let chunks = chunks
                            .into_iter()
                            .map(|(raw, data)| (u64::from(raw), data))
                            .collect();
                        (
                            name,
                            AssetBody {
                                record,
                                head_size: i64::from(head),
                                chunks,
                            },
                        )
                    })
                    .collect(),
            );
        }
        assets = Some(found);
        bodies = Some(kept_all);
    }
    Ok(Delta {
        files: entries,
        info: info.unwrap_or_else(|| Value::Object(Map::new())),
        assets,
        bodies,
    })
}

/// `write_atomic(path, data)`: replace <path> with <data> only once the new bytes are durable.
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<(), PyError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| PyError::os(&e, parent))?;
    }
    let partial = path.with_file_name(format!("{}.partial", name_of(path)));
    let result = (|| {
        let mut file = File::create(&partial).map_err(|e| PyError::os(&e, &partial))?;
        file.write_all(data)
            .map_err(|e| PyError::os(&e, &partial))?;
        file.sync_all().map_err(|e| PyError::os(&e, &partial))?;
        drop(file);
        pyos::replace(&partial, path)?;
        #[cfg(unix)]
        if let Some(parent) = path.parent() {
            File::open(parent)
                .and_then(|d| d.sync_all())
                .map_err(|e| PyError::os(&e, parent))?;
        }
        Ok(())
    })();
    let _ = fs::remove_file(&partial);
    result
}

fn file_value(item: &FileEntry) -> Value {
    let mut map = Map::new();
    map.insert("path".into(), Value::String(item.path.clone()));
    map.insert("pristine_size".into(), item.pristine_size.into());
    map.insert(
        "pristine_sha256".into(),
        item.pristine_sha256
            .clone()
            .map_or(Value::Null, Value::String),
    );
    map.insert("staged_size".into(), item.staged_size.into());
    map.insert(
        "staged_sha256".into(),
        Value::String(item.staged_sha256.clone()),
    );
    map.insert(
        "ranges".into(),
        Value::Array(
            item.ranges
                .iter()
                .map(|(offset, data)| Value::Array(vec![(*offset).into(), data.len().into()]))
                .collect(),
        ),
    );
    Value::Object(map)
}

/// `encode(delta)`: Python's bytes.
pub fn encode(delta: &Delta) -> Vec<u8> {
    let body: Vec<u8> = delta
        .files
        .iter()
        .flat_map(|f| &f.ranges)
        .flat_map(|(_, d)| d.iter().copied())
        .collect();
    let mut header = Map::new();
    header.insert("schema".into(), SCHEMA.into());
    header.insert("info".into(), delta.info.clone());
    header.insert(
        "files".into(),
        Value::Array(delta.files.iter().map(file_value).collect()),
    );
    header.insert("body_bytes".into(), body.len().into());
    header.insert("body_sha256".into(), Value::String(sha256(&body)));
    if let Some(assets) = &delta.assets {
        let value: Map<String, Value> = assets
            .iter()
            .map(|(package, changed)| {
                let inner: Map<String, Value> = changed
                    .iter()
                    .map(|(name, (a, b))| (name.clone(), Value::Array(vec![a.clone(), b.clone()])))
                    .collect();
                (package.clone(), Value::Object(inner))
            })
            .collect();
        header.insert("assets".into(), Value::Object(value));
    }
    let mut kept: Vec<u8> = Vec::new();
    if let Some(bodies) = &delta.bodies {
        let mut layout = Map::new();
        for (package, assets) in bodies {
            let mut inner = Map::new();
            for (name, item) in assets {
                let mut chunks = Vec::new();
                for (raw_size, payload) in &item.chunks {
                    chunks.push(Value::Array(vec![
                        (*raw_size).into(),
                        kept.len().into(),
                        payload.len().into(),
                    ]));
                    kept.extend(payload);
                }
                let mut entry = Map::new();
                entry.insert(
                    "record".into(),
                    Value::Array(vec![kept.len().into(), item.record.len().into()]),
                );
                entry.insert("head".into(), item.head_size.into());
                entry.insert("chunks".into(), Value::Array(chunks));
                inner.insert(name.clone(), Value::Object(entry));
                kept.extend(&item.record);
            }
            layout.insert(package.clone(), Value::Object(inner));
        }
        header.insert("asset_bodies".into(), Value::Object(layout));
        header.insert("asset_body_bytes".into(), kept.len().into());
        header.insert("asset_body_sha256".into(), Value::String(sha256(&kept)));
    }
    let mut out = MAGIC.to_vec();
    out.extend(pyos::dumps(&Value::Object(header), Layout::Compact).into_bytes());
    out.push(b'\n');
    out.extend(pyzlib::compress(&body));
    out.extend(kept);
    out
}

/// Python's `repr()` of a JSON value as `json.loads` gives it.
fn value_repr(value: &Value) -> String {
    match value {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Number(n) => pyos::number_repr(n),
        Value::String(s) => py_repr(s),
        Value::Array(items) => format!(
            "[{}]",
            items.iter().map(value_repr).collect::<Vec<_>>().join(", ")
        ),
        Value::Object(map) => format!(
            "{{{}}}",
            map.iter()
                .map(|(k, v)| format!("{}: {}", py_repr(k), value_repr(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// `value == n` as Python compares a JSON value with an int.
fn equals_int(value: Option<&Value>, n: u64) -> bool {
    match value {
        Some(Value::Number(number)) => {
            number.as_u64() == Some(n) || (number.is_f64() && number.as_f64() == Some(n as f64))
        }
        Some(Value::Bool(b)) => u64::from(*b) == n,
        _ => false,
    }
}

/// `type(value) is int` and its value, for a JSON number with no fraction.
fn int_of(value: &Value) -> Option<i128> {
    match value {
        Value::Number(n) if !n.is_f64() => {
            n.as_i64().map(i128::from).or(n.as_u64().map(i128::from))
        }
        _ => None,
    }
}

/// An exception caught as `{error!r}`.
struct Caught(String);

fn caught(class: &str, message: &str) -> Caught {
    Caught(format!("{class}({})", py_repr(message)))
}

fn type_error_subscript(value: &Value) -> Caught {
    match value {
        Value::Array(_) => caught(
            "TypeError",
            "list indices must be integers or slices, not str",
        ),
        Value::String(_) => caught("TypeError", "string indices must be integers, not 'str'"),
        other => caught(
            "TypeError",
            &format!("'{}' object is not subscriptable", pyos::type_name(other)),
        ),
    }
}

fn subscript<'a>(value: &'a Value, key: &str) -> Result<&'a Value, Caught> {
    match value {
        Value::Object(map) => map
            .get(key)
            .ok_or_else(|| Caught(format!("KeyError({})", py_repr(key)))),
        other => Err(type_error_subscript(other)),
    }
}

/// `a, b, ... = value` for `want` names.
fn unpack(value: &Value, want: usize) -> Result<&[Value], Caught> {
    match value {
        Value::Array(items) if items.len() == want => Ok(items),
        Value::Array(items) if items.len() < want => Err(caught(
            "ValueError",
            &format!(
                "not enough values to unpack (expected {want}, got {})",
                items.len()
            ),
        )),
        Value::Array(_) => Err(caught(
            "ValueError",
            &format!("too many values to unpack (expected {want})"),
        )),
        other => Err(caught(
            "TypeError",
            &format!(
                "cannot unpack non-iterable {} object",
                pyos::type_name(other)
            ),
        )),
    }
}

fn items_of(value: &Value) -> Result<&Map<String, Value>, Caught> {
    match value {
        Value::Object(map) => Ok(map),
        other => Err(caught(
            "AttributeError",
            &format!(
                "'{}' object has no attribute 'items'",
                pyos::type_name(other)
            ),
        )),
    }
}

fn decode_bodies(header: &Map<String, Value>, kept: &[u8]) -> Result<Option<Bodies>, PyError> {
    let Some(layout) = header.get("asset_bodies").filter(|v| !v.is_null()) else {
        if !kept.is_empty() {
            return Err(delta_error("pristine delta has bytes after its body"));
        }
        return Ok(None);
    };
    if !equals_int(header.get("asset_body_bytes"), kept.len() as u64)
        || header.get("asset_body_sha256") != Some(&Value::String(sha256(kept)))
    {
        return Err(delta_error(
            "pristine delta's asset bodies do not match its header",
        ));
    }
    let span = |offset: &Value, length: &Value| -> Result<Vec<u8>, Caught> {
        match (int_of(offset), int_of(length)) {
            (Some(o), Some(l)) if o >= 0 && l >= 0 && o + l <= kept.len() as i128 => {
                Ok(kept[o as usize..(o + l) as usize].to_vec())
            }
            _ => Err(Caught(format!(
                "ValueError(({}, {}))",
                value_repr(offset),
                value_repr(length)
            ))),
        }
    };
    let read = || -> Result<Bodies, Caught> {
        let mut bodies: Bodies = IndexMap::new();
        for (package, assets) in items_of(layout)? {
            if !pyos::is_ascii_decimal(package) {
                return Err(caught("ValueError", package));
            }
            let mut found = IndexMap::new();
            for (name, item) in items_of(assets)? {
                let listed = subscript(item, "chunks")?;
                let rows = match listed {
                    Value::Array(rows) => rows.as_slice(),
                    other => {
                        return Err(caught(
                            "TypeError",
                            &format!("'{}' object is not iterable", pyos::type_name(other)),
                        ));
                    }
                };
                let mut chunks = Vec::new();
                let mut raw_ok = true;
                for row in rows {
                    let parts = unpack(row, 3)?;
                    let data = span(&parts[1], &parts[2])?;
                    match int_of(&parts[0]) {
                        Some(raw) if raw >= 0 => chunks.push((raw as u64, data)),
                        _ => {
                            raw_ok = false;
                            chunks.push((0, data));
                        }
                    }
                }
                if chunks.is_empty() || !raw_ok || int_of(subscript(item, "head")?).is_none() {
                    return Err(caught("ValueError", name));
                }
                let head = int_of(subscript(item, "head")?).unwrap_or_default() as i64;
                let record_at = subscript(item, "record")?;
                let record = match record_at {
                    Value::Array(pair) if pair.len() == 2 => span(&pair[0], &pair[1])?,
                    Value::Array(pair) if pair.len() < 2 => {
                        let missing = if pair.is_empty() {
                            "2 required positional arguments: 'offset' and 'length'"
                        } else {
                            "1 required positional argument: 'length'"
                        };
                        return Err(caught(
                            "TypeError",
                            &format!("_decode_bodies.<locals>.span() missing {missing}"),
                        ));
                    }
                    Value::Array(pair) => {
                        return Err(caught(
                            "TypeError",
                            &format!(
                                "_decode_bodies.<locals>.span() takes 2 positional arguments but {} were given",
                                pair.len()
                            ),
                        ));
                    }
                    other => {
                        return Err(caught(
                            "TypeError",
                            &format!(
                                "pristine_delta._decode_bodies.<locals>.span() argument after * must be an iterable, not {}",
                                pyos::type_name(other)
                            ),
                        ));
                    }
                };
                found.insert(
                    name.clone(),
                    AssetBody {
                        record,
                        head_size: head,
                        chunks,
                    },
                );
            }
            bodies.insert(package.clone(), found);
        }
        Ok(bodies)
    };
    read().map(Some).map_err(|Caught(repr)| {
        delta_error(format!(
            "pristine delta's asset bodies do not read ({repr})"
        ))
    })
}

fn need<'a>(map: &'a Map<String, Value>, key: &str) -> Result<&'a Value, PyError> {
    map.get(key)
        .ok_or_else(|| PyError::new("KeyError", py_repr(key)))
}

fn need_in<'a>(value: &'a Value, key: &str) -> Result<&'a Value, PyError> {
    match value {
        Value::Object(map) => need(map, key),
        other => Err(PyError::new("TypeError", type_error_subscript(other).0)),
    }
}

fn typed_u64(value: &Value) -> Result<u64, PyError> {
    value
        .as_u64()
        .ok_or_else(|| PyError::new("TypeError", format!("{} is not a size", value_repr(value))))
}

fn typed_str(value: &Value) -> Result<String, PyError> {
    value.as_str().map(str::to_owned).ok_or_else(|| {
        PyError::new(
            "AttributeError",
            format!(
                "'{}' object has no attribute 'split'",
                pyos::type_name(value)
            ),
        )
    })
}

/// `decode(data)`.
pub fn decode(data: &[u8]) -> Result<Delta, PyError> {
    if !data.starts_with(MAGIC) {
        return Err(delta_error("not a pristine delta"));
    }
    // `data.find(b"\n", len(MAGIC))`, -1 when absent: the header slice then stops one byte short.
    let found = data[MAGIC.len()..]
        .iter()
        .position(|&b| b == b'\n')
        .map(|at| at + MAGIC.len());
    let (header_bytes, body_at) = match found {
        Some(end) => (&data[MAGIC.len()..end], end + 1),
        None => (cut(data, MAGIC.len(), data.len().saturating_sub(1)), 0),
    };
    let text = crate::axml::decode_utf8(header_bytes).map_err(|error| {
        delta_error(format!(
            "pristine delta header does not read: {}",
            error.message
        ))
    })?;
    let header: Value = serde_json::from_str(&text).map_err(|error| {
        let message = crate::pyjson::decode_error(&text).unwrap_or_else(|| error.to_string());
        delta_error(format!("pristine delta header does not read: {message}"))
    })?;
    let Value::Object(header) = header else {
        return Err(PyError::new(
            "AttributeError",
            format!(
                "'{}' object has no attribute 'get'",
                pyos::type_name(&header)
            ),
        ));
    };
    let schema = header.get("schema").cloned().unwrap_or(Value::Null);
    if !equals_int(Some(&schema), SCHEMA) {
        return Err(delta_error(format!(
            "pristine delta schema {} is not {SCHEMA}",
            value_repr(&schema)
        )));
    }
    let stream = pyzlib::decompressobj(&data[body_at..]).map_err(|error| {
        delta_error(format!(
            "pristine delta body does not decompress: {}",
            error.message
        ))
    })?;
    if !stream.eof {
        return Err(delta_error(
            "pristine delta body does not decompress: the body is cut short",
        ));
    }
    let body = stream.output;
    if !equals_int(Some(need(&header, "body_bytes")?), body.len() as u64)
        || need(&header, "body_sha256")? != &Value::String(sha256(&body))
    {
        return Err(delta_error("pristine delta body does not match its header"));
    }
    let mut files = Vec::new();
    let mut position = 0usize;
    let listed = need(&header, "files")?;
    for item in listed.as_array().map(Vec::as_slice).unwrap_or_default() {
        let path = typed_str(need_in(item, "path")?)?;
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() != 2
            || !pyos::is_ascii_decimal(parts[0])
            || matches!(parts[1], "" | "." | "..")
        {
            return Err(delta_error(format!(
                "pristine delta names an invalid path: {}",
                py_repr(&path)
            )));
        }
        let mut ranges = Vec::new();
        for pair in need_in(item, "ranges")?
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            let parts = unpack(pair, 2).map_err(|Caught(repr)| PyError::new("ValueError", repr))?;
            let (offset, length) = (typed_u64(&parts[0])?, typed_u64(&parts[1])? as usize);
            ranges.push((offset, cut(&body, position, position + length).to_vec()));
            position += length;
        }
        let pristine_sha = need_in(item, "pristine_sha256")?;
        files.push(FileEntry {
            path,
            pristine_size: typed_u64(need_in(item, "pristine_size")?)?,
            pristine_sha256: if pristine_sha.is_null() {
                None
            } else {
                Some(typed_str(pristine_sha)?)
            },
            staged_size: typed_u64(need_in(item, "staged_size")?)?,
            staged_sha256: typed_str(need_in(item, "staged_sha256")?)?,
            ranges,
        });
    }
    let assets = match header.get("assets").filter(|v| !v.is_null()) {
        None => None,
        Some(Value::Object(map)) => {
            let mut out: Assets = IndexMap::new();
            for (package, changed) in map {
                let Value::Object(changed) = changed else {
                    return Err(delta_error("pristine delta's asset record does not read"));
                };
                if !pyos::is_ascii_decimal(package) {
                    return Err(delta_error("pristine delta's asset record does not read"));
                }
                let mut inner = IndexMap::new();
                for (name, pair) in changed {
                    match pair {
                        Value::Array(pair) if pair.len() == 2 => {
                            inner.insert(name.clone(), (pair[0].clone(), pair[1].clone()));
                        }
                        _ => {
                            return Err(delta_error("pristine delta's asset record does not read"));
                        }
                    }
                }
                out.insert(package.clone(), inner);
            }
            Some(out)
        }
        Some(_) => return Err(delta_error("pristine delta's asset record does not read")),
    };
    let info = match header.get("info") {
        Some(value) if pyos::truthy(value) => value.clone(),
        _ => Value::Object(Map::new()),
    };
    let bodies = decode_bodies(&header, &stream.unused)?;
    Ok(Delta {
        files,
        info,
        assets,
        bodies,
    })
}

pub fn write(delta: &Delta, path: &Path) -> Result<(), PyError> {
    write_atomic(path, &encode(delta))
}

pub fn read(path: &Path) -> Result<Delta, PyError> {
    let data = fs::read(path).map_err(|error| {
        let error = PyError::os(&error, path);
        delta_error(format!("pristine delta cannot be read: {}", error.message))
    })?;
    decode(&data)
}

/// `_apply(entry, target)`: turn <target>, holding the staged bytes, into the pristine file.
fn apply(entry: &FileEntry, target: &Path) -> Result<(), PyError> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(target)
        .map_err(|e| PyError::os(&e, target))?;
    file.set_len(entry.pristine_size)
        .map_err(|e| PyError::os(&e, target))?;
    for (offset, data) in &entry.ranges {
        file.seek(SeekFrom::Start(*offset))
            .map_err(|e| PyError::os(&e, target))?;
        file.write_all(data).map_err(|e| PyError::os(&e, target))?;
    }
    drop(file);
    if file_size(target)? != entry.pristine_size
        || Some(sha256_file(target)?) != entry.pristine_sha256
    {
        return Err(delta_error(format!(
            "{}: the rebuilt file does not match its pristine SHA-256",
            entry.path
        )));
    }
    Ok(())
}

/// `classify(entry, layer_dir)`.
pub fn classify(entry: &FileEntry, layer_dir: &Path) -> Result<&'static str, PyError> {
    let path = layer_dir.join(&entry.path);
    if !pyos::is_file(&path)? {
        return Ok(if entry.created() {
            ALREADY_PRISTINE
        } else {
            MISSING
        });
    }
    let size = file_size(&path)?;
    if size != entry.staged_size && size != entry.pristine_size {
        return Ok(CHANGED);
    }
    let digest = sha256_file(&path)?;
    if !entry.created()
        && size == entry.pristine_size
        && Some(&digest) == entry.pristine_sha256.as_ref()
    {
        return Ok(ALREADY_PRISTINE);
    }
    if size == entry.staged_size && digest == entry.staged_sha256 {
        return Ok(REBUILT);
    }
    Ok(CHANGED)
}

/// `rebuild(layer_dir, delta, out_dir, fallback=..., log=...)`.
pub fn rebuild(
    layer_dir: &Path,
    delta: &Delta,
    out_dir: &Path,
    fallback: Option<&Delta>,
    log: &mut dyn FnMut(String),
) -> Result<RebuildReport, PyError> {
    let mut report = RebuildReport::default();
    let in_place = pyos::same_path(&pyos::resolve(layer_dir), &pyos::resolve(out_dir));
    let mut entries: IndexMap<&str, Vec<&FileEntry>> = IndexMap::new();
    for item in &delta.files {
        entries.insert(&item.path, vec![item]);
    }
    for item in fallback.map(|f| f.files.as_slice()).unwrap_or_default() {
        entries.entry(&item.path).or_default().push(item);
    }
    for candidates in entries.values() {
        let mut state = MISSING;
        let mut entry = candidates[0];
        for &candidate in candidates {
            entry = candidate;
            state = classify(candidate, layer_dir)?;
            if state != MISSING && state != CHANGED {
                break;
            }
        }
        if state == MISSING || state == CHANGED {
            report.unmatched.insert(entry.path.clone(), state);
            continue;
        }
        let source = layer_dir.join(&entry.path);
        let target = out_dir.join(&entry.path);
        if entry.created() {
            match fs::remove_file(&target) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(PyError::os(&error, &target));
                }
                _ => {}
            }
        } else if !in_place {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| PyError::os(&e, parent))?;
            }
            fs::copy(&source, &target).map_err(|e| PyError::os(&e, &source))?;
        }
        if state == REBUILT && !entry.created() {
            apply(entry, &target)?;
        }
        if state == REBUILT {
            report.rebuilt.push(entry.path.clone());
        } else {
            report.pristine.push(entry.path.clone());
        }
        log(format!("{}: {state}", entry.path));
    }
    Ok(report)
}

fn package_of(path: &str) -> &str {
    path.split('/').next().unwrap_or("")
}

/// `current.get(name)` beside a recorded staged value.
fn current_value(current: &IndexMap<String, Option<String>>, name: &str) -> Value {
    current
        .get(name)
        .cloned()
        .flatten()
        .map_or(Value::Null, Value::String)
}

/// `_bodies_by_package(delta, fallback)`.
fn bodies_by_package<'a>(
    delta: &'a Delta,
    fallback: Option<&'a Delta>,
) -> IndexMap<String, Option<&'a IndexMap<String, AssetBody>>> {
    let mut found = IndexMap::new();
    for source in [fallback, Some(delta)].into_iter().flatten() {
        if let Some(assets) = &source.assets {
            for package in assets.keys() {
                found.insert(
                    package.clone(),
                    source.bodies.as_ref().and_then(|b| b.get(package)),
                );
            }
        }
    }
    found
}

/// What `accept_replaced` returns: accepted paths, restorable and refused packages with reasons.
pub type Accepted = (
    Vec<String>,
    IndexMap<String, String>,
    IndexMap<String, String>,
);

/// `accept_replaced(layer_dir, delta, report, fallback=...)`.
pub fn accept_replaced(
    layer_dir: &Path,
    delta: &Delta,
    report: &RebuildReport,
    fallback: Option<&Delta>,
) -> Result<Accepted, PyError> {
    let mut entries: IndexMap<String, Vec<&FileEntry>> = IndexMap::new();
    for item in delta
        .files
        .iter()
        .chain(fallback.map(|f| f.files.as_slice()).unwrap_or_default())
    {
        entries
            .entry(package_of(&item.path).to_owned())
            .or_default()
            .push(item);
    }
    let mut recorded_by_package: IndexMap<String, &IndexMap<String, (Value, Value)>> =
        IndexMap::new();
    for source in [fallback, Some(delta)].into_iter().flatten() {
        for (package, changed) in source.assets.iter().flatten() {
            recorded_by_package.insert(package.clone(), changed);
        }
    }
    let kept_by_package = bodies_by_package(delta, fallback);
    let (mut accepted, mut restorable, mut refused) =
        (Vec::new(), IndexMap::new(), IndexMap::new());
    let mut packages: Vec<String> = report
        .unmatched
        .keys()
        .map(|n| package_of(n).to_owned())
        .collect();
    packages.sort_by_key(|p| decimal_key(p));
    packages.dedup();
    for package in packages {
        let listed = entries
            .get(&package)
            .ok_or_else(|| PyError::new("KeyError", py_repr(&package)))?;
        let ours: Vec<String> = sorted_set(
            listed
                .iter()
                .filter(|i| report.rebuilt.contains(&i.path))
                .map(|i| i.path.clone()),
        );
        if !ours.is_empty() {
            refused.insert(
                package,
                format!(
                    "{} still holds this patcher's bytes, while the update changed the rest",
                    ours.join(", ")
                ),
            );
            continue;
        }
        let unmatched = sorted_set(
            listed
                .iter()
                .filter(|i| report.unmatched.contains_key(&i.path))
                .map(|i| i.path.clone()),
        );
        let missing: Vec<String> = unmatched
            .iter()
            .filter(|n| report.unmatched[n.as_str()] == MISSING)
            .cloned()
            .collect();
        if !pyos::is_file(&layer_dir.join(&package).join(format!("{package}.db")))? {
            if missing.len() == unmatched.len() {
                accepted.extend(unmatched);
            } else {
                refused.insert(package, "its index is missing".to_owned());
            }
            continue;
        }
        if !missing.is_empty() {
            refused.insert(package, format!("{} is missing", missing.join(", ")));
            continue;
        }
        let Some(recorded) = recorded_by_package.get(&package) else {
            refused.insert(
                package,
                "no record of the assets this patcher changed in it (an older patcher version)"
                    .to_owned(),
            );
            continue;
        };
        let wanted: HashSet<String> = recorded.keys().cloned().collect();
        let current = match af::package_assets(&layer_dir.join(&package), Some(&wanted)) {
            Ok(current) => current,
            Err(error) if error.class == "UnreadablePackage" => {
                refused.insert(package, format!("it does not read ({})", error.message));
                continue;
            }
            Err(error) => return Err(error),
        };
        let surviving: Vec<&String> = recorded
            .iter()
            .filter(|(name, (_, staged))| &current_value(&current, name) == staged)
            .map(|(n, _)| n)
            .collect();
        if !surviving.is_empty() {
            let reason = format!(
                "{} of the assets this patcher changed are still translated",
                surviving.len()
            );
            let kept = kept_by_package.get(&package).copied().flatten();
            let appended = surviving
                .iter()
                .filter(|n| recorded[n.as_str()].0.is_null())
                .count();
            if appended > 0 {
                refused.insert(
                    package,
                    format!("{reason}, {appended} of them added by the patcher"),
                );
            } else if !surviving
                .iter()
                .all(|n| kept.is_some_and(|k| k.contains_key(n.as_str())))
            {
                refused.insert(
                    package,
                    format!("{reason}, and the patcher kept no copy of their original bytes"),
                );
            } else {
                restorable.insert(package, reason);
            }
            continue;
        }
        accepted.extend(unmatched);
    }
    Ok((accepted, restorable, refused))
}

fn sorted_set(items: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = items.collect::<HashSet<_>>().into_iter().collect();
    out.sort();
    out
}

fn relocate_caught(class: &str) -> bool {
    matches!(
        class,
        "RuntimeError" | "ValueError" | "IndexError" | "TreeFull" | "UnreachableSlot"
    )
}

/// `restore_assets(package_dir, recorded, bodies)`: the restored asset hashes.
pub fn restore_assets(
    package_dir: &Path,
    recorded: &IndexMap<String, (Value, Value)>,
    bodies: &IndexMap<String, AssetBody>,
) -> Result<Vec<String>, PyError> {
    let wanted: HashSet<String> = recorded.keys().cloned().collect();
    let current = af::package_assets(package_dir, Some(&wanted)).map_err(|error| {
        if error.class == "UnreadablePackage" {
            delta_error(format!("it does not read ({})", error.message))
        } else {
            error
        }
    })?;
    let mut surviving: Vec<String> = recorded
        .iter()
        .filter(|(name, (_, staged))| &current_value(&current, name) == staged)
        .map(|(n, _)| n.clone())
        .collect();
    surviving.sort();
    if surviving.is_empty() {
        return Ok(surviving);
    }
    let opened = (|| {
        let package = Package::open(package_dir)?;
        let slots = scan::build_slot_map(&package, &mut Vec::new())?;
        if package.shard_paths.len() != 1 {
            return Err(delta_error(format!(
                "{} shards; restore handles one",
                package.shard_paths.len()
            )));
        }
        let shard = Shard::open(&package.shard_paths[0])?;
        let index =
            fs::read(&package.index_path).map_err(|e| PyError::os(&e, &package.index_path))?;
        Ok((package, slots, shard, index))
    })();
    let (package, slots, mut shard, mut index) = opened.map_err(|error| {
        if error.class == "DeltaError" {
            error
        } else {
            delta_error(format!("it does not read ({})", error.message))
        }
    })?;
    for name in &surviving {
        let body = bodies.get(name);
        let body = match body {
            Some(body) if !recorded[name.as_str()].0.is_null() => body,
            _ => return Err(delta_error(format!("{name}: no original bytes kept"))),
        };
        let file_hash = u64::from_str_radix(name, 16).map_err(|_| {
            PyError::value(format!(
                "invalid literal for int() with base 16: {}",
                py_repr(name)
            ))
        })?;
        let entry = package
            .entries
            .get(&file_hash)
            .ok_or_else(|| PyError::new("KeyError", file_hash.to_string()))?;
        let start = entry.entry_offset as usize;
        let record = cut(&index, start, start + entry.entry_size as usize).to_vec();
        if (i128::from(entry.entry_size), i128::from(entry.head_size))
            != (body.record.len() as i128, i128::from(body.head_size))
        {
            return Err(delta_error(format!(
                "{name}: its index record changed shape"
            )));
        }
        if cut(&record, TOKEN_START, TOKEN_END) != cut(&body.record, TOKEN_START, TOKEN_END) {
            return Err(delta_error(format!(
                "{name}: the update changed its check token"
            )));
        }
        let empty = BTreeMap::new();
        let chunks = slots.get(&file_hash).unwrap_or(&empty);
        if chunks.len() != body.chunks.len() {
            return Err(delta_error(format!(
                "{name}: {} chunks, {} originally",
                chunks.len(),
                body.chunks.len()
            )));
        }
        for ((_, slot), (raw_size, payload)) in chunks.iter().zip(&body.chunks) {
            let raw = u32::try_from(*raw_size).map_err(|_| {
                PyError::new("error", "'I' format requires 0 <= number <= 4294967295")
            })?;
            if let Err(error) = shard.relocate(&slot.slot, payload, raw, None) {
                if relocate_caught(error.class) {
                    return Err(delta_error(format!("{name}: {}", error.message)));
                }
                return Err(error);
            }
        }
        for field_at in [
            RAW_LENGTH_AT,
            entry.head_size as usize + CHUNK_SIZE_AFTER_HEAD,
        ] {
            let value = cut(&body.record, field_at, field_at + 4).to_vec();
            assign(
                &mut index,
                (start + field_at) as u64,
                (start + field_at + 4) as u64,
                &value,
            );
        }
    }
    let wanted: HashSet<String> = surviving.iter().cloned().collect();
    let verify = (|| {
        shard.save()?;
        fs::write(&package.index_path, &index).map_err(|e| PyError::os(&e, &package.index_path))?;
        let after = af::package_assets(package_dir, Some(&wanted))?;
        let stored = af::asset_bodies(package_dir, &wanted)?;
        Ok((after, stored))
    })();
    let (after, stored) = verify.map_err(|error: PyError| {
        if matches!(
            error.class,
            "OSError" | "RuntimeError" | "UnreadablePackage" | "TreeFull" | "UnreachableSlot"
        ) || pyos_is_os_class(error.class)
        {
            delta_error(format!(
                "the restored copy does not read ({})",
                error.message
            ))
        } else {
            error
        }
    })?;
    for name in &surviving {
        let body = &bodies[name.as_str()];
        let read_back = after
            .get(name.as_str())
            .cloned()
            .flatten()
            .map_or(Value::Null, Value::String);
        let same_chunks = stored.get(name.as_str()).is_some_and(|(_, _, chunks)| {
            chunks.len() == body.chunks.len()
                && chunks
                    .iter()
                    .zip(&body.chunks)
                    .all(|((r, d), (raw, data))| u64::from(*r) == *raw && d == data)
        });
        if read_back != recorded[name.as_str()].0 || !same_chunks {
            return Err(delta_error(format!(
                "{name}: does not read back as its original bytes"
            )));
        }
    }
    Ok(surviving)
}

/// The `OSError` subclasses Python names by errno.
fn pyos_is_os_class(class: &str) -> bool {
    matches!(
        class,
        "FileNotFoundError"
            | "PermissionError"
            | "FileExistsError"
            | "IsADirectoryError"
            | "NotADirectoryError"
            | "BlockingIOError"
            | "InterruptedError"
            | "TimeoutError"
            | "ConnectionError"
    )
}

fn as_int(value: &Value) -> i64 {
    match value {
        Value::Number(n) => n.as_i64().unwrap_or(0),
        Value::Bool(b) => i64::from(*b),
        _ => 0,
    }
}

/// `text_not_pristine(summary)`.
pub fn text_not_pristine(summary: &Value) -> Result<Option<String>, PyError> {
    let empty = Value::Object(Map::new());
    let counts = summary.get("counts").unwrap_or(&empty);
    let scanned = counts.get("tables").map_or(0, as_int);
    let mut planned = 0i64;
    for entry in summary
        .get("packages")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let mode = entry.get("mode").and_then(Value::as_str);
        if matches!(mode, Some("full" | "fit-only" | "relocated-text")) {
            planned += as_int(need_in(
                need_in(entry, "stage_report")?,
                "replacement_count",
            )?);
        }
    }
    for entry in summary
        .get("text_skipped")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        planned += entry.get("dropped_count").map_or(0, as_int);
    }
    if planned == 0 {
        return Ok(Some("the text pass found no Chinese text table".to_owned()));
    }
    if planned < scanned {
        return Ok(Some(format!(
            "the text pass found Chinese in only {planned} of the {scanned} text tables it read"
        )));
    }
    Ok(None)
}

/// Like [`text_not_pristine`], plus detecting an EN->ID bridge over another patcher's translation.
pub fn foreign_translation_signal(summary: &Value) -> Result<Option<String>, PyError> {
    if let Some(reason) = text_not_pristine(summary)? {
        return Ok(Some(reason));
    }
    let bridged = summary
        .get("counts")
        .and_then(|counts| counts.get("bridged_from_english"))
        .map_or(0, as_int);
    if bridged > 0 {
        return Ok(Some(format!(
            "the text pass bridged {bridged} English string(s) from an existing translation"
        )));
    }
    Ok(None)
}

/// `files_at(layer_dir, hashes)`.
pub fn files_at(layer_dir: &Path, hashes: &HashSet<String>) -> Result<Vec<String>, PyError> {
    if hashes.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for name in package_files(layer_dir)? {
        if hashes.contains(&sha256_file(&layer_dir.join(&name))?) {
            out.push(name);
        }
    }
    Ok(out)
}

/// What `layer_verdict` reads the layer as, before anything is built or written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    First,
    NoRecord,
    Stale,
    Mixed,
    Changed,
    Uncovered,
    Rebuilt,
}

impl Layer {
    pub fn value(self) -> &'static str {
        match self {
            Layer::First => "first",
            Layer::NoRecord => "no-record",
            Layer::Stale => "stale",
            Layer::Mixed => "mixed",
            Layer::Changed => "changed",
            Layer::Uncovered => "uncovered",
            Layer::Rebuilt => "rebuilt",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerVerdict {
    pub kind: Layer,
    pub names: Vec<String>,
}

/// `layer_verdict(translated, report, refused)`.
pub fn layer_verdict(
    translated: &[String],
    report: Option<&RebuildReport>,
    refused: Option<&IndexMap<String, String>>,
) -> LayerVerdict {
    let verdict = |kind, names: Vec<String>| LayerVerdict { kind, names };
    let Some(report) = report else {
        return if translated.is_empty() {
            verdict(Layer::First, Vec::new())
        } else {
            verdict(Layer::NoRecord, translated.to_vec())
        };
    };
    if !report.complete() {
        let mut unmatched: Vec<String> = report.unmatched.keys().cloned().collect();
        unmatched.sort();
        if translated.is_empty() {
            return verdict(Layer::Stale, unmatched);
        }
        match refused {
            None => return verdict(Layer::Mixed, unmatched),
            Some(refused) if !refused.is_empty() => {
                return verdict(Layer::Changed, refused.keys().cloned().collect());
            }
            Some(_) => {}
        }
    }
    let rebuilt: HashSet<&String> = report.rebuilt.iter().collect();
    let leftover: Vec<String> = translated
        .iter()
        .filter(|n| !rebuilt.contains(n))
        .cloned()
        .collect();
    if !leftover.is_empty() {
        return verdict(Layer::Uncovered, leftover);
    }
    verdict(Layer::Rebuilt, report.rebuilt.clone())
}

/// `load_staged_hashes(path)`: empty when none is kept or it does not read.
pub fn load_staged_hashes(path: &Path) -> HashSet<String> {
    let Ok(bytes) = fs::read(path) else {
        return HashSet::new();
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return HashSet::new();
    };
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return HashSet::new();
    };
    match value.get("sha256") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect(),
        Some(Value::String(text)) => text.chars().map(String::from).collect(),
        Some(Value::Object(map)) => map.keys().cloned().collect(),
        _ => HashSet::new(),
    }
}

/// `record_staged_hashes(path, hashes)`: add <hashes> to the record at <path>, durably.
pub fn record_staged_hashes(
    path: &Path,
    hashes: impl IntoIterator<Item = String>,
) -> Result<(), PyError> {
    let mut merged: Vec<String> = load_staged_hashes(path)
        .into_iter()
        .chain(hashes)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    merged.sort();
    let mut map = Map::new();
    map.insert("schema".into(), SCHEMA.into());
    map.insert(
        "sha256".into(),
        Value::Array(merged.into_iter().map(Value::String).collect()),
    );
    write_atomic(
        path,
        pyos::dumps(&Value::Object(map), Layout::Indent1).as_bytes(),
    )
}

/// Where a patcher keeps its delta beside its other kept files.
pub fn delta_path(keep: &Path) -> PathBuf {
    keep.join(DELTA_NAME)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn empty_delta_round_trips() {
        let delta = Delta {
            files: Vec::new(),
            info: Value::Object(Map::new()),
            assets: None,
            bodies: None,
        };
        let data = encode(&delta);
        assert!(data.starts_with(MAGIC));
        assert_eq!(decode(&data).unwrap(), delta);
    }

    #[test]
    fn foreign_translation_signal_detects_missing_chinese_and_english_bridge() {
        let pristine = json!({
            "counts": {"tables": 2},
            "text_skipped": [],
            "packages": [{"package_id": "1", "mode": "full", "stage_report": {"replacement_count": 2}}]
        });
        assert_eq!(text_not_pristine(&pristine).unwrap(), None);
        assert_eq!(foreign_translation_signal(&pristine).unwrap(), None);

        let bridged = json!({
            "counts": {"tables": 2, "bridged_from_english": 7},
            "text_skipped": [],
            "packages": [{"package_id": "1", "mode": "full", "stage_report": {"replacement_count": 2}}]
        });
        assert_eq!(text_not_pristine(&bridged).unwrap(), None);
        assert_eq!(
            foreign_translation_signal(&bridged).unwrap().as_deref(),
            Some("the text pass bridged 7 English string(s) from an existing translation")
        );

        let already_translated = json!({
            "counts": {"tables": 2},
            "text_skipped": [],
            "packages": []
        });
        assert_eq!(
            foreign_translation_signal(&already_translated).unwrap(),
            text_not_pristine(&already_translated).unwrap()
        );
    }

    #[test]
    fn verdicts_follow_the_order() {
        let report = RebuildReport {
            rebuilt: vec!["1/1.db".into()],
            ..Default::default()
        };
        assert_eq!(layer_verdict(&[], None, None).kind, Layer::First);
        assert_eq!(
            layer_verdict(&["1/1.db".into()], Some(&report), None).kind,
            Layer::Rebuilt
        );
        assert_eq!(
            layer_verdict(&["2/2.db".into()], Some(&report), None).kind,
            Layer::Uncovered
        );
    }
}
