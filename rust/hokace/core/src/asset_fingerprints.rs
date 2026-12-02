//! `tools/asset_fingerprints.py`: SHA-256 of each asset's uncompressed bytes in a package, to tell
//! which assets an install changed.
//!
//! Held to `rust/harness/relocate_tap.py`. A package whose index or slot map will not read is
//! `UnreadablePackage` with `f"{package_dir.name}: {error}"`, as the Python words it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use sha2::{Digest, Sha256};

use crate::qts_relocate::read_raw;
use crate::scan::{self, Package, PyError, Slot};

type SlotMap = HashMap<u64, BTreeMap<u32, Slot>>;

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn name_of(file_hash: u64) -> String {
    format!("{file_hash:016X}")
}

fn open(package_dir: &Path) -> Result<(Package, SlotMap), PyError> {
    let unreadable = |error: PyError| {
        let name = package_dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        PyError::new("UnreadablePackage", format!("{name}: {}", error.message))
    };
    let package = Package::open(package_dir).map_err(unreadable)?;
    let mut fallbacks = Vec::new();
    let slots = scan::build_slot_map(&package, &mut fallbacks).map_err(unreadable)?;
    Ok((package, slots))
}

struct Handles(HashMap<PathBuf, File>);

impl Handles {
    fn read(&mut self, slot: &Slot) -> Result<Vec<u8>, PyError> {
        let path = &slot.shard_path;
        if !self.0.contains_key(path) {
            let file = File::open(path).map_err(|error| PyError::os(&error, path))?;
            self.0.insert(path.clone(), file);
        }
        let handle = self.0.get_mut(path).expect("inserted above");
        let os = |error: std::io::Error| PyError::new("OSError", error.to_string());
        handle
            .seek(SeekFrom::Start(slot.slot.payload_offset))
            .map_err(os)?;
        let mut data = Vec::with_capacity(slot.slot.compressed_size as usize);
        handle
            .take(slot.slot.compressed_size.into())
            .read_to_end(&mut data)
            .map_err(os)?;
        Ok(data)
    }
}

/// `package_assets(package_dir, wanted)`: asset name to the SHA-256 of its bytes, or None.
pub fn package_assets(
    package_dir: &Path,
    wanted: Option<&HashSet<String>>,
) -> Result<IndexMap<String, Option<String>>, PyError> {
    let (package, slots) = open(package_dir)?;
    let mut found = IndexMap::new();
    for &file_hash in package.entries.keys() {
        let name = name_of(file_hash);
        if wanted.is_some_and(|wanted| !wanted.contains(&name)) {
            continue;
        }
        let raw = read_raw(&package, &slots, file_hash)?;
        found.insert(name, raw.map(|raw| hex(&Sha256::digest(&raw))));
    }
    Ok(found)
}

/// One asset as `_stored` records it: compression, and each chunk's id, raw size and stored digest.
pub type Stored = (u16, Vec<(u32, u32, String)>);

/// `_stored(package_dir)`: every asset's stored chunks, read without decoding.
pub fn stored(package_dir: &Path) -> Result<IndexMap<String, Stored>, PyError> {
    let (package, slots) = open(package_dir)?;
    let mut handles = Handles(HashMap::new());
    let mut found = IndexMap::new();
    for (&file_hash, entry) in &package.entries {
        let mut chunks = Vec::new();
        for (&chunk_id, slot) in slots.get(&file_hash).into_iter().flatten() {
            let data = handles.read(slot)?;
            chunks.push((
                chunk_id,
                slot.slot.uncompressed_size,
                hex(&Sha256::digest(&data)),
            ));
        }
        found.insert(name_of(file_hash), (entry.compression, chunks));
    }
    Ok(found)
}

/// One asset as `asset_bodies` returns it: its index record, head size, and `(raw size, stored)`
/// for each chunk in chunk-id order.
pub type Body = (Vec<u8>, u32, Vec<(u32, Vec<u8>)>);

/// `asset_bodies(package_dir, wanted)`.
pub fn asset_bodies(
    package_dir: &Path,
    wanted: &HashSet<String>,
) -> Result<IndexMap<String, Body>, PyError> {
    let (package, slots) = open(package_dir)?;
    let index = std::fs::read(&package.index_path)
        .map_err(|error| PyError::os(&error, &package.index_path))?;
    let mut handles = Handles(HashMap::new());
    let mut found = IndexMap::new();
    for (&file_hash, entry) in &package.entries {
        let name = name_of(file_hash);
        if !wanted.contains(&name) {
            continue;
        }
        let mut chunks = Vec::new();
        for slot in slots
            .get(&file_hash)
            .into_iter()
            .flatten()
            .map(|(_, slot)| slot)
        {
            chunks.push((slot.slot.uncompressed_size, handles.read(slot)?));
        }
        let start = (entry.entry_offset as usize).min(index.len());
        let end = (start + entry.entry_size as usize).min(index.len());
        found.insert(name, (index[start..end].to_vec(), entry.head_size, chunks));
    }
    Ok(found)
}

/// `changed_assets(pristine_dir, staged_dir)`: asset name to `[pristine SHA-256 or None, staged]`
/// for every asset whose bytes the install changed.
pub fn changed_assets(
    pristine_dir: &Path,
    staged_dir: &Path,
) -> Result<IndexMap<String, (Option<String>, String)>, PyError> {
    let pristine_name = pristine_dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let has_pristine = pristine_dir.join(format!("{pristine_name}.db")).is_file();
    let stored_staged = stored(staged_dir)?;
    let stored_pristine = if has_pristine {
        stored(pristine_dir)?
    } else {
        IndexMap::new()
    };
    let differing: HashSet<String> = stored_staged
        .iter()
        .filter(|(name, stored)| stored_pristine.get(*name) != Some(stored))
        .map(|(name, _)| name.clone())
        .collect();
    let staged = package_assets(staged_dir, Some(&differing))?;
    let pristine = if has_pristine {
        package_assets(pristine_dir, Some(&differing))?
    } else {
        IndexMap::new()
    };
    Ok(staged
        .into_iter()
        .filter_map(|(name, digest)| {
            let digest = digest?;
            let before = pristine.get(&name).cloned().flatten();
            (before.as_ref() != Some(&digest)).then_some((name, (before, digest)))
        })
        .collect())
}
