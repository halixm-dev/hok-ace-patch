//! `tools/mobile_snapshot.py`: extract bounded game snapshots and retain a complete source identity
//! for Android recovery.
//!
//! Held to `rust/harness/snapshot_tap.py`. The tar stream is read with the `tar` crate (ustar, GNU
//! long names, pax); the snapshot's own refusals keep Python's `ValueError` texts, and a stream
//! `tarfile` refuses is a `ReadError`. `checkpoint_snapshot` goes through `run_artifacts`.

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::catalog::py_repr;
use crate::pyos::{self, Call, Layout};
use crate::run_artifacts as ra;
use crate::scan::PyError;

pub mod build_checkpoint;
pub mod capture;
mod final_manifest;
pub mod manifest;
pub mod mixed;
pub mod redownload;
pub mod removal;
pub mod scratch;
pub mod selection;
pub mod translation;

pub use capture::{
    MAX_HASH_STREAM_BYTES, extract_metadata_stream, extract_selected_files_stream,
    is_metadata_file, is_shard_file, parse_hash_stream, reuse_shards_from_snapshot,
};
pub use manifest::{
    manifest_schema, materialized_packages, package_of_path, require_materialized_packages,
    require_stored_if_listed, stored_paths,
};
pub use selection::{SelectionInputs, SelectionPlan, select_snapshot_files};

pub const MAX_FILES: usize = 8192;
pub const MAX_BYTES: u64 = 8 * 1024 * 1024 * 1024;
pub const GLOBAL_INDEX: &str = "packages/builtin/Globalindex/GlobalIndexPrime.data";

/// List numeric snapshot packages whose download has not produced an index.
pub fn unfinished_packages(packages: &Path) -> Result<Vec<String>, PyError> {
    let entries = fs::read_dir(packages).map_err(|error| PyError::os(&error, packages))?;
    let mut unfinished = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| PyError::os(&error, packages))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if pyos::is_ascii_decimal(&name)
            && pyos::is_dir(&path)?
            && !pyos::is_file(&path.join(format!("{name}.db")))?
        {
            unfinished.push(name);
        }
    }
    unfinished.sort_by(|left, right| {
        let left = left.trim_start_matches('0');
        let right = right.trim_start_matches('0');
        left.len().cmp(&right.len()).then_with(|| left.cmp(right))
    });
    Ok(unfinished)
}

fn value_error(message: impl Into<String>) -> PyError {
    PyError::value(message)
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn digits(part: &str) -> bool {
    (1..=10).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit())
}

fn package_id(part: &str) -> bool {
    digits(part) && part.parse::<u64>().is_ok_and(|n| n <= 0xFFFF_FFFF)
}

/// `validate_path(name, directory=...)`: the privileged adapter's fixed scope.
pub fn validate_path(name: &str, directory: bool) -> Result<(), PyError> {
    if name.chars().count() > 512 || name.contains('\\') || name.starts_with('/') {
        return Err(value_error("Invalid snapshot path"));
    }
    let parts: Vec<&str> = name.split('/').collect();
    if parts.iter().any(|part| matches!(*part, "" | "." | "..")) {
        return Err(value_error("Invalid snapshot path"));
    }
    if parts[0] == "Watchdog" {
        if parts.len() > 5 || (!directory && parts.len() < 2) {
            return Err(value_error("Unsupported Watchdog path"));
        }
        let ok = |part: &&str| {
            (1..=128).contains(&part.len())
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
        };
        if !parts[1..].iter().all(ok) {
            return Err(value_error("Unsupported Watchdog filename"));
        }
        return Ok(());
    }
    if directory
        && matches!(
            name,
            "packages" | "packages/builtin" | "packages/builtin/Globalindex"
        )
    {
        return Ok(());
    }
    if directory
        && matches!(parts.len(), 3 | 4)
        && parts[..2] == ["packages", "builtin"]
        && matches!(parts[2], "Merge" | "CleanCopy")
    {
        if parts.len() == 3 || package_id(parts[3]) {
            return Ok(());
        }
        return Err(value_error(format!(
            "Invalid updater package directory: {name}"
        )));
    }
    if !directory && name == GLOBAL_INDEX {
        return Ok(());
    }
    if parts.len() != if directory { 2 } else { 3 } || parts[0] != "packages" {
        return Err(value_error(format!("Unsupported package path: {name}")));
    }
    let package = parts[1];
    if !package_id(package) {
        return Err(value_error("Invalid package ID"));
    }
    if !directory {
        let file = parts[2];
        let shard = file
            .strip_prefix(package)
            .and_then(|rest| rest.strip_suffix(".db"))
            .is_some_and(|middle| {
                middle.is_empty()
                    || middle.strip_prefix('_').is_some_and(|n| {
                        (1..=3).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit())
                    })
            });
        if !shard && file != format!("{package}.info") {
            return Err(value_error("Unsupported package filename"));
        }
    }
    Ok(())
}

