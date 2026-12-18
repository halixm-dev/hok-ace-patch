//! Selective Android snapshot capture: full-layer hash inventory parsing, metadata-only tar
//! extraction into a schema 2 manifest, and bounded selected-shard extraction.

use std::collections::{BTreeSet, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::pyos::{self, Call, Layout};
use crate::scan::PyError;

use super::manifest::{is_lower_hex_sha256, manifest_schema, stored_paths};
use super::{
    Blocks, HashingReader, MAX_BYTES, MAX_FILES, header_error, hex, is_budget, package_id,
    read_text_json, tar_error, validate_path, value_error,
};

/// Upper bound for the bounded hash inventory stream (`D\t...` / `F\t...` lines).
pub const MAX_HASH_STREAM_BYTES: u64 = 16 * 1024 * 1024;

/// True when `path` is a numeric package shard (`packages/<id>/<id>_<n>.db`).
pub fn is_shard_file(path: &str) -> bool {
    if validate_path(path, false).is_err() {
        return false;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() != 3 || parts[0] != "packages" || !package_id(parts[1]) {
        return false;
    }
    let package = parts[1];
    let file = parts[2];
    file.strip_prefix(package)
        .and_then(|rest| rest.strip_prefix('_'))
        .and_then(|rest| rest.strip_suffix(".db"))
        .is_some_and(|n| (1..=3).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
}

/// True when `path` is a valid non-shard snapshot file (indexes, `.info`, builtin, or Watchdog).
pub fn is_metadata_file(path: &str) -> bool {
    validate_path(path, false).is_ok() && !is_shard_file(path)
}

fn sync_snapshot_dirs(destination: &Path) -> Result<(), PyError> {
    #[cfg(unix)]
    {
        let mut parents: Vec<PathBuf> = Vec::new();
        super::collect_dirs(destination, &mut parents);
        parents.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
        parents.push(destination.to_path_buf());
        if let Some(parent) = destination.parent() {
            parents.push(parent.to_path_buf());
        }
        for directory in parents {
            fs::File::open(&directory)
                .and_then(|d| d.sync_all())
                .map_err(|e| pyos::os_error(&e, Call::Crt, &[&directory]))?;
        }
    }
    #[cfg(not(unix))]
    let _ = destination;
    Ok(())
}

fn write_manifest_atomic(destination: &Path, manifest: &Value) -> Result<(), PyError> {
    let temporary = destination.join("manifest.json.partial");
    let _ = fs::remove_file(&temporary);
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|e| pyos::os_error(&e, Call::Crt, &[&temporary]))?;
    output
        .write_all(&pyos::text_bytes(&pyos::dumps(
            manifest,
            Layout::Indent2Sorted,
        )))
        .and_then(|()| output.sync_all())
        .map_err(|e| pyos::os_error(&e, Call::Crt, &[&temporary]))?;
    drop(output);
    pyos::replace(&temporary, &destination.join("manifest.json"))?;
    sync_snapshot_dirs(destination)
}

/// Parse and validate the full-layer hash inventory stream produced by `hashGameSnapshot`.
///
/// Record format (UTF-8, LF-terminated):
/// - `D\t<relative_dir_path>`
/// - `F\t<bytes>\t<64-char-lower-hex-sha256>\t<relative_file_path>`
///
/// Returns `{"manifest": <schema 2 skeleton>, "bytes": <stream_bytes>, "sha256": <stream_sha256>}`.
pub fn parse_hash_stream(stream: impl Read, maximum_bytes: u64) -> Result<Value, PyError> {
    if !(1..=MAX_HASH_STREAM_BYTES).contains(&maximum_bytes) {
        return Err(value_error("Snapshot hash stream requires a bounded budget"));
    }
    let mut reader = HashingReader::new(stream, maximum_bytes);
    let mut raw = Vec::new();
    reader.read_to_end(&mut raw).map_err(|e| tar_error(&e))?;
    if raw.is_empty() {
        return Err(value_error("Snapshot hash stream is empty"));
    }
    let text = std::str::from_utf8(&raw)
        .map_err(|_| value_error("Snapshot hash stream is not valid UTF-8"))?;
    if text.contains('\r') {
        return Err(value_error("Snapshot hash stream contains invalid line endings"));
    }

    let mut files = Map::new();
    let mut directories: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut total_bytes: u64 = 0;

    for line in text.split('\n') {
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('\t').collect();
        match parts.as_slice() {
            ["D", path] => {
                validate_path(path, true)?;
                if !seen.insert((*path).to_owned()) {
                    return Err(value_error(
                        "Snapshot contains a duplicate or non-regular entry",
                    ));
                }
                if seen.len() > MAX_FILES * 2 {
                    return Err(value_error("Snapshot contains too many entries"));
                }
                directories.push((*path).to_owned());
            }
            ["F", size_str, sha256, path] => {
                validate_path(path, false)?;
                if !seen.insert((*path).to_owned()) {
                    return Err(value_error(
                        "Snapshot contains a duplicate or non-regular entry",
                    ));
                }
                if seen.len() > MAX_FILES * 2 {
                    return Err(value_error("Snapshot contains too many entries"));
                }
                if size_str.is_empty() || !size_str.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(value_error("Invalid snapshot file size"));
                }
                let size: u64 = size_str
                    .parse()
                    .map_err(|_| value_error("Invalid snapshot file size"))?;
                if !is_lower_hex_sha256(sha256) {
                    return Err(value_error("Invalid snapshot file hash"));
                }
                total_bytes = total_bytes
                    .checked_add(size)
                    .ok_or_else(|| value_error("Snapshot exceeds its storage budget"))?;
                if total_bytes > MAX_BYTES || files.len() >= MAX_FILES {
                    return Err(value_error("Snapshot exceeds its storage budget"));
                }
                let mut entry = Map::new();
                entry.insert("bytes".into(), size.into());
                entry.insert("sha256".into(), Value::String((*sha256).to_owned()));
                files.insert((*path).to_owned(), Value::Object(entry));
            }
            _ => {
                return Err(value_error("Unsupported snapshot hash stream record"));
            }
        }
    }

    if files.is_empty() || !files.contains_key("packages/1/1.info") {
        return Err(value_error("Snapshot has no game version identity"));
    }
    directories.sort();

    let mut manifest = Map::new();
    manifest.insert("schema".into(), 2.into());
    manifest.insert("files".into(), Value::Object(files));
    manifest.insert(
        "directories".into(),
        Value::Array(directories.into_iter().map(Value::String).collect()),
    );
    manifest.insert("bytes".into(), total_bytes.into());
    manifest.insert("stored".into(), Value::Array(Vec::new()));
    manifest.insert("game_info".into(), Value::Null);

    Ok(json!({
        "manifest": Value::Object(manifest),
        "bytes": reader.bytes,
        "sha256": reader.hexdigest(),
    }))
}

fn validate_full_skeleton(full_manifest: &Value) -> Result<(&Map<String, Value>, BTreeSet<String>, u64), PyError> {
    if manifest_schema(full_manifest)? != 2 {
        return Err(value_error("Unsupported snapshot manifest"));
    }
    let _ = stored_paths(full_manifest)?;
    let map = full_manifest
        .as_object()
        .ok_or_else(|| value_error("Unsupported snapshot manifest"))?;
    let files = map
        .get("files")
        .and_then(Value::as_object)
        .ok_or_else(|| value_error("Unsupported snapshot manifest"))?;
    let dirs_arr = map
        .get("directories")
        .and_then(Value::as_array)
        .ok_or_else(|| value_error("Unsupported snapshot manifest"))?;
    let mut dirs = BTreeSet::new();
    for item in dirs_arr {
        let Some(d) = item.as_str() else {
            return Err(value_error("Unsupported snapshot manifest"));
        };
        validate_path(d, true)?;
        dirs.insert(d.to_owned());
    }
    let total_bytes = map
        .get("bytes")
        .and_then(Value::as_u64)
        .ok_or_else(|| value_error("Unsupported snapshot manifest"))?;
    Ok((files, dirs, total_bytes))
}

/// Extract a metadata-only tar stream into a fresh `destination`, verifying every extracted file
/// against `full_manifest` and writing a complete schema 2 `manifest.json` with `stored` metadata
/// paths and validated `game_info`.
pub fn extract_metadata_stream(
    stream: impl Read,
    destination: &Path,
    full_manifest: &Value,
    maximum_bytes: u64,
) -> Result<Value, PyError> {
    if pyos::exists(destination)? || !(1..=MAX_BYTES).contains(&maximum_bytes) {
        return Err(value_error(
            "Snapshot requires a fresh destination and a bounded budget",
        ));
    }
    let (expected_files, expected_dirs, total_bytes) = validate_full_skeleton(full_manifest)?;
    fs::create_dir_all(destination).map_err(|e| pyos::os_error(&e, Call::Win, &[destination]))?;

    let mut reader = HashingReader::new(stream, maximum_bytes);
    let result = extract_metadata_into(
        &mut reader,
        destination,
        expected_files,
        &expected_dirs,
        total_bytes,
        maximum_bytes,
    );
    let manifest = match result {
        Ok(manifest) => manifest,
        Err(error) => {
            let _ = fs::remove_dir_all(destination);
            return Err(error);
        }
    };
    if let Err(error) = reader.drain() {
        let _ = fs::remove_dir_all(destination);
        return Err(tar_error(&error));
    }
    Ok(json!({
        "manifest": manifest,
        "bytes": reader.bytes,
        "sha256": reader.hexdigest(),
    }))
}

fn extract_metadata_into(
    archive: impl Read,
    destination: &Path,
    expected_files: &Map<String, Value>,
    expected_dirs: &BTreeSet<String>,
    total_bytes: u64,
    maximum_bytes: u64,
) -> Result<Value, PyError> {
    let consumed = std::rc::Rc::new(std::cell::Cell::new(0));
    let archive = Blocks {
        inner: archive,
        buffer: Vec::new(),
        at: 0,
        consumed: consumed.clone(),
    };
    let mut stored: BTreeSet<String> = BTreeSet::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut extracted_bytes: u64 = 0;
    let mut source = tar::Archive::new(archive);
    let mut members = 0usize;

    for member in source.entries().map_err(|e| tar_error(&e))? {
        let mut member = match member {
            Ok(member) => member,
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
        let byte = member.header().as_bytes()[156];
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
            if !expected_dirs.contains(&name) {
                return Err(value_error("Snapshot metadata contains unexpected directory"));
            }
            fs::create_dir_all(&target).map_err(|e| pyos::os_error(&e, Call::Win, &[&target]))?;
            continue;
        }
        if !is_metadata_file(&name) {
            return Err(value_error("Snapshot metadata stream contains shard file"));
        }
        let Some(expected) = expected_files.get(&name) else {
            return Err(value_error("Snapshot metadata contains unhashed file"));
        };
        let exp_bytes = expected["bytes"]
            .as_u64()
            .ok_or_else(|| value_error("Unsupported snapshot manifest"))?;
        let exp_sha = expected["sha256"]
            .as_str()
            .ok_or_else(|| value_error("Unsupported snapshot manifest"))?;

        let size = member.header().entry_size().map_err(|e| tar_error(&e))?;
        extracted_bytes = extracted_bytes
            .checked_add(size)
            .ok_or_else(|| value_error("Snapshot exceeds its storage budget"))?;
        if extracted_bytes > maximum_bytes || stored.len() >= MAX_FILES {
            return Err(value_error("Snapshot exceeds its storage budget"));
        }
        if size != exp_bytes {
            return Err(value_error("Snapshot metadata differs from hashed manifest"));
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
        let actual_sha = hex(&digest.finalize());
        if actual_sha != exp_sha {
            return Err(value_error("Snapshot metadata differs from hashed manifest"));
        }
        stored.insert(name);
    }

    if members == 0 && consumed.get() == 0 {
        return Err(PyError::new("ReadError", "empty file"));
    }

    // Ensure every metadata file from the full hash inventory was extracted.
    for name in expected_files.keys() {
        if is_metadata_file(name) && !stored.contains(name) {
            return Err(value_error("Snapshot metadata is incomplete"));
        }
    }
    if !stored.contains("packages/1/1.info") {
        return Err(value_error("Snapshot has no game version identity"));
    }

    // Ensure every directory from the full manifest exists on disk for verify_snapshot parity.
    for dir in expected_dirs {
        let target = dir
            .split('/')
            .fold(destination.to_path_buf(), |path, part| path.join(part));
        fs::create_dir_all(&target).map_err(|e| pyos::os_error(&e, Call::Win, &[&target]))?;
    }

    let info_path = destination.join("packages").join("1").join("1.info");
    let version = read_text_json(&info_path)?;
    if !version.get("version").is_some_and(Value::is_string) || !version.is_object() {
        return Err(value_error("Unsupported game version identity"));
    }

    let mut manifest = Map::new();
    manifest.insert("schema".into(), 2.into());
    manifest.insert("files".into(), Value::Object(expected_files.clone()));
    manifest.insert(
        "directories".into(),
        Value::Array(expected_dirs.iter().cloned().map(Value::String).collect()),
    );
    manifest.insert("bytes".into(), total_bytes.into());
    manifest.insert(
        "stored".into(),
        Value::Array(stored.into_iter().map(Value::String).collect()),
    );
    manifest.insert("game_info".into(), version);
    let manifest = Value::Object(manifest);
    write_manifest_atomic(destination, &manifest)?;
    Ok(manifest)
}

/// Extract an explicitly selected set of shard files into an existing schema 2 snapshot directory,
/// verifying each file against the manifest and `allowed_selection`, and atomically updating
/// `manifest.json`'s `stored` list.
pub fn extract_selected_files_stream(
    stream: impl Read,
    destination: &Path,
    allowed_selection: &BTreeSet<String>,
    maximum_bytes: u64,
) -> Result<Value, PyError> {
    if !(1..=MAX_BYTES).contains(&maximum_bytes) {
        return Err(value_error("Snapshot requires a bounded budget"));
    }
    if allowed_selection.is_empty() {
        return Err(value_error("Snapshot file selection is empty"));
    }
    let manifest_path = destination.join("manifest.json");
    let mut manifest = read_text_json(&manifest_path)?;
    if manifest_schema(&manifest)? != 2 {
        return Err(value_error("Unsupported snapshot manifest"));
    }
    let mut stored = stored_paths(&manifest)?;
    let expected_files = manifest
        .get("files")
        .and_then(Value::as_object)
        .ok_or_else(|| value_error("Unsupported snapshot manifest"))?
        .clone();

    for path in allowed_selection {
        if !is_shard_file(path) {
            return Err(value_error("Snapshot selection contains non-shard path"));
        }
        if !expected_files.contains_key(path) {
            return Err(value_error("Snapshot selection contains unknown path"));
        }
        if stored.contains(path) {
            return Err(value_error("Snapshot selection contains already stored path"));
        }
    }

    let mut reader = HashingReader::new(stream, maximum_bytes);
    let mut created_files: Vec<std::path::PathBuf> = Vec::new();
    let extracted = extract_selected_into(
        &mut reader,
        destination,
        &expected_files,
        allowed_selection,
        &stored,
        maximum_bytes,
        &mut created_files,
    );
    let extracted = match extracted {
        Ok(set) => set,
        Err(error) => {
            for path in &created_files {
                let _ = fs::remove_file(path);
            }
            return Err(error);
        }
    };
    if let Err(error) = reader.drain() {
        for path in &created_files {
            let _ = fs::remove_file(path);
        }
        return Err(tar_error(&error));
    }

    stored.extend(extracted);
    if let Some(map) = manifest.as_object_mut() {
        map.insert(
            "stored".into(),
            Value::Array(stored.into_iter().map(Value::String).collect()),
        );
    }
    write_manifest_atomic(destination, &manifest)?;

    Ok(json!({
        "manifest": manifest,
        "bytes": reader.bytes,
        "sha256": reader.hexdigest(),
    }))
}

fn extract_selected_into(
    archive: impl Read,
    destination: &Path,
    expected_files: &Map<String, Value>,
    allowed_selection: &BTreeSet<String>,
    already_stored: &BTreeSet<String>,
    maximum_bytes: u64,
    created_files: &mut Vec<std::path::PathBuf>,
) -> Result<BTreeSet<String>, PyError> {
    let consumed = std::rc::Rc::new(std::cell::Cell::new(0));
    let archive = Blocks {
        inner: archive,
        buffer: Vec::new(),
        at: 0,
        consumed: consumed.clone(),
    };
    let mut extracted: BTreeSet<String> = BTreeSet::new();
    let mut total_bytes: u64 = 0;
    let mut source = tar::Archive::new(archive);
    let mut members = 0usize;

    for member in source.entries().map_err(|e| tar_error(&e))? {
        let mut member = match member {
            Ok(member) => member,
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
        let byte = member.header().as_bytes()[156];
        let is_dir = kind.is_dir() || (byte == b'\0' && raw.ends_with('/'));
        let is_file = !is_dir && matches!(byte, b'0' | b'\0' | b'7' | b'S');
        if !is_file {
            return Err(value_error(
                "Snapshot contains a duplicate or non-regular entry",
            ));
        }
        validate_path(&raw, false)?;
        if !allowed_selection.contains(&raw) {
            return Err(value_error("Snapshot file outside selection"));
        }
        if extracted.contains(&raw) || already_stored.contains(&raw) {
            return Err(value_error(
                "Snapshot contains a duplicate or non-regular entry",
            ));
        }
        let Some(expected) = expected_files.get(&raw) else {
            return Err(value_error("Snapshot file not in hashed manifest"));
        };
        let exp_bytes = expected["bytes"]
            .as_u64()
            .ok_or_else(|| value_error("Unsupported snapshot manifest"))?;
        let exp_sha = expected["sha256"]
            .as_str()
            .ok_or_else(|| value_error("Unsupported snapshot manifest"))?;

        let size = member.header().entry_size().map_err(|e| tar_error(&e))?;
        total_bytes = total_bytes
            .checked_add(size)
            .ok_or_else(|| value_error("Snapshot exceeds its storage budget"))?;
        if total_bytes > maximum_bytes || extracted.len() >= MAX_FILES {
            return Err(value_error("Snapshot exceeds its storage budget"));
        }
        if size != exp_bytes {
            return Err(value_error("Snapshot file differs from hashed manifest"));
        }
        let target = raw
            .split('/')
            .fold(destination.to_path_buf(), |path, part| path.join(part));
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| pyos::os_error(&e, Call::Win, &[parent]))?;
        }
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|e| pyos::os_error(&e, Call::Crt, &[&target]))?;
        created_files.push(target.clone());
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
        let actual_sha = hex(&digest.finalize());
        if actual_sha != exp_sha {
            return Err(value_error("Snapshot file differs from hashed manifest"));
        }
        extracted.insert(raw);
    }

    if members == 0 && consumed.get() == 0 {
        return Err(PyError::new("ReadError", "empty file"));
    }
    if extracted != *allowed_selection {
        return Err(value_error("Snapshot selection is incomplete"));
    }
    Ok(extracted)
}

