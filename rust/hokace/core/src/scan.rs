//! The runtime's package scan: `wxq_patch.adaptive.discover`, `scan` and `apply_graphic_payload`.
//!
//! Ported from the bytecode (ADR-003) and held to `rust/harness/runtime_tap.py --scan-runtime`.
//! `scan` reads each package through the slot map the pipeline installs before scanning
//! (`tools/qts_relocate.install_btree_slot_map`): the stock map, with a single shard's superseded
//! chunks repointed at the slot its B-tree names. A B-tree that will not read keeps the stock map
//! and is reported in [`ScanReport::fallbacks`], as `qts_relocate.BTREE_FALLBACKS` records it.
//!
//! Every exception the runtime raises or catches on purpose keeps its class and message. Three
//! things are the port's own:
//! - a package folder named in non-ASCII digits, which `str.isdecimal` would accept, is refused;
//! - two live slots for one chunk, which the reference settles by Python's set order, are refused;
//! - an `OSError` other than a missing file or a refused permission, and an LZ4 block that will not
//!   decompress, carry Rust's text, not Python's (the mobile summary keeps only their count).
//!
//! A graphic whose hashes or patch ranges are not the strings and integers the shipped catalogs
//! hold is refused as a `TypeError` of the port's own.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::catalog::{CatalogData, py_repr};
use crate::qts::{self, ChunkSlot, ExtractError, IndexEntry, Payload};
use crate::translation::{self, Catalog};

const BUILTIN: [&str; 3] = ["WXQ_Data", "Package", "builtin"];
const PAGE: u64 = 0x1000;
const KEYS_PER_PAGE: u64 = 510;
const LEAF_TYPE: u32 = 3;

/// A Python exception: its class and `str()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PyError {
    pub class: &'static str,
    pub message: String,
    pub detail: Option<Box<PyErrorDetail>>,
}

/// Extra exception arguments needed by the Windows Python bridge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PyErrorDetail {
    PatchKey {
        key: String,
        values: Vec<(String, String)>,
    },
    Os {
        errno: i32,
        winerror: Option<i32>,
        /// The files the refused call named.
        paths: Vec<PathBuf>,
    },
    Json(String),
    Utf8(Vec<u8>),
    Key(String),
    UnreachableSlot {
        path: PathBuf,
        key: u32,
        slot_offset: u64,
    },
    Refusal(crate::facade::Refusal),
}

impl PyError {
    pub fn new(class: &'static str, message: impl Into<String>) -> Self {
        Self {
            class,
            message: message.into(),
            detail: None,
        }
    }

    pub fn with_detail(mut self, detail: PyErrorDetail) -> Self {
        self.detail = Some(Box::new(detail));
        self
    }

    pub(crate) fn key(key: &str) -> Self {
        Self::new("KeyError", py_repr(key)).with_detail(PyErrorDetail::Key(key.to_owned()))
    }

    pub(crate) fn value(message: impl Into<String>) -> Self {
        Self::new("ValueError", message)
    }

    /// `OSError` as `open()` raises it for `path`.
    pub(crate) fn os(error: &io::Error, path: &Path) -> Self {
        let name = py_repr(&path.display().to_string());
        match error.kind() {
            io::ErrorKind::NotFound => Self::new(
                "FileNotFoundError",
                format!("[Errno 2] No such file or directory: {name}"),
            ),
            io::ErrorKind::PermissionDenied => Self::new(
                "PermissionError",
                format!("[Errno 13] Permission denied: {name}"),
            ),
            _ => Self::new("OSError", format!("{error}: {name}")),
        }
        .refused(error, path)
    }

    /// Keep the path when Windows refused the file (access denied, sharing or lock violation), so a
    /// PC job can say which program holds it. Not [`PyErrorDetail::Os`]: a saved run decides from
    /// that one whether it can resume.
    fn refused(self, error: &io::Error, path: &Path) -> Self {
        let code = error.raw_os_error();
        if !cfg!(windows) || !matches!(code, Some(5 | 32 | 33)) {
            return self;
        }
        let refusal = crate::facade::Refusal::FileInUse {
            message: self.message.clone(),
            paths: vec![path.to_path_buf()],
            shared: code != Some(5),
        };
        self.with_detail(PyErrorDetail::Refusal(refusal))
    }

    fn is_os(&self) -> bool {
        matches!(
            self.class,
            "OSError" | "FileNotFoundError" | "PermissionError"
        )
    }
}

impl fmt::Display for PyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.class, self.message)
    }
}

impl std::error::Error for PyError {}

/// `qtsvfs.QtsPackage` as `__init__` leaves it.
#[derive(Debug)]
pub struct Package {
    pub package_id: String,
    pub package_dir: PathBuf,
    pub index_path: PathBuf,
    /// `sorted(<id>_*.db)`, files only, as Windows or POSIX globs and sorts them.
    pub shard_paths: Vec<PathBuf>,
    /// `parse_index` in its dictionary order.
    pub entries: IndexMap<u64, IndexEntry>,
}