/// `HashingReader`: hashes and counts every byte read through it, refusing more than its limit.
pub struct HashingReader<R> {
    stream: R,
    limit: u64,
    pub bytes: u64,
    hash: Sha256,
}

impl<R: Read> HashingReader<R> {
    pub fn new(stream: R, limit: u64) -> Self {
        Self {
            stream,
            limit,
            bytes: 0,
            hash: Sha256::new(),
        }
    }

    pub fn hexdigest(&self) -> String {
        hex(&self.hash.clone().finalize())
    }

    /// Read to the end, so the transport identity covers the tar's trailing padding too.
    pub fn drain(&mut self) -> io::Result<()> {
        let mut buffer = vec![0; 1 << 20];
        while self.read(&mut buffer)? > 0 {}
        Ok(())
    }
}

const BUDGET: &str = "Snapshot stream exceeds its storage budget";

impl<R: Read> Read for HashingReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.stream.read(buffer)?;
        if count > 0 {
            self.bytes += count as u64;
            if self.bytes > self.limit {
                return Err(io::Error::other(BUDGET));
            }
            self.hash.update(&buffer[..count]);
        }
        Ok(count)
    }
}

fn is_budget(error: &io::Error) -> bool {
    error.to_string() == BUDGET
        || error
            .get_ref()
            .is_some_and(|inner| inner.to_string() == BUDGET)
}

/// An I/O error from the tar reader: the budget's `ValueError`, or `tarfile`'s `ReadError`.
fn tar_error(error: &io::Error) -> PyError {
    let text = error.to_string();
    if text == BUDGET
        || error
            .get_ref()
            .is_some_and(|inner| inner.to_string() == BUDGET)
    {
        return value_error(BUDGET);
    }
    PyError::new("ReadError", text)
}

/// `extract_snapshot_stream(stream, destination, maximum_bytes=...)`.
pub fn extract_snapshot_stream(
    stream: impl Read,
    destination: &Path,
    maximum_bytes: u64,
) -> Result<Value, PyError> {
    let mut reader = HashingReader::new(stream, maximum_bytes);
    let manifest = extract_snapshot(&mut reader, destination, maximum_bytes)?;
    if let Err(error) = reader.drain() {
        let _ = fs::remove_dir_all(destination);
        return Err(tar_error(&error));
    }
    let mut out = Map::new();
    out.insert("manifest".into(), manifest);
    out.insert("bytes".into(), reader.bytes.into());
    out.insert("sha256".into(), Value::String(reader.hexdigest()));
    Ok(Value::Object(out))
}

/// `extract_snapshot(archive, destination, maximum_bytes=...)` from a readable stream.
pub fn extract_snapshot(
    archive: impl Read,
    destination: &Path,
    maximum_bytes: u64,
) -> Result<Value, PyError> {
    if pyos::exists(destination)? || !(1..=MAX_BYTES).contains(&maximum_bytes) {
        return Err(value_error(
            "Snapshot requires a fresh destination and a bounded budget",
        ));
    }
    fs::create_dir_all(destination).map_err(|e| pyos::os_error(&e, Call::Win, &[destination]))?;
    let result = extract_into(archive, destination, maximum_bytes);
    if result.is_err() {
        let _ = fs::remove_dir_all(destination);
    }
    result
}

