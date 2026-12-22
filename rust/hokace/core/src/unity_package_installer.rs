//! The runtime's in-place stager: `wxq_patch.unity_package_installer` (`stage_unity_package`,
//! `capacity_report`, `_replacement_files`, `_fit_with_preceding_donations`) and the
//! `wxq_patch.installer` helpers it calls (`_find_fit`, `_slot_bytes`,
//! `_apply_official_chunk_metadata`, `_moved_slot_offsets`, `_plan_preceding_slot_donation`,
//! `_apply_preceding_slot_donations`, `_merge_preceding_slot_donation_plans`).
//!
//! The runtime ships only bytecode, so this follows its disassembly (ADR-003). The phone's
//! `build_patch` reaches it as [`RuntimeStager`] with synthetic metadata. PC jobs use
//! [`stage_official_pc`] with the installed DLL's builder and native read-back.
//!
//! A failure reports the `file_hash` local that `stage_unity_package`'s frame held when the
//! exception left it, as `build_device_patch.attribute_failure` reads it from the traceback.
//! The local moves as the bytecode moves it: through the replacements, then the moved slots of
//! each shard, then the inserted ones, then every index entry of the source package.
//!
//! A shard the runtime opens through `mmap` is read into memory and written back whether or not
//! the pass failed, because the mapping writes through as it goes.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use indexmap::IndexMap;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::build_device_patch::{self as bdp, MetadataAsset, StageFailure, StageRequest, Stager};
use crate::pyos::{self, Layout};
use crate::qts::{self, ChunkSlot, IndexEntry, Position};
use crate::scan::{self, Package, PyError, Slot};

mod official;
pub use official::{OfficialPackageBuilder, stage_official_pc};

pub const PACKAGE_ID: &str = "19";
pub const DESCRIPTOR_OFFSET: u64 = 28;
pub const DESCRIPTOR_SIZE: usize = 32;
pub const MAX_QTS_PAGE_SIZE: u64 = 307_200;
const COMP_LZ4: u16 = 1;

pub(crate) type SlotMap = HashMap<u64, BTreeMap<u32, Slot>>;
type SlotReader = fn(&Package) -> Result<SlotMap, PyError>;

enum StageMode<'a> {
    Synthetic(SlotReader),
    Official(&'a mut dyn official::OfficialStage),
}

fn btree_slots(package: &Package) -> Result<SlotMap, PyError> {
    scan::build_slot_map(package, &mut Vec::new())
}
/// A merged donation window: first and last shard index, and each target's hash and need.
type Component = (usize, usize, Vec<(u64, i64)>);

fn runtime(message: impl Into<String>) -> PyError {
    PyError::new("RuntimeError", message)
}

fn struct_error() -> PyError {
    PyError::new("error", "argument out of range")
}

fn u32_of(value: i64) -> Result<u32, PyError> {
    u32::try_from(value).map_err(|_| struct_error())
}

fn u64_of(value: i64) -> Result<u64, PyError> {
    u64::try_from(value).map_err(|_| struct_error())
}

/// `48 + ((len(payload) + 3) & -4)`: a slot's header, payload and trailer.
fn minimum(payload: usize) -> i64 {
    48 + ((payload as i64 + 3) & -4)
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `installer._compress`.
pub fn compress(raw: &[u8]) -> Result<Vec<u8>, PyError> {
    hokace_codecs::lz4::compress_hc12(raw)
        .map_err(|error| PyError::new("LZ4BlockError", error.to_string()))
}

fn decompress(block: &[u8], size: u32) -> Result<Vec<u8>, PyError> {
    hokace_codecs::lz4::decompress(block, size as usize).map_err(|_| {
        PyError::new(
            "LZ4BlockError",
            "Decompression failed: corrupt input or insufficient space in destination buffer",
        )
    })
}

/// `[raw[o:o + size] for o in range(0, len(raw), size)]`.
fn split(raw: &[u8], size: u64) -> Result<Vec<Vec<u8>>, PyError> {
    if size == 0 {
        return Err(PyError::value("range() arg 3 must not be zero"));
    }
    Ok(raw.chunks(size as usize).map(<[u8]>::to_vec).collect())
}

fn read_at(path: &Path, offset: u64, size: u32) -> Result<Vec<u8>, PyError> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = fs::File::open(path).map_err(|e| PyError::os(&e, path))?;
    file.seek(SeekFrom::Start(offset))
        .map_err(|e| PyError::os(&e, path))?;
    let mut data = Vec::with_capacity(size as usize);
    file.take(u64::from(size))
        .read_to_end(&mut data)
        .map_err(|e| PyError::os(&e, path))?;
    Ok(data)
}

fn sha256_file(path: &Path) -> Result<String, PyError> {
    let data = fs::read(path).map_err(|e| PyError::os(&e, path))?;
    Ok(hex(&Sha256::digest(data)))
}

/// `list(iter_chunk_slots(path, include_reserved_variants=True))`, each with its shard.
fn shard_slots(path: &Path) -> Result<Vec<Slot>, PyError> {
    Ok(scan::iter_chunk_slots(path, true)?
        .into_iter()
        .map(|slot| Slot {
            shard_path: path.to_owned(),
            slot,
        })
        .collect())
}

fn same(left: &Slot, right: &Slot) -> bool {
    left.shard_path == right.shard_path && left.slot == right.slot
}

fn edit(slot: &Slot, change: impl FnOnce(&mut ChunkSlot)) -> Slot {
    let mut copy = slot.clone();
    change(&mut copy.slot);
    copy
}

/// What `_find_fit` returns, less the `donor_bytes` and `capacities` nothing here reads.
#[derive(Debug, Clone)]
pub struct Fit {
    pub chunk_size: u64,
    pub chunks: Vec<Vec<u8>>,
    pub compressed: Vec<Vec<u8>>,
    pub slots: Vec<Slot>,
    pub original_slots: Vec<Slot>,
    pub original_slot_count: usize,
    pub slot_sizes: Vec<u64>,
    pub slot_offsets: Vec<u64>,
}

/// `installer._find_fit(raw, slots, original_chunk_size)`.
pub fn find_fit(raw: &[u8], slots: &[Slot], original_chunk_size: u32) -> Result<Fit, PyError> {
    if slots.is_empty() {
        return Err(runtime("Target localization has no QtsVFS slots"));
    }
    let mut slots = slots.to_vec();
    slots.sort_by_key(|slot| slot.slot.chunk_id);
    if slots
        .iter()
        .enumerate()
        .any(|(i, slot)| slot.slot.chunk_id as usize != i)
    {
        return Err(runtime("Target localization has sparse QtsVFS chunks"));
    }
    let chunk_size = u64::from(original_chunk_size).min(MAX_QTS_PAGE_SIZE);
    let chunks = split(raw, chunk_size)?;
    if chunks.len() < slots.len() {
        return Err(runtime(format!(
            "Translated table needs only {} chunks at the runtime-safe {chunk_size}-byte page size; destination has {}",
            chunks.len(),
            slots.len()
        )));
    }
    let compressed = chunks
        .iter()
        .map(|c| compress(c))
        .collect::<Result<Vec<_>, _>>()?;
    let minimum_sizes: Vec<i64> = compressed.iter().map(|p| minimum(p.len())).collect();
    let original_slots = slots.clone();
    let original_slot_count = original_slots.len();
    if chunks.len() == original_slot_count
        && minimum_sizes
            .iter()
            .zip(&original_slots)
            .all(|(&m, s)| m <= i64::from(s.slot.slot_size))
    {
        return Ok(Fit {
            chunk_size,
            chunks,
            compressed,
            slot_sizes: original_slots
                .iter()
                .map(|s| u64::from(s.slot.slot_size))
                .collect(),
            slot_offsets: original_slots.iter().map(|s| s.slot.slot_offset).collect(),
            slots: original_slots.clone(),
            original_slots,
            original_slot_count,
        });
    }
    if chunks.len() > original_slot_count {
        let shards: HashSet<&PathBuf> = original_slots.iter().map(|s| &s.shard_path).collect();
        let gapped = original_slots.windows(2).any(|w| {
            w[0].slot.slot_offset + u64::from(w[0].slot.slot_size) != w[1].slot.slot_offset
        });
        if shards.len() != 1 || gapped {
            return Err(runtime(
                "Additional QtsVFS chunks require one contiguous physical window",
            ));
        }
        let template = original_slots[original_slot_count - 1].clone();
        for chunk_id in original_slot_count..chunks.len() {
            slots.push(edit(&template, |s| {
                s.chunk_id = chunk_id as u32;
                s.hash1 = 0;
                s.uncompressed_size = 0;
                s.compressed_size = 0;
                s.slot_offset = 0;
                s.slot_size = 0;
                s.payload_offset = 0;
                s.trailer_offset = 0;
            }));
        }
    }
    let mut slot_sizes: Vec<i64> = original_slots
        .iter()
        .map(|s| i64::from(s.slot.slot_size))
        .collect();
    slot_sizes.resize(slot_sizes.len() + (chunks.len() - original_slot_count), 0);
    for target_index in 0..slots.len() {
        let mut deficit = (minimum_sizes[target_index] - slot_sizes[target_index]).max(0);
        if deficit == 0 {
            continue;
        }
        for donor_index in (0..target_index).rev() {
            let available = (slot_sizes[donor_index] - minimum_sizes[donor_index]).max(0);
            let take = available.min(deficit) & -4;
            if take != 0 {
                slot_sizes[donor_index] -= take;
                slot_sizes[target_index] += take;
                deficit -= take;
            }
            if deficit <= 0 {
                break;
            }
        }
        if deficit > 0 {
            return Err(runtime(format!(
                "Chunk {target_index} needs {deficit} additional physical bytes; preceding target chunks do not have enough donor slack"
            )));
        }
    }
    let total: i64 = slots.iter().map(|s| i64::from(s.slot.slot_size)).sum();
    if slot_sizes.iter().sum::<i64>() != total {
        return Err(runtime("Slot rebalance changed the target window size"));
    }
    let mut slot_offsets = Vec::with_capacity(slot_sizes.len());
    let mut offset = original_slots[0].slot.slot_offset as i64;
    for &size in &slot_sizes {
        slot_offsets.push(offset);
        offset += size;
    }
    let last = &original_slots[original_slot_count - 1].slot;
    if offset != (last.slot_offset + u64::from(last.slot_size)) as i64 {
        return Err(runtime("Slot rebalance changed the target window end"));
    }
    let mut effective = Vec::with_capacity(slots.len());
    for (index, slot) in slots.iter().enumerate() {
        let (at, size) = (u64_of(slot_offsets[index])?, u32_of(slot_sizes[index])?);
        effective.push(edit(slot, |s| {
            s.chunk_id = index as u32;
            s.slot_offset = at;
            s.slot_size = size;
            s.payload_offset = at + 32;
            s.trailer_offset = (at + u64::from(size)).wrapping_sub(16);
        }));
    }
    Ok(Fit {
        chunk_size,
        chunks,
        compressed,
        slots: effective,
        original_slots,
        original_slot_count,
        slot_sizes: slot_sizes.iter().map(|&s| s as u64).collect(),
        slot_offsets: slot_offsets.iter().map(|&s| s as u64).collect(),
    })
}

