//! `tools/device_extensions.py`: the passes that extend a patch beyond what the in-place stager
//! could write -- appended text tables, card dictionaries that gain chunks under measured native
//! keys, and extra assets.
//!
//! Held to `rust/harness/extensions_tap.py`. The texture pass (`port_graphics`, `extend_graphics`)
//! waits for `mobile_graphics` (wave 4). Errors keep Python's class and text.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use serde_json::{Value, json};

use crate::catalog::CatalogData;
use crate::qts_relocate::{Shard, chunk_size_for, read_raw};
use crate::scan::{self, Package, PyError, Slot};

/// The card dictionaries' one chunk size the client reads.
pub const NATIVE_CHUNK_SIZE: u64 = 307_200;

/// Each card dictionary's measured native chunk keys (chunk hash1 by chunk index).
pub const NATIVE_CHUNK_KEYS: [(u64, &[u64]); 14] = [
    (
        0xC059EA43719099F1,
        &[0x15A33357ECBFA5CC, 0x29157589AC92F155],
    ),
    (
        0x28D9F8B02CAA94E2,
        &[0xDF3E388D824BA647, 0x106CE6E96D181721, 0xF1334A1AFDEF7A42],
    ),
    (
        0xA336359CD92A858E,
        &[0xEEDD3A39A715583D, 0x3703FE65783D648C, 0x7636E7F15BF9A4FA],
    ),
    (
        0x35BD8168FDC2341A,
        &[
            0x04FEB226B0FE5C21,
            0x87225F5F894478E7,
            0x5F4EB4A220C6901F,
            0x1649460F4600EF49,
        ],
    ),
    (
        0xB91D26C481D7BB36,
        &[
            0xCB9F55D176911B14,
            0x5226FA92F2F4493E,
            0x47161E54AA8A00CC,
            0x8AC5578A4A4E053C,
        ],
    ),
    (
        0x698442F23DAD9CE0,
        &[0x29FBB481389EB63F, 0xF67A31E3794EECBC],
    ),
    (
        0x666DC40230B31A30,
        &[0x48E6394509FDD6AB, 0x379743B433B99DE1],
    ),
    (
        0xF628F40CE23D983E,
        &[0x50E3487DFFE72C54, 0x876D20F0AA4E7DC5],
    ),
    (
        0x42E8DB43608C2FF1,
        &[0x87F061C69DD6E272, 0xDFC5B1EECDF2E589],
    ),
    (
        0x9BE81CD52C660467,
        &[0xF9779D71928E5099, 0xBBD69700ACFCD33E],
    ),
    (
        0x27BBF8CDFFFA177F,
        &[0x240D4B90C7A9FF1D, 0xCE2F0DC5C6A90FEE],
    ),
    (
        0xC4E32B49AE8B7FFB,
        &[0x53B319290B67B270, 0x3D3674505997D563],
    ),
    (
        0x5EB61A0269CD8550,
        &[0xA3FC1EBFF30A1BE4, 0xADF8F4F47197142E],
    ),
    (
        0x04F21C6735D0D555,
        &[0x984A9068A9C3B0F0, 0xDF4EA49367E1E315],
    ),
];

/// LZ4 and Oodle: the containers `write_assets` can re-cut an asset into.
pub const WRITABLE_COMPRESSION: [u16; 2] = [1, 4];

type Chunks = BTreeMap<u32, Slot>;
type SlotMap = HashMap<u64, Chunks>;

pub fn native_keys(file_hash: u64) -> Option<&'static [u64]> {
    NATIVE_CHUNK_KEYS
        .iter()
        .find(|(hash, _)| *hash == file_hash)
        .map(|(_, keys)| *keys)
}

fn name(file_hash: u64) -> String {
    format!("{file_hash:016X}")
}

fn key_error(file_hash: u64) -> PyError {
    PyError::new("KeyError", file_hash.to_string())
}

fn os(error: &std::io::Error, path: &Path) -> PyError {
    PyError::os(error, path)
}