/// `extract_snapshot(path, ...)`: a tar file on disk.
pub fn extract_snapshot_file(
    archive: &Path,
    destination: &Path,
    maximum_bytes: u64,
) -> Result<Value, PyError> {
    if pyos::exists(destination)? || !(1..=MAX_BYTES).contains(&maximum_bytes) {
        return Err(value_error(
            "Snapshot requires a fresh destination and a bounded budget",
        ));
    }
    fs::create_dir_all(destination).map_err(|e| pyos::os_error(&e, Call::Win, &[destination]))?;
    let result = File::open(archive)
        .map_err(|e| pyos::os_error(&e, Call::Crt, &[archive]))
        .and_then(|file| extract_into(io::BufReader::new(file), destination, maximum_bytes));
    if result.is_err() {
        let _ = fs::remove_dir_all(destination);
    }
    result
}

/// `tarfile`'s `_Stream`: every read of the source asks it for one 20-record block, so a budget
/// overrun surfaces at the same point it does in Python.
struct Blocks<R> {
    inner: R,
    buffer: Vec<u8>,
    at: usize,
    consumed: std::rc::Rc<std::cell::Cell<u64>>,
}

const BLOCK: usize = 20 * 512;

impl<R: Read> Read for Blocks<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.at == self.buffer.len() {
            self.buffer.resize(BLOCK, 0);
            let count = self.inner.read(&mut self.buffer)?;
            self.buffer.truncate(count);
            self.at = 0;
            self.consumed.set(self.consumed.get() + count as u64);
            if count == 0 {
                return Ok(0);
            }
        }
        let count = out.len().min(self.buffer.len() - self.at);
        out[..count].copy_from_slice(&self.buffer[self.at..self.at + count]);
        self.at += count;
        Ok(count)
    }
}

/// A header error as `tarfile.TarFile.next` words it.
fn header_error(error: &io::Error) -> PyError {
    let text = error.to_string();
    if text.contains("checksum mismatch") {
        return PyError::new("ReadError", "bad checksum");
    }
    if text.contains("numeric field") {
        return PyError::new("ReadError", "invalid header");
    }
    if text.contains("failed to read entire block") {
        return PyError::new("ReadError", "truncated header");
    }
    tar_error(error)
}

