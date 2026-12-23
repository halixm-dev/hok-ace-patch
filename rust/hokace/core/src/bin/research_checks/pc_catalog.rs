//! Counterpart to the offline atlas-translation and PC catalog assembly checks in
//! `tools/research/check_pc_catalog.py`.
//!
//! Uses real synthetic QtsVFS packages and synthetic Unity sprite tables (no mocks) to verify
//! `mobile_graphics::dimensions`, `mobile_graphics::label_texture`, `hand_card_titles` banner
//! manifests, `pc_catalog::build` caching/invalidation, S2 lobby moved-atlas drop, ADR-0006
//! missing-table refusal, and ADR-0009 title-atlas refusal/rollback.

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use flate2::Compression;
use flate2::read::MultiGzDecoder;
use flate2::write::GzEncoder;
use hokace_core::card_titles::TITLE_ATLAS;
use hokace_core::hand_card_titles;
use hokace_core::mobile_graphics::{self as mg, LABEL_TEXTURES};
use hokace_core::pc_catalog::{self, BuildRequest};
use hokace_core::pyos;
use hokace_core::qts_insert::{self, CHUNK_SIZE_AT, RAW_LENGTH_AT};
use hokace_core::qts_relocate::{KEYS_PER_PAGE, LEAF_TYPE, PAGE, Shard};
use hokace_core::sprite_table::REGION_SPRITE_ASSETS;
use serde_json::{Map, Value, json};

use super::CheckResult;