/// `installer._slot_bytes(slot, payload, raw_size, file_hash=..., slot_offset=..., slot_size=...,
/// reserved=None)`.
fn slot_bytes(
    slot: &ChunkSlot,
    payload: &[u8],
    raw_size: u32,
    file_hash: u64,
    slot_offset: u64,
    slot_size: u64,
) -> Result<Vec<u8>, PyError> {
    if slot_size < 32 {
        return Err(PyError::new(
            "error",
            format!(
                "pack_into requires a buffer of at least 4 bytes for packing 4 bytes at offset 0 (actual buffer size is {slot_size})"
            ),
        ));
    }
    let mut buffer = vec![0u8; slot_size as usize];
    let offset = u32::try_from(slot_offset).map_err(|_| struct_error())?;
    let size = u32::try_from(slot_size).map_err(|_| struct_error())?;
    buffer[0..4].copy_from_slice(&offset.to_le_bytes());
    buffer[4..8].copy_from_slice(&(-1i32).to_le_bytes());
    buffer[8..12].copy_from_slice(&size.to_le_bytes());
    buffer[12..20].copy_from_slice(&slot.hash1.to_le_bytes());
    buffer[20..24].copy_from_slice(&slot.header_flags.to_le_bytes());
    buffer[24..28].copy_from_slice(&(payload.len() as u32 + 4).to_le_bytes());
    buffer[28..32].copy_from_slice(&raw_size.to_le_bytes());
    let trailer = (32 + payload.len() + 3) & !3;
    if trailer as u64 + 16 > slot_size {
        return Err(runtime(format!(
            "Compressed chunk {} exceeds its physical slot",
            slot.chunk_id
        )));
    }
    buffer[32..32 + payload.len()].copy_from_slice(payload);
    buffer[trailer..trailer + 8].copy_from_slice(&file_hash.to_le_bytes());
    buffer[trailer + 8..trailer + 12].copy_from_slice(&slot.reserved.to_le_bytes());
    buffer[trailer + 12..trailer + 16].copy_from_slice(&slot.chunk_id.to_le_bytes());
    Ok(buffer)
}

/// `installer._apply_official_chunk_metadata(fit, official_report)`.
fn apply_official_chunk_metadata(fit: &mut Fit, report: &bdp::Metadata) -> Result<(), PyError> {
    let official: HashMap<u32, (u64, u32)> = report
        .chunks
        .iter()
        .map(|&(id, hash1, flags)| (id, (hash1, flags)))
        .collect();
    let wanted: HashSet<u32> = (0..fit.chunks.len() as u32).collect();
    if official.keys().copied().collect::<HashSet<_>>() != wanted {
        return Err(runtime("Official QtsVFS chunk metadata is incomplete"));
    }
    let mut updated = Vec::with_capacity(fit.slots.len());
    for slot in &fit.slots {
        let &(hash1, flags) = official
            .get(&slot.slot.chunk_id)
            .ok_or_else(|| PyError::new("KeyError", slot.slot.chunk_id.to_string()))?;
        if (slot.slot.chunk_id as usize) < fit.original_slot_count && slot.slot.hash1 != hash1 {
            return Err(runtime(format!(
                "Official QtsVFS hash changed for existing chunk {}",
                slot.slot.chunk_id
            )));
        }
        updated.push(edit(slot, |s| {
            s.hash1 = hash1;
            s.header_flags = flags;
        }));
    }
    fit.slots = updated;
    Ok(())
}

/// `installer._moved_slot_offsets(fit)`.
fn moved_slot_offsets(fit: &Fit) -> IndexMap<u64, u64> {
    let mut moved = IndexMap::new();
    for slot in &fit.original_slots {
        let new = fit.slot_offsets[slot.slot.chunk_id as usize];
        if slot.slot.slot_offset != new {
            moved.insert(slot.slot.slot_offset, new);
        }
    }
    moved
}

/// A donation plan: `_plan_preceding_slot_donation`'s, a global donation, or a merged one.
#[derive(Debug, Clone)]
struct Plan {
    file_hash: u64,
    required_bytes: u64,
    original_slots: Vec<Slot>,
    adjusted_slots: Vec<Slot>,
    donor_payload: Vec<u8>,
    donor_raw_size: u32,
    /// `replacement_payloads`: slot offset to its recompressed payload and raw size.
    replacement_payloads: HashMap<u64, (Vec<u8>, u32)>,
}

/// `installer._plan_preceding_slot_donation(source_package, all_slot_map, target_slot,
/// required_bytes)`: the adjusted target slot and its plan (without `file_hash`).
fn plan_preceding_slot_donation(target: &Slot, required: i64) -> Result<(Slot, Plan), PyError> {
    let required = (required + 3) & -4;
    let slots = shard_slots(&target.shard_path)?;
    let Some(target_index) = slots
        .iter()
        .position(|s| s.slot.slot_offset == target.slot.slot_offset)
    else {
        return Err(runtime("Target QtsVFS slot is missing from its shard"));
    };
    for donor_index in (0..target_index).rev() {
        let donor = &slots[donor_index];
        if donor.shard_path != target.shard_path {
            continue;
        }
        let donor_payload = read_at(
            &donor.shard_path,
            donor.slot.payload_offset,
            donor.slot.compressed_size,
        )?;
        if donor_payload.len() != donor.slot.compressed_size as usize {
            return Err(PyError::new(
                "OSError",
                format!(
                    "Short QtsVFS donor read from {}",
                    donor.shard_path.display()
                ),
            ));
        }
        if i64::from(donor.slot.slot_size) - minimum(donor_payload.len()) < required {
            continue;
        }
        let original_slots = slots[donor_index..=target_index].to_vec();
        if original_slots.windows(2).any(|w| {
            w[0].slot.slot_offset + u64::from(w[0].slot.slot_size) != w[1].slot.slot_offset
        }) {
            return Err(runtime(
                "QtsVFS donation window is not physically contiguous",
            ));
        }
        let last = original_slots.len() - 1;
        let mut adjusted_slots = Vec::with_capacity(original_slots.len());
        for (index, slot) in original_slots.iter().enumerate() {
            let s = &slot.slot;
            let shifted = |v: u64| u64_of(v as i64 - required);
            let adjusted = if index == 0 {
                let size = u32_of(i64::from(s.slot_size) - required)?;
                edit(slot, |c| c.slot_size = size)
            } else if index == last {
                let (at, payload) = (shifted(s.slot_offset)?, shifted(s.payload_offset)?);
                let size = u32_of(i64::from(s.slot_size) + required)?;
                edit(slot, |c| {
                    c.slot_offset = at;
                    c.slot_size = size;
                    c.payload_offset = payload;
                })
            } else {
                let (at, payload, trailer) = (
                    shifted(s.slot_offset)?,
                    shifted(s.payload_offset)?,
                    shifted(s.trailer_offset)?,
                );
                edit(slot, |c| {
                    c.slot_offset = at;
                    c.payload_offset = payload;
                    c.trailer_offset = trailer;
                })
            };
            adjusted_slots.push(adjusted);
        }
        let end = |s: &Slot| s.slot.slot_offset + u64::from(s.slot.slot_size);
        if end(&adjusted_slots[last]) != end(&original_slots[last]) {
            return Err(runtime("QtsVFS donation changed the window end"));
        }
        let plan = Plan {
            file_hash: 0,
            required_bytes: required as u64,
            original_slots,
            adjusted_slots: adjusted_slots.clone(),
            donor_payload,
            donor_raw_size: donor.slot.uncompressed_size,
            replacement_payloads: HashMap::new(),
        };
        return Ok((adjusted_slots[last].clone(), plan));
    }
    Err(runtime(format!(
        "No preceding QtsVFS slot can donate {required} compressed bytes"
    )))
}