fn extract_into(
    archive: impl Read,
    destination: &Path,
    maximum_bytes: u64,
) -> Result<Value, PyError> {
    let consumed = std::rc::Rc::new(std::cell::Cell::new(0));
    let archive = Blocks {
        inner: archive,
        buffer: Vec::new(),
        at: 0,
        consumed: consumed.clone(),
    };
    let mut files = Map::new();
    let mut directories: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut total = 0u64;
    let mut source = tar::Archive::new(archive);
    let mut members = 0usize;
    for member in source.entries().map_err(|e| tar_error(&e))? {
        let mut member = match member {
            Ok(member) => member,
            // Past the first header `tarfile` ends the archive at a bad or truncated header.
            Err(error) if members > 0 && !is_budget(&error) => {
                let text = error.to_string();
                if [
                    "checksum mismatch",
                    "failed to read entire block",
                    "numeric field",
                ]
                .iter()
                .any(|t| text.contains(t))
                {
                    break;
                }
                return Err(tar_error(&error));
            }
            Err(error) => return Err(header_error(&error)),
        };
        members += 1;
        let raw = String::from_utf8_lossy(&member.path_bytes()).into_owned();
        let kind = member.header().entry_type();
        // The raw type flag: the crate reads an old `\0` regular entry as `0`.
        let byte = member.header().as_bytes()[156];
        // `tarfile`: an old regular entry named with a slash is a directory.
        let is_dir = kind.is_dir() || (byte == b'\0' && raw.ends_with('/'));
        let is_file = !is_dir && matches!(byte, b'0' | b'\0' | b'7' | b'S');
        let name = if is_dir {
            raw.trim_end_matches('/').to_owned()
        } else {
            raw
        };
        validate_path(&name, is_dir)?;
        if seen.contains(&name) || !(is_dir || is_file) {
            return Err(value_error(
                "Snapshot contains a duplicate or non-regular entry",
            ));
        }
        seen.insert(name.clone());
        if seen.len() > MAX_FILES * 2 {
            return Err(value_error("Snapshot contains too many entries"));
        }
        let target = name
            .split('/')
            .fold(destination.to_path_buf(), |path, part| path.join(part));
        if is_dir {
            fs::create_dir_all(&target).map_err(|e| pyos::os_error(&e, Call::Win, &[&target]))?;
            directories.push(name);
            continue;
        }
        let size = member.header().entry_size().map_err(|e| tar_error(&e))?;
        total += size;
        if total > maximum_bytes || files.len() >= MAX_FILES {
            return Err(value_error("Snapshot exceeds its storage budget"));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| pyos::os_error(&e, Call::Win, &[parent]))?;
        }
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|e| pyos::os_error(&e, Call::Crt, &[&target]))?;
        let mut digest = Sha256::new();
        let mut remaining = size;
        let mut buffer = vec![0; 1 << 20];
        while remaining > 0 {
            let want = remaining.min(buffer.len() as u64) as usize;
            let read = member
                .read(&mut buffer[..want])
                .map_err(|e| tar_error(&e))?;
            if read == 0 {
                return Err(PyError::new("ReadError", "unexpected end of data"));
            }
            output
                .write_all(&buffer[..read])
                .map_err(|e| pyos::os_error(&e, Call::Crt, &[&target]))?;
            digest.update(&buffer[..read]);
            remaining -= read as u64;
        }
        output
            .sync_all()
            .map_err(|e| pyos::os_error(&e, Call::Crt, &[&target]))?;
        let mut entry = Map::new();
        entry.insert("bytes".into(), size.into());
        entry.insert("sha256".into(), Value::String(hex(&digest.finalize())));
        files.insert(name, Value::Object(entry));
    }
    if members == 0 && consumed.get() == 0 {
        return Err(PyError::new("ReadError", "empty file"));
    }
    if !files.contains_key("packages/1/1.info") {
        return Err(value_error("Snapshot has no game version identity"));
    }
    let info_path = destination.join("packages").join("1").join("1.info");
    let version = read_text_json(&info_path)?;
    if !version.get("version").is_some_and(Value::is_string) || !version.is_object() {
        return Err(value_error("Unsupported game version identity"));
    }
    directories.sort();
    let mut manifest = Map::new();
    manifest.insert("schema".into(), 1.into());
    manifest.insert("files".into(), Value::Object(files));
    manifest.insert(
        "directories".into(),
        Value::Array(directories.into_iter().map(Value::String).collect()),
    );
    manifest.insert("bytes".into(), total.into());
    manifest.insert("game_info".into(), version);
    let manifest = Value::Object(manifest);
    let temporary = destination.join("manifest.json.partial");
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|e| pyos::os_error(&e, Call::Crt, &[&temporary]))?;
    output
        .write_all(&pyos::text_bytes(&pyos::dumps(
            &manifest,
            Layout::Indent2Sorted,
        )))
        .and_then(|()| output.sync_all())
        .map_err(|e| pyos::os_error(&e, Call::Crt, &[&temporary]))?;
    drop(output);
    pyos::replace(&temporary, &destination.join("manifest.json"))?;
    #[cfg(unix)]
    {
        let mut parents: Vec<PathBuf> = Vec::new();
        collect_dirs(destination, &mut parents);
        parents.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
        parents.push(destination.to_path_buf());
        if let Some(parent) = destination.parent() {
            parents.push(parent.to_path_buf());
        }
        for directory in parents {
            File::open(&directory)
                .and_then(|d| d.sync_all())
                .map_err(|e| pyos::os_error(&e, Call::Crt, &[&directory]))?;
        }
    }
    Ok(manifest)
}

/// `json.loads(path.read_text(encoding="utf-8"))`.
fn read_text_json(path: &Path) -> Result<Value, PyError> {
    let bytes = fs::read(path).map_err(|e| pyos::os_error(&e, Call::Crt, &[path]))?;
    let text = crate::axml::decode_utf8(&bytes).map_err(|e| PyError::new(e.class, e.message))?;
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    serde_json::from_str(&text).map_err(|error| {
        PyError::new(
            "JSONDecodeError",
            crate::pyjson::decode_error(&text).unwrap_or_else(|| error.to_string()),
        )
    })
}