impl Package {
    /// `QtsPackage(package_dir)`.
    pub fn open(package_dir: &Path) -> Result<Self, PyError> {
        let package_id = file_name(package_dir);
        let index_path = package_dir.join(format!("{package_id}.db"));
        if !index_path.is_file() {
            return Err(PyError::new(
                "FileNotFoundError",
                index_path.display().to_string(),
            ));
        }
        let shown = index_path.display().to_string();
        let file = File::open(&index_path).map_err(|error| PyError::os(&error, &index_path))?;
        let entries = match qts::parse_index(file) {
            Ok(entries) => entries,
            Err(qts::Error::SmallIndex) => {
                return Err(PyError::value(format!(
                    "QtsVFS index is too small: {shown}"
                )));
            }
            Err(qts::Error::MissingEntries) => {
                return Err(PyError::value(format!(
                    "No QtsVFS entries found in {shown}"
                )));
            }
            Err(qts::Error::EmptyShard) => {
                return Err(PyError::value("cannot mmap an empty file"));
            }
            Err(qts::Error::Io(error)) => return Err(PyError::os(&error, &index_path)),
        };
        let shard_paths =
            shards(package_dir, &package_id).map_err(|error| PyError::os(&error, package_dir))?;
        Ok(Self {
            entries: entries.into_iter().map(|e| (e.file_hash, e)).collect(),
            package_id,
            package_dir: package_dir.to_owned(),
            index_path,
            shard_paths,
        })
    }
}

/// One slot of the map `build_slot_map` returns, with the shard it was read from.
#[derive(Debug, Clone)]
pub struct Slot {
    pub shard_path: PathBuf,
    pub slot: ChunkSlot,
}

/// A skipped package (`asset` is `None`) or asset, with `str(exc)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skip {
    pub package: String,
    pub asset: Option<String>,
    pub reason: String,
}