/// One update `_apply_preceding_slot_donations` returns.
struct DonationUpdate {
    plan: usize,
    old: u64,
    new: u64,
    references: Vec<usize>,
}

/// A shard opened through `mmap`: changed in memory, written back however the pass ends.
struct Mapped {
    path: PathBuf,
    data: Vec<u8>,
}

impl Mapped {
    fn open(path: &Path) -> Result<Self, PyError> {
        let data = fs::read(path).map_err(|e| PyError::os(&e, path))?;
        if data.is_empty() {
            return Err(PyError::value("cannot mmap an empty file"));
        }
        Ok(Self {
            path: path.to_owned(),
            data,
        })
    }

    /// `shard_data[start:end] = replacement`.
    fn assign(&mut self, start: u64, replacement: &[u8]) -> Result<(), PyError> {
        let start = start as usize;
        let end = start + replacement.len();
        if end > self.data.len() {
            return Err(PyError::new(
                "IndexError",
                "mmap slice assignment is wrong size",
            ));
        }
        self.data[start..end].copy_from_slice(replacement);
        Ok(())
    }

    fn word(&self, at: usize) -> Result<u32, PyError> {
        self.data
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes(b.try_into().expect("four bytes")))
            .ok_or_else(|| {
                PyError::new("error", "unpack_from requires a buffer of at least 4 bytes")
            })
    }

    fn close(self) -> Result<(), PyError> {
        fs::write(&self.path, &self.data).map_err(|e| PyError::os(&e, &self.path))
    }
}

fn offset32(value: u64) -> u32 {
    value as u32
}

/// `installer._apply_preceding_slot_donations(staged_shard, plans)`.
fn apply_preceding_slot_donations(
    staged_shard: &Path,
    plans: &[Plan],
    indexes: &[usize],
) -> Result<Vec<DonationUpdate>, PyError> {
    let current: HashSet<u32> = shard_slots(staged_shard)?
        .iter()
        .map(|s| offset32(s.slot.slot_offset))
        .collect();
    let mut shard = Mapped::open(staged_shard)?;
    let result = (|| {
        let mut moved: IndexMap<u64, u64> = IndexMap::new();
        let mut move_plans: HashMap<u64, usize> = HashMap::new();
        let mut occupied: Vec<(u64, u64)> = Vec::new();
        for &plan_index in indexes {
            let plan = &plans[plan_index];
            let old_start = plan.original_slots[0].slot.slot_offset;
            let last = &plan.original_slots[plan.original_slots.len() - 1].slot;
            let old_end = last.slot_offset + u64::from(last.slot_size);
            if occupied
                .iter()
                .any(|&(start, end)| old_start < end && start < old_end)
            {
                return Err(runtime("Overlapping QtsVFS donation windows"));
            }
            occupied.push((old_start, old_end));
            let mut replacement = Vec::new();
            for (index, (original, adjusted)) in plan
                .original_slots
                .iter()
                .zip(&plan.adjusted_slots)
                .enumerate()
            {
                let o = &original.slot;
                let (payload, raw_size) = if let Some((payload, raw_size)) =
                    plan.replacement_payloads.get(&o.slot_offset)
                {
                    (payload.clone(), *raw_size)
                } else if index == 0 {
                    (plan.donor_payload.clone(), plan.donor_raw_size)
                } else {
                    let start = (o.payload_offset as usize).min(shard.data.len());
                    let end = (o.payload_offset as usize + o.compressed_size as usize)
                        .min(shard.data.len());
                    (shard.data[start..end].to_vec(), o.uncompressed_size)
                };
                replacement.extend(slot_bytes(
                    o,
                    &payload,
                    raw_size,
                    o.file_hash,
                    adjusted.slot.slot_offset,
                    u64::from(adjusted.slot.slot_size),
                )?);
            }
            if replacement.len() as u64 != old_end - old_start {
                return Err(runtime("QtsVFS donation window size changed"));
            }
            shard.assign(old_start, &replacement)?;
            for (original, adjusted) in plan.original_slots.iter().zip(&plan.adjusted_slots) {
                if original.slot.slot_offset == adjusted.slot.slot_offset {
                    continue;
                }
                if moved.contains_key(&original.slot.slot_offset) {
                    return Err(runtime("QtsVFS donation moves a slot more than once"));
                }
                moved.insert(original.slot.slot_offset, adjusted.slot.slot_offset);
                move_plans.insert(original.slot.slot_offset, plan_index);
            }
        }
        let references = qts::find_position_references(
            &shard.data,
            &current,
            moved.keys().map(|&o| offset32(o)),
        );
        let mut updates = Vec::new();
        for (&old, &new) in &moved {
            let refs = references.get(&offset32(old)).cloned().unwrap_or_default();
            if refs.is_empty() {
                return Err(runtime(format!(
                    "No QtsVFS position reference found for donated slot {old}"
                )));
            }
            for &reference in &refs {
                shard.assign(reference as u64, &offset32(new).to_le_bytes())?;
            }
            updates.push(DonationUpdate {
                plan: move_plans[&old],
                old,
                new,
                references: refs,
            });
        }
        Ok(updates)
    })();
    shard.close()?;
    result
}