#[cfg(unix)]
fn collect_dirs(root: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.push(path.clone());
            collect_dirs(&path, out);
        }
    }
}

/// `read_manifest(destination)`: the retained manifest, unverified.
pub fn read_manifest(destination: &Path) -> Result<Value, PyError> {
    let path = destination.join("manifest.json");
    let payload = fs::read(&path).map_err(|e| pyos::os_error(&e, Call::Crt, &[&path]))?;
    parse_manifest(&payload)
}

/// `len(value)` as Python takes it of a JSON value.
fn py_len(value: &Value) -> Result<usize, PyError> {
    match value {
        Value::Object(map) => Ok(map.len()),
        Value::Array(items) => Ok(items.len()),
        Value::String(text) => Ok(text.chars().count()),
        other => Err(PyError::new(
            "TypeError",
            format!("object of type '{}' has no len()", pyos::type_name(other)),
        )),
    }
}

fn parse_manifest(payload: &[u8]) -> Result<Value, PyError> {
    let text = crate::axml::decode_utf8(payload).map_err(|e| PyError::new(e.class, e.message))?;
    let manifest: Value = serde_json::from_str(&text).map_err(|error| {
        PyError::new(
            "JSONDecodeError",
            crate::pyjson::decode_error(&text).unwrap_or_else(|| error.to_string()),
        )
    })?;
    let Some(map) = manifest.as_object() else {
        return Err(PyError::new(
            "AttributeError",
            format!(
                "'{}' object has no attribute 'get'",
                pyos::type_name(&manifest)
            ),
        ));
    };
    // Schema 1 keeps Python's `!= 1` (`true` and `1.0`); schema 2 requires exact integer `2`.
    let schema = match map.get("schema") {
        Some(Value::Bool(true)) => 1,
        Some(Value::Number(n)) if n.as_f64() == Some(1.0) => 1,
        Some(Value::Number(n)) if n.as_u64() == Some(2) => 2,
        _ => return Err(value_error("Unsupported snapshot manifest")),
    };
    let files = map
        .get("files")
        .ok_or_else(|| PyError::new("KeyError", py_repr("files")))?;
    if !(1..=MAX_FILES).contains(&py_len(files)?) {
        return Err(value_error("Unsupported snapshot manifest"));
    }
    if schema == 1 {
        if map.contains_key("stored") {
            return Err(value_error("Unsupported snapshot manifest"));
        }
    } else {
        stored_paths(&manifest)?;
    }
    Ok(manifest)
}

/// `package_files_at(manifest, hashes)`: `pristine_delta.files_at` over a verified snapshot.
pub fn package_files_at(manifest: &Value, hashes: &HashSet<String>) -> Vec<String> {
    let mut found = Vec::new();
    for (name, entry) in manifest["files"].as_object().into_iter().flatten() {
        let parts: Vec<&str> = name.split('/').collect();
        if parts.len() == 3
            && parts[0] == "packages"
            && pyos::is_ascii_decimal(parts[1])
            && parts[2].ends_with(".db")
            && entry["sha256"].as_str().is_some_and(|h| hashes.contains(h))
        {
            found.push(format!("{}/{}", parts[1], parts[2]));
        }
    }
    found.sort_by_key(|name| {
        let id = name
            .split('/')
            .next()
            .unwrap_or("")
            .trim_start_matches('0')
            .to_owned();
        ((id.len(), id), name.clone())
    });
    found
}