/// `_native_slots(file_hash, entry, chunks, raw_size)`: slot templates for a card dictionary, its
/// chunks gaining the measured keys, or None for an unmeasured layout.
pub fn native_slots(
    file_hash: u64,
    compression: u16,
    chunks: &Chunks,
    raw_size: u64,
) -> Option<BTreeMap<u32, (PathBuf, crate::qts::ChunkSlot)>> {
    let keys = native_keys(file_hash)?;
    let needed = raw_size.div_ceil(NATIVE_CHUNK_SIZE) as usize;
    let contiguous = chunks.keys().copied().eq(0..chunks.len() as u32);
    if compression != 1
        || chunks.is_empty()
        || !(1..=keys.len()).contains(&needed)
        || !contiguous
        || chunks.len() > needed
        || chunks.iter().any(|(&i, slot)| {
            slot.slot.hash1 != keys[i as usize]
                || slot.slot.header_flags != 16
                || slot.slot.reserved != 0
        })
    {
        return None;
    }
    let mut result: BTreeMap<u32, (PathBuf, crate::qts::ChunkSlot)> = chunks
        .iter()
        .map(|(&i, slot)| (i, (slot.shard_path.clone(), slot.slot.clone())))
        .collect();
    let first = &chunks[&0];
    for (chunk_id, &key) in keys.iter().enumerate().take(needed).skip(chunks.len()) {
        let mut slot = first.slot.clone();
        slot.chunk_id = chunk_id as u32;
        slot.hash1 = key;
        result.insert(chunk_id as u32, (first.shard_path.clone(), slot));
    }
    Some(result)
}

/// `shutil.copy2`: the bytes, then the modification time.
pub fn copy2(from: &Path, to: &Path) -> Result<(), PyError> {
    fs::copy(from, to).map_err(|error| os(&error, from))?;
    if let Ok(modified) = fs::metadata(from).and_then(|m| m.modified()) {
        let _ = fs::File::options()
            .write(true)
            .open(to)
            .and_then(|file| file.set_modified(modified));
    }
    Ok(())
}

/// `_package_output(package, output)`: the staged copy, copied from the game dump if absent.
pub fn package_output(package: &Package, output: &Path) -> Result<PathBuf, PyError> {
    let target = output.join(&package.package_id);
    if !target.exists() {
        fs::create_dir_all(&target).map_err(|error| os(&error, &target))?;
        for path in std::iter::once(&package.index_path).chain(&package.shard_paths) {
            let file = path.file_name().expect("a package file has a name");
            copy2(path, &target.join(file))?;
        }
    }
    Ok(target)
}

/// `index[a:a + 4] = value.to_bytes(4, "little")` on a `bytearray`, with the slice's clamping.
fn assign_word(index: &mut Vec<u8>, at: u64, value: u64) -> Result<(), PyError> {
    let value = u32::try_from(value)
        .map_err(|_| PyError::new("OverflowError", "int too big to convert"))?;
    let len = index.len() as u64;
    let start = at.min(len) as usize;
    let end = ((at + 4).min(len) as usize).max(start);
    index.splice(start..end, value.to_le_bytes());
    Ok(())
}