/// A package the scan staged replacements for.
#[derive(Debug)]
pub struct Plan {
    pub package: Package,
    pub replacements: PathBuf,
    /// Per asset, in sorted order, its counts in their `Counter` order.
    pub per_asset: Vec<(u64, Vec<(&'static str, usize)>)>,
}

/// What `scan` returns, plus the shards whose B-tree would not read.
#[derive(Debug, Default)]
pub struct ScanReport {
    pub plans: Vec<Plan>,
    /// `str(path.relative_to(game))` to its SHA-256, in insertion order.
    pub fingerprints: IndexMap<String, String>,
    /// `dict(total)`: the `Counter` in first-increment order.
    pub total: IndexMap<&'static str, usize>,
    pub skipped: Vec<Skip>,
    /// `qts_relocate.BTREE_FALLBACKS` entries this scan added: shard path and reason.
    pub fallbacks: Vec<(String, String)>,
    /// What `build_device_patch._scan_text` collects while the scan runs: the counts of tables the
    /// catalog has no record for that translated nothing, plus one `tables` each. `total` still
    /// includes them; `build_device_patch::scan_text` takes them out.
    pub uncatalogued_noop: IndexMap<&'static str, usize>,
    /// Non-CJK records in tables that did not match the catalog (used to detect foreign patches).
    pub foreign_non_cjk: usize,
    /// Package IDs containing foreign-translated tables or graphics, sorted numerically.
    pub foreign_packages: Vec<String>,
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The path as `pathlib` normalizes it: native separators, no `.` parts, no trailing separator.
pub fn python_path(path: &Path) -> PathBuf {
    path.components().collect()
}

/// `name.isdecimal()`, refusing the non-ASCII decimal digits the port does not compare.
fn is_decimal(name: &str) -> Result<bool, PyError> {
    if !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(true);
    }
    if !name.is_empty() && !name.is_ascii() && name.chars().all(char::is_numeric) {
        return Err(PyError::new(
            "ValueError",
            format!("package folder {} is not in ASCII digits", py_repr(name)),
        ));
    }
    Ok(false)
}

/// The sort key `sorted()` gives a `WindowsPath` (case-insensitive) or a `PosixPath`.
fn sort_key(name: &str) -> String {
    if cfg!(windows) {
        name.to_lowercase()
    } else {
        name.to_owned()
    }
}

/// `sorted(p for p in package_dir.glob(f"{id}_*.db") if p.is_file())`.
fn shards(package_dir: &Path, package_id: &str) -> io::Result<Vec<PathBuf>> {
    let prefix = sort_key(&format!("{package_id}_"));
    let mut found = Vec::new();
    for item in fs::read_dir(package_dir)? {
        let path = item?.path();
        let name = sort_key(&file_name(&path));
        if name.len() >= prefix.len() + 3
            && name.starts_with(&prefix)
            && name.ends_with(".db")
            && path.is_file()
        {
            found.push((name, path));
        }
    }
    found.sort();
    Ok(found.into_iter().map(|(_, path)| path).collect())
}

/// `adaptive.discover(game, catalog)`: every package folder, and why one would not open.
pub fn discover(game: &Path, catalog: &CatalogData) -> Result<(Vec<Package>, Vec<Skip>), PyError> {
    discover_packages(game, catalog, false)
}

fn discover_packages(
    game: &Path,
    catalog: &CatalogData,
    exact_errors: bool,
) -> Result<(Vec<Package>, Vec<Skip>), PyError> {
    let builtin: PathBuf = BUILTIN
        .iter()
        .fold(python_path(game), |path, part| path.join(part));
    if !builtin.is_dir() {
        return Err(PyError::value("WXQ_Data/Package/builtin was not found"));
    }
    let mut folders = Vec::new();
    for item in fs::read_dir(&builtin).map_err(|error| PyError::os(&error, &builtin))? {
        let path = item.map_err(|error| PyError::os(&error, &builtin))?.path();
        folders.push((sort_key(&file_name(&path)), path));
    }
    folders.sort();
    let (mut packages, mut skipped) = (Vec::new(), Vec::new());
    for (_, directory) in folders {
        let name = file_name(&directory);
        if !directory.is_dir() || !is_decimal(&name)? {
            continue;
        }
        let package = match Package::open(&directory) {
            Ok(package) => package,
            Err(error)
                if error.class == "PermissionError"
                    || (exact_errors && error.class == "OSError") =>
            {
                return Err(error);
            }
            Err(error) if error.is_os() || error.class == "ValueError" => {
                skipped.push(Skip {
                    package: name,
                    asset: None,
                    reason: error.message,
                });
                continue;
            }
            Err(error) => return Err(error),
        };
        let wanted = package.entries.keys().any(|&hash| {
            let hash = i128::from(hash);
            catalog.known.contains(&hash) || catalog.graphics.contains_key(&hash)
        });
        if name == "1" || wanted {
            packages.push(package);
        }
    }
    Ok((packages, skipped))
}

/// `list(qtsvfs.iter_chunk_slots(shard_path, include_reserved_variants=...))`.
pub fn iter_chunk_slots(
    shard_path: &Path,
    include_reserved: bool,
) -> Result<Vec<ChunkSlot>, PyError> {
    let file = File::open(shard_path).map_err(|error| PyError::os(&error, shard_path))?;
    match qts::chunk_slots(file, include_reserved) {
        Ok(slots) => Ok(slots),
        Err(qts::Error::EmptyShard) => Err(PyError::value("cannot mmap an empty file")),
        Err(qts::Error::Io(error)) => Err(PyError::os(&error, shard_path)),
        Err(error) => Err(PyError::value(error.to_string())),
    }
}

/// The runtime's own `QtsPackage.build_slot_map`: per asset, the first slot each shard lists for
/// each chunk, shards in their sorted order. The PC edition reads packages through it.
pub fn stock_slot_map(package: &Package) -> Result<HashMap<u64, BTreeMap<u32, Slot>>, PyError> {
    let mut map: HashMap<u64, BTreeMap<u32, Slot>> = HashMap::new();
    for shard_path in &package.shard_paths {
        for slot in iter_chunk_slots(shard_path, false)? {
            map.entry(slot.file_hash)
                .or_default()
                .entry(slot.chunk_id)
                .or_insert_with(|| Slot {
                    shard_path: shard_path.clone(),
                    slot,
                });
        }
    }
    Ok(map)
}

/// `QtsPackage.build_slot_map` as `qts_relocate.install_btree_slot_map` replaces it.
pub fn build_slot_map(
    package: &Package,
    fallbacks: &mut Vec<(String, String)>,
) -> Result<HashMap<u64, BTreeMap<u32, Slot>>, PyError> {
    let mut map = stock_slot_map(package)?;
    let [path] = package.shard_paths.as_slice() else {
        return Ok(map);
    };
    let live = match btree_offsets(path) {
        Ok(live) => live,
        Err(reason) => {
            fallbacks.push((path.display().to_string(), reason));
            return Ok(map);
        }
    };
    let stale = |slot: &ChunkSlot| {
        let key = (slot.hash1 & 0xFFFF_FFFF) as u32;
        !u32::try_from(slot.slot_offset)
            .is_ok_and(|offset| live.get(&key).is_some_and(|set| set.contains(&offset)))
    };
    if !map
        .values()
        .flat_map(BTreeMap::values)
        .any(|s| stale(&s.slot))
    {
        return Ok(map);
    }
    let file = File::open(path).map_err(|error| PyError::os(&error, path))?;
    let mut by_offset: HashMap<u64, ChunkSlot> = match qts::chunk_slots(file, false) {
        Ok(slots) => slots.into_iter().map(|s| (s.slot_offset, s)).collect(),
        Err(qts::Error::Io(error)) => return Err(PyError::os(&error, path)),
        Err(error) => return Err(PyError::value(error.to_string())),
    };
    for chunks in map.values_mut() {
        for current in chunks.values_mut() {
            if !stale(&current.slot) {
                continue;
            }
            let key = (current.slot.hash1 & 0xFFFF_FFFF) as u32;
            let (file_hash, chunk_id) = (current.slot.file_hash, current.slot.chunk_id);
            let mut matches = live.get(&key).into_iter().flatten().filter(|&&offset| {
                by_offset
                    .get(&u64::from(offset))
                    .is_some_and(|c| c.file_hash == file_hash && c.chunk_id == chunk_id)
            });
            let Some(&offset) = matches.next() else {
                continue;
            };
            if matches.next().is_some() {
                return Err(PyError::new(
                    "RuntimeError",
                    format!("{file_hash:016X} chunk {chunk_id} has more than one live slot"),
                ));
            }
            if let Some(slot) = by_offset.remove(&u64::from(offset)) {
                current.slot = slot;
            }
        }
    }
    Ok(map)
}

/// `qts_relocate._read_btree_offsets`, with `str(error)` for every way it fails.
fn btree_offsets(path: &Path) -> Result<HashMap<u32, Vec<u32>>, String> {
    let mut file = File::open(path).map_err(|error| PyError::os(&error, path).message)?;
    let mut read = |offset: u64, size: usize| -> Result<Vec<u8>, String> {
        file.seek(SeekFrom::Start(offset))
            .map_err(|error| error.to_string())?;
        let mut data = Vec::with_capacity(size);
        (&mut file)
            .take(size as u64)
            .read_to_end(&mut data)
            .map_err(|error| error.to_string())?;
        Ok(data)
    };
    let word = |data: &[u8], at: usize| {
        u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
    };
    let unpack = |data: Vec<u8>, size: usize| {
        if data.len() == size {
            Ok(data)
        } else {
            Err(format!("unpack requires a buffer of {size} bytes"))
        }
    };
    let table = u64::from(word(&unpack(read(0x30, 4)?, 4)?, 0));
    let rows = word(&unpack(read(table + 4, 4)?, 4)?, 0);
    let mut offsets: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut leaves = 0;
    for row in 0..u64::from(rows) {
        let pair = unpack(read(table + 24 + row * 24, 8)?, 8)?;
        let (logical, active) = (word(&pair, 0), word(&pair, 4));
        let page = read(u64::from(active), PAGE as usize)?;
        if page.len() < PAGE as usize {
            return Err(format!(
                "unpack_from requires a buffer of at least {PAGE} bytes for unpacking 16 bytes \
                 at offset {} (actual buffer size is {})",
                PAGE - 16,
                page.len()
            ));
        }
        let footer = (PAGE - 16) as usize;
        let (self_id, tail) = (word(&page, footer), word(&page, footer + 12));
        if tail >> 16 != LEAF_TYPE || self_id != logical {
            continue;
        }
        leaves += 1;
        let count = u64::from(tail & 0xFFFF);
        for start in [0, KEYS_PER_PAGE * 4] {
            if start + count * 4 > PAGE {
                return Err(format!(
                    "unpack_from requires a buffer of at least {} bytes for unpacking {} bytes \
                     at offset {start} (actual buffer size is {PAGE})",
                    start + count * 4,
                    count * 4
                ));
            }
        }
        for i in 0..count as usize {
            let key = word(&page, i * 4);
            let value = word(&page, (KEYS_PER_PAGE as usize + i) * 4);
            let set = offsets.entry(key).or_default();
            if !set.contains(&value) {
                set.push(value);
            }
        }
    }
    if leaves == 0 {
        return Err(format!(
            "{}: no active B-tree leaf pages found",
            file_name(path)
        ));
    }
    Ok(offsets)
}

/// `installer.sha256_file`.
fn sha256_file(path: &Path) -> Result<String, PyError> {
    let mut file = File::open(path).map_err(|error| PyError::os(&error, path))?;
    let mut digest = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| PyError::os(&error, path))?;
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
    }
    Ok(hex(&digest.finalize()))
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn graphic_text<'a>(graphic: &'a Map<String, Value>, key: &str) -> Result<&'a str, PyError> {
    match graphic.get(key) {
        None => Err(PyError::new("KeyError", py_repr(key))),
        Some(Value::String(text)) => Ok(text),
        Some(_) => Err(PyError::new(
            "TypeError",
            format!("graphic {} is not a string", py_repr(key)),
        )),
    }
}

