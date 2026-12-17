//! `tools/qts_insert.py`: add assets to an existing single-shard QtsVFS package in place, copying
//! each record and its slots' keys from a package that already carries the asset.
//!
//! Held to `rust/harness/relocate_tap.py --insert`. Errors keep Python's class and text: a missing
//! entry or chunk is `KeyError`, a tree that cannot take the key is `TreeFull`, and a read-back that
//! differs is `RuntimeError`.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use crate::device_extensions::{NATIVE_CHUNK_SIZE, native_keys, native_slots};
use crate::qts_relocate::{Shard, chunk_size_for, read_raw};
use crate::scan::{self, Package, PyError, Slot};

/// Where the raw length sits in an index record, and the chunk size's place after the head.
pub const RAW_LENGTH_AT: usize = 28 + 16;
pub const CHUNK_SIZE_AT: usize = 24;

type SlotMap = HashMap<u64, BTreeMap<u32, Slot>>;

/// `_encode(piece, compression)`: the piece in its entry's framing, or None when it cannot be written.
pub fn encode(piece: &[u8], compression: u16) -> Result<Option<Vec<u8>>, PyError> {
    match compression {
        1 => {
            let payload = hokace_codecs::lz4::compress_hc12(piece)
                .map_err(|error| PyError::new("LZ4BlockError", error.to_string()))?;
            if payload.len() != piece.len() {
                return Ok(Some(payload));
            }
            // Equal sizes signal a stored chunk. Emit a final sequence with only literals.
            let length = piece.len();
            let mut block = vec![(length.min(15) as u8) << 4];
            if length >= 15 {
                let extra = length - 15;
                block.extend(std::iter::repeat_n(255, extra / 255));
                block.push((extra % 255) as u8);
            }
            block.extend_from_slice(piece);
            Ok(Some(block))
        }
        4 => Ok(Some(hokace_oodle::encode_stored(piece))),
        _ => Ok(None),
    }
}

fn pack_u32(record: &mut [u8], at: usize, value: u64) -> Result<(), PyError> {
    let value = u32::try_from(value)
        .map_err(|_| PyError::new("error", "'I' format requires 0 <= number <= 4294967295"))?;
    if at + 4 > record.len() {
        return Err(PyError::new(
            "error",
            format!(
                "pack_into requires a buffer of at least {} bytes for packing 4 bytes at offset {at} \
                 (actual buffer size is {})",
                at + 4,
                record.len()
            ),
        ));
    }
    record[at..at + 4].copy_from_slice(&value.to_le_bytes());
    Ok(())
}

/// `add_assets(package_id, target, assets, source, log, source_slots=...)`: returns the names
/// (16 hex digits) of the assets written.
pub fn add_assets(
    package_id: &str,
    target: &Path,
    assets: &[(u64, Vec<u8>)],
    source: &Package,
    source_slots: Option<&SlotMap>,
    log: &mut dyn FnMut(String),
) -> Result<Vec<String>, PyError> {
    let scanned;
    let source_slots = match source_slots {
        Some(slots) => slots,
        None => {
            scanned = scan::build_slot_map(source, &mut Vec::new())?;
            &scanned
        }
    };
    let source_index = std::fs::read(&source.index_path)
        .map_err(|error| PyError::os(&error, &source.index_path))?;
    let mut index = Shard::open(&target.join(format!("{package_id}.db")))?;
    let mut shard = Shard::open(&target.join(format!("{package_id}_0.db")))?;
    let mut written = Vec::new();
    let mut refused = Vec::new();
    for (file_hash, raw) in assets {
        let entry = source
            .entries
            .get(file_hash)
            .ok_or_else(|| PyError::new("KeyError", file_hash.to_string()))?;
        let original = source_slots
            .get(file_hash)
            .ok_or_else(|| PyError::new("KeyError", file_hash.to_string()))?;
        let mut chunk_size = chunk_size_for(
            raw.len() as u64,
            entry.chunk_size.into(),
            original.len() as u64,
        )?;
        let mut measured = None;
        if native_keys(*file_hash).is_some()
            && raw.len() as u64 > NATIVE_CHUNK_SIZE * original.len() as u64
        {
            let Some(templates) =
                native_slots(*file_hash, entry.compression, original, raw.len() as u64)
            else {
                refused.push(format!("{file_hash:016X}"));
                continue;
            };
            measured = Some(
                templates
                    .into_iter()
                    .map(|(chunk_id, (shard_path, slot))| (chunk_id, Slot { shard_path, slot }))
                    .collect::<BTreeMap<u32, Slot>>(),
            );
            chunk_size = Some(NATIVE_CHUNK_SIZE);
        }
        let slots = measured.as_ref().unwrap_or(original);
        let mut encoded = Vec::new();
        if let Some(chunk_size) = chunk_size {
            for (chunk_id, piece) in raw.chunks(chunk_size as usize).enumerate() {
                let Some(payload) = encode(piece, entry.compression)? else {
                    break;
                };
                encoded.push((chunk_id as u32, piece, payload));
            }
        }
        if encoded.len() != slots.len() {
            refused.push(format!("{file_hash:016X}"));
            continue;
        }
        for (chunk_id, piece, payload) in &encoded {
            let slot = slots
                .get(chunk_id)
                .ok_or_else(|| PyError::new("KeyError", chunk_id.to_string()))?;
            shard.append_slot(&slot.slot, payload, piece.len() as u32, None)?;
        }
        let start = (entry.entry_offset as usize).min(source_index.len());
        let end = (start + entry.entry_size as usize).min(source_index.len());
        let mut record = source_index[start..end].to_vec();
        pack_u32(&mut record, RAW_LENGTH_AT, raw.len() as u64)?;
        pack_u32(
            &mut record,
            entry.head_size as usize + CHUNK_SIZE_AT,
            chunk_size.unwrap_or_default(),
        )?;
        let key = record
            .get(12..16)
            .map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
            .ok_or_else(|| {
                PyError::new(
                    "error",
                    format!(
                        "unpack_from requires a buffer of at least 16 bytes for unpacking 4 bytes \
                         at offset 12 (actual buffer size is {})",
                        record.len()
                    ),
                )
            })?;
        index.append_record(&record, key)?;
        written.push(format!("{file_hash:016X}"));
    }
    shard.save()?;
    index.save()?;

    let staged = Package::open(target)?;
    let slots = scan::build_slot_map(&staged, &mut Vec::new())?;
    for (file_hash, raw) in assets {
        if written.contains(&format!("{file_hash:016X}"))
            && read_raw(&staged, &slots, *file_hash)?.as_deref() != Some(raw.as_slice())
        {
            return Err(PyError::new(
                "RuntimeError",
                format!("package {package_id}: read-back differs for {file_hash:016X}"),
            ));
        }
    }
    let mut message = format!(
        "package {package_id}: {} translated assets added from the APK",
        written.len()
    );
    if !refused.is_empty() {
        message += &format!(
            "; {} could not be encoded and stay in Chinese ({})",
            refused.len(),
            refused.join(", ")
        );
    }
    log(message);
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::encode;
    use hokace_codecs::lz4::{compress_hc12, decompress};

    #[test]
    fn lz4_size_collision_round_trips_as_a_compressed_chunk() {
        for (zeroes, tail) in [(5, 8), (6, 15)] {
            let mut piece = vec![0; zeroes];
            piece.extend(1..=tail);
            assert_eq!(compress_hc12(&piece).unwrap().len(), piece.len());
            let block = encode(&piece, 1).unwrap().unwrap();
            assert!(block.len() > piece.len());
            assert_eq!(decompress(&block, piece.len()).unwrap(), piece);
        }
    }
}