fn walk_files(root: &Path, base: &Path, out: &mut HashSet<String>) -> Result<(), PyError> {
    let Ok(listing) = fs::read_dir(root) else {
        return Ok(());
    };
    for entry in listing.flatten() {
        let path = entry.path();
        if pyos::is_symlink(&path)? {
            return Err(value_error("Snapshot contains a link"));
        }
        if pyos::is_dir(&path)? {
            walk_files(&path, base, out)?;
        } else if pyos::is_file(&path)? {
            out.insert(
                path.strip_prefix(base)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
        }
    }
    Ok(())
}

/// `verify_snapshot(destination)`: rehash retained originals before trusting them.
pub fn verify_snapshot(destination: &Path) -> Result<Value, PyError> {
    if pyos::is_symlink(destination)? {
        return Err(value_error("Snapshot destination contains a link"));
    }
    let manifest = read_manifest(destination)?;
    let stored = stored_paths(&manifest)?;
    let mut actual = HashSet::new();
    for root_name in ["packages", "Watchdog"] {
        let root = destination.join(root_name);
        if pyos::is_symlink(&root)? {
            return Err(value_error("Snapshot root contains a link"));
        }
        walk_files(&root, destination, &mut actual)?;
    }
    let listed = manifest["files"].as_object().cloned().unwrap_or_default();
    let names: HashSet<String> = stored.iter().cloned().collect();
    if actual != names {
        return Err(value_error("Snapshot file set changed"));
    }
    for name in &stored {
        validate_path(name, false)?;
        let expected = &listed[name];
        let path = destination.join(name);
        let digest = pyos::sha256_file(&path)?;
        if Some(pyos::size(&path)?) != expected["bytes"].as_u64()
            || expected["sha256"] != digest.as_str()
        {
            return Err(value_error(format!("Snapshot file changed: {name}")));
        }
    }
    Ok(manifest)
}

/// `checkpoint_snapshot(destination, identity=..., run_id=..., publish=...)`: the receipt and the
/// manifest whose exact bytes its audit verified.
pub fn checkpoint_snapshot(
    destination: &Path,
    identity: &Value,
    run_id: &str,
    publish: bool,
) -> Result<(Value, Value), PyError> {
    let manifest_path = destination.join("manifest.json");
    ra::safe_file(&manifest_path, false)?;
    let payload =
        fs::read(&manifest_path).map_err(|e| pyos::os_error(&e, Call::Crt, &[&manifest_path]))?;
    let manifest = parse_manifest(&payload)?;
    let stored = stored_paths(&manifest)?;
    let mut files = Map::new();
    for (name, item) in manifest["files"].as_object().into_iter().flatten() {
        let mut entry = Map::new();
        entry.insert("size".into(), item["bytes"].clone());
        entry.insert("sha256".into(), item["sha256"].clone());
        files.insert(name.clone(), Value::Object(entry));
    }
    for name in files.keys() {
        validate_path(name, false)?;
    }
    if Value::Object(files.clone()) != identity["game"]["files"] {
        return Err(PyError::new(
            "ArtifactError",
            "Snapshot differs from independently measured source set",
        ));
    }
    let mut expected = Map::new();
    for name in &stored {
        if let Some(entry) = files.get(name) {
            expected.insert(name.clone(), entry.clone());
        }
    }
    let mut own = Map::new();
    own.insert("size".into(), payload.len().into());
    own.insert(
        "sha256".into(),
        Value::String(hex(&Sha256::digest(&payload))),
    );
    expected.insert("manifest.json".into(), Value::Object(own));
    let expected = Value::Object(expected);
    if publish {
        if pyos::exists(&destination.join(ra::RECEIPT_NAME))? {
            return Err(PyError::new(
                "ArtifactError",
                "Snapshot checkpoint is already published",
            ));
        }
        let references =
            serde_json::json!({"summary": null, "delta": null, "manifest": "manifest.json"});
        let receipt = ra::publish_receipt(
            destination,
            identity,
            run_id,
            "snapshot",
            Some(&references),
            Some(&expected),
            None,
        )?;
        return Ok((receipt, manifest));
    }
    let receipt = ra::verify_receipt(destination, None, None, Some("snapshot"))?;
    if receipt["artifacts"] != expected {
        return Err(PyError::new(
            "ArtifactError",
            "Snapshot differs from its committed artifacts",
        ));
    }
    if receipt["run_id"] != run_id {
        return Err(PyError::new("ArtifactError", "Snapshot owner differs"));
    }
    for field in ["target", "game", "apks"] {
        if receipt["identity"][field] != identity[field] {
            return Err(PyError::new(
                "ArtifactError",
                format!("Snapshot {field} identity changed"),
            ));
        }
    }
    Ok((receipt, manifest))
}