/// `installer._merge_preceding_slot_donation_plans(plans, patched_minimum_sizes, source_package,
/// all_slot_map)`. The caches fill as `refresh_minimum` fills them, so the lookups stay explicit.
#[allow(clippy::map_entry)]
fn merge_preceding_slot_donation_plans(
    plans: &[Plan],
    patched: &HashMap<(u64, u32), i64>,
    source: &Package,
    all_slots: &SlotMap,
) -> Result<Vec<Plan>, PyError> {
    let mut by_shard: IndexMap<PathBuf, Vec<&Plan>> = IndexMap::new();
    for plan in plans {
        by_shard
            .entry(plan.original_slots[0].shard_path.clone())
            .or_default()
            .push(plan);
    }
    let mut merged = Vec::new();
    for (shard_path, shard_plans) in by_shard {
        let slots = shard_slots(&shard_path)?;
        let mut index_by_offset: HashMap<u64, usize> = HashMap::new();
        for (index, slot) in slots.iter().enumerate() {
            index_by_offset.insert(slot.slot.slot_offset, index);
        }
        let mut sizes: Vec<i64> = slots.iter().map(|s| i64::from(s.slot.slot_size)).collect();
        let floor = |s: &ChunkSlot| {
            patched
                .get(&(s.file_hash, s.chunk_id))
                .copied()
                .unwrap_or(0)
        };
        let mut minimums: Vec<i64> = slots
            .iter()
            .map(|s| (48 + ((i64::from(s.slot.compressed_size) + 3) & -4)).max(floor(&s.slot)))
            .collect();
        let mut recompressed: HashMap<usize, (Vec<u8>, u32)> = HashMap::new();
        let mut raw_cache: HashMap<(u64, bool), Vec<u8>> = HashMap::new();
        let mut refresh_minimum = |index: usize,
                                   minimums: &mut Vec<i64>,
                                   recompressed: &mut HashMap<usize, (Vec<u8>, u32)>|
         -> Result<i64, PyError> {
            if !recompressed.contains_key(&index) {
                let slot = &slots[index];
                let entry = source.entries.get(&slot.slot.file_hash);
                let Some(entry) = entry.filter(|e| e.compression == COMP_LZ4) else {
                    return Ok(minimums[index]);
                };
                let chunk = if slot.slot.reserved != 0 {
                    let key = (slot.slot.slot_offset, true);
                    if !raw_cache.contains_key(&key) {
                        let compressed = read_at(
                            &slot.shard_path,
                            slot.slot.payload_offset,
                            slot.slot.compressed_size,
                        )?;
                        if compressed.len() != slot.slot.compressed_size as usize {
                            return Err(PyError::new(
                                "OSError",
                                format!("Short read from {}", slot.shard_path.display()),
                            ));
                        }
                        raw_cache
                            .insert(key, decompress(&compressed, slot.slot.uncompressed_size)?);
                    }
                    raw_cache[&key].clone()
                } else {
                    let key = (slot.slot.file_hash, false);
                    if !raw_cache.contains_key(&key) {
                        raw_cache
                            .insert(key, scan::extract(source, all_slots, slot.slot.file_hash)?);
                    }
                    let raw = &raw_cache[&key];
                    let start =
                        (slot.slot.chunk_id as usize * entry.chunk_size as usize).min(raw.len());
                    let end = (start + entry.chunk_size as usize).min(raw.len());
                    raw[start..end].to_vec()
                };
                let payload = compress(&chunk)?;
                minimums[index] = minimum(payload.len()).max(floor(&slot.slot));
                recompressed.insert(index, (payload, chunk.len() as u32));
            }
            Ok(minimums[index])
        };
        let mut intervals: Vec<(usize, usize, u64, i64)> = Vec::new();
        let mut targets = shard_plans.clone();
        targets.sort_by_key(|plan| {
            plan.original_slots[plan.original_slots.len() - 1]
                .slot
                .slot_offset
        });
        for plan in targets {
            let target = &plan.original_slots[plan.original_slots.len() - 1];
            let target_index = *index_by_offset
                .get(&target.slot.slot_offset)
                .ok_or_else(|| PyError::new("KeyError", target.slot.slot_offset.to_string()))?;
            let required = (minimums[target_index] - sizes[target_index]).max(0);
            if required == 0 {
                continue;
            }
            let mut remaining = required;
            let mut donors = Vec::new();
            for donor_index in (0..target_index).rev() {
                let (donor, right) = (&slots[donor_index].slot, &slots[donor_index + 1].slot);
                if donor.slot_offset + u64::from(donor.slot_size) != right.slot_offset {
                    break;
                }
                let available = (sizes[donor_index]
                    - refresh_minimum(donor_index, &mut minimums, &mut recompressed)?)
                .max(0);
                let take = available.min(remaining) & -4;
                if take != 0 {
                    sizes[donor_index] -= take;
                    sizes[target_index] += take;
                    donors.push(donor_index);
                    remaining -= take;
                }
                if remaining <= 0 {
                    break;
                }
            }
            if remaining != 0 {
                for donor_index in target_index + 1..slots.len() {
                    let (left, donor) = (&slots[donor_index - 1].slot, &slots[donor_index].slot);
                    if left.slot_offset + u64::from(left.slot_size) != donor.slot_offset {
                        break;
                    }
                    let available = (sizes[donor_index]
                        - refresh_minimum(donor_index, &mut minimums, &mut recompressed)?)
                    .max(0);
                    let take = available.min(remaining) & -4;
                    if take != 0 {
                        sizes[donor_index] -= take;
                        sizes[target_index] += take;
                        donors.push(donor_index);
                        remaining -= take;
                    }
                    if remaining <= 0 {
                        break;
                    }
                }
            }
            if remaining != 0 {
                return Err(runtime(format!(
                    "Global QtsVFS donation cannot supply {remaining} bytes to {}",
                    plan.file_hash
                )));
            }
            let start = donors
                .iter()
                .copied()
                .chain([target_index])
                .min()
                .expect("one index");
            let end = donors
                .iter()
                .copied()
                .chain([target_index])
                .max()
                .expect("one index");
            intervals.push((start, end, plan.file_hash, required));
        }
        // `sorted(intervals)` compares the target dictionaries when two intervals tie.
        intervals.sort_by_key(|&(start, end, _, _)| (start, end));
        if intervals
            .windows(2)
            .any(|w| (w[0].0, w[0].1) == (w[1].0, w[1].1))
        {
            return Err(PyError::new(
                "TypeError",
                "'<' not supported between instances of 'dict' and 'dict'",
            ));
        }
        let mut components: Vec<Component> = Vec::new();
        for (start, end, file_hash, required) in intervals {
            match components.last_mut() {
                Some(last) if start <= last.1 => {
                    last.1 = last.1.max(end);
                    last.2.push((file_hash, required));
                }
                _ => components.push((start, end, vec![(file_hash, required)])),
            }
        }
        for (start, end, component_targets) in components {
            let original_slots = slots[start..=end].to_vec();
            let mut adjusted_slots = Vec::with_capacity(original_slots.len());
            let mut offset = original_slots[0].slot.slot_offset as i64;
            for index in start..=end {
                let (at, size) = (u64_of(offset)?, u32_of(sizes[index])?);
                adjusted_slots.push(edit(&slots[index], |s| {
                    s.slot_offset = at;
                    s.slot_size = size;
                    s.payload_offset = at + 32;
                    s.trailer_offset = (at + u64::from(size)).wrapping_sub(16);
                }));
                offset += sizes[index];
            }
            let last = &original_slots[original_slots.len() - 1].slot;
            if offset != (last.slot_offset + u64::from(last.slot_size)) as i64 {
                return Err(runtime("Merged QtsVFS donation changed the window end"));
            }
            let first = &original_slots[0];
            let donor_payload = read_at(
                &shard_path,
                first.slot.payload_offset,
                first.slot.compressed_size,
            )?;
            if donor_payload.len() != first.slot.compressed_size as usize {
                return Err(PyError::new(
                    "OSError",
                    format!("Short read from {}", shard_path.display()),
                ));
            }
            let replacement_payloads = (start..=end)
                .filter_map(|index| {
                    recompressed
                        .get(&index)
                        .map(|p| (slots[index].slot.slot_offset, p.clone()))
                })
                .collect();
            merged.push(Plan {
                file_hash: component_targets[component_targets.len() - 1].0,
                required_bytes: component_targets.iter().map(|t| t.1 as u64).sum(),
                donor_raw_size: first.slot.uncompressed_size,
                original_slots,
                adjusted_slots,
                donor_payload,
                replacement_payloads,
            });
        }
    }
    Ok(merged)
}

/// Python's `int(text, 16)` accepts this (whitespace, a sign, a `0x` prefix, single underscores).
fn python_hex(text: &str) -> bool {
    let text = text.trim();
    let text = text.strip_prefix(['+', '-']).unwrap_or(text);
    let text = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .map_or(text, |t| t.strip_prefix('_').unwrap_or(t));
    !text.is_empty()
        && !text.starts_with('_')
        && !text.ends_with('_')
        && !text.contains("__")
        && text.chars().all(|c| c.is_ascii_hexdigit() || c == '_')
}