/// `write_assets(package_dir, jobs)`: new raw bytes for assets of the staged package, each keeping
/// its chunk count (a card dictionary gains chunks instead). Returns (written, refused) names.
pub fn write_assets(
    package_dir: &Path,
    jobs: &[(u64, Vec<u8>)],
) -> Result<(Vec<String>, Vec<String>), PyError> {
    let package = Package::open(package_dir)?;
    let slots = scan::build_slot_map(&package, &mut Vec::new())?;
    let shard_path = package
        .shard_paths
        .first()
        .ok_or_else(|| PyError::new("IndexError", "list index out of range"))?;
    let mut shard = Shard::open(shard_path)?;
    let mut index =
        fs::read(&package.index_path).map_err(|error| os(&error, &package.index_path))?;
    let empty = Chunks::new();
    let (mut written, mut refused) = (Vec::new(), Vec::new());
    for (file_hash, raw) in jobs {
        let file_hash = *file_hash;
        let entry = package
            .entries
            .get(&file_hash)
            .ok_or_else(|| key_error(file_hash))?;
        let original = slots.get(&file_hash).unwrap_or(&empty);
        let mut chunk_size = if original.is_empty() {
            None
        } else {
            chunk_size_for(
                raw.len() as u64,
                entry.chunk_size.into(),
                original.len() as u64,
            )?
        };
        let native = if native_keys(file_hash).is_some() {
            let templates = native_slots(file_hash, entry.compression, original, raw.len() as u64);
            chunk_size = templates.as_ref().map(|_| NATIVE_CHUNK_SIZE);
            Some(templates)
        } else {
            None
        };
        let Some(size) = chunk_size.filter(|_| WRITABLE_COMPRESSION.contains(&entry.compression))
        else {
            refused.push(name(file_hash));
            continue;
        };
        for (chunk_id, piece) in raw.chunks(size as usize).enumerate() {
            let chunk_id = chunk_id as u32;
            let payload = if entry.compression == 1 {
                crate::qts_insert::encode(piece, 1)?
                    .expect("compression 1 is supported")
            } else {
                hokace_oodle::encode_stored(piece)
            };
            let raw_size = piece.len() as u32;
            if let Some(slot) = original.get(&chunk_id) {
                shard.relocate(&slot.slot, &payload, raw_size, None)?;
            } else {
                let template = match &native {
                    Some(Some(templates)) => templates.get(&chunk_id).map(|(_, slot)| slot.clone()),
                    _ => None,
                };
                let template =
                    template.ok_or_else(|| PyError::new("KeyError", chunk_id.to_string()))?;
                shard.append_slot(&template, &payload, raw_size, None)?;
            }
        }
        assign_word(&mut index, entry.entry_offset + 28 + 16, raw.len() as u64)?;
        assign_word(
            &mut index,
            entry.entry_offset + u64::from(entry.head_size) + 24,
            size,
        )?;
        written.push(name(file_hash));
    }
    shard.save()?;
    fs::write(&package.index_path, &index).map_err(|error| os(&error, &package.index_path))?;
    let native: Vec<&(u64, Vec<u8>)> = jobs
        .iter()
        .filter(|(hash, _)| native_keys(*hash).is_some() && written.contains(&name(*hash)))
        .collect();
    if !native.is_empty() {
        let checked = Package::open(package_dir)?;
        let checked_slots = scan::build_slot_map(&checked, &mut Vec::new())?;
        for (file_hash, raw) in native {
            if read_raw(&checked, &checked_slots, *file_hash)?.as_deref() != Some(raw.as_slice()) {
                return Err(PyError::new(
                    "RuntimeError",
                    format!(
                        "card dictionary {} failed read-back after staging",
                        name(*file_hash)
                    ),
                ));
            }
        }
    }
    Ok((written, refused))
}

/// `relocate_text(package, output, dropped, log)`: append the tables the stager could not fit.
pub fn relocate_text(
    package: &Package,
    output: &Path,
    dropped: &[(u64, PathBuf)],
    log: &mut dyn FnMut(String),
) -> Result<(Vec<String>, Vec<String>), PyError> {
    let mut jobs = Vec::new();
    for (hash, path) in dropped {
        jobs.push((*hash, fs::read(path).map_err(|error| os(&error, path))?));
    }
    let (written, refused) = write_assets(&package_output(package, output)?, &jobs)?;
    let mut message = format!(
        "package {}: {} text tables moved to new space at the end of the package",
        package.package_id,
        written.len()
    );
    if !refused.is_empty() {
        message += &format!(", {} refused", refused.len());
    }
    log(message);
    Ok((written, refused))
}

/// `relocate_assets(package, output, jobs, log)`: non-catalog translations; returns the count.
pub fn relocate_assets(
    package: &Package,
    output: &Path,
    jobs: &[(u64, Vec<u8>)],
    log: &mut dyn FnMut(String),
) -> Result<usize, PyError> {
    let (written, refused) = write_assets(&package_output(package, output)?, jobs)?;
    let mut message = format!(
        "package {}: {} extra assets translated",
        package.package_id,
        written.len()
    );
    if !refused.is_empty() {
        message += &format!(", {} refused", refused.len());
    }
    log(message);
    Ok(written.len())
}

