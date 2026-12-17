//! Counterpart to the offline QtsVFS package mutation checks in
//! `tools/research/check_package_mutation.py`.
//!
//! Exercises active B-tree leaf scans, LZ4 equal-size collision encoding, Oodle stored framing,
//! `device_extensions::write_assets` relocation + index updates, `qts_insert::add_assets`
//! appending, and `pristine_delta::restore_assets` restoration + check-token refusal.
//! Python-specific `PackageMutator` mock-injection rollback tests and `qts_builder` /
//! `synthetic_metadata_builder` helper tests remain in Python.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use hokace_codecs::lz4;
use hokace_core::asset_fingerprints::{asset_bodies, package_assets};
use hokace_core::device_extensions;
use hokace_core::mobile_graphics;
use hokace_core::pristine_delta::{self, AssetBody, TOKEN_START};
use hokace_core::pyos;
use hokace_core::qts_insert::{self, CHUNK_SIZE_AT, RAW_LENGTH_AT};
use hokace_core::qts_relocate::{
    KEYS_PER_PAGE, LEAF_TYPE, PAGE, Shard, btree_offsets, read_btree_offsets, read_raw,
};
use hokace_core::scan::{self, Package};
use indexmap::IndexMap;
use serde_json::json;
use sha2::{Digest, Sha256};

use super::CheckResult;