/// Reuse unchanged verified package shards from a retired schema 1 or schema 2 snapshot into a
/// fresh metadata-only schema 2 snapshot `destination`, atomically updating
/// `destination/manifest.json`'s `stored` list.
///
/// Fails closed if the retired snapshot or any candidate shard is structurally invalid, linked,
/// missing, unreadable, or disagrees with the destination manifest's expected byte size or SHA-256.
/// Legitimately changed or unmaterialized shards are returned in `remaining` for normal streaming.
/// A legacy schema 1 retired manifest has no `stored` list, so all its listed files count as stored.
pub fn reuse_shards_from_snapshot(
    retired: &Path,
    destination: &Path,
    selection: &BTreeSet<String>,
) -> Result<Value, PyError> {
    if selection.is_empty() {
        return Err(value_error("Snapshot file selection is empty"));
    }
    let manifest_path = destination.join("manifest.json");
    let mut manifest = read_text_json(&manifest_path)?;
    if manifest_schema(&manifest)? != 2 {
        return Err(value_error("Unsupported snapshot manifest"));
    }
    let mut stored = stored_paths(&manifest)?;
    let expected_files = manifest
        .get("files")
        .and_then(Value::as_object)
        .ok_or_else(|| value_error("Unsupported snapshot manifest"))?
        .clone();

    for path in selection {
        if !is_shard_file(path) {
            return Err(value_error("Snapshot selection contains non-shard path"));
        }
        if !expected_files.contains_key(path) {
            return Err(value_error("Snapshot selection contains unknown path"));
        }
        if stored.contains(path) {
            return Err(value_error("Snapshot selection contains already stored path"));
        }
    }

    crate::run_artifacts::safe_file(retired, true)?;
    let retired_manifest_path = retired.join("manifest.json");
    crate::run_artifacts::safe_file(&retired_manifest_path, false)?;
    if !crate::run_artifacts::single_link(&retired_manifest_path)? {
        return Err(value_error(
            "Retired snapshot manifest is not a single-link regular file",
        ));
    }
    let retired_manifest = read_text_json(&retired_manifest_path)?;
    if !matches!(manifest_schema(&retired_manifest)?, 1 | 2) {
        return Err(value_error("Unsupported retired snapshot manifest"));
    }
    let retired_stored = stored_paths(&retired_manifest)?;
    let retired_files = retired_manifest
        .get("files")
        .and_then(Value::as_object)
        .ok_or_else(|| value_error("Unsupported retired snapshot manifest"))?;

    let mut created_files: Vec<std::path::PathBuf> = Vec::new();
    let copy_result = copy_reusable_shards(
        retired,
        destination,
        selection,
        &expected_files,
        retired_files,
        &retired_stored,
        &mut created_files,
    );
    let (reused, remaining, reused_bytes, remaining_bytes) = match copy_result {
        Ok(result) => result,
        Err(error) => {
            for path in &created_files {
                let _ = fs::remove_file(path);
            }
            return Err(error);
        }
    };

    if !reused.is_empty() {
        stored.extend(reused.iter().cloned());
        if let Some(map) = manifest.as_object_mut() {
            map.insert(
                "stored".into(),
                Value::Array(stored.into_iter().map(Value::String).collect()),
            );
        }
        if let Err(error) = write_manifest_atomic(destination, &manifest) {
            for path in &created_files {
                let _ = fs::remove_file(path);
            }
            return Err(error);
        }
    }

    Ok(json!({
        "manifest": manifest,
        "reused": reused.into_iter().collect::<Vec<_>>(),
        "remaining": remaining.into_iter().collect::<Vec<_>>(),
        "reused_bytes": reused_bytes,
        "remaining_bytes": remaining_bytes,
    }))
}