/// `repair_card_dictionaries(game, catalog, output, log, skip)`: (reports, skipped) as JSON.
pub fn repair_card_dictionaries(
    game: &Path,
    catalog: &CatalogData,
    output: &Path,
    log: &mut dyn FnMut(String),
    skip: &HashSet<String>,
) -> Result<(Vec<Value>, Vec<Value>), PyError> {
    let wanted: Vec<u64> = NATIVE_CHUNK_KEYS
        .iter()
        .map(|(hash, _)| *hash)
        .filter(|hash| catalog.known.contains(&i128::from(*hash)))
        .collect();
    if wanted.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let (discovered, _) = scan::discover(game, catalog)?;
    let (mut reports, mut skipped) = (Vec::new(), Vec::new());
    for source in &discovered {
        if skip.contains(&source.package_id) {
            continue;
        }
        let staged_dir = output.join(&source.package_id);
        let staged;
        let package = if staged_dir.exists() {
            staged = Package::open(&staged_dir)?;
            &staged
        } else {
            source
        };
        let needs_repair: Vec<u64> = wanted
            .iter()
            .copied()
            .filter(|hash| {
                package
                    .entries
                    .get(hash)
                    .is_some_and(|entry| u64::from(entry.chunk_size) != NATIVE_CHUNK_SIZE)
            })
            .collect();
        if needs_repair.is_empty() {
            continue;
        }
        let slots: SlotMap = scan::build_slot_map(package, &mut Vec::new())?;
        let empty = Chunks::new();
        let (mut jobs, mut unmeasured) = (Vec::new(), Vec::new());
        for file_hash in needs_repair {
            let entry = &package.entries[&file_hash];
            let raw = read_raw(package, &slots, file_hash)?;
            let chunks = slots.get(&file_hash).unwrap_or(&empty);
            match raw {
                Some(raw)
                    if native_slots(file_hash, entry.compression, chunks, raw.len() as u64)
                        .is_some() =>
                {
                    jobs.push((file_hash, raw));
                }
                _ => unmeasured.push(name(file_hash)),
            }
        }
        if !unmeasured.is_empty() {
            skipped.push(json!({
                "package_id": source.package_id, "mode": "relocated-text",
                "considered_count": unmeasured.len() + jobs.len(),
                "dropped_count": unmeasured.len(), "dropped": unmeasured,
            }));
            log(format!(
                "package {}: {} card dictionary layouts are unmeasured; repair skipped ({})",
                source.package_id,
                unmeasured.len(),
                unmeasured.join(", ")
            ));
        }
        if jobs.is_empty() {
            continue;
        }
        let (written, refused) = write_assets(&package_output(source, output)?, &jobs)?;
        if !refused.is_empty() {
            return Err(PyError::new(
                "RuntimeError",
                format!(
                    "Verified card dictionary repair was refused: {}",
                    refused.join(", ")
                ),
            ));
        }
        reports.push(json!({
            "package_id": source.package_id, "mode": "relocated-text",
            "stage_report": {"status": "repaired", "replacement_count": written.len()},
        }));
        log(format!(
            "package {}: repaired {} card dictionary chunk layouts",
            source.package_id,
            written.len()
        ));
    }
    Ok((reports, skipped))
}

/// `exclude_extra_chunks(package, replacements, work, log)`: copy the replacements without the
/// tables that would need more chunks than the asset has. Returns the copy and the excluded names.
pub fn exclude_extra_chunks(
    package: &Package,
    replacements: &Path,
    work: &Path,
    log: &mut dyn FnMut(String),
) -> Result<(PathBuf, Vec<String>), PyError> {
    let slots = scan::build_slot_map(package, &mut Vec::new())?;
    let target = work.join("safe-replacements").join(&package.package_id);
    if target.exists() {
        fs::remove_dir_all(&target).map_err(|error| os(&error, &target))?;
    }
    fs::create_dir_all(&target).map_err(|error| os(&error, &target))?;
    let mut excluded = Vec::new();
    let listing = fs::read_dir(replacements).map_err(|error| os(&error, replacements))?;
    for item in listing {
        let path = item.map_err(|error| os(&error, replacements))?.path();
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        // `glob("*.assets")`: pathlib matches dot files too, and is case-blind on Windows.
        if !file.to_lowercase().ends_with(".assets") {
            continue;
        }
        let stem = path
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let stem = stem.as_str();
        let file_hash = parse_hex(stem)?;
        let excluded_here = match package.entries.get(&file_hash) {
            Some(entry) if slots.contains_key(&file_hash) => {
                let size = fs::metadata(&path)
                    .map_err(|error| os(&error, &path))?
                    .len();
                if entry.chunk_size == 0 {
                    return Err(PyError::new("ZeroDivisionError", "division by zero"));
                }
                native_keys(file_hash).is_some()
                    || size.div_ceil(entry.chunk_size.into()) > slots[&file_hash].len() as u64
            }
            _ => false,
        };
        if excluded_here {
            excluded.push(stem.to_uppercase());
            continue;
        }
        copy2(&path, &target.join(&file))?;
    }
    if !excluded.is_empty() {
        log(format!(
            "package {}: {} tables outgrow their chunks; relocating them later",
            package.package_id,
            excluded.len()
        ));
    }
    Ok((target, excluded))
}