/// `unity_package_installer._replacement_files(replacement_dir)`.
pub fn replacement_files(replacement_dir: &Path) -> Result<IndexMap<u64, PathBuf>, PyError> {
    let mut paths: Vec<PathBuf> = match fs::read_dir(replacement_dir) {
        Ok(items) => items
            .flatten()
            .map(|item| item.path())
            .filter(|path| {
                let name = file_name(path);
                name.len() >= 7 && name[name.len() - 7..].eq_ignore_ascii_case(".assets")
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    paths.sort_by_key(|path| file_name(path));
    let mut result = IndexMap::new();
    for path in paths {
        let name = file_name(&path);
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        // `int(stem, 16)` first, then `len(stem) != 16 or stem.upper() != f"{hash:016X}"`: any
        // case passes, and only sixteen hex digits upper-case to the formatted hash.
        if !python_hex(&stem) {
            return Err(PyError::value(format!(
                "replacement filename is not a hexadecimal hash: {name}"
            )));
        }
        let strict = stem.len() == 16 && stem.chars().all(|c| c.is_ascii_hexdigit());
        if !strict {
            return Err(PyError::value(format!(
                "replacement filename must use 16 uppercase hex digits: {name}"
            )));
        }
        let file_hash = u64::from_str_radix(&stem, 16).expect("sixteen hex digits");
        if result.contains_key(&file_hash) {
            return Err(PyError::value(format!(
                "duplicate replacement hash: {file_hash:016X}"
            )));
        }
        result.insert(file_hash, path);
    }
    if result.is_empty() {
        return Err(PyError::value(format!(
            "no *.assets replacements found under {}",
            replacement_dir.display()
        )));
    }
    Ok(result)
}

/// `unity_package_installer._fit_with_preceding_donations(package, slot_map, file_hash, raw, entry,
/// slots)`.
fn fit_with_preceding_donations(
    file_hash: u64,
    raw: &[u8],
    entry: &IndexEntry,
    slots: &[Slot],
) -> Result<(Fit, Vec<Plan>), PyError> {
    let original_error = match find_fit(raw, slots, entry.chunk_size) {
        Ok(fit) => return Ok((fit, Vec::new())),
        Err(error) if error.class == "RuntimeError" => error,
        Err(error) => return Err(error),
    };
    let chunks = split(raw, u64::from(entry.chunk_size))?;
    if chunks.len() != slots.len() {
        return Err(original_error);
    }
    let mut deficits = Vec::new();
    for (index, (chunk, slot)) in chunks.iter().zip(slots).enumerate() {
        let deficit = minimum(compress(chunk)?.len()) - i64::from(slot.slot.slot_size);
        if deficit > 0 {
            deficits.push((index, deficit));
        }
    }
    if let [(chunk_index, required)] = deficits[..] {
        match plan_preceding_slot_donation(&slots[chunk_index], required) {
            Err(error) if error.class == "RuntimeError" => {}
            Err(error) => return Err(error),
            Ok((adjusted, mut donation)) => {
                let mut effective = slots.to_vec();
                effective[chunk_index] = adjusted;
                donation.file_hash = file_hash;
                let fit = find_fit(raw, &effective, entry.chunk_size)?;
                return Ok((fit, vec![donation]));
            }
        }
    }
    Err(original_error)
}

/// `unity_package_installer.capacity_report(source_package_dir, replacement_dir)`.
pub fn capacity_report(
    source_package_dir: &Path,
    replacement_dir: &Path,
) -> Result<Value, PyError> {
    capacity_with_slots(source_package_dir, replacement_dir, btree_slots)
}

fn capacity_with_slots(
    source_package_dir: &Path,
    replacement_dir: &Path,
    read_slots: SlotReader,
) -> Result<Value, PyError> {
    let package = Package::open(source_package_dir)?;
    let replacements = replacement_files(replacement_dir)?;
    let slot_map = read_slots(&package)?;
    let mut assets = Vec::new();
    for (&file_hash, path) in &replacements {
        let hash = format!("{file_hash:016X}");
        let Some(entry) = package.entries.get(&file_hash) else {
            assets.push(json!({"hash": hash, "status": "missing_index_entry"}));
            continue;
        };
        let slots: Vec<Slot> = slot_map
            .get(&file_hash)
            .map(|c| c.values().cloned().collect())
            .unwrap_or_default();
        let raw = fs::read(path).map_err(|e| PyError::os(&e, path))?;
        let (fit, donations) = match fit_with_preceding_donations(file_hash, &raw, entry, &slots) {
            Ok(found) => found,
            Err(error) if error.class == "RuntimeError" => {
                assets.push(json!({"hash": hash, "status": "blocked", "error": error.message}));
                continue;
            }
            Err(error) => return Err(error),
        };
        let status = if donations.is_empty() {
            "fits_target_window"
        } else {
            "fits_with_preceding_donation"
        };
        assets.push(json!({
            "hash": hash,
            "status": status,
            "chunk_size": fit.chunk_size,
            "raw_size": raw.len(),
            "chunks": fit.chunks.len(),
            "original_chunks": fit.original_slot_count,
            "window_size": fit.original_slots.iter().map(|s| u64::from(s.slot.slot_size)).sum::<u64>(),
            "minimum_size": fit.compressed.iter().map(|p| minimum(p.len())).sum::<i64>(),
        }));
    }
    let blocked = assets
        .iter()
        .filter(|item| {
            matches!(
                item["status"].as_str(),
                Some("blocked" | "missing_index_entry")
            )
        })
        .count();
    Ok(json!({
        "package_id": package.package_id,
        "replacement_count": replacements.len(),
        "status": if blocked > 0 { "blocked" } else { "fits" },
        "blocked_count": blocked,
        "assets": assets,
    }))
}

struct Asset<'a> {
    file_hash: u64,
    raw: Vec<u8>,
    entry: &'a IndexEntry,
    slots: Vec<Slot>,
    fit: Fit,
}

/// `tempfile.mkdtemp(prefix=prefix, dir=root)`.
fn mkdtemp(root: &Path, prefix: &str) -> Result<PathBuf, PyError> {
    const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789_";
    let mut seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64)
        ^ u64::from(std::process::id());
    loop {
        let name: String = (0..8)
            .map(|_| {
                seed = seed
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                LETTERS[(seed >> 33) as usize % LETTERS.len()] as char
            })
            .collect();
        let path = root.join(format!("{prefix}{name}"));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(PyError::os(&error, &path)),
        }
    }
}