fn previous_hashes(graphic: &Map<String, Value>) -> Result<Vec<&str>, PyError> {
    let refused = || {
        PyError::new(
            "TypeError",
            "graphic 'previous_sha256' is not a list of strings",
        )
    };
    match graphic.get("previous_sha256") {
        None => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|i| i.as_str().ok_or_else(refused))
            .collect(),
        Some(_) => Err(refused()),
    }
}

/// `adaptive.apply_graphic_payload(raw, payload, graphic)`.
pub fn apply_graphic_payload(
    raw: &[u8],
    payload: &[u8],
    graphic: &Map<String, Value>,
) -> Result<Vec<u8>, PyError> {
    let translated = match graphic.get("patch_ranges") {
        None => payload.to_vec(),
        Some(ranges) => {
            let refused =
                || PyError::new("TypeError", "graphic 'patch_ranges' is not a list of pairs");
            let mut translated = raw.to_vec();
            let (mut cursor, mut previous_end) = (0i128, 0i128);
            for range in ranges.as_array().ok_or_else(refused)? {
                let pair = range.as_array().ok_or_else(refused)?;
                let [start, size] = pair.as_slice() else {
                    return Err(refused());
                };
                let number = |value: &Value| {
                    value
                        .as_i64()
                        .map(i128::from)
                        .or_else(|| value.as_u64().map(i128::from))
                        .ok_or_else(refused)
                };
                let (start, size) = (number(start)?, number(size)?);
                let end = start + size;
                if start < previous_end
                    || size <= 0
                    || end > raw.len() as i128
                    || cursor + size > payload.len() as i128
                {
                    return Err(PyError::value("Invalid embedded graphics patch range"));
                }
                // INFALLIBLE: the checks above keep 0 <= start < end <= len(raw) and the cursor in payload.
                let (s, e, c) = (start as usize, end as usize, cursor as usize);
                translated[s..e].copy_from_slice(&payload[c..c + (e - s)]);
                cursor += size;
                previous_end = end;
            }
            if cursor != payload.len() as i128 {
                return Err(PyError::value("Unexpected embedded graphics patch bytes"));
            }
            translated
        }
    };
    if hex(&Sha256::digest(&translated)) != graphic_text(graphic, "patched_sha256")? {
        return Err(PyError::value("Embedded graphics integrity check failed"));
    }
    Ok(translated)
}