/// `int(text, 16)` for a file stem: hex digits, an optional `0x`, underscores between digits.
fn parse_hex(text: &str) -> Result<u64, PyError> {
    let refuse = || {
        PyError::value(format!(
            "invalid literal for int() with base 16: {}",
            crate::catalog::py_repr(text)
        ))
    };
    let trimmed = text.trim();
    let digits = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    if digits.is_empty()
        || digits.starts_with('_')
        || digits.ends_with('_')
        || digits.contains("__")
    {
        return Err(refuse());
    }
    u64::from_str_radix(&digits.replace('_', ""), 16).map_err(|_| refuse())
}

/// Jobs in insertion order, keyed by hash, as `{h: bytes}` holds them.
pub type Jobs = IndexMap<u64, Vec<u8>>;

fn from_axml(error: crate::axml::PyErr) -> PyError {
    PyError::new(error.class, error.message)
}

/// `_read_chunks(slots)`: each chunk's slot and compressed payload, in chunk order.
type Payloads = Vec<(Slot, Vec<u8>)>;

fn read_chunks(slots: Option<&Chunks>) -> Result<Payloads, PyError> {
    use std::io::{Read, Seek, SeekFrom};
    let mut chunks = Vec::new();
    for slot in slots.into_iter().flat_map(BTreeMap::values) {
        let mut handle =
            fs::File::open(&slot.shard_path).map_err(|error| os(&error, &slot.shard_path))?;
        handle
            .seek(SeekFrom::Start(slot.slot.payload_offset))
            .map_err(|error| os(&error, &slot.shard_path))?;
        let mut payload = Vec::new();
        handle
            .take(slot.slot.compressed_size.into())
            .read_to_end(&mut payload)
            .map_err(|error| os(&error, &slot.shard_path))?;
        chunks.push((slot.clone(), payload));
    }
    Ok(chunks)
}

/// `int(graphic[key])` for a catalog graphic.
fn int_field(graphic: &serde_json::Map<String, Value>, key: &str) -> Result<i64, PyError> {
    let value = graphic
        .get(key)
        .ok_or_else(|| PyError::new("KeyError", format!("'{key}'")))?;
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|s| s.trim().parse().ok()))
        .ok_or_else(|| PyError::new("ValueError", format!("invalid literal for int(): {value}")))
}

fn region_sprites(texture: u64) -> Option<u64> {
    crate::sprite_table::REGION_SPRITE_ASSETS
        .iter()
        .find(|(atlas, _)| *atlas == texture)
        .map(|(_, sprites)| *sprites)
}

/// `device_sprites` inside `port_graphics`: the device's sprite rects for a regioned atlas, with
/// the Secret Technique title relayout folded into <moved>.
struct Source<'a> {
    package: &'a Package,
    slots: &'a HashMap<u64, BTreeMap<u32, Slot>>,
    catalog_dir: &'a Path,
}

fn device_sprites(
    source: &Source,
    texture: u64,
    width: i64,
    height: i64,
    moved: &mut Jobs,
    log: &mut dyn FnMut(String),
) -> Result<Option<crate::mobile_graphics::Sprites>, PyError> {
    use crate::{card_titles, sprite_table};
    let Source {
        package,
        slots: source_slots,
        catalog_dir,
    } = *source;
    let Some(sprite_asset) = region_sprites(texture).filter(|s| package.entries.contains_key(s))
    else {
        return Ok(None);
    };
    let read = |asset: u64| -> Result<Option<Vec<u8>>, PyError> {
        if package.entries.contains_key(&asset) {
            read_raw(package, source_slots, asset)
        } else {
            Ok(None)
        }
    };
    let mut table = read(sprite_asset)?;
    let layout = if texture == card_titles::TITLE_ATLAS {
        card_titles::load_layout(catalog_dir).map_err(from_axml)?
    } else {
        None
    };
    if let Some(layout) = layout.filter(|_| table.as_ref().is_some_and(|t| !t.is_empty())) {
        let mut failure = None;
        let mut reader = |asset: u64| match read(asset) {
            Ok(raw) => raw,
            Err(error) => {
                failure.get_or_insert(error);
                None
            }
        };
        let mut jobs = card_titles::relayout(&mut reader, &layout).map_err(from_axml)?;
        if let Some(error) = failure {
            return Err(error);
        }
        if let Some(found) = &jobs {
            for (hash, _) in found {
                let entry = package.entries.get(hash).ok_or_else(|| key_error(*hash))?;
                if !WRITABLE_COMPRESSION.contains(&entry.compression) {
                    jobs = None;
                    break;
                }
            }
        }
        match jobs {
            None => log(format!(
                "package {}: the Secret Technique title layout does not match this package; its titles stay as they are",
                package.package_id
            )),
            Some(jobs) => {
                if let Some((_, raw)) = jobs.iter().find(|(h, _)| *h == sprite_asset) {
                    table = Some(raw.clone());
                }
                for (hash, raw) in jobs {
                    moved.insert(hash, raw);
                }
            }
        }
    }
    Ok(table.filter(|t| !t.is_empty()).map(|t| {
        sprite_table::sprite_rects(&t, width, Some(height))
            .into_iter()
            .collect()
    }))
}