/// The common staging path with `verify_all_unrelated=False`, as used by both patchers.
/// `local` follows the frame's `file_hash`.
fn stage(
    replacement_dir: &Path,
    stage_root: &Path,
    source: &Package,
    global_donations: bool,
    source_hashes: Option<&IndexMap<String, String>>,
    local: &mut Option<u64>,
    mut mode: StageMode<'_>,
) -> Result<Value, PyError> {
    let read_slots = match mode {
        StageMode::Synthetic(read) => read,
        StageMode::Official(_) => scan::stock_slot_map,
    };
    let package_id = source.package_id.clone();
    let replacements = replacement_files(replacement_dir)?;
    let all_slots = read_slots(source)?;
    let mut assets: Vec<Asset> = Vec::new();
    let mut donation_plans: Vec<Plan> = Vec::new();
    for (&file_hash, path) in &replacements {
        *local = Some(file_hash);
        let Some(entry) = source.entries.get(&file_hash) else {
            return Err(PyError::key(&format!(
                "{file_hash:016X} is absent from package {PACKAGE_ID}"
            )));
        };
        if entry.compression != COMP_LZ4 {
            return Err(runtime(format!("{file_hash:016X} is not LZ4-compressed")));
        }
        let slots: Vec<Slot> = all_slots
            .get(&file_hash)
            .map(|c| c.values().cloned().collect())
            .unwrap_or_default();
        let raw = fs::read(path).map_err(|e| PyError::os(&e, path))?;
        let chunk_size = u64::from(entry.chunk_size).min(MAX_QTS_PAGE_SIZE);
        if chunk_size == 0 && global_donations && !slots.is_empty() {
            return Err(PyError::new(
                "ZeroDivisionError",
                "integer division or modulo by zero",
            ));
        }
        let (fit, asset_donations) = if global_donations
            && !slots.is_empty()
            && (raw.len() as u64).div_ceil(chunk_size) == slots.len() as u64
        {
            let minimums = split(&raw, chunk_size)?
                .iter()
                .map(|chunk| compress(chunk).map(|p| minimum(p.len())))
                .collect::<Result<Vec<_>, _>>()?;
            let mut effective = Vec::new();
            for (slot, &floor) in slots.iter().zip(&minimums) {
                let size = u32_of(i64::from(slot.slot.slot_size).max(floor))?;
                effective.push(edit(slot, |s| s.slot_size = size));
            }
            let fit = find_fit(&raw, &effective, entry.chunk_size)?;
            let donations = slots
                .iter()
                .zip(&effective)
                .filter(|(slot, adjusted)| slot.slot.slot_size < adjusted.slot.slot_size)
                .map(|(slot, adjusted)| Plan {
                    file_hash,
                    required_bytes: u64::from(adjusted.slot.slot_size - slot.slot.slot_size),
                    original_slots: vec![slot.clone()],
                    adjusted_slots: vec![adjusted.clone()],
                    donor_payload: Vec::new(),
                    donor_raw_size: 0,
                    replacement_payloads: HashMap::new(),
                })
                .collect();
            (fit, donations)
        } else {
            fit_with_preceding_donations(file_hash, &raw, entry, &slots)?
        };
        donation_plans.extend(asset_donations);
        assets.push(Asset {
            file_hash,
            raw,
            entry,
            slots,
            fit,
        });
    }
    if global_donations {
        let mut minimums: HashMap<(u64, u32), i64> = HashMap::new();
        for asset in &assets {
            for (slot, payload) in asset.slots.iter().zip(&asset.fit.compressed) {
                minimums.insert(
                    (slot.slot.file_hash, slot.slot.chunk_id),
                    minimum(payload.len()),
                );
            }
        }
        donation_plans =
            merge_preceding_slot_donation_plans(&donation_plans, &minimums, source, &all_slots)?;
    }
    let mut adjusted_patched: HashMap<(u64, u32), Slot> = HashMap::new();
    for plan in &donation_plans {
        for (original, adjusted) in plan.original_slots.iter().zip(&plan.adjusted_slots) {
            // The bytecode's own test: without global donations only the window's other assets'
            // slots are patched; the planned asset keeps the fit it was given.
            if global_donations || original.slot.file_hash != plan.file_hash {
                adjusted_patched.insert(
                    (original.slot.file_hash, original.slot.chunk_id),
                    adjusted.clone(),
                );
            }
        }
    }
    for asset in &mut assets {
        let effective: Vec<Slot> = asset
            .slots
            .iter()
            .map(|slot| {
                adjusted_patched
                    .get(&(slot.slot.file_hash, slot.slot.chunk_id))
                    .unwrap_or(slot)
                    .clone()
            })
            .collect();
        if effective.len() == asset.slots.len()
            && effective.iter().zip(&asset.slots).all(|(a, b)| same(a, b))
        {
            continue;
        }
        asset.fit = find_fit(&asset.raw, &effective, asset.entry.chunk_size)?;
    }
    pyos::mkdir(stage_root, true)?;
    let build_root_guard =
        ScratchDirGuard(mkdtemp(stage_root, &format!("package{package_id}_metadata_"))?);
    let official = match &mut mode {
        StageMode::Synthetic(_) => {
            let requests: Vec<MetadataAsset> = assets
                .iter()
                .map(|a| MetadataAsset {
                    file_hash: a.file_hash,
                    raw_len: a.raw.len() as u32,
                    chunk_count: a.fit.chunks.len() as u32,
                })
                .collect();
            bdp::synthetic_metadata_with_slots(source, &all_slots, &requests)?
        }
        StageMode::Official(builder) => {
            builder.metadata(&assets, &build_root_guard.0, &package_id)?
        }
    };
    for asset in &mut assets {
        let report = official
            .get(&asset.file_hash)
            .ok_or_else(|| PyError::new("KeyError", asset.file_hash.to_string()))?;
        apply_official_chunk_metadata(&mut asset.fit, report)?;
    }
    drop(build_root_guard);
    let staged_dir = stage_root.join(&package_id);
    pyos::mkdir(&staged_dir, true)?;
    let is_official = matches!(mode, StageMode::Official(_));
    let mut mutated_files: HashSet<String> = HashSet::new();
    mutated_files.insert(file_name(&source.index_path));
    for plan in &donation_plans {
        mutated_files.insert(file_name(&plan.original_slots[0].shard_path));
    }
    for asset in &assets {
        let count = asset
            .fit
            .slots
            .len()
            .min(asset.fit.chunks.len())
            .min(asset.fit.compressed.len());
        for chunk in 0..count {
            mutated_files.insert(file_name(&asset.fit.slots[chunk].shard_path));
        }
    }
    for path in std::iter::once(&source.index_path).chain(&source.shard_paths) {
        let target = staged_dir.join(file_name(path));
        let name = file_name(path);
        if is_official && !mutated_files.contains(&name) {
            if fs::hard_link(path, &target).is_err() {
                fs::copy(path, &target).map_err(|e| PyError::os(&e, path))?;
            }
        } else {
            fs::copy(path, &target).map_err(|e| PyError::os(&e, path))?;
        }
    }
    let mut donation_updates: Vec<Value> = Vec::new();
    let mut donation_moves: HashMap<(String, u64), u64> = HashMap::new();
    let mut plans_by_shard: IndexMap<PathBuf, Vec<usize>> = IndexMap::new();
    for (index, plan) in donation_plans.iter().enumerate() {
        plans_by_shard
            .entry(plan.original_slots[0].shard_path.clone())
            .or_default()
            .push(index);
    }
    for (source_shard, indexes) in &plans_by_shard {
        if !mutated_files.contains(&file_name(source_shard)) {
            return Err(runtime(format!(
                "internal error: donation target shard {} was not copied for mutation",
                file_name(source_shard)
            )));
        }
        let shard = file_name(source_shard);
        for update in
            apply_preceding_slot_donations(&staged_dir.join(&shard), &donation_plans, indexes)?
        {
            let plan = &donation_plans[update.plan];
            donation_moves.insert((shard.clone(), update.old), update.new);
            donation_updates.push(json!({
                "target_hash": format!("{:016X}", plan.file_hash),
                "shard": shard,
                "donated_bytes": plan.required_bytes,
                "old_slot_offset": update.old,
                "new_slot_offset": update.new,
                "reference_offsets": update.references,
            }));
        }
    }
    let staged_index = staged_dir.join(file_name(&source.index_path));
    let mut index_data = fs::read(&staged_index).map_err(|e| PyError::os(&e, &staged_index))?;
    for asset in &assets {
        let entry = asset.entry;
        let report = &official[&asset.file_hash];
        let at = |offset: u64| offset as usize;
        let shard_at = at(entry.entry_offset + 48);
        let descriptor = at(entry.entry_offset + DESCRIPTOR_OFFSET);
        let chunk_at = at(entry.entry_offset + 28 + u64::from(entry.head_size) - 4);
        if shard_at + 4 > index_data.len()
            || descriptor + DESCRIPTOR_SIZE > index_data.len()
            || chunk_at + 4 > index_data.len()
        {
            return Err(PyError::new(
                "error",
                "unpack_from requires a buffer of at least 4 bytes",
            ));
        }
        let original_shard: [u8; 4] = index_data[shard_at..shard_at + 4]
            .try_into()
            .expect("four bytes");
        index_data[descriptor..descriptor + DESCRIPTOR_SIZE].copy_from_slice(&report.descriptor);
        index_data[shard_at..shard_at + 4].copy_from_slice(&original_shard);
        let chunk_size = u32::try_from(asset.fit.chunk_size).map_err(|_| struct_error())?;
        index_data[chunk_at..chunk_at + 4].copy_from_slice(&chunk_size.to_le_bytes());
    }
    fs::write(&staged_index, &index_data).map_err(|e| PyError::os(&e, &staged_index))?;

    let mut position_updates: Vec<Value> = Vec::new();
    let mut position_insertions: Vec<Value> = Vec::new();
    // `writes_by_shard`: per shard, (asset, chunk index) in the order the fits list them.
    let mut writes_by_shard: IndexMap<PathBuf, Vec<(usize, usize)>> = IndexMap::new();
    for (asset_index, asset) in assets.iter().enumerate() {
        let count = asset
            .fit
            .slots
            .len()
            .min(asset.fit.chunks.len())
            .min(asset.fit.compressed.len());
        for chunk in 0..count {
            writes_by_shard
                .entry(asset.fit.slots[chunk].shard_path.clone())
                .or_default()
                .push((asset_index, chunk));
        }
    }
    for (source_shard, mut writes) in writes_by_shard {
        if !mutated_files.contains(&file_name(&source_shard)) {
            return Err(runtime(format!(
                "internal error: write target shard {} was not copied for mutation",
                file_name(&source_shard)
            )));
        }
        let shard = file_name(&source_shard);
        let staged_shard = staged_dir.join(&shard);
        let slots_now = shard_slots(&staged_shard)?;
        let known: HashSet<u32> = slots_now
            .iter()
            .map(|s| offset32(s.slot.slot_offset))
            .collect();
        let mut mapped = Mapped::open(&staged_shard)?;
        let result = (|| -> Result<(), PyError> {
            let mut written: Vec<(u64, u64, u64)> = Vec::new();
            let mut moved_with_hash: IndexMap<u64, (u64, u64)> = IndexMap::new();
            let mut inserted_with_hash: Vec<(Slot, u64)> = Vec::new();
            writes.sort_by_key(|&(a, c)| {
                let fit = &assets[a].fit;
                (
                    fit.slot_offsets[fit.slots[c].slot.chunk_id as usize],
                    assets[a].file_hash,
                    fit.slots[c].slot.chunk_id,
                )
            });
            for (asset_index, chunk) in writes {
                let asset = &assets[asset_index];
                let fit = &asset.fit;
                let slot = &fit.slots[chunk];
                let start = fit.slot_offsets[slot.slot.chunk_id as usize];
                let size = fit.slot_sizes[slot.slot.chunk_id as usize];
                let end = start + size;
                if let Some(&(_, _, prior)) =
                    written.iter().find(|&&(s, e, _)| start < e && s < end)
                {
                    return Err(runtime(format!(
                        "replacement slots overlap: {prior:016X} and {:016X}",
                        asset.file_hash
                    )));
                }
                let replacement = slot_bytes(
                    &slot.slot,
                    &fit.compressed[chunk],
                    fit.chunks[chunk].len() as u32,
                    asset.file_hash,
                    start,
                    size,
                )?;
                mapped.assign(start, &replacement)?;
                written.push((start, end, asset.file_hash));
                if slot.slot.chunk_id as usize >= fit.original_slot_count {
                    inserted_with_hash.push((slot.clone(), asset.file_hash));
                }
            }
            for asset in &assets {
                let fit = &asset.fit;
                if !fit.slots.iter().any(|s| s.shard_path == source_shard) {
                    continue;
                }
                for (old, new) in moved_slot_offsets(fit) {
                    let original = fit
                        .original_slots
                        .iter()
                        .find(|s| s.slot.slot_offset == old)
                        .ok_or_else(|| PyError::new("StopIteration", ""))?;
                    if original.shard_path != source_shard {
                        continue;
                    }
                    if let Some(prior) = donation_moves.get(&(shard.clone(), old)) {
                        return Err(runtime(format!(
                            "donation position reference would be updated twice: {old}->{prior} and {old}->{new}"
                        )));
                    }
                    if let Some(&previous) = moved_with_hash.get(&old)
                        && previous != (new, asset.file_hash)
                    {
                        return Err(runtime(format!("conflicting moves for slot {old}")));
                    }
                    moved_with_hash.insert(old, (new, asset.file_hash));
                }
            }
            let moves: IndexMap<u64, u64> = moved_with_hash
                .iter()
                .map(|(&old, &(new, _))| (old, new))
                .collect();
            let references = qts::find_position_references(
                &mapped.data,
                &known,
                moves.keys().map(|&o| offset32(o)),
            );
            for (&old, &(new, file_hash)) in &moved_with_hash {
                *local = Some(file_hash);
                let refs = references.get(&offset32(old)).cloned().unwrap_or_default();
                if refs.is_empty() {
                    return Err(runtime(format!(
                        "no position reference for moved slot {old}"
                    )));
                }
                for &offset in &refs {
                    if u64::from(mapped.word(offset)?) != old {
                        return Err(runtime("position reference changed unexpectedly"));
                    }
                    mapped.assign(offset as u64, &offset32(new).to_le_bytes())?;
                }
                position_updates.push(json!({
                    "hash": format!("{file_hash:016X}"),
                    "shard": shard,
                    "old": old,
                    "new": new,
                    "references": refs,
                }));
            }
            if !inserted_with_hash.is_empty() {
                let position = |s: &ChunkSlot, offset: u64| Position {
                    offset: offset32(offset),
                    key: (s.hash1 & 0xFFFF_FFFF) as u32,
                };
                let indexed: Vec<Position> = slots_now
                    .iter()
                    .map(|s| {
                        position(
                            &s.slot,
                            moves
                                .get(&s.slot.slot_offset)
                                .copied()
                                .unwrap_or(s.slot.slot_offset),
                        )
                    })
                    .collect();
                let inserted: Vec<Position> = inserted_with_hash
                    .iter()
                    .map(|(s, _)| position(&s.slot, s.slot.slot_offset))
                    .collect();
                let mut hash_by_offset: HashMap<u32, u64> = HashMap::new();
                for (slot, file_hash) in &inserted_with_hash {
                    hash_by_offset.insert(offset32(slot.slot.slot_offset), *file_hash);
                }
                let updates =
                    qts::insert_position_references(&mut mapped.data, &indexed, &inserted)
                        .map_err(runtime)?;
                for update in updates {
                    let file_hash = hash_by_offset[&update.position.offset];
                    *local = Some(file_hash);
                    position_insertions.push(json!({
                        "hash": format!("{file_hash:016X}"),
                        "shard": shard,
                        "slot_offset": update.position.offset,
                        "position_key": format!("{:08X}", update.position.key),
                        "reference_offsets": update.reference_offsets,
                    }));
                }
            }
            Ok(())
        })();
        mapped.close()?;
        result?;
    }

    let staged = Package::open(&staged_dir)?;
    let staged_slots = read_slots(&staged)?;
    for asset in &assets {
        if scan::extract(&staged, &staged_slots, asset.file_hash)? != asset.raw {
            return Err(runtime(format!(
                "staged read-back differs for {:016X}",
                asset.file_hash
            )));
        }
    }
    let keys = |p: &Package| p.entries.keys().copied().collect::<HashSet<u64>>();
    if keys(source) != keys(&staged) {
        return Err(runtime("package index key set changed"));
    }
    for (&file_hash, entry) in &source.entries {
        *local = Some(file_hash);
        let candidate = &staged.entries[&file_hash];
        if !replacements.contains_key(&file_hash) && candidate != entry {
            return Err(runtime(format!(
                "unrelated index entry changed for {file_hash:016X}"
            )));
        }
    }
    let mut files = Vec::new();
    for path in std::iter::once(&source.index_path).chain(&source.shard_paths) {
        let name = file_name(path);
        let source_sha256 = match source_hashes {
            Some(hashes) => hashes
                .get(&name)
                .cloned()
                .ok_or_else(|| PyError::key(&name))?,
            None => sha256_file(path)?,
        };
        files.push(json!({
            "name": name,
            "source_sha256": source_sha256,
            "staged_sha256": sha256_file(&staged_dir.join(&name))?,
        }));
    }
    let mut report = json!({
        "status": "verified",
        "package_id": package_id,
        "replacement_count": assets.len(),
        "verified_unrelated_assets": 0,
        "batch_builder_invocations": 1,
        "position_reference_updates": position_updates,
        "position_reference_insertions": position_insertions,
        "slot_donation_updates": donation_updates,
        "assets": assets.iter().map(|a| json!({
            "hash": format!("{:016X}", a.file_hash),
            "raw_size": a.raw.len(),
            "raw_sha256": hex(&Sha256::digest(&a.raw)),
            "chunks": a.fit.chunks.len(),
        })).collect::<Vec<_>>(),
        "files": files,
    });
    if let StageMode::Official(builder) = mode {
        let verify_guard =
            ScratchDirGuard(stage_root.join(format!("native_verify_{}", pyos::random_hex())));
        report["native_verification"] = builder.verify(
            source,
            &staged_dir,
            assets.into_iter().map(|a| (a.file_hash, a.raw)).collect(),
            &verify_guard.0,
        )?;
    }
    let manifest = if package_id == "19" {
        "unity19_stage_manifest.json".to_owned()
    } else {
        format!("package{package_id}_stage_manifest.json")
    };
    pyos::write_text(
        &stage_root.join(manifest),
        &(pyos::dumps(&report, Layout::Indent2Sorted) + "\n"),
    )?;
    Ok(report)
}