const PAGE_BYTES: usize = PAGE as usize;
const CAPACITY: usize = KEYS_PER_PAGE as usize;
const NIL: u32 = u32::MAX;
const TABLE: usize = 0x1a000;
const TABLE_SIZE: u32 = 0x318;
const DATA: u32 = 0x1b000;
const INDEX_KEY_OFFSET: usize = 12;
const LOBBY_ATLAS: u64 = 0xC9F4_9510_F2F6_7402;
const REGION_ATLAS: u64 = 0x13C1_9E4E_4486_B31C;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> io::Result<Self> {
        let path =
            std::env::temp_dir().join(format!("hokace-pc-catalog-check-{}", pyos::random_hex()));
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

fn one_leaf_shard(path: &Path) -> io::Result<()> {
    let mut data = vec![0u8; DATA as usize];
    write_words(&mut data, 0x08, &[DATA, DATA, 0x1000, 0x1000, 0x3000, NIL]);
    write_words(
        &mut data,
        0x30,
        &[TABLE as u32, TABLE_SIZE, TABLE as u32, TABLE_SIZE],
    );
    for offset in [0x1000usize, 0x2000usize] {
        write_words(
            &mut data,
            offset + PAGE_BYTES - 16,
            &[0x1000, NIL, NIL, LEAF_TYPE << 16],
        );
    }
    write_words(&mut data, TABLE, &[0x20, 1, 1, 0, 5, 0x20]);
    write_words(
        &mut data,
        TABLE + 24,
        &[0x1000, 0x1000, 0x2000, NIL, NIL, NIL],
    );
    let _ = CAPACITY;
    fs::write(path, data)
}

fn build_synthetic_package(
    package_dir: &Path,
    package_id: &str,
    assets: &[(u64, &[u8])],
) -> CheckResult<()> {
    fs::create_dir_all(package_dir)?;
    let index_path = package_dir.join(format!("{package_id}.db"));
    let shard_path = package_dir.join(format!("{package_id}_0.db"));
    one_leaf_shard(&index_path)?;
    one_leaf_shard(&shard_path)?;
    let mut index = Shard::open(&index_path)?;
    let mut shard = Shard::open(&shard_path)?;
    let head_size: usize = 60;
    let entry_size: usize = 28 + head_size + 8;

    for (idx, &(file_hash, raw)) in assets.iter().enumerate() {
        let hash1 = 0x1000_0000_0000_0001u64 + idx as u64;
        let payload = qts_insert::encode(raw, 1)?.ok_or("LZ4 encode failed")?;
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
        write_u16(&mut rec, 28 + head_size - 8, 1);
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

/// Build a minimal sprite-table asset containing one valid `Image_123456` sprite rect.
fn synthetic_sprite_table(name: &str, rect: [f32; 4]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(name.len() as u32).to_le_bytes());
    out.extend_from_slice(name.as_bytes());
    while out.len() % 4 != 0 {
        out.push(0);
    }
    for value in rect {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

fn write_catalog_gz(path: &Path, graphics_entries: Vec<Value>) -> CheckResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let payload = serde_json::to_vec(&json!({
        "graphics": graphics_entries,
        "texts": {},
    }))?;
    let file = File::create(path)?;
    let mut encoder = GzEncoder::new(file, Compression::default());
    encoder.write_all(&payload)?;
    encoder.finish()?;
    Ok(())
}

fn read_catalog_gz(path: &Path) -> CheckResult<Value> {
    let file = File::open(path)?;
    let mut raw = String::new();
    MultiGzDecoder::new(BufReader::new(file)).read_to_string(&mut raw)?;
    Ok(serde_json::from_str(&raw)?)
}

fn region_table_for(atlas: u64) -> CheckResult<u64> {
    REGION_SPRITE_ASSETS
        .iter()
        .find(|(a, _)| *a == atlas)
        .map(|(_, table)| *table)
        .ok_or_else(|| format!("no region sprite table for {atlas:016X}").into())
}

struct Fixture {
    game: PathBuf,
    resources: PathBuf,
    supplement: PathBuf,
    work: PathBuf,
}

fn make_fixture(
    base: &Path,
    repo_root: &Path,
    graphics_entries: Vec<Value>,
    pkg19_assets: &[(u64, &[u8])],
) -> CheckResult<Fixture> {
    let game = base.join("game");
    let pkg19 = game
        .join("WXQ_Data")
        .join("Package")
        .join("builtin")
        .join("19");
    build_synthetic_package(&pkg19, "19", pkg19_assets)?;

    let resources = base.join("resources");
    write_catalog_gz(
        &resources.join("catalog").join("catalog.json.gz"),
        graphics_entries,
    )?;
    let supplement = repo_root.join("resources").join("catalog_supplement");
    let work = base.join("work");
    fs::create_dir_all(&work)?;

    Ok(Fixture {
        game,
        resources,
        supplement,
        work,
    })
}

fn test_dimensions_label_texture_and_banner_edits(repo_root: &Path) -> CheckResult<()> {
    let valid: Map<String, Value> = serde_json::from_value(json!({
        "width": "128",
        "height": "64",
        "format": "BC7"
    }))?;
    require(
        mg::dimensions(&valid) == (128, 64, Some("bc7".to_owned())),
        "dimensions valid case mismatch",
    )?;
    let invalid: Map<String, Value> = serde_json::from_value(json!({
        "width": "bad",
        "height": "64",
        "format": "BC7"
    }))?;
    require(
        mg::dimensions(&invalid) == (0, 0, None),
        "dimensions invalid case mismatch",
    )?;

    let catalog_dir = repo_root.join("resources").join("catalog");
    let (tex, (w, h, _)) = LABEL_TEXTURES[0];
    let blank = vec![0u8; w * h * 4];
    let drawn = mg::label_texture(&blank, &format!("{tex:016X}"), &catalog_dir, "rgba32")?
        .ok_or("label_texture returned None for shipped rgba32 label")?;
    require(
        drawn.len() == w * h * 4,
        format!("expected {} bytes, got {}", w * h * 4, drawn.len()),
    )?;

    let astc_banners =
        hand_card_titles::load_card_edits(&catalog_dir).map_err(|e| format!("{e:?}"))?;
    let pc_banners =
        hand_card_titles::load_pc_faction_edits(&catalog_dir).map_err(|e| format!("{e:?}"))?;
    require(
        !astc_banners.is_empty() && !pc_banners.is_empty(),
        "expected non-empty ASTC and PC banner edit manifests",
    )
}

fn test_pc_catalog_caching(scratch: &Path, repo_root: &Path) -> CheckResult<()> {
    let case_dir = scratch.join("caching");
    let atlas_bytes = vec![0u8; 64 * 64];
    let entry = json!({
        "hash": format!("{REGION_ATLAS:016X}"),
        "package": "19",
        "width": 64,
        "height": 64,
        "format": "bc7",
        "payload": format!("{REGION_ATLAS:016X}.blocks"),
        "regions": [],
    });
    let fixture = make_fixture(
        &case_dir,
        repo_root,
        vec![entry],
        &[(REGION_ATLAS, &atlas_bytes)],
    )?;
    let previous = BTreeMap::new();
    let mut noop = |_line: String| Ok(());

    let build_req = |cycle: &'static [u64]| BuildRequest {
        game: &fixture.game,
        resources: &fixture.resources,
        supplement: &fixture.supplement,
        work: &fixture.work,
        version: "1.0.0",
        language: "en",
        previous: &previous,
        cycle_assets: cycle,
        follow_btree: false,
        foreign_base: false,
    };

    let first = pc_catalog::build(&build_req(&[]), &mut noop)?;
    require(!first.cached, "first build should not be cached")?;

    let second = pc_catalog::build(&build_req(&[]), &mut noop)?;
    require(second.cached, "second identical build should be cached")?;

    // Mutate package 19 input bytes -> invalidates cache.
    let mut updated_bytes = vec![0u8; 64 * 64];
    updated_bytes[0] = 1;
    let pkg19 = fixture
        .game
        .join("WXQ_Data")
        .join("Package")
        .join("builtin")
        .join("19");
    build_synthetic_package(&pkg19, "19", &[(REGION_ATLAS, &updated_bytes)])?;
    // Bump mtime past Windows NTFS's ~15.6 ms clock-tick granularity so package_stamps
    // always detects the rewritten shard even when its byte length is unchanged.
    let bumped = SystemTime::now() + Duration::from_secs(2);
    File::options()
        .write(true)
        .open(pkg19.join("19_0.db"))?
        .set_modified(bumped)?;
    let third = pc_catalog::build(&build_req(&[]), &mut noop)?;
    require(!third.cached, "mutated package should invalidate cache")?;

    // Changing cycle_assets also invalidates cache.
    let fourth = pc_catalog::build(&build_req(&[0xDEAD_BEEF]), &mut noop)?;
    require(
        !fourth.cached,
        "changed cycle_assets should invalidate cache",
    )
}

fn test_pc_catalog_moved_atlas_drop(scratch: &Path, repo_root: &Path) -> CheckResult<()> {
    let case_dir = scratch.join("moved_lobby");
    let table_asset = region_table_for(LOBBY_ATLAS)?;
    let lobby_bytes = vec![0u8; 1024 * 512];
    let table_bytes = synthetic_sprite_table("Image_123456", [0.0, 0.0, 4.0, 4.0]);
    let entry = json!({
        "hash": format!("{LOBBY_ATLAS:016X}"),
        "package": "19",
        "width": 1024,
        "height": 512,
        "format": "bc7",
        "payload": format!("{LOBBY_ATLAS:016X}.blocks"),
        "regions": [{"sprite": "OldStartBtn", "box": [0, 0, 4, 4]}],
    });
    let fixture = make_fixture(
        &case_dir,
        repo_root,
        vec![entry],
        &[(LOBBY_ATLAS, &lobby_bytes), (table_asset, &table_bytes)],
    )?;
    let previous = BTreeMap::new();
    let mut noop = |_line: String| Ok(());
    let req = BuildRequest {
        game: &fixture.game,
        resources: &fixture.resources,
        supplement: &fixture.supplement,
        work: &fixture.work,
        version: "1.0.0",
        language: "en",
        previous: &previous,
        cycle_assets: &[],
        follow_btree: false,
        foreign_base: false,
    };

    let stage = pc_catalog::build(&req, &mut noop)?;
    let lobby_name = format!("{LOBBY_ATLAS:016X}");
    require(
        !stage.skipped.contains(&lobby_name),
        "moved S2 lobby atlas should be dropped cleanly, not recorded as skipped",
    )?;
    let staged = read_catalog_gz(&stage.catalog.join("catalog.json.gz"))?;
    let hashes: HashSet<&str> = staged["graphics"]
        .as_array()
        .ok_or("staged graphics missing")?
        .iter()
        .filter_map(|item| item["hash"].as_str())
        .collect();
    require(
        !hashes.contains(lobby_name.as_str()),
        "moved S2 lobby atlas should be absent from staged catalog",
    )
}

fn test_pc_catalog_refusal_never_falls_back_adr0006(
    scratch: &Path,
    repo_root: &Path,
) -> CheckResult<()> {
    let case_dir = scratch.join("refusal_adr0006");
    let atlas_bytes = vec![0u8; 64 * 64];
    let entry = json!({
        "hash": format!("{REGION_ATLAS:016X}"),
        "package": "19",
        "width": 64,
        "height": 64,
        "format": "bc7",
        "payload": format!("{REGION_ATLAS:016X}.blocks"),
        "regions": [{"sprite": "SomeSprite", "box": [0, 0, 4, 4]}],
    });
    // Sprite table intentionally omitted.
    let fixture = make_fixture(
        &case_dir,
        repo_root,
        vec![entry],
        &[(REGION_ATLAS, &atlas_bytes)],
    )?;
    let previous = BTreeMap::new();
    let mut noop = |_line: String| Ok(());
    let req = BuildRequest {
        game: &fixture.game,
        resources: &fixture.resources,
        supplement: &fixture.supplement,
        work: &fixture.work,
        version: "1.0.0",
        language: "en",
        previous: &previous,
        cycle_assets: &[],
        follow_btree: false,
        foreign_base: false,
    };

    let stage = pc_catalog::build(&req, &mut noop)?;
    let name = format!("{REGION_ATLAS:016X}");
    require(
        stage.skipped.contains(&name),
        "regioned atlas without sprite table must be skipped (ADR-0006)",
    )?;
    let staged = read_catalog_gz(&stage.catalog.join("catalog.json.gz"))?;
    let hashes: HashSet<&str> = staged["graphics"]
        .as_array()
        .ok_or("staged graphics missing")?
        .iter()
        .filter_map(|item| item["hash"].as_str())
        .collect();
    require(
        !hashes.contains(name.as_str()),
        "refused regioned atlas must not appear in staged catalog",
    )
}

fn test_pc_catalog_title_relayout_rollback_adr0009(
    scratch: &Path,
    repo_root: &Path,
) -> CheckResult<()> {
    let case_dir = scratch.join("rollback_adr0009");
    let table_asset = region_table_for(TITLE_ATLAS)?;
    let table_bytes = synthetic_sprite_table("Image_123456", [0.0, 0.0, 8.0, 8.0]);
    // TITLE_ATLAS has wrong byte size -> render refuses and no layout asset is staged.
    let fixture = make_fixture(
        &case_dir,
        repo_root,
        Vec::new(),
        &[(TITLE_ATLAS, b"wrong-size"), (table_asset, &table_bytes)],
    )?;
    let previous = BTreeMap::new();
    let mut noop = |_line: String| Ok(());
    let req = BuildRequest {
        game: &fixture.game,
        resources: &fixture.resources,
        supplement: &fixture.supplement,
        work: &fixture.work,
        version: "1.0.0",
        language: "en",
        previous: &previous,
        cycle_assets: &[],
        follow_btree: false,
        foreign_base: false,
    };

    let stage = pc_catalog::build(&req, &mut noop)?;
    let atlas_name = format!("{TITLE_ATLAS:016X}");
    let table_name = format!("{table_asset:016X}");
    require(
        stage.skipped.contains(&atlas_name),
        "wrong-size TITLE_ATLAS must be skipped (ADR-0009)",
    )?;
    require(
        !stage.patched.contains_key(&atlas_name) && !stage.patched.contains_key(&table_name),
        "failed TITLE_ATLAS must not leave patched entries behind",
    )?;
    let staged = read_catalog_gz(&stage.catalog.join("catalog.json.gz"))?;
    require(
        staged["graphics"].as_array().is_some_and(Vec::is_empty),
        "staged graphics should be empty after TITLE_ATLAS refusal",
    )
}

pub fn run(root: &Path) -> CheckResult<u8> {
    let scratch = Scratch::new()?;
    test_dimensions_label_texture_and_banner_edits(root)?;
    test_pc_catalog_caching(&scratch.0, root)?;
    test_pc_catalog_moved_atlas_drop(&scratch.0, root)?;
    test_pc_catalog_refusal_never_falls_back_adr0006(&scratch.0, root)?;
    test_pc_catalog_title_relayout_rollback_adr0009(&scratch.0, root)?;
    println!("check_pc_catalog: 5/5 check groups passed");
    Ok(0)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn check_pc_catalog_passes() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(3)
            .expect("repo root");
        assert_eq!(super::run(root).unwrap(), 0);
    }
}