/// `port_graphics(package, catalog, catalog_dir, output, log)`: every catalog texture edit, repo
/// label, hand title, and faction banner in <package>; returns `{"considered", "written", "skipped"}`.
pub fn port_graphics(
    package: &Package,
    catalog: &CatalogData,
    catalog_dir: &Path,
    output: &Path,
    log: &mut dyn FnMut(String),
) -> Result<Value, PyError> {
    use crate::{card_titles, hand_card_titles, mobile_graphics as mg};

    let graphics = mg::catalog_graphics(&catalog.graphics);
    let card_edits: HashMap<u64, hand_card_titles::TitleEdit> =
        if package.package_id == hand_card_titles::PACKAGE {
            hand_card_titles::load_card_edits(catalog_dir)
                .map_err(from_axml)?
                .into_iter()
                .collect()
        } else {
            HashMap::new()
        };
    let wanted: Vec<u64> = package
        .entries
        .keys()
        .copied()
        .filter(|h| {
            graphics.contains_key(&i128::from(*h))
                || mg::label_atlas_size(*h).is_some()
                || mg::label_texture_size(*h).is_some()
                || card_edits.contains_key(h)
        })
        .collect();
    if wanted.is_empty() {
        return Ok(json!({"considered": 0, "written": 0, "skipped": []}));
    }
    let source_slots = scan::build_slot_map(package, &mut Vec::new())?;
    let source = Source {
        package,
        slots: &source_slots,
        catalog_dir,
    };
    let mut moved: Jobs = IndexMap::new();
    let mut pending: Vec<(u64, Payloads, Vec<u8>)> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();
    for &file_hash in &wanted {
        let chunks = read_chunks(source_slots.get(&file_hash))?;
        let mut raw = Vec::new();
        for (slot, payload) in &chunks {
            raw.extend(mg::oodle_decompress(
                payload,
                slot.slot.uncompressed_size as usize,
            )?);
        }
        let texture_name = format!("{file_hash:016X}");
        let new = if let Some(edit) = card_edits.get(&file_hash) {
            edit.apply(&raw)
        } else if let Some(graphic) = graphics.get(&i128::from(file_hash)) {
            let texture = u64::from_str_radix(graphic["hash"].as_str().unwrap_or(""), 16)
                .map_err(|e| PyError::new("ValueError", e.to_string()))?;
            let sprites = if region_sprites(texture).is_some() {
                let (width, height) = (int_field(graphic, "width")?, int_field(graphic, "height")?);
                device_sprites(&source, texture, width, height, &mut moved, log)?
            } else {
                None
            };
            mg::english_raw(&raw, graphic, catalog_dir, sprites.as_ref())?
        } else if mg::label_texture_size(file_hash).is_some() {
            mg::label_texture(&raw, &texture_name, catalog_dir, "astc")?
        } else {
            let (width, height) = mg::label_atlas_size(file_hash).expect("a wanted label atlas");
            let sprites = device_sprites(
                &source,
                file_hash,
                width as i64,
                height as i64,
                &mut moved,
                log,
            )?;
            match sprites {
                Some(sprites) if !sprites.is_empty() => {
                    mg::label_atlas(&raw, &texture_name, catalog_dir, &sprites, "astc")?
                }
                _ => None,
            }
        };
        match new {
            Some(new) if new.len() == raw.len() => {
                if new != raw {
                    pending.push((file_hash, chunks, new));
                }
            }
            _ => {
                skipped.push(texture_name);
                if file_hash == card_titles::TITLE_ATLAS {
                    moved.clear();
                }
            }
        }
    }
    let written = pending.len();
    if !pending.is_empty() || !moved.is_empty() {
        let fresh_copy = !output.join(&package.package_id).exists();
        let target = Package::open(&package_output(package, output)?)?;
        let target_slots = if fresh_copy {
            None
        } else {
            Some(scan::build_slot_map(&target, &mut Vec::new())?)
        };
        let shard_path = target
            .shard_paths
            .first()
            .ok_or_else(|| PyError::new("IndexError", "list index out of range"))?;
        let mut shard = Shard::open(shard_path)?;
        for (file_hash, chunks, new) in &pending {
            let mut cursor = 0usize;
            for (slot, _) in chunks {
                let size = slot.slot.uncompressed_size as usize;
                let piece = &new[cursor.min(new.len())..(cursor + size).min(new.len())];
                cursor += size;
                let at = match &target_slots {
                    None => &slot.slot,
                    Some(map) => {
                        &map.get(file_hash)
                            .and_then(|c| c.get(&slot.slot.chunk_id))
                            .ok_or_else(|| key_error(*file_hash))?
                            .slot
                    }
                };
                shard.relocate(at, &mg::oodle_stored(piece), piece.len() as u32, None)?;
            }
        }
        shard.save()?;
    }
    if !moved.is_empty() {
        let jobs: Vec<(u64, Vec<u8>)> = moved.into_iter().collect();
        let (done, refused) = write_assets(&package_output(package, output)?, &jobs)?;
        if !refused.is_empty() {
            return Err(PyError::new(
                "RuntimeError",
                format!(
                    "package {}: title layout assets refused: {}",
                    package.package_id,
                    refused.join(", ")
                ),
            ));
        }
        log(format!(
            "package {}: Secret Technique title layout, {} assets moved",
            package.package_id,
            done.len()
        ));
    }
    let mut message = format!(
        "package {}: {written} textures translated",
        package.package_id
    );
    if !skipped.is_empty() {
        message += &format!(
            ", {} of {} skipped ({})",
            skipped.len(),
            wanted.len(),
            skipped.join(", ")
        );
    }
    log(message);
    Ok(json!({"considered": wanted.len(), "written": written, "skipped": skipped}))
}