struct ScratchDirGuard(PathBuf);

impl Drop for ScratchDirGuard {
    fn drop(&mut self) {
        let _ = pyos::rmtree(&self.0);
    }
}

fn failure(error: PyError, staging_hash: Option<u64>) -> StageFailure {
    StageFailure {
        class: error.class.to_owned(),
        message: error.message,
        runtime_error: error.class == "RuntimeError",
        staging_hash,
    }
}

/// `stage_unity_package` over `source` with the synthetic metadata builder, as `build_patch`
/// calls it.
pub fn stage_unity_package(
    stage_root: &Path,
    replacement_dir: &Path,
    source: &Package,
    global_donations: bool,
    source_hashes: Option<&IndexMap<String, String>>,
) -> Result<Value, StageFailure> {
    let mut local = None;
    stage(
        replacement_dir,
        stage_root,
        source,
        global_donations,
        source_hashes,
        &mut local,
        StageMode::Synthetic(btree_slots),
    )
    .map_err(|error| failure(error, local))
}

/// The runtime's stager in Rust.
#[derive(Debug, Default)]
pub struct RuntimeStager;

impl Stager for RuntimeStager {
    fn stage(&mut self, request: &StageRequest) -> Result<Value, StageFailure> {
        stage_unity_package(
            request.output,
            request.replacements,
            request.package,
            request.global_donations,
            Some(request.source_hashes),
        )
    }

    fn capacity_report(
        &mut self,
        package_dir: &Path,
        replacements: &Path,
    ) -> Result<Value, StageFailure> {
        capacity_report(package_dir, replacements).map_err(|error| failure(error, None))
    }
}

/// The standalone one-package command runs without the B-tree slot-map hook.
pub(crate) struct StockStager;

impl Stager for StockStager {
    fn stage(&mut self, request: &StageRequest) -> Result<Value, StageFailure> {
        let mut local = None;
        stage(
            request.replacements,
            request.output,
            request.package,
            request.global_donations,
            Some(request.source_hashes),
            &mut local,
            StageMode::Synthetic(scan::stock_slot_map),
        )
        .map_err(|error| failure(error, local))
    }

    fn capacity_report(
        &mut self,
        package_dir: &Path,
        replacements: &Path,
    ) -> Result<Value, StageFailure> {
        capacity_with_slots(package_dir, replacements, scan::stock_slot_map)
            .map_err(|error| failure(error, None))
    }
}

#[cfg(test)]
mod tests {
    use super::official::OfficialStage;
    use super::*;
    use crate::qts_insert::{self, CHUNK_SIZE_AT, RAW_LENGTH_AT};
    use crate::qts_relocate::{KEYS_PER_PAGE, LEAF_TYPE, PAGE, Shard};