const PAGE_BYTES: usize = PAGE as usize;
const CAPACITY: usize = KEYS_PER_PAGE as usize;
const NIL: u32 = u32::MAX;
const TABLE: usize = 0x1a000;
const TABLE_SIZE: u32 = 0x318;
const DATA: u32 = 0x1b000;
const INDEX_KEY_OFFSET: usize = 12;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> io::Result<Self> {
        let path = std::env::temp_dir().join(format!(
            "hokace-package-mutation-check-{}",
            pyos::random_hex()
        ));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn require(ok: bool, message: impl Into<String>) -> CheckResult<()> {
    if !ok {
        return Err(message.into().into());
    }
    Ok(())
}

fn write_words(data: &mut [u8], offset: usize, values: &[u32]) {
    for (bytes, value) in data[offset..].as_chunks_mut::<4>().0.iter_mut().zip(values) {
        bytes.copy_from_slice(&value.to_le_bytes());
    }
}

fn write_u16(data: &mut [u8], offset: usize, value: u16) {
    data[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn write_u32(data: &mut [u8], offset: usize, value: u32) {
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn write_i32(data: &mut [u8], offset: usize, value: i32) {
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn write_u64(data: &mut [u8], offset: usize, value: u64) {
    data[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

fn read_u32(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().expect("4 bytes"))
}

fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn one_leaf_shard(path: &Path, keys: &[u32]) -> io::Result<()> {
    let mut data = vec![0u8; DATA as usize];
    write_words(&mut data, 0x08, &[DATA, DATA, 0x1000, 0x1000, 0x3000, NIL]);
    write_words(
        &mut data,
        0x30,
        &[TABLE as u32, TABLE_SIZE, TABLE as u32, TABLE_SIZE],
    );
    let values = vec![DATA; keys.len()];
    for offset in [0x1000usize, 0x2000usize] {
        write_words(&mut data, offset, keys);
        write_words(&mut data, offset + CAPACITY * 4, &values);
        write_words(
            &mut data,
            offset + PAGE_BYTES - 16,
            &[0x1000, NIL, NIL, (LEAF_TYPE << 16) | keys.len() as u32],
        );
    }
    write_words(&mut data, TABLE, &[0x20, 1, 1, 0, 5, 0x20]);
    write_words(
        &mut data,
        TABLE + 24,
        &[0x1000, 0x1000, 0x2000, NIL, NIL, NIL],
    );
    fs::write(path, data)
}

fn build_synthetic_package(
    package_dir: &Path,
    package_id: &str,
    assets: &[(u64, u64, u16, &[u8])],
) -> CheckResult<()> {
    fs::create_dir_all(package_dir)?;
    let index_path = package_dir.join(format!("{package_id}.db"));
    let shard_path = package_dir.join(format!("{package_id}_0.db"));
    one_leaf_shard(&index_path, &[])?;
    one_leaf_shard(&shard_path, &[])?;
    let mut index = Shard::open(&index_path)?;
    let mut shard = Shard::open(&shard_path)?;
    let head_size: usize = 60;
    let entry_size: usize = 28 + head_size + 8;

    for &(file_hash, hash1, compression, raw) in assets {
        let payload = qts_insert::encode(raw, compression)?
            .ok_or("unsupported compression in synthetic fixture")?;
        let trailer = (32 + payload.len() + 3) & !3;
        let mut slot_buf = vec![0u8; trailer + 16];
        write_u32(&mut slot_buf, 0, 0);
        write_i32(&mut slot_buf, 4, -1);
        write_u32(&mut slot_buf, 8, (trailer + 16) as u32);
        write_u64(&mut slot_buf, 12, hash1);
        write_u32(&mut slot_buf, 20, 16);
        write_u32(&mut slot_buf, 24, (payload.len() + 4) as u32);
        write_u32(&mut slot_buf, 28, raw.len() as u32);
        slot_buf[32..32 + payload.len()].copy_from_slice(&payload);
        write_u64(&mut slot_buf, trailer, file_hash);
        write_u32(&mut slot_buf, trailer + 8, 0);
        write_u32(&mut slot_buf, trailer + 12, 0);
        shard.append_record(&slot_buf, (hash1 & 0xFFFF_FFFF) as u32)?;

        let mut rec = vec![0u8; entry_size];
        write_u32(&mut rec, 0, 0);
        write_i32(&mut rec, 4, -1);
        write_u32(&mut rec, 8, entry_size as u32);
        write_u64(&mut rec, 12, hash1);
        write_u32(&mut rec, 24, head_size as u32);
        write_u16(&mut rec, 28 + head_size - 8, compression);
        write_u64(&mut rec, 28 + head_size, file_hash);
        write_u32(&mut rec, RAW_LENGTH_AT, raw.len() as u32);
        write_u32(&mut rec, head_size + CHUNK_SIZE_AT, raw.len() as u32);
        let key = read_u32(&rec, INDEX_KEY_OFFSET);
        index.append_record(&rec, key)?;
    }
    shard.save()?;
    index.save()?;
    Ok(())
}

fn test_active_btree_leaf_scans(root: &Path) -> CheckResult<()> {
    let shard_path = root.join("1_0.db");
    one_leaf_shard(&shard_path, &[0x1111_1111, 0x2222_2222])?;
    // Corrupt spare page (0x2000) to prove active scanning reads 0x1000 only.
    let mut raw = fs::read(&shard_path)?;
    write_u32(&mut raw, 0x2000 + PAGE_BYTES - 4, 0);
    fs::write(&shard_path, &raw)?;

    let offsets = read_btree_offsets(&shard_path)?;
    require(
        offsets.len() == 2
            && offsets.get(&0x1111_1111) == Some(&vec![DATA])
            && offsets.get(&0x2222_2222) == Some(&vec![DATA]),
        format!("read_btree_offsets mismatch: {offsets:?}"),
    )?;
    let shard = Shard::open(&shard_path)?;
    let shard_offsets = btree_offsets(&shard)?;
    require(
        shard_offsets.len() == 2
            && shard_offsets.get(&0x1111_1111) == Some(&HashSet::from([DATA]))
            && shard_offsets.get(&0x2222_2222) == Some(&HashSet::from([DATA])),
        "btree_offsets mismatch",
    )?;

    // Zero active leaf tail type -> must fail with RuntimeError.
    let empty_path = root.join("empty_0.db");
    one_leaf_shard(&empty_path, &[0x1111_1111])?;
    let mut empty_raw = fs::read(&empty_path)?;
    write_u32(&mut empty_raw, 0x1000 + PAGE_BYTES - 4, 0);
    fs::write(&empty_path, &empty_raw)?;
    match read_btree_offsets(&empty_path) {
        Err(err) if err.class == "RuntimeError" => {}
        other => {
            return Err(
                format!("expected RuntimeError from read_btree_offsets, got {other:?}").into(),
            );
        }
    }
    match Shard::open(&empty_path) {
        Err(err) if err.class == "RuntimeError" => Ok(()),
        other => Err(format!("expected RuntimeError from Shard::open, got {other:?}").into()),
    }
}

fn test_chunk_encoding() -> CheckResult<()> {
    for (zeroes, tail) in [(5usize, 8u8), (6, 15)] {
        let mut piece = vec![0u8; zeroes];
        piece.extend(1..=tail);
        let compressed = lz4::compress_hc12(&piece).map_err(|e| format!("{e:?}"))?;
        require(
            compressed.len() == piece.len(),
            format!("fixture ({zeroes}, {tail}) did not collide in LZ4 size"),
        )?;
        let payload =
            qts_insert::encode(&piece, 1)?.ok_or("encode returned None for LZ4 collision")?;
        require(
            payload.len() != piece.len(),
            "encoded LZ4 collision still equals uncompressed size",
        )?;
        let decoded = lz4::decompress(&payload, piece.len()).map_err(|e| format!("{e:?}"))?;
        require(decoded == piece, "LZ4 collision round-trip mismatch")?;
    }

    let oodle_piece = b"Hello Oodle stored framing!".repeat(10);
    let oodle_payload =
        qts_insert::encode(&oodle_piece, 4)?.ok_or("encode returned None for Oodle stored")?;
    require(
        oodle_payload.starts_with(b"\xcc\x0c"),
        "Oodle stored framing missing 0xCC 0x0C header",
    )?;
    let oodle_decoded = mobile_graphics::oodle_decompress(&oodle_payload, oodle_piece.len())?;
    require(
        oodle_decoded == oodle_piece,
        "Oodle stored round-trip mismatch",
    )?;

    require(
        qts_insert::encode(b"abc", 99)?.is_none(),
        "unsupported compression should return None",
    )
}

fn test_relocate_lz4_collision_via_write_assets(root: &Path) -> CheckResult<()> {
    let pkg_dir = root.join("relocate").join("1");
    let file_hash = 0xAABB_CCDD_EEFF_0011;
    let hash1 = 0x1122_3344_5566_7788;
    let initial = b"initial lz4 content ".repeat(4);
    let mut collision = vec![0u8; 5];
    collision.extend(1u8..=8u8);
    require(
        lz4::compress_hc12(&collision)
            .map_err(|e| format!("{e:?}"))?
            .len()
            == collision.len(),
        "collision fixture did not collide",
    )?;

    build_synthetic_package(&pkg_dir, "1", &[(file_hash, hash1, 1, &initial)])?;
    let (written, refused) =
        device_extensions::write_assets(&pkg_dir, &[(file_hash, collision.clone())])?;
    require(
        written == vec![format!("{file_hash:016X}")] && refused.is_empty(),
        format!("unexpected write_assets result: written={written:?}, refused={refused:?}"),
    )?;

    let reopened = Package::open(&pkg_dir)?;
    let slots = scan::build_slot_map(&reopened, &mut Vec::new())?;
    require(
        read_raw(&reopened, &slots, file_hash)?.as_deref() == Some(collision.as_slice()),
        "relocated LZ4 collision read-back mismatch",
    )?;
    let entry = reopened
        .entries
        .get(&file_hash)
        .ok_or("missing relocated entry")?;
    require(
        entry.chunk_size as usize == initial.len(),
        format!(
            "expected chunk_size={}, got {}",
            initial.len(),
            entry.chunk_size
        ),
    )?;
    let index_bytes = fs::read(&reopened.index_path)?;
    let raw_len = read_u32(&index_bytes, entry.entry_offset as usize + RAW_LENGTH_AT);
    require(
        raw_len as usize == collision.len(),
        format!("expected raw_len={}, got {raw_len}", collision.len()),
    )
}

fn test_append_lz4_collision_via_qts_insert(root: &Path) -> CheckResult<()> {
    let target_dir = root.join("insert_target").join("1");
    let source_dir = root.join("insert_source").join("1");
    let existing_hash = 0x1000_0000_0000_0001;
    let existing_raw = b"existing asset payload ".repeat(3);
    let prime_hash = 0x2000_0000_0000_0002;
    let prime_orig = b"prime original bytes ".repeat(2);
    let mut collision = vec![0u8; 6];
    collision.extend(1u8..=15u8);
    require(
        lz4::compress_hc12(&collision)
            .map_err(|e| format!("{e:?}"))?
            .len()
            == collision.len(),
        "collision fixture (6, 15) did not collide",
    )?;

    build_synthetic_package(
        &target_dir,
        "1",
        &[(existing_hash, 0x1111_2222, 1, &existing_raw)],
    )?;
    build_synthetic_package(
        &source_dir,
        "1",
        &[(prime_hash, 0x3333_4444, 1, &prime_orig)],
    )?;

    let source = Package::open(&source_dir)?;
    let source_slots = scan::build_slot_map(&source, &mut Vec::new())?;
    let mut logs = Vec::new();
    let written = qts_insert::add_assets(
        "1",
        &target_dir,
        &[(prime_hash, collision.clone())],
        &source,
        Some(&source_slots),
        &mut |line| logs.push(line),
    )?;
    require(
        written == vec![format!("{prime_hash:016X}")],
        format!("unexpected add_assets result: {written:?}"),
    )?;

    let reopened = Package::open(&target_dir)?;
    let reopened_slots = scan::build_slot_map(&reopened, &mut Vec::new())?;
    require(
        read_raw(&reopened, &reopened_slots, existing_hash)?.as_deref()
            == Some(existing_raw.as_slice()),
        "existing asset read-back mismatch after append",
    )?;
    require(
        read_raw(&reopened, &reopened_slots, prime_hash)?.as_deref() == Some(collision.as_slice()),
        "appended LZ4 collision asset read-back mismatch",
    )
}

fn test_restore_assets_and_rejects_bad_token(root: &Path) -> CheckResult<()> {
    let pkg_dir = root.join("restore").join("1");
    let file_hash = 0xAABB_CCDD_EEFF_0033;
    let name = format!("{file_hash:016X}");
    let pristine_raw = b"pristine payload bytes ".repeat(4);
    let staged_raw = b"staged translated bytes ".repeat(5);
    build_synthetic_package(&pkg_dir, "1", &[(file_hash, 0x1122_3344, 1, &pristine_raw)])?;

    let wanted = HashSet::from([name.clone()]);
    let pristine_sha = sha256_hex(&pristine_raw);
    let staged_sha = sha256_hex(&staged_raw);
    let pristine_body = asset_bodies(&pkg_dir, &wanted)?
        .shift_remove(&name)
        .ok_or("missing pristine asset body")?;
    let pristine_chunks = pristine_body.2.clone();

    let mut recorded = IndexMap::new();
    recorded.insert(name.clone(), (json!(pristine_sha), json!(staged_sha)));
    let mut bodies = IndexMap::new();
    bodies.insert(
        name.clone(),
        AssetBody {
            record: pristine_body.0,
            head_size: i64::from(pristine_body.1),
            chunks: pristine_body
                .2
                .into_iter()
                .map(|(raw_size, payload)| (u64::from(raw_size), payload))
                .collect(),
        },
    );

    // Stage in place.
    device_extensions::write_assets(&pkg_dir, &[(file_hash, staged_raw.clone())])?;
    let after_stage = package_assets(&pkg_dir, Some(&wanted))?;
    require(
        after_stage.get(&name).and_then(|v| v.as_deref()) == Some(staged_sha.as_str()),
        "staged asset hash mismatch before restore",
    )?;

    // Restore back to pristine.
    let restored = pristine_delta::restore_assets(&pkg_dir, &recorded, &bodies)?;
    require(
        restored == vec![name.clone()],
        format!("unexpected restored list: {restored:?}"),
    )?;
    let after_restore = package_assets(&pkg_dir, Some(&wanted))?;
    require(
        after_restore.get(&name).and_then(|v| v.as_deref()) == Some(pristine_sha.as_str()),
        "restored asset hash mismatch",
    )?;
    let restored_chunks = asset_bodies(&pkg_dir, &wanted)?
        .shift_remove(&name)
        .ok_or("missing restored asset body")?
        .2;
    require(
        restored_chunks == pristine_chunks,
        "restored stored chunks do not match pristine chunks",
    )?;

    // Corrupt check token in staged index -> DeltaError.
    device_extensions::write_assets(&pkg_dir, &[(file_hash, staged_raw)])?;
    let idx_path = pkg_dir.join("1.db");
    let mut idx_bytes = fs::read(&idx_path)?;
    let entry_offset = Package::open(&pkg_dir)?
        .entries
        .get(&file_hash)
        .ok_or("missing entry for token corruption")?
        .entry_offset as usize;
    idx_bytes[entry_offset + TOKEN_START] ^= 0xFF;
    fs::write(&idx_path, &idx_bytes)?;

    match pristine_delta::restore_assets(&pkg_dir, &recorded, &bodies) {
        Err(err) if err.class == "DeltaError" => Ok(()),
        other => Err(format!("expected DeltaError on corrupted check token, got {other:?}").into()),
    }
}

fn test_native_card_dictionary_keys_and_write_assets(root: &Path) -> CheckResult<()> {
    for (hash, keys) in [
        (
            0x35BD8168FDC2341Au64,
            &[
                0x04FEB226B0FE5C21u64,
                0x87225F5F894478E7,
                0x5F4EB4A220C6901F,
                0x1649460F4600EF49,
            ][..],
        ),
        (
            0xB91D26C481D7BB36,
            &[
                0xCB9F55D176911B14,
                0x5226FA92F2F4493E,
                0x47161E54AA8A00CC,
                0x8AC5578A4A4E053C,
            ][..],
        ),
        (
            0x698442F23DAD9CE0,
            &[0x29FBB481389EB63F, 0xF67A31E3794EECBC][..],
        ),
    ] {
        require(
            device_extensions::native_keys(hash) == Some(keys),
            format!("missing or wrong native chunk keys for {hash:016X}"),
        )?;
    }
    require(
        device_extensions::NATIVE_CHUNK_KEYS.len() == 14,
        format!(
            "expected 14 native chunk key tables, got {}",
            device_extensions::NATIVE_CHUNK_KEYS.len()
        ),
    )?;

    let pkg_dir = root.join("native_write").join("1");
    let file_hash = 0x698442F23DAD9CE0u64;
    let source_raw = vec![0u8; 307_200];
    build_synthetic_package(
        &pkg_dir,
        "1",
        &[(file_hash, 0x29FBB481389EB63F, 1, &source_raw)],
    )?;
    let grown = vec![b'x'; 307_205];
    let (written, refused) =
        device_extensions::write_assets(&pkg_dir, &[(file_hash, grown.clone())])?;
    require(
        written == vec![format!("{file_hash:016X}")] && refused.is_empty(),
        format!(
            "unexpected native write_assets result: written={written:?}, refused={refused:?}"
        ),
    )?;
    let reopened = Package::open(&pkg_dir)?;
    let slots = scan::build_slot_map(&reopened, &mut Vec::new())?;
    require(
        read_raw(&reopened, &slots, file_hash)?.as_deref() == Some(grown.as_slice()),
        "native write_assets read-back mismatch",
    )?;
    let entry = reopened
        .entries
        .get(&file_hash)
        .ok_or("missing native write_assets entry")?;
    require(
        u64::from(entry.chunk_size) == device_extensions::NATIVE_CHUNK_SIZE,
        format!(
            "expected native chunk_size=307200, got {}",
            entry.chunk_size
        ),
    )?;
    let keys: Vec<u64> = slots
        .get(&file_hash)
        .ok_or("missing native write_assets slots")?
        .values()
        .map(|slot| slot.slot.hash1)
        .collect();
    require(
        keys == vec![0x29FBB481389EB63F, 0xF67A31E3794EECBC],
        format!("unexpected native write_assets slot keys: {keys:?}"),
    )
}

fn test_native_card_dictionary_chunks_via_qts_insert(root: &Path) -> CheckResult<()> {
    let target_dir = root.join("native_insert_target").join("1");
    let source_dir = root.join("native_insert_source").join("1");
    let existing_hash = 0x1000_0000_0000_0003u64;
    let existing_raw = b"existing native payload ".repeat(3);
    let prime_hash = 0x698442F23DAD9CE0u64;
    let source_raw = vec![0u8; 307_200];
    let grown = vec![b'y'; 307_210];
    build_synthetic_package(
        &target_dir,
        "1",
        &[(existing_hash, 0x1111_2222, 1, &existing_raw)],
    )?;
    build_synthetic_package(
        &source_dir,
        "1",
        &[(prime_hash, 0x29FBB481389EB63F, 1, &source_raw)],
    )?;

    let source = Package::open(&source_dir)?;
    let source_slots = scan::build_slot_map(&source, &mut Vec::new())?;
    let mut logs = Vec::new();
    let written = qts_insert::add_assets(
        "1",
        &target_dir,
        &[(prime_hash, grown.clone())],
        &source,
        Some(&source_slots),
        &mut |line| logs.push(line),
    )?;
    require(
        written == vec![format!("{prime_hash:016X}")],
        format!("unexpected native add_assets result: {written:?}"),
    )?;

    let reopened = Package::open(&target_dir)?;
    let reopened_slots = scan::build_slot_map(&reopened, &mut Vec::new())?;
    require(
        read_raw(&reopened, &reopened_slots, existing_hash)?.as_deref()
            == Some(existing_raw.as_slice()),
        "existing asset read-back mismatch after native append",
    )?;
    require(
        read_raw(&reopened, &reopened_slots, prime_hash)?.as_deref() == Some(grown.as_slice()),
        "native appended asset read-back mismatch",
    )?;
    let entry = reopened
        .entries
        .get(&prime_hash)
        .ok_or("missing appended native entry")?;
    require(
        u64::from(entry.chunk_size) == device_extensions::NATIVE_CHUNK_SIZE,
        format!(
            "expected native appended chunk_size=307200, got {}",
            entry.chunk_size
        ),
    )?;
    let keys: Vec<u64> = reopened_slots
        .get(&prime_hash)
        .ok_or("missing appended native slots")?
        .values()
        .map(|slot| slot.slot.hash1)
        .collect();
    require(
        keys == vec![0x29FBB481389EB63F, 0xF67A31E3794EECBC],
        format!("unexpected native appended slot keys: {keys:?}"),
    )?;

    let mut refused_logs = Vec::new();
    let refused_written = qts_insert::add_assets(
        "1",
        &target_dir,
        &[(prime_hash, vec![b'z'; 614_405])],
        &source,
        Some(&source_slots),
        &mut |line| refused_logs.push(line),
    )?;
    require(
        refused_written.is_empty()
            && refused_logs
                == vec![format!(
                    "package 1: 0 translated assets added from the APK; 1 could not be encoded and stay in Chinese ({prime_hash:016X})"
                )],
        format!(
            "unexpected native refusal result: written={refused_written:?}, logs={refused_logs:?}"
        ),
    )?;
    let still = Package::open(&target_dir)?;
    let still_slots = scan::build_slot_map(&still, &mut Vec::new())?;
    require(
        read_raw(&still, &still_slots, prime_hash)?.as_deref() == Some(grown.as_slice()),
        "native appended asset changed after refused oversized append",
    )
}

pub fn run() -> CheckResult<u8> {
    let scratch = Scratch::new()?;
    test_active_btree_leaf_scans(&scratch.0)?;
    test_chunk_encoding()?;
    test_relocate_lz4_collision_via_write_assets(&scratch.0)?;
    test_append_lz4_collision_via_qts_insert(&scratch.0)?;
    test_restore_assets_and_rejects_bad_token(&scratch.0)?;
    test_native_card_dictionary_keys_and_write_assets(&scratch.0)?;
    test_native_card_dictionary_chunks_via_qts_insert(&scratch.0)?;
    println!("check_package_mutation: 7/7 check groups passed");
    Ok(0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn check_package_mutation_passes() {
        assert_eq!(super::run().unwrap(), 0);
    }
}