/// `extend_graphics(game, catalog_dir, output, log, skip, candidates)`: the texture pass over every
/// discovered package, then the extra-text pass; (entries of packages that wrote, entries of
/// packages whose every texture was skipped). <catalog> is the catalog `catalog_dir` loads.
pub fn extend_graphics(
    game: &Path,
    catalog: &CatalogData,
    catalog_dir: &Path,
    output: &Path,
    log: &mut dyn FnMut(String),
    skip: &HashSet<String>,
    candidates: &[u64],
) -> Result<(Vec<Value>, Vec<Value>), PyError> {
    let (packages, _skipped) = scan::discover(game, catalog)?;
    let mut reports = Vec::new();
    let mut skipped = Vec::new();
    for package in &packages {
        if skip.contains(&package.package_id) {
            continue;
        }
        let report = port_graphics(package, catalog, catalog_dir, output, log)?;
        let written = report["written"].as_u64().unwrap_or(0);
        let skipped_list = report["skipped"].as_array().cloned().unwrap_or_default();
        if written > 0 {
            reports.push(json!({
                "package_id": package.package_id,
                "mode": "graphics",
                "stage_report": {"status": "relocated", "replacement_count": written},
            }));
        } else if !skipped_list.is_empty() {
            skipped.push(json!({
                "package_id": package.package_id,
                "mode": "graphics",
                "skipped_count": skipped_list.len(),
                "considered_count": report["considered"],
                "skipped": skipped_list,
            }));
        }
    }
    let terms = crate::languages::for_catalog(catalog_dir).resource_terms;
    reports.extend(crate::extra_text::extend_text(
        game,
        catalog,
        output,
        log,
        skip,
        candidates,
        Some(terms),
    )?);
    Ok((reports, skipped))
}