    fn same_file_identity(a: &Path, b: &Path) -> bool {
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let Ok(ha) = fs::OpenOptions::new().access_mode(0).open(a) else {
                return false;
            };
            let Ok(hb) = fs::OpenOptions::new().access_mode(0).open(b) else {
                return false;
            };
            let (Ok(ia), Ok(ib)) = (
                winapi_util::file::information(&ha),
                winapi_util::file::information(&hb),
            ) else {
                return false;
            };
            ia.volume_serial_number() == ib.volume_serial_number()
                && ia.file_index() == ib.file_index()
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let (Ok(ma), Ok(mb)) = (fs::metadata(a), fs::metadata(b)) else {
                return false;
            };
            ma.dev() == mb.dev() && ma.ino() == mb.ino()
        }
        #[cfg(not(any(windows, unix)))]
        {
            let _ = (a, b);
            true
        }
    }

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
        let _ = KEYS_PER_PAGE;
        fs::write(path, data).unwrap();
    }

    fn build_two_shard_package(package_dir: &Path, package_id: &str, file_hash: u64, raw: &[u8]) {
        fs::create_dir_all(package_dir).unwrap();
        let index_path = package_dir.join(format!("{package_id}.db"));
        let shard0_path = package_dir.join(format!("{package_id}_0.db"));
        let shard1_path = package_dir.join(format!("{package_id}_1.db"));
        one_leaf_shard(&index_path);
        one_leaf_shard(&shard0_path);
        one_leaf_shard(&shard1_path);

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

    struct StubOfficialBuilder<'a> {
        source: &'a Package,
        fail_verify: bool,
        saw_build_root_removed_before_verify: bool,
    }

    impl OfficialStage for StubOfficialBuilder<'_> {
        fn metadata(
            &mut self,
            assets: &[Asset<'_>],
            build_root: &Path,
            _package_id: &str,
        ) -> Result<IndexMap<u64, bdp::Metadata>, PyError> {
            fs::write(build_root.join("scratch.tmp"), b"meta-scratch")
                .map_err(|e| PyError::os(&e, build_root))?;
            let slots = btree_slots(self.source)?;
            let requests: Vec<MetadataAsset> = assets
                .iter()
                .map(|a| MetadataAsset {
                    file_hash: a.file_hash,
                    raw_len: a.raw.len() as u32,
                    chunk_count: a.fit.chunks.len() as u32,
                })
                .collect();
            bdp::synthetic_metadata_with_slots(self.source, &slots, &requests)
        }

        fn verify(
            &mut self,
            _source: &Package,
            staged_dir: &Path,
            _assets: std::collections::BTreeMap<u64, Vec<u8>>,
            verify_root: &Path,
        ) -> Result<Value, PyError> {
            fs::create_dir_all(verify_root).map_err(|e| PyError::os(&e, verify_root))?;
            fs::write(verify_root.join("verify.tmp"), b"verify-scratch")
                .map_err(|e| PyError::os(&e, verify_root))?;
            let stage_root = staged_dir.parent().unwrap();
            let leftover_meta = fs::read_dir(stage_root)
                .unwrap()
                .filter_map(|e| e.ok())
                .any(|e| e.file_name().to_string_lossy().contains("_metadata_"));
            self.saw_build_root_removed_before_verify = !leftover_meta;
            if self.fail_verify {
                return Err(runtime("forced native verify failure"));
            }
            Ok(json!({"status": "verified"}))
        }
    }

    #[test]
    fn official_and_synthetic_staging_hardlink_and_cleanup() {
        let base = std::env::temp_dir().join(format!("hokace-stage-test-{}", pyos::random_hex()));
        let pkg_dir = base.join("source").join("99");
        let rep_dir = base.join("replacements");
        let file_hash: u64 = 0x1111_2222_3333_4444;
        build_two_shard_package(&pkg_dir, "99", file_hash, b"hello world original!!");
        fs::create_dir_all(&rep_dir).unwrap();
        fs::write(
            rep_dir.join(format!("{file_hash:016X}.assets")),
            b"hello world replaced!!",
        )
        .unwrap();

        let orig_index = fs::read(pkg_dir.join("99.db")).unwrap();
        let orig_shard0 = fs::read(pkg_dir.join("99_0.db")).unwrap();
        let orig_shard1 = fs::read(pkg_dir.join("99_1.db")).unwrap();

        let source = Package::open(&pkg_dir).unwrap();

        // 1. Official mode success: unmodified shard hard-linked, modified files copied, scratch removed.
        let official_stage = base.join("stage_official_ok");
        let mut builder = StubOfficialBuilder {
            source: &source,
            fail_verify: false,
            saw_build_root_removed_before_verify: false,
        };
        let mut local = None;
        stage(
            &rep_dir,
            &official_stage,
            &source,
            true,
            None,
            &mut local,
            StageMode::Official(&mut builder),
        )
        .unwrap();
        assert!(
            builder.saw_build_root_removed_before_verify,
            "build_root must be dropped before verify runs"
        );
        assert!(same_file_identity(
            &pkg_dir.join("99_1.db"),
            &official_stage.join("99").join("99_1.db")
        ));
        assert!(!same_file_identity(
            &pkg_dir.join("99_0.db"),
            &official_stage.join("99").join("99_0.db")
        ));
        assert!(!same_file_identity(
            &pkg_dir.join("99.db"),
            &official_stage.join("99").join("99.db")
        ));
        assert_eq!(fs::read(pkg_dir.join("99.db")).unwrap(), orig_index);
        assert_eq!(fs::read(pkg_dir.join("99_0.db")).unwrap(), orig_shard0);
        assert_eq!(fs::read(pkg_dir.join("99_1.db")).unwrap(), orig_shard1);
        for entry in fs::read_dir(&official_stage).unwrap().filter_map(|e| e.ok()) {
            let name = entry.file_name().to_string_lossy().into_owned();
            assert!(!name.contains("_metadata_"), "leftover metadata dir: {name}");
            assert!(
                !name.starts_with("native_verify_"),
                "leftover native_verify dir: {name}"
            );
        }

        // 2. Official mode verify error: both metadata and native_verify scratch dirs removed.
        let official_err_stage = base.join("stage_official_err");
        let mut failing_builder = StubOfficialBuilder {
            source: &source,
            fail_verify: true,
            saw_build_root_removed_before_verify: false,
        };
        let mut local = None;
        let err = stage(
            &rep_dir,
            &official_err_stage,
            &source,
            true,
            None,
            &mut local,
            StageMode::Official(&mut failing_builder),
        );
        assert!(err.is_err());
        for entry in fs::read_dir(&official_err_stage)
            .unwrap()
            .filter_map(|e| e.ok())
        {
            let name = entry.file_name().to_string_lossy().into_owned();
            assert!(!name.contains("_metadata_"), "leftover metadata dir: {name}");
            assert!(
                !name.starts_with("native_verify_"),
                "leftover native_verify dir: {name}"
            );
        }

        // 3. Synthetic mode: unmodified shard is copied (not hard-linked), metadata dir removed.
        let synth_stage = base.join("stage_synthetic");
        stage_unity_package(&synth_stage, &rep_dir, &source, true, None).unwrap();
        assert!(!same_file_identity(
            &pkg_dir.join("99_1.db"),
            &synth_stage.join("99").join("99_1.db")
        ));
        for entry in fs::read_dir(&synth_stage).unwrap().filter_map(|e| e.ok()) {
            let name = entry.file_name().to_string_lossy().into_owned();
            assert!(!name.contains("_metadata_"), "leftover metadata dir: {name}");
        }

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn python_hex_follows_int() {
        assert!(python_hex("00ab"));
        assert!(python_hex(" 0x1_f "));
        assert!(!python_hex("xyz"));
        assert!(!python_hex("1__2"));
        assert!(!python_hex(""));
    }

    #[test]
    fn slot_record_layout() {
        let slot = ChunkSlot {
            file_hash: 1,
            chunk_id: 2,
            uncompressed_size: 0,
            compressed_size: 0,
            slot_offset: 0,
            slot_size: 0,
            payload_offset: 0,
            trailer_offset: 0,
            hash1: 0x0102,
            header_flags: 16,
            reserved: 0,
        };
        let bytes = slot_bytes(&slot, b"abc", 9, 7, 100, 64).unwrap();
        assert_eq!(bytes.len(), 64);
        assert_eq!(&bytes[24..28], &7u32.to_le_bytes());
        assert_eq!(&bytes[36..44], &7u64.to_le_bytes());
        assert!(slot_bytes(&slot, &[0; 20], 9, 7, 100, 64).is_err());
    }
}