/// A `collections.Counter` keeping first-increment order.
#[derive(Default)]
struct Counter(IndexMap<&'static str, usize>);

impl Counter {
    fn add(&mut self, key: &'static str, count: usize) {
        *self.0.entry(key).or_default() += count;
    }
}

/// `_scan_text`'s `track`: `uncatalogued.update(counts)` and one more `tables`.
fn record_noop(noop: &mut Counter, counts: &[(&'static str, usize)]) {
    for &(key, count) in counts {
        noop.add(key, count);
    }
    noop.add("tables", 1);
}

fn get(counts: &[(&'static str, usize)], key: &str) -> usize {
    counts
        .iter()
        .find(|(name, _)| *name == key)
        .map_or(0, |(_, count)| *count)
}

/// Reads one asset as the scan's first `try` does: chunks, payload, descriptor size.
fn read_asset(
    package: &Package,
    slots: &HashMap<u64, BTreeMap<u32, Slot>>,
    index_data: &[u8],
    hash: u64,
) -> Result<Vec<u8>, PyError> {
    let chunk_map = slots.get(&hash);
    let contiguous = chunk_map.is_some_and(|chunks| {
        !chunks.is_empty() && chunks.keys().copied().eq(0..chunks.len() as u32)
    });
    if chunk_map.filter(|_| contiguous).is_none() {
        return Err(PyError::value("Missing or non-contiguous asset chunks"));
    }
    let entry = &package.entries[&hash];
    let raw = extract(package, slots, hash)?;
    let at = entry.entry_offset as usize + 44;
    let expected = index_data
        .get(at..at + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| {
            PyError::new("error", "unpack_from requires a buffer of at least 4 bytes")
        })?;
    if raw.len() != expected as usize {
        return Err(PyError::value(
            "Asset length differs from its current index descriptor",
        ));
    }
    Ok(raw)
}

/// `package.extract(hash, slots)` for an asset in `package.entries`.
pub fn extract(
    package: &Package,
    slots: &HashMap<u64, BTreeMap<u32, Slot>>,
    hash: u64,
) -> Result<Vec<u8>, PyError> {
    let entry = &package.entries[&hash];
    let chunks: HashMap<u32, Payload> = slots
        .get(&hash)
        .into_iter()
        .flatten()
        .map(|(&id, slot)| {
            let payload = Payload {
                path: slot.shard_path.clone(),
                offset: slot.slot.payload_offset,
                compressed_size: slot.slot.compressed_size,
                uncompressed_size: slot.slot.uncompressed_size,
            };
            (id, payload)
        })
        .collect();
    let raw = qts::extract(entry.compression, &chunks).map_err(|error| match error {
        ExtractError::Io(error) => PyError::os(&error, &package.index_path),
        ExtractError::MissingChunks => PyError::value(format!("No chunks found for {hash:016X}")),
        ExtractError::ShortRead(path) => {
            PyError::new("OSError", format!("Short read from {}", path.display()))
        }
        ExtractError::UnsupportedCompression(codec) => {
            PyError::value(format!("Unsupported compression {codec} for {hash:016X}"))
        }
        ExtractError::Decompression => PyError::new(
            "LZ4BlockError",
            "Decompression failed: corrupt input or insufficient space in destination buffer",
        ),
        ExtractError::UnexpectedSize(chunk) => {
            PyError::value(format!("Chunk {chunk} decompressed to an unexpected size"))
        }
    })?;
    Ok(raw)
}

/// `adaptive.scan(game, assets, work, materialize=...)` on a catalog already loaded from
/// `assets` (`load_catalog(assets)`, the scan's first call) and its text view.
pub fn scan(
    game: &Path,
    assets: &Path,
    catalog: &CatalogData,
    text: &Catalog,
    work: &Path,
    materialize: bool,
) -> Result<ScanReport, PyError> {
    scan_impl(
        game,
        assets,
        catalog,
        text,
        work,
        materialize,
        (true, false),
    )
}

/// Scan with the slot policy of the caller's runtime. Return errors whose skip diagnostics
/// would differ so the Python caller can produce the original report.
pub fn scan_with_slots(
    game: &Path,
    assets: &Path,
    catalog: &CatalogData,
    text: &Catalog,
    work: &Path,
    materialize: bool,
    follow_btree: bool,
) -> Result<ScanReport, PyError> {
    scan_impl(
        game,
        assets,
        catalog,
        text,
        work,
        materialize,
        (follow_btree, true),
    )
}

fn scan_impl(
    game: &Path,
    assets: &Path,
    catalog: &CatalogData,
    text: &Catalog,
    work: &Path,
    materialize: bool,
    (follow_btree, exact_errors): (bool, bool),
) -> Result<ScanReport, PyError> {
    let game = python_path(game);
    let (packages, skipped) = discover_packages(&game, catalog, exact_errors)?;
    let mut report = ScanReport::default();
    let mut total = Counter::default();
    let mut noop = Counter::default();
    let mut details = Vec::new();
    for package in packages {
        let mut before = IndexMap::new();
        if materialize {
            for path in std::iter::once(&package.index_path).chain(&package.shard_paths) {
                let relative = path.strip_prefix(&game).unwrap_or(path);
                before.insert(relative.display().to_string(), sha256_file(path)?);
            }
        }
        let slots = if follow_btree {
            build_slot_map(&package, &mut report.fallbacks)?
        } else {
            stock_slot_map(&package)?
        };
        let index_data =
            fs::read(&package.index_path).map_err(|e| PyError::os(&e, &package.index_path))?;
        let replacements = work.join("replacements").join(&package.package_id);
        let mut per_asset = Vec::new();
        let scan_tables = package.package_id == "1"
            || package
                .entries
                .keys()
                .any(|&hash| catalog.known.contains(&i128::from(hash)));
        let mut hashes: Vec<u64> = package.entries.keys().copied().collect();
        hashes.sort_unstable();
        let mut pkg_already: usize = 0;
        let mut pkg_bridged: usize = 0;
        let mut pkg_foreign_non_cjk: usize = 0;
        let mut pkg_translated: usize = 0;
        let mut pkg_graphics_already: usize = 0;
        for hash in hashes {
            let graphic = catalog.graphics.get(&i128::from(hash));
            if !scan_tables && graphic.is_none() {
                continue;
            }
            let raw = match read_asset(&package, &slots, &index_data, hash) {
                Ok(raw) => raw,
                Err(error) if error.class == "PermissionError" => return Err(error),
                Err(error) if exact_errors && (error.is_os() || error.class == "LZ4BlockError") => {
                    return Err(error);
                }
                Err(error)
                    if error.is_os()
                        || matches!(error.class, "ValueError" | "KeyError" | "LZ4BlockError") =>
                {
                    details.push(Skip {
                        package: package.package_id.clone(),
                        asset: Some(format!("{hash:016X}")),
                        reason: error.message,
                    });
                    total.add("unreadable_assets", 1);
                    continue;
                }
                Err(error) => return Err(error),
            };
            let (translated, counts) = if let Some(graphic) = graphic {
                let digest = hex(&Sha256::digest(&raw));
                if digest == graphic_text(graphic, "patched_sha256")? {
                    total.add("graphics_already", 1);
                    pkg_graphics_already += 1;
                    continue;
                }
                let source = graphic_text(graphic, "source_sha256")?;
                let previous = previous_hashes(graphic)?;
                if digest != source && !previous.contains(&digest.as_str()) {
                    total.add("graphics_changed", 1);
                    continue;
                }
                let translated = if materialize {
                    let payload = assets.join(graphic_text(graphic, "payload")?);
                    let bytes = fs::read(&payload).map_err(|e| PyError::os(&e, &payload))?;
                    Some(apply_graphic_payload(&raw, &bytes, graphic)?)
                } else {
                    None
                };
                (translated, vec![("graphics", 1)])
            } else {
                let result = match translation::translate_table(&raw, hash, text, materialize) {
                    Ok(result) => result,
                    Err(error)
                        if matches!(
                            error.python_class(),
                            "ProtobufError" | "UnicodeDecodeError"
                        ) =>
                    {
                        if catalog.known.contains(&i128::from(hash)) {
                            total.add("unrecognized_tables", 1);
                        }
                        continue;
                    }
                    Err(error) => {
                        return Err(PyError::new(error.python_class(), error.to_string()));
                    }
                };
                total.add("tables", 1);
                report.foreign_non_cjk += result.foreign_non_cjk;
                pkg_foreign_non_cjk += result.foreign_non_cjk;
                pkg_already += get(&result.counts, "already_english");
                pkg_bridged += get(&result.counts, "bridged_from_english");
                pkg_translated += get(&result.counts, "translated");
                for &(key, count) in &result.counts {
                    if key != "translated" {
                        total.add(key, count);
                    }
                }
                if get(&result.counts, "translated") == 0 {
                    if !catalog.known.contains(&i128::from(hash)) {
                        record_noop(&mut noop, &result.counts);
                    }
                    continue;
                }
                (result.output, result.counts)
            };
            if package.entries[&hash].compression != 1 {
                total.add("capacity_skipped", get(&counts, "translated"));
                total.add("assets_skipped", 1);
                details.push(Skip {
                    package: package.package_id.clone(),
                    asset: Some(format!("{hash:016X}")),
                    reason: "Unrecognized compression".into(),
                });
                continue;
            }
            if materialize {
                fs::create_dir_all(&replacements).map_err(|e| PyError::os(&e, &replacements))?;
                let path = replacements.join(format!("{hash:016X}.assets"));
                // INFALLIBLE: with materialize set, both branches above built the output.
                let output = translated.unwrap_or_default();
                fs::write(&path, output).map_err(|e| PyError::os(&e, &path))?;
            }
            total.add("translated", get(&counts, "translated"));
            total.add("graphics", get(&counts, "graphics"));
            if materialize {
                per_asset.push((hash, counts));
            }
        }
        if (pkg_already + pkg_foreign_non_cjk + pkg_bridged)
            > pkg_translated.saturating_sub(pkg_bridged)
            || pkg_graphics_already > 0
        {
            report.foreign_packages.push(package.package_id.clone());
        }
        if !per_asset.is_empty() {
            report.plans.push(Plan {
                package,
                replacements,
                per_asset,
            });
        }
        if materialize {
            report.fingerprints.extend(before);
        }
    }
    report
        .foreign_packages
        .sort_by_key(|name| crate::pristine_delta::decimal_key(name));
    report.total = total.0;
    report.uncatalogued_noop = noop.0;
    report.skipped = skipped.into_iter().chain(details).collect();
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn graphic(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            _ => Map::new(),
        }
    }

    #[test]
    fn decimal_names_are_ascii_digits_and_others_are_refused() {
        assert_eq!(is_decimal("21"), Ok(true));
        assert_eq!(is_decimal(""), Ok(false));
        assert_eq!(is_decimal("1a"), Ok(false));
        assert_eq!(is_decimal("½x"), Ok(false));
        assert!(is_decimal("١٢").is_err());
    }

    #[test]
    fn patch_ranges_splice_in_order_and_refuse_other_shapes() {
        let payload = b"ENGXY";
        let mut expected = b"older art bytes!!".to_vec();
        expected[2..5].copy_from_slice(b"ENG");
        expected[8..10].copy_from_slice(b"XY");
        let patched = hex(&Sha256::digest(&expected));
        let ok = graphic(json!({"patched_sha256": patched, "patch_ranges": [[2, 3], [8, 2]]}));
        assert_eq!(
            apply_graphic_payload(b"older art bytes!!", payload, &ok),
            Ok(expected)
        );
        for ranges in [json!([[2, 3], [3, 2]]), json!([[2, 0]]), json!([[16, 2]])] {
            let bad = graphic(json!({"patched_sha256": patched, "patch_ranges": ranges}));
            let error = apply_graphic_payload(b"older art bytes!!", payload, &bad).unwrap_err();
            assert_eq!(error.message, "Invalid embedded graphics patch range");
        }
        for ranges in [json!(null), json!([[2]]), json!([["2", 3]])] {
            let bad = graphic(json!({"patched_sha256": patched, "patch_ranges": ranges}));
            let error = apply_graphic_payload(b"older art bytes!!", payload, &bad).unwrap_err();
            assert_eq!(error.class, "TypeError");
        }
    }

    #[test]
    fn python_path_uses_native_separators() {
        let path = python_path(Path::new("game/./WXQ_Data/"));
        assert_eq!(path, Path::new("game").join("WXQ_Data"));
    }

    #[test]
    fn foreign_packages_includes_only_foreign_and_excludes_pristine_chinese() {
        use crate::qts_insert;
        use crate::qts_relocate::Shard;
        const RAW_LENGTH_AT: usize = 44;
        const CHUNK_SIZE_AT: usize = 16;

        fn write_words(data: &mut [u8], offset: usize, values: &[u32]) {
            for (i, &value) in values.iter().enumerate() {
                let at = offset + i * 4;
                data[at..at + 4].copy_from_slice(&value.to_le_bytes());
            }
        }

        fn one_leaf_shard(path: &Path) {
            let data_start: u32 = 0x1b000;
            let table: usize = 0x1a000;
            let table_size: u32 = 0x318;
            let nil = u32::MAX;
            let page_bytes = PAGE as usize;
            let mut data = vec![0u8; data_start as usize];
            write_words(
                &mut data,
                0x08,
                &[data_start, data_start, 0x1000, 0x1000, 0x3000, nil],
            );
            write_words(&mut data, 0x30, &[table as u32, table_size, table as u32, table_size]);
            for offset in [0x1000usize, 0x2000usize] {
                write_words(
                    &mut data,
                    offset + page_bytes - 16,
                    &[0x1000, nil, nil, LEAF_TYPE << 16],
                );
            }
            write_words(&mut data, table, &[0x20, 1, 1, 0, 5, 0x20]);
            write_words(&mut data, table + 24, &[0x1000, 0x1000, 0x2000, nil, nil, nil]);
            fs::write(path, data).unwrap();
        }

        fn build_package(package_dir: &Path, package_id: &str, file_hash: u64, raw: &[u8]) {
            fs::create_dir_all(package_dir).unwrap();
            let index_path = package_dir.join(format!("{package_id}.db"));
            let shard0_path = package_dir.join(format!("{package_id}_0.db"));
            one_leaf_shard(&index_path);
            one_leaf_shard(&shard0_path);

            let mut index = Shard::open(&index_path).unwrap();
            let mut shard0 = Shard::open(&shard0_path).unwrap();
            let hash1: u64 = 0x0102_0304_0506_0708;
            let compression: u16 = 1;
            let payload = qts_insert::encode(raw, compression).unwrap().unwrap();
            let trailer = (32 + payload.len() + 3) & !3;
            let mut slot_buf = vec![0u8; trailer + 16];
            slot_buf[0..4].copy_from_slice(&0u32.to_le_bytes());
            slot_buf[4..8].copy_from_slice(&(-1i32).to_le_bytes());
            slot_buf[8..12].copy_from_slice(&((trailer + 16) as u32).to_le_bytes());
            slot_buf[12..20].copy_from_slice(&hash1.to_le_bytes());
            slot_buf[20..24].copy_from_slice(&16u32.to_le_bytes());
            slot_buf[24..28].copy_from_slice(&((payload.len() + 4) as u32).to_le_bytes());
            slot_buf[28..32].copy_from_slice(&(raw.len() as u32).to_le_bytes());
            slot_buf[32..32 + payload.len()].copy_from_slice(&payload);
            slot_buf[trailer..trailer + 8].copy_from_slice(&file_hash.to_le_bytes());
            shard0
                .append_record(&slot_buf, (hash1 & 0xFFFF_FFFF) as u32)
                .unwrap();

            let head_size: usize = 60;
            let entry_size: usize = 28 + head_size + 8;
            let mut rec = vec![0u8; entry_size];
            rec[0..4].copy_from_slice(&0u32.to_le_bytes());
            rec[4..8].copy_from_slice(&(-1i32).to_le_bytes());
            rec[8..12].copy_from_slice(&(entry_size as u32).to_le_bytes());
            rec[12..20].copy_from_slice(&hash1.to_le_bytes());
            rec[24..28].copy_from_slice(&(head_size as u32).to_le_bytes());
            rec[28 + head_size - 8..28 + head_size - 6].copy_from_slice(&compression.to_le_bytes());
            rec[28 + head_size..28 + head_size + 8].copy_from_slice(&file_hash.to_le_bytes());
            rec[RAW_LENGTH_AT..RAW_LENGTH_AT + 4].copy_from_slice(&(raw.len() as u32).to_le_bytes());
            rec[head_size + CHUNK_SIZE_AT..head_size + CHUNK_SIZE_AT + 4]
                .copy_from_slice(&(raw.len() as u32).to_le_bytes());
            let key = u32::from_le_bytes(rec[12..16].try_into().unwrap());
            index.append_record(&rec, key).unwrap();

            shard0.save().unwrap();
            index.save().unwrap();
        }

        fn put_field(out: &mut Vec<u8>, tag: u8, bytes: &[u8]) {
            out.push(tag);
            out.extend_from_slice(&crate::protobuf::encode_varint(bytes.len() as u128));
            out.extend_from_slice(bytes);
        }

        fn build_table(rows: &[(&str, &str)]) -> Vec<u8> {
            let mut out = Vec::new();
            for &(key, value) in rows {
                let mut rec = Vec::new();
                put_field(&mut rec, 10, key.as_bytes());
                put_field(&mut rec, 18, value.as_bytes());
                put_field(&mut out, 10, &rec);
            }
            out
        }

        let base = std::env::temp_dir().join(format!(
            "hokace-scan-foreign-pkgs-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let game = base.join("game");
        let builtin = game.join("WXQ_Data/Package/builtin");
        let assets = base.join("assets");
        let work = base.join("work");
        fs::create_dir_all(&assets).unwrap();
        fs::create_dir_all(&work).unwrap();

        let h_cn: u64 = 0x1111_1111_1111_1111;
        let h_en: u64 = 0x2222_2222_2222_2222;
        let h_gfx: u64 = 0x3333_3333_3333_3333;

        let cn_raw = build_table(&[("k1", "开始游戏"), ("k2", "设置")]);
        let en_raw = build_table(&[("k1", "Start Game"), ("k2", "Settings")]);
        let gfx_raw = b"already patched graphic bytes".to_vec();
        let gfx_sha = hex(&Sha256::digest(&gfx_raw));

        build_package(&builtin.join("1"), "1", h_cn, &cn_raw);
        build_package(&builtin.join("2"), "2", h_en, &en_raw);
        build_package(&builtin.join("10"), "10", h_gfx, &gfx_raw);

        let mut unique = IndexMap::new();
        unique.insert("开始游戏".to_owned(), "Start Game".to_owned());
        unique.insert("设置".to_owned(), "Settings".to_owned());
        let mut catalog = CatalogData {
            unique: unique.clone(),
            ..CatalogData::default()
        };
        catalog.known.insert(i128::from(h_cn));
        catalog.known.insert(i128::from(h_en));
        catalog.graphics.insert(
            i128::from(h_gfx),
            graphic(json!({"patched_sha256": gfx_sha, "source_sha256": "0000"})),
        );
        let text = Catalog::from_entries(unique.into_iter().collect(), Vec::new(), Vec::new());

        let report = scan(&game, &assets, &catalog, &text, &work, false).unwrap();
        assert_eq!(report.foreign_packages, vec!["2", "10"]);
        let _ = fs::remove_dir_all(&base);
    }
}