#[allow(clippy::type_complexity)]
fn copy_reusable_shards(
    retired: &Path,
    destination: &Path,
    selection: &BTreeSet<String>,
    expected_files: &Map<String, Value>,
    retired_files: &Map<String, Value>,
    retired_stored: &BTreeSet<String>,
    created_files: &mut Vec<std::path::PathBuf>,
) -> Result<(BTreeSet<String>, BTreeSet<String>, u64, u64), PyError> {
    let mut reused = BTreeSet::new();
    let mut remaining = BTreeSet::new();
    let mut reused_bytes: u64 = 0;
    let mut remaining_bytes: u64 = 0;
    let mut buffer = vec![0u8; 1 << 20];

    for path in selection {
        let expected = expected_files
            .get(path)
            .ok_or_else(|| value_error("Snapshot selection contains unknown path"))?;
        let exp_bytes = expected["bytes"]
            .as_u64()
            .ok_or_else(|| value_error("Unsupported snapshot manifest"))?;
        let exp_sha = expected["sha256"]
            .as_str()
            .ok_or_else(|| value_error("Unsupported snapshot manifest"))?;

        let is_candidate = retired_stored.contains(path)
            && retired_files.get(path).is_some_and(|entry| {
                entry.get("bytes").and_then(Value::as_u64) == Some(exp_bytes)
                    && entry.get("sha256").and_then(Value::as_str) == Some(exp_sha)
            });

        if !is_candidate {
            remaining_bytes = remaining_bytes
                .checked_add(exp_bytes)
                .ok_or_else(|| value_error("Snapshot exceeds its storage budget"))?;
            remaining.insert(path.clone());
            continue;
        }

        let src = path
            .split('/')
            .fold(retired.to_path_buf(), |p, part| p.join(part));
        crate::run_artifacts::safe_file(&src, false)?;
        if !crate::run_artifacts::single_link(&src)? {
            return Err(value_error(
                "Retired snapshot shard is not a single-link regular file",
            ));
        }

        let target = path
            .split('/')
            .fold(destination.to_path_buf(), |p, part| p.join(part));
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| pyos::os_error(&e, Call::Win, &[parent]))?;
        }
        let mut input =
            fs::File::open(&src).map_err(|e| pyos::os_error(&e, Call::Crt, &[&src]))?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|e| pyos::os_error(&e, Call::Crt, &[&target]))?;
        created_files.push(target.clone());

        let mut digest = Sha256::new();
        let mut copied: u64 = 0;
        loop {
            let read = input
                .read(&mut buffer)
                .map_err(|e| pyos::os_error(&e, Call::Crt, &[&src]))?;
            if read == 0 {
                break;
            }
            copied = copied
                .checked_add(read as u64)
                .ok_or_else(|| value_error("Retired snapshot shard differs from expected manifest"))?;
            if copied > exp_bytes {
                return Err(value_error(
                    "Retired snapshot shard differs from expected manifest",
                ));
            }
            output
                .write_all(&buffer[..read])
                .map_err(|e| pyos::os_error(&e, Call::Crt, &[&target]))?;
            digest.update(&buffer[..read]);
        }
        output
            .sync_all()
            .map_err(|e| pyos::os_error(&e, Call::Crt, &[&target]))?;
        if copied != exp_bytes || hex(&digest.finalize()) != exp_sha {
            return Err(value_error(
                "Retired snapshot shard differs from expected manifest",
            ));
        }

        reused_bytes = reused_bytes
            .checked_add(exp_bytes)
            .ok_or_else(|| value_error("Snapshot exceeds its storage budget"))?;
        reused.insert(path.clone());
    }

    Ok((reused, remaining, reused_bytes, remaining_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mobile_snapshot::{materialized_packages, verify_snapshot};
    use std::io::Cursor;

    fn sha(data: &[u8]) -> String {
        hex(&Sha256::digest(data))
    }

    fn build_tar(entries: &[(&str, Option<&[u8]>)]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut builder = tar::Builder::new(&mut out);
            for &(name, data) in entries {
                let mut header = tar::Header::new_gnu();
                match data {
                    Some(bytes) => {
                        header.set_entry_type(tar::EntryType::Regular);
                        header.set_size(bytes.len() as u64);
                        header.set_mode(0o644);
                        header.set_cksum();
                        builder.append_data(&mut header, name, bytes).unwrap();
                    }
                    None => {
                        header.set_entry_type(tar::EntryType::Directory);
                        header.set_size(0);
                        header.set_mode(0o755);
                        header.set_cksum();
                        builder.append_data(&mut header, name, &[][..]).unwrap();
                    }
                }
            }
            builder.finish().unwrap();
        }
        out
    }

    fn temp_dir(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hokace_capture_test_{label}_{}_{}",
            std::process::id(),
            pyos::random_hex()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn shard_and_metadata_path_classification() {
        assert!(is_shard_file("packages/1/1_0.db"));
        assert!(is_shard_file("packages/217/217_12.db"));
        assert!(!is_shard_file("packages/1/1.db"));
        assert!(!is_shard_file("packages/1/1.info"));
        assert!(!is_shard_file("Watchdog/BrokenList.db"));
        assert!(!is_shard_file("packages/builtin/Globalindex/GlobalIndexPrime.data"));

        assert!(is_metadata_file("packages/1/1.db"));
        assert!(is_metadata_file("packages/1/1.info"));
        assert!(is_metadata_file("Watchdog/BrokenList.db"));
        assert!(is_metadata_file("packages/builtin/Globalindex/GlobalIndexPrime.data"));
        assert!(!is_metadata_file("packages/1/1_0.db"));
        assert!(!is_metadata_file("../escape"));
    }

    #[test]
    fn selective_capture_produces_valid_schema_2_snapshot() {
        let root = temp_dir("ok");
        let dest = root.join("snapshot");
        let info = br#"{"version":"1.2.3"}"#;
        let idx1 = b"idx1";
        let shard1 = b"shard1-body";
        let idx2 = b"idx2";
        let shard2 = b"shard2-body-unselected";
        let wd = b"watchdog";

        let inventory = format!(
            "D\tpackages\nD\tpackages/1\nD\tpackages/2\nD\tWatchdog\n\
             F\t{}\t{}\tpackages/1/1.info\n\
             F\t{}\t{}\tpackages/1/1.db\n\
             F\t{}\t{}\tpackages/1/1_0.db\n\
             F\t{}\t{}\tpackages/2/2.db\n\
             F\t{}\t{}\tpackages/2/2_0.db\n\
             F\t{}\t{}\tWatchdog/BrokenList.db\n",
            info.len(),
            sha(info),
            idx1.len(),
            sha(idx1),
            shard1.len(),
            sha(shard1),
            idx2.len(),
            sha(idx2),
            shard2.len(),
            sha(shard2),
            wd.len(),
            sha(wd),
        );
        let parsed = parse_hash_stream(Cursor::new(inventory.as_bytes()), 1024 * 1024).unwrap();
        let skeleton = &parsed["manifest"];
        assert_eq!(skeleton["schema"], 2);
        assert_eq!(skeleton["files"].as_object().unwrap().len(), 6);

        let meta_tar = build_tar(&[
            ("packages", None),
            ("packages/1", None),
            ("packages/2", None),
            ("Watchdog", None),
            ("packages/1/1.info", Some(info)),
            ("packages/1/1.db", Some(idx1)),
            ("packages/2/2.db", Some(idx2)),
            ("Watchdog/BrokenList.db", Some(wd)),
        ]);
        let meta = extract_metadata_stream(Cursor::new(meta_tar), &dest, skeleton, 1024 * 1024).unwrap();
        assert_eq!(meta["manifest"]["game_info"]["version"], "1.2.3");
        assert!(!dest.join("packages/1/1_0.db").exists());
        assert!(!dest.join("packages/2/2_0.db").exists());

        let selected: BTreeSet<String> = ["packages/1/1_0.db".to_owned()].into_iter().collect();
        let shard_tar = build_tar(&[("packages/1/1_0.db", Some(shard1))]);
        let after =
            extract_selected_files_stream(Cursor::new(shard_tar), &dest, &selected, 1024 * 1024)
                .unwrap();

        assert!(dest.join("packages/1/1_0.db").is_file());
        assert!(!dest.join("packages/2/2_0.db").exists());
        let verified = verify_snapshot(&dest).unwrap();
        assert_eq!(verified["schema"], 2);
        assert_eq!(verified["stored"], after["manifest"]["stored"]);
        let mat = materialized_packages(&verified).unwrap();
        assert!(mat.contains("1"));
        assert!(!mat.contains("2"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn tamper_and_selection_refusals() {
        let root = temp_dir("tamper");
        let dest = root.join("snapshot");
        let info = br#"{"version":"1.2.3"}"#;
        let shard1 = b"shard1-body";
        let inventory = format!(
            "D\tpackages\nD\tpackages/1\n\
             F\t{}\t{}\tpackages/1/1.info\n\
             F\t{}\t{}\tpackages/1/1_0.db\n",
            info.len(),
            sha(info),
            shard1.len(),
            sha(shard1),
        );
        let parsed = parse_hash_stream(Cursor::new(inventory.as_bytes()), 1024 * 1024).unwrap();
        let skeleton = &parsed["manifest"];

        // Tampered metadata hash is refused and destination is cleaned up.
        let bad_meta_tar = build_tar(&[
            ("packages", None),
            ("packages/1", None),
            ("packages/1/1.info", Some(br#"{"version":"9.9.9"}"#)),
        ]);
        let err = extract_metadata_stream(Cursor::new(bad_meta_tar), &dest, skeleton, 1024 * 1024)
            .unwrap_err();
        assert!(err.message.contains("differs from hashed manifest"), "{err:?}");
        assert!(!dest.exists());

        // Good metadata extraction.
        let good_meta_tar = build_tar(&[
            ("packages", None),
            ("packages/1", None),
            ("packages/1/1.info", Some(info)),
        ]);
        extract_metadata_stream(Cursor::new(good_meta_tar), &dest, skeleton, 1024 * 1024).unwrap();

        // Tampered shard hash is refused and partial file is removed.
        let selected: BTreeSet<String> = ["packages/1/1_0.db".to_owned()].into_iter().collect();
        let bad_shard_tar = build_tar(&[("packages/1/1_0.db", Some(b"tamper-body"))]);
        let err = extract_selected_files_stream(
            Cursor::new(bad_shard_tar),
            &dest,
            &selected,
            1024 * 1024,
        )
        .unwrap_err();
        assert!(err.message.contains("differs from hashed manifest"), "{err:?}");
        assert!(!dest.join("packages/1/1_0.db").exists());

        // Unknown selection path is refused.
        let unknown: BTreeSet<String> = ["packages/99/99_0.db".to_owned()].into_iter().collect();
        let err = extract_selected_files_stream(
            Cursor::new(Vec::<u8>::new()),
            &dest,
            &unknown,
            1024 * 1024,
        )
        .unwrap_err();
        assert!(err.message.contains("unknown path"), "{err:?}");

        let _ = fs::remove_dir_all(&root);
    }

    fn setup_schema2_snapshot(
        dest: &Path,
        info: &[u8],
        shards: &[(&str, &[u8], bool)],
    ) -> Value {
        let mut inv = format!(
            "D\tpackages\nD\tpackages/1\nD\tpackages/2\n\
             F\t{}\t{}\tpackages/1/1.info\n",
            info.len(),
            sha(info),
        );
        for &(rel, bytes, _) in shards {
            inv.push_str(&format!("F\t{}\t{}\t{rel}\n", bytes.len(), sha(bytes)));
        }
        let parsed = parse_hash_stream(Cursor::new(inv.as_bytes()), 1024 * 1024).unwrap();
        let skeleton = &parsed["manifest"];
        let meta_tar = build_tar(&[
            ("packages", None),
            ("packages/1", None),
            ("packages/2", None),
            ("packages/1/1.info", Some(info)),
        ]);
        let meta =
            extract_metadata_stream(Cursor::new(meta_tar), dest, skeleton, 1024 * 1024).unwrap();
        let to_store: Vec<(&str, &[u8])> = shards
            .iter()
            .filter(|&&(_, _, stored)| stored)
            .map(|&(rel, bytes, _)| (rel, bytes))
            .collect();
        if to_store.is_empty() {
            return meta["manifest"].clone();
        }
        let selection: BTreeSet<String> = to_store.iter().map(|&(r, _)| r.to_owned()).collect();
        let tar_entries: Vec<(&str, Option<&[u8]>)> =
            to_store.iter().map(|&(r, b)| (r, Some(b))).collect();
        let shard_tar = build_tar(&tar_entries);
        extract_selected_files_stream(Cursor::new(shard_tar), dest, &selection, 1024 * 1024)
            .unwrap()["manifest"]
            .clone()
    }

    #[test]
    fn reuse_shards_copies_unchanged_and_leaves_changed_or_unstored_in_remaining() {
        let root = temp_dir("reuse-partial");
        let retired = root.join("retired");
        let dest = root.join("dest");
        let info = br#"{"version":"1.2.3"}"#;
        let s1 = b"pkg1-shard0-unchanged";
        let s2_old = b"pkg1-shard1-old";
        let s2_new = b"pkg1-shard1-new-version";
        let s3 = b"pkg2-shard0-not-stored-in-retired";

        setup_schema2_snapshot(
            &retired,
            info,
            &[
                ("packages/1/1_0.db", s1, true),
                ("packages/1/1_1.db", s2_old, true),
                ("packages/2/2_0.db", s3, false),
            ],
        );
        setup_schema2_snapshot(
            &dest,
            info,
            &[
                ("packages/1/1_0.db", s1, false),
                ("packages/1/1_1.db", s2_new, false),
                ("packages/2/2_0.db", s3, false),
            ],
        );

        let selection: BTreeSet<String> = [
            "packages/1/1_0.db".to_owned(),
            "packages/1/1_1.db".to_owned(),
            "packages/2/2_0.db".to_owned(),
        ]
        .into_iter()
        .collect();
        let report = reuse_shards_from_snapshot(&retired, &dest, &selection).unwrap();
        assert_eq!(report["reused"], json!(["packages/1/1_0.db"]));
        assert_eq!(
            report["remaining"],
            json!(["packages/1/1_1.db", "packages/2/2_0.db"])
        );
        assert_eq!(report["reused_bytes"], s1.len() as u64);
        assert_eq!(report["remaining_bytes"], (s2_new.len() + s3.len()) as u64);

        let copied = dest.join("packages/1/1_0.db");
        assert_eq!(fs::read(&copied).unwrap(), s1);
        assert_eq!(crate::run_artifacts::link_count(&copied).unwrap(), 1);
        assert!(!dest.join("packages/1/1_1.db").exists());
        assert!(!dest.join("packages/2/2_0.db").exists());

        let stored = stored_paths(&report["manifest"]).unwrap();
        assert!(stored.contains("packages/1/1_0.db"));
        assert!(!stored.contains("packages/1/1_1.db"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reuse_shards_all_reusable_produces_valid_schema_2_snapshot() {
        let root = temp_dir("reuse-all");
        let retired = root.join("retired");
        let dest = root.join("dest");
        let info = br#"{"version":"1.2.3"}"#;
        let s1 = b"pkg1-shard0-same";
        let s2 = b"pkg1-shard1-same";

        setup_schema2_snapshot(
            &retired,
            info,
            &[
                ("packages/1/1_0.db", s1, true),
                ("packages/1/1_1.db", s2, true),
            ],
        );
        setup_schema2_snapshot(
            &dest,
            info,
            &[
                ("packages/1/1_0.db", s1, false),
                ("packages/1/1_1.db", s2, false),
            ],
        );

        let selection: BTreeSet<String> = [
            "packages/1/1_0.db".to_owned(),
            "packages/1/1_1.db".to_owned(),
        ]
        .into_iter()
        .collect();
        let report = reuse_shards_from_snapshot(&retired, &dest, &selection).unwrap();
        assert_eq!(
            report["reused"],
            json!(["packages/1/1_0.db", "packages/1/1_1.db"])
        );
        assert_eq!(report["remaining"], json!([]));
        assert_eq!(report["reused_bytes"], (s1.len() + s2.len()) as u64);
        assert_eq!(report["remaining_bytes"], 0);

        let verified = verify_snapshot(&dest).unwrap();
        assert_eq!(verified["schema"], 2);
        let mat = materialized_packages(&verified).unwrap();
        assert!(mat.contains("1"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reuse_shards_tampered_missing_or_hardlinked_retired_fails_closed_without_partials() {
        let root = temp_dir("reuse-tamper");
        let info = br#"{"version":"1.2.3"}"#;
        let s1 = b"pkg1-shard0-good";
        let s2 = b"pkg1-shard1-good";
        let selection: BTreeSet<String> = [
            "packages/1/1_0.db".to_owned(),
            "packages/1/1_1.db".to_owned(),
        ]
        .into_iter()
        .collect();

        // 1. Tampered bytes on second shard cleans up first copied shard too.
        let retired1 = root.join("retired-tampered");
        let dest1 = root.join("dest-tampered");
        setup_schema2_snapshot(
            &retired1,
            info,
            &[
                ("packages/1/1_0.db", s1, true),
                ("packages/1/1_1.db", s2, true),
            ],
        );
        setup_schema2_snapshot(
            &dest1,
            info,
            &[
                ("packages/1/1_0.db", s1, false),
                ("packages/1/1_1.db", s2, false),
            ],
        );
        fs::write(retired1.join("packages/1/1_1.db"), b"pkg1-shard1-EVIL").unwrap();
        let err = reuse_shards_from_snapshot(&retired1, &dest1, &selection).unwrap_err();
        assert!(err.message.contains("differs from expected manifest"), "{err:?}");
        assert!(!dest1.join("packages/1/1_0.db").exists());
        assert!(!dest1.join("packages/1/1_1.db").exists());

        // 2. Missing candidate shard fails closed.
        let retired2 = root.join("retired-missing");
        let dest2 = root.join("dest-missing");
        setup_schema2_snapshot(&retired2, info, &[("packages/1/1_0.db", s1, true)]);
        setup_schema2_snapshot(&dest2, info, &[("packages/1/1_0.db", s1, false)]);
        fs::remove_file(retired2.join("packages/1/1_0.db")).unwrap();
        let one: BTreeSet<String> = ["packages/1/1_0.db".to_owned()].into_iter().collect();
        assert!(reuse_shards_from_snapshot(&retired2, &dest2, &one).is_err());
        assert!(!dest2.join("packages/1/1_0.db").exists());

        // 3. Hard-linked candidate shard fails closed.
        let retired3 = root.join("retired-hardlink");
        let dest3 = root.join("dest-hardlink");
        setup_schema2_snapshot(&retired3, info, &[("packages/1/1_0.db", s1, true)]);
        setup_schema2_snapshot(&dest3, info, &[("packages/1/1_0.db", s1, false)]);
        fs::hard_link(retired3.join("packages/1/1_0.db"), root.join("extra-link.db")).unwrap();
        let err = reuse_shards_from_snapshot(&retired3, &dest3, &one).unwrap_err();
        assert!(err.message.contains("single-link"), "{err:?}");
        assert!(!dest3.join("packages/1/1_0.db").exists());

        // 4. Non-shard and already-stored selections are rejected.
        let non_shard: BTreeSet<String> = ["packages/1/1.info".to_owned()].into_iter().collect();
        let err = reuse_shards_from_snapshot(&retired2, &dest2, &non_shard).unwrap_err();
        assert!(err.message.contains("non-shard"), "{err:?}");

        let dest4 = root.join("dest-already");
        setup_schema2_snapshot(&dest4, info, &[("packages/1/1_0.db", s1, true)]);
        let err = reuse_shards_from_snapshot(&retired2, &dest4, &one).unwrap_err();
        assert!(err.message.contains("already stored"), "{err:?}");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reuse_shards_accepts_legacy_schema_1_retired_snapshot() {
        let root = temp_dir("reuse-legacy");
        let retired = root.join("retired");
        let dest = root.join("dest");
        let info = br#"{"version":"1.2.3"}"#;
        let s1 = b"pkg1-shard0-legacy";
        let s2 = b"pkg1-shard1-legacy";

        let legacy = setup_schema2_snapshot(
            &retired,
            info,
            &[
                ("packages/1/1_0.db", s1, true),
                ("packages/1/1_1.db", s2, true),
            ],
        );
        let mut legacy = legacy.as_object().unwrap().clone();
        legacy.remove("stored");
        legacy.insert("schema".into(), json!(1));
        fs::write(
            retired.join("manifest.json"),
            Value::Object(legacy).to_string(),
        )
        .unwrap();
        setup_schema2_snapshot(
            &dest,
            info,
            &[
                ("packages/1/1_0.db", s1, false),
                ("packages/1/1_1.db", s2, false),
            ],
        );

        let selection: BTreeSet<String> = [
            "packages/1/1_0.db".to_owned(),
            "packages/1/1_1.db".to_owned(),
        ]
        .into_iter()
        .collect();
        let report = reuse_shards_from_snapshot(&retired, &dest, &selection).unwrap();
        assert_eq!(
            report["reused"],
            json!(["packages/1/1_0.db", "packages/1/1_1.db"])
        );
        assert_eq!(report["remaining"], json!([]));
        assert_eq!(report["reused_bytes"], (s1.len() + s2.len()) as u64);
        assert_eq!(
            fs::read(dest.join("packages/1/1_0.db")).unwrap(),
            s1
        );
        assert_eq!(verify_snapshot(&dest).unwrap()["schema"], 2);

        let _ = fs::remove_dir_all(&root);
    }
}
