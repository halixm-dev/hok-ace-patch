//! Check the S2 Lua hooks and the game scripts they go into.
//!
//! With a pristine package 10, rewrites its 22 S2 Lua 5.4 scripts via `extra_text::rewrite_script`, checks
//! that the rewrite is idempotent and refuses other builds, and walks the result's prototypes. Each changed
//! method then runs in a stock Lua 5.4 VM against a mock of the game APIs it reaches (`lua/mocks/`); the
//! game's opcodes are one above stock, so test bytecode is translated by `-1`.
//!
//! `--emit-hooks` prints the hook entries after checking them against their sources (`hooks.rs`), and
//! `--write-extra-text` stores freshly compiled hooks. `cargo test` checks the stored hooks too.

mod hooks;
mod vm;

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hokace_core::catalog::CatalogData;
use hokace_core::extra_text;
use hokace_core::qts_relocate::read_raw;
use hokace_core::scan::{self, Package};
use serde_json::{Map, Value, json};

use crate::hooks::Hooks;
use crate::vm::Vm;

type Check<T> = Result<T, Box<dyn Error>>;

const FILTER: u64 = 0x9BD3_0F0D_F58B_1FBF;
const RANK: u64 = 0x6CB5_05C6_5531_41B4;
const CAMP_ITEM: u64 = 0xA7D0_0B2D_657B_B71F;
const CAMP_BAR: u64 = 0x6788_10D3_1DBD_5621;
const TOP_CAMP_ITEM: u64 = 0x32C3_7B66_D330_7774;
const PREFAB: u64 = 0x3482_BF89_614B_5ABB;
const ATLAS_EFFECT: u64 = 0xCC7A_D272_A50A_9960;
const ATLAS_HERO: u64 = 0x6B99_C795_FDFF_E9A7;
const ATLAS_EQUIPMENT: u64 = 0xA700_A9BD_1290_CE8F;
const ATLAS_TALENT: u64 = 0xF92D_42C3_0E9F_AC31;
const LOBBY_BTN: u64 = 0xEFB6_33FD_63FC_35CF;
const LORD_LIST: u64 = 0x428A_F248_1FE3_5A3A;
const MAIN_MENU: u64 = 0xD752_489A_B26C_EFC8;
const CAREER: u64 = 0x3142_86AA_90A6_0098;
const CAREER_STAT: u64 = 0xC08C_09E3_2934_B2D1;
const CAREER_RANK: u64 = 0xAD58_510A_B6BA_18D8;
const PRIVILEGE: u64 = 0x8972_9889_DF8F_CE3B;
const LORD_DETAIL: u64 = 0x3EF1_BE08_6B77_011A;
const HERO_DETAIL: u64 = 0x6D67_44A2_20C5_3F50;
const HERO_DETAIL_PAGE: u64 = 0xFEC4_D3A0_7AE3_4A12;
const ATLAS_TABS: u64 = 0xFE5A_2BCA_CD86_4638;
const ATLAS_CARD_INFO: u64 = 0x5471_D39F_4D90_63ED;

const ATLAS_ITEMS: [u64; 4] = [ATLAS_EFFECT, ATLAS_HERO, ATLAS_EQUIPMENT, ATLAS_TALENT];

/// A mock's file name and source.
type Mock = (&'static str, &'static str);

macro_rules! mock {
    ($name:literal) => {
        ($name, include_str!(concat!("../lua/mocks/", $name)))
    };
}

struct MethodSpec {
    asset: u64,
    paths: &'static [&'static [usize]],
    mock: Mock,
}

const METHODS: &[MethodSpec] = &[
    MethodSpec {
        asset: CAMP_ITEM,
        paths: &[&[5]],
        mock: mock!("camp_item.lua"),
    },
    MethodSpec {
        asset: CAMP_BAR,
        paths: &[&[1, 0]],
        mock: mock!("camp_bar.lua"),
    },
    MethodSpec {
        asset: TOP_CAMP_ITEM,
        paths: &[&[5]],
        mock: mock!("top_camp_item.lua"),
    },
    MethodSpec {
        asset: PREFAB,
        paths: &[&[8]],
        mock: mock!("prefab.lua"),
    },
    MethodSpec {
        asset: FILTER,
        paths: &[&[2]],
        mock: mock!("filter.lua"),
    },
    MethodSpec {
        asset: RANK,
        paths: &[&[32], &[34]],
        mock: mock!("rank.lua"),
    },
    MethodSpec {
        asset: ATLAS_EFFECT,
        paths: &[&[6]],
        mock: mock!("atlas_items.lua"),
    },
    MethodSpec {
        asset: ATLAS_HERO,
        paths: &[&[5]],
        mock: mock!("atlas_items.lua"),
    },
    MethodSpec {
        asset: ATLAS_EQUIPMENT,
        paths: &[&[6]],
        mock: mock!("atlas_items.lua"),
    },
    MethodSpec {
        asset: ATLAS_TALENT,
        paths: &[&[5]],
        mock: mock!("atlas_items.lua"),
    },
    MethodSpec {
        asset: LOBBY_BTN,
        paths: &[&[6]],
        mock: mock!("lobby_btn.lua"),
    },
    MethodSpec {
        asset: LORD_LIST,
        paths: &[&[1]],
        mock: mock!("lord_list.lua"),
    },
    MethodSpec {
        asset: MAIN_MENU,
        paths: &[&[6]],
        mock: mock!("main_menu.lua"),
    },
    MethodSpec {
        asset: CAREER,
        paths: &[&[63]],
        mock: mock!("career.lua"),
    },
    MethodSpec {
        asset: CAREER_STAT,
        paths: &[&[5]],
        mock: mock!("career_stat.lua"),
    },
    MethodSpec {
        asset: CAREER_RANK,
        paths: &[&[8], &[26]],
        mock: mock!("career_rank.lua"),
    },
    MethodSpec {
        asset: PRIVILEGE,
        paths: &[&[6]],
        mock: mock!("privilege.lua"),
    },
    MethodSpec {
        asset: LORD_DETAIL,
        paths: &[&[9]],
        mock: mock!("lord_detail.lua"),
    },
    MethodSpec {
        asset: HERO_DETAIL,
        paths: &[&[5]],
        mock: mock!("hero_role.lua"),
    },
    MethodSpec {
        asset: HERO_DETAIL_PAGE,
        paths: &[&[9]],
        mock: mock!("hero_role.lua"),
    },
    MethodSpec {
        asset: ATLAS_TABS,
        paths: &[&[15]],
        mock: mock!("atlas_tabs.lua"),
    },
    MethodSpec {
        asset: ATLAS_CARD_INFO,
        paths: &[&[5]],
        mock: mock!("atlas_card_info.lua"),
    },
];

/// Walks Lua 5.4 prototype boundaries and translates opcodes between the game's build and stock.
struct LuaReader {
    raw: Vec<u8>,
    pos: usize,
    opcode_delta: i32,
    ranges: BTreeMap<Vec<usize>, (usize, usize, usize, usize)>,
}

impl LuaReader {
    fn read(raw: &[u8], opcode_delta: i32) -> Check<Self> {
        if raw.len() < 32 || !raw.starts_with(b"\x1bLua") {
            return Err("invalid Lua 5.4 chunk header".into());
        }
        let mut reader = Self {
            raw: raw.to_vec(),
            pos: 32, // Lua 5.4 header plus the main closure's upvalue count
            opcode_delta,
            ranges: BTreeMap::new(),
        };
        reader.prototype(&[])?;
        if reader.pos != reader.raw.len() {
            return Err(format!(
                "trailing bytes after root prototype: pos={} len={}",
                reader.pos,
                reader.raw.len()
            )
            .into());
        }
        Ok(reader)
    }

    fn take_byte(&mut self) -> Check<u8> {
        let byte = *self
            .raw
            .get(self.pos)
            .ok_or("unexpected EOF in Lua chunk")?;
        self.pos += 1;
        Ok(byte)
    }

    fn advance(&mut self, count: usize) -> Check<()> {
        let end = self
            .pos
            .checked_add(count)
            .ok_or("Lua chunk offset overflow")?;
        if end > self.raw.len() {
            return Err("unexpected EOF while advancing Lua chunk".into());
        }
        self.pos = end;
        Ok(())
    }

    fn count(&mut self) -> Check<usize> {
        let mut value: usize = 0;
        loop {
            let digit = self.take_byte()?;
            value = value.checked_shl(7).ok_or("Lua varint overflow")? | usize::from(digit & 0x7f);
            if digit & 0x80 != 0 {
                return Ok(value);
            }
        }
    }

    fn skip_string(&mut self) -> Check<()> {
        let length = self.count()?;
        self.advance(length.saturating_sub(1))
    }

    fn prototype(&mut self, path: &[usize]) -> Check<()> {
        let start = self.pos;
        self.skip_string()?;
        self.count()?;
        self.count()?;
        self.advance(3)?; // parameters, varargs, stack size
        let instructions = self.count()?;
        let code_bytes = instructions
            .checked_mul(4)
            .ok_or("Lua instruction count overflow")?;
        let code_start = self.pos;
        self.advance(code_bytes)?;
        for offset in (code_start..code_start + code_bytes).step_by(4) {
            let opcode = i32::from(self.raw[offset] & 0x7f);
            let converted = opcode + self.opcode_delta;
            if !(0..128).contains(&converted) {
                return Err(format!(
                    "translated opcode out of range at offset {offset}: {converted}"
                )
                .into());
            }
            self.raw[offset] = (self.raw[offset] & 0x80) | (converted as u8);
        }
        let constants = self.count()?;
        for _ in 0..constants {
            let tag = self.take_byte()?;
            match tag {
                3 | 19 => self.advance(8)?,
                4 | 20 => self.skip_string()?,
                0 | 1 | 17 => {}
                other => return Err(format!("unknown Lua constant tag: {other}").into()),
            }
        }
        let upvalues = self.count()?;
        let descriptors = self.pos;
        self.advance(
            upvalues
                .checked_mul(3)
                .ok_or("Lua upvalue count overflow")?,
        )?;
        let children = self.count()?;
        let mut child_path = path.to_vec();
        for i in 0..children {
            child_path.push(i);
            self.prototype(&child_path)?;
            child_path.pop();
        }
        let lines = self.count()?;
        self.advance(lines)?;
        let abs_lines = self.count()?;
        for _ in 0..abs_lines {
            self.count()?;
            self.count()?;
        }
        let locals = self.count()?;
        for _ in 0..locals {
            self.skip_string()?;
            self.count()?;
            self.count()?;
        }
        let upvalue_names = self.count()?;
        for _ in 0..upvalue_names {
            self.skip_string()?;
        }
        self.ranges
            .insert(path.to_vec(), (start, self.pos, upvalues, descriptors));
        Ok(())
    }

    /// One method as a chunk of its own.
    fn method(&self, path: &[usize]) -> Check<Vec<u8>> {
        let &(start, end, upvalues, _) = self
            .ranges
            .get(path)
            .ok_or_else(|| format!("missing expected prototype path {path:?}"))?;
        let mut chunk = self.raw[..31].to_vec();
        chunk.push(u8::try_from(upvalues)?);
        chunk.extend_from_slice(&self.raw[start..end]);
        Ok(chunk)
    }
}

fn catalog_with(general: Option<&str>) -> CatalogData {
    let mut catalog = CatalogData::default();
    if let Some(value) = general {
        catalog.unique.insert("通用".to_owned(), value.to_owned());
    }
    catalog
}

fn default_script_hashes() -> Vec<u64> {
    let mut hashes: BTreeSet<u64> = extra_text::TABLES.script_assets.iter().copied().collect();
    hashes.extend(METHODS.iter().map(|spec| spec.asset));
    hashes.into_iter().collect()
}

fn parse_hashes(spec: &str) -> Check<Vec<u64>> {
    let mut hashes = BTreeSet::new();
    for raw in spec.split(',') {
        let token = raw.trim();
        if token.is_empty() {
            continue;
        }
        let hex = token
            .strip_prefix("0x")
            .or_else(|| token.strip_prefix("0X"))
            .unwrap_or(token);
        let value =
            u64::from_str_radix(hex, 16).map_err(|_| format!("invalid hex asset hash: {token}"))?;
        hashes.insert(value);
    }
    if hashes.is_empty() {
        return Err("--hashes requires at least one hex asset hash".into());
    }
    Ok(hashes.into_iter().collect())
}

fn dump_scripts(package_dir: &Path, out_dir: &Path, hashes: &[u64]) -> Check<usize> {
    let package = Package::open(package_dir)?;
    let slots = scan::build_slot_map(&package, &mut Vec::new())?;
    fs::create_dir_all(out_dir)?;

    let mut manifest = Map::new();
    let mut extracted = 0usize;
    for &asset in hashes {
        if !package.entries.contains_key(&asset) || !slots.contains_key(&asset) {
            continue;
        }
        let Some(raw) = read_raw(&package, &slots, asset)? else {
            continue;
        };
        let hash_hex = format!("{asset:016X}");
        let filename = format!("{hash_hex}.luac");
        fs::write(out_dir.join(&filename), &raw)?;
        manifest.insert(
            hash_hex,
            json!({
                "file": filename,
                "size": raw.len(),
            }),
        );
        extracted += 1;
    }

    let manifest_json = serde_json::to_string_pretty(&Value::Object(manifest))? + "\n";
    fs::write(out_dir.join("manifest.json"), manifest_json)?;
    Ok(extracted)
}

fn run_dump(args: &[OsString]) -> Check<()> {
    let usage =
        "Usage: check_s2_lua --dump-scripts <pkg10-dir> --out <dir> [--hashes <hex1,hex2,...>]";
    let Some(package_dir) = args.first() else {
        return Err(usage.into());
    };
    let package_dir = PathBuf::from(package_dir);
    let mut out_dir: Option<PathBuf> = None;
    let mut hashes_spec: Option<String> = None;

    let mut i = 1;
    while i < args.len() {
        let flag = args[i].to_str().ok_or(usage)?;
        match flag {
            "--out" => {
                i += 1;
                let value = args.get(i).ok_or(usage)?;
                out_dir = Some(PathBuf::from(value));
            }
            "--hashes" => {
                i += 1;
                let value = args.get(i).and_then(|v| v.to_str()).ok_or(usage)?;
                hashes_spec = Some(value.to_owned());
            }
            _ => {
                return Err(format!("unknown argument for --dump-scripts: {flag}\n{usage}").into());
            }
        }
        i += 1;
    }

    let out_dir = out_dir.ok_or(usage)?;
    let hashes = match hashes_spec {
        Some(spec) => parse_hashes(&spec)?,
        None => default_script_hashes(),
    };
    let count = dump_scripts(&package_dir, &out_dir, &hashes)?;
    println!("dumped {count} scripts to {}", out_dir.display());
    Ok(())
}

/// Rewrite one pristine script, then load it and exercise its changed methods.
fn check_script(vm: &Vm, spec: &MethodSpec, raw: &[u8]) -> Check<()> {
    let asset = spec.asset;
    let rewrite =
        |raw: &[u8], general| extra_text::rewrite_script(asset, raw, &catalog_with(general));
    let new = rewrite(raw, Some("General")).ok_or("rewrite_script returned None")?;
    if new == raw {
        return Err("rewrite_script returned unchanged bytes".into());
    }
    if rewrite(&new, Some("General")).is_some() {
        return Err("rewrite_script is not idempotent".into());
    }
    let mut tampered = raw.to_vec();
    tampered.push(0);
    if rewrite(&tampered, Some("General")).is_some() {
        return Err("rewrite_script accepted mismatched digest".into());
    }
    if asset == FILTER {
        let umum = rewrite(raw, Some("Umum")).ok_or("rewrite_script returned None for Umum")?;
        if umum == raw || umum == new {
            return Err("Umum rewrite did not differ from raw/General".into());
        }
        if rewrite(raw, None).is_some() {
            return Err("rewrite_script should return None for empty catalog".into());
        }
    }

    let reader = LuaReader::read(&new, -1)?;
    vm.load(&reader.raw)?; // Lua loads the whole chunk without running game initialization.
    let mut functions = Vec::new();
    for path in spec.paths {
        let mut path = path.to_vec();
        if ATLAS_ITEMS.contains(&asset) {
            path.push(0); // the inserted hook itself
        }
        functions.push(vm.load(&reader.method(&path)?)?);
    }
    let (name, source) = spec.mock;
    vm.run(name, source, functions)
}

/// Check every script, so one that fails does not hide the rest.
fn check_scripts(vm: &Vm, read: impl Fn(u64) -> Check<Option<Vec<u8>>>) -> Check<()> {
    let mut failed = 0;
    for spec in METHODS {
        let result = read(spec.asset)
            .and_then(|raw| raw.ok_or_else(|| "missing script".into()))
            .and_then(|raw| check_script(vm, spec, &raw));
        match result {
            Ok(()) => println!("{:016X} passed", spec.asset),
            Err(error) => {
                eprintln!("{:016X} FAILED: {error}", spec.asset);
                failed += 1;
            }
        }
    }
    if failed > 0 {
        return Err(format!("{failed} of {} scripts failed", METHODS.len()).into());
    }
    Ok(())
}

const USAGE: &str = "Usage: check_s2_lua <pristine-package-10-dir>
       check_s2_lua --scripts-dir <dir of <HEX>.luac files>
       check_s2_lua --emit-hooks | --write-extra-text
       check_s2_lua --dump-scripts <pkg10-dir> --out <dir> [--hashes <hex1,hex2,...>]";

fn run() -> Check<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let flag = args.first().and_then(|arg| arg.to_str()).unwrap_or("");
    if flag == "--dump-scripts" {
        return run_dump(&args[1..]);
    }

    let extra_text_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/data/extra_text.json");
    let mut extra_text: Value = serde_json::from_slice(&fs::read(&extra_text_path)?)?;
    let vm = Vm::new();
    let hooks = Hooks::compile(&vm, &extra_text)?;
    match (flag, &args[..]) {
        ("--write-extra-text", [_]) => hooks.write(&mut extra_text, &extra_text_path),
        ("--emit-hooks", [_]) => {
            print!("{}", hooks::to_json(&hooks.verify(&extra_text)?)?);
            Ok(())
        }
        ("--scripts-dir", [_, dir]) => {
            hooks.verify(&extra_text)?;
            check_scripts(&vm, |asset| {
                Ok(Some(fs::read(
                    Path::new(dir).join(format!("{asset:016X}.luac")),
                )?))
            })
        }
        (_, [dir]) if !flag.starts_with("--") => {
            hooks.verify(&extra_text)?;
            let package = Package::open(Path::new(dir))?;
            let slots = scan::build_slot_map(&package, &mut Vec::new())?;
            check_scripts(&vm, |asset| Ok(read_raw(&package, &slots, asset)?))
        }
        _ => Err(USAGE.into()),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_lua54_chunk(opcode: u8) -> Vec<u8> {
        let mut out = vec![0u8; 32];
        out[..4].copy_from_slice(b"\x1bLua");
        out[31] = 1; // main closure upvalue count
        out.push(0x80); // empty source name
        out.push(0x80); // linedefined = 0
        out.push(0x80); // lastlinedefined = 0
        out.extend_from_slice(&[0, 0, 2]); // numparams, is_vararg, maxstacksize
        out.push(0x81); // 1 instruction
        out.extend_from_slice(&[opcode, 0, 0, 0]);
        out.push(0x80); // 0 constants
        out.push(0x81); // 1 upvalue
        out.extend_from_slice(&[1, 0, 0]);
        out.push(0x80); // 0 child prototypes
        out.push(0x80); // 0 lineinfo
        out.push(0x80); // 0 abslineinfo
        out.push(0x80); // 0 locvars
        out.push(0x80); // 0 upvalue names
        out
    }

    #[test]
    fn reader_walks_minimal_chunk_and_shifts_opcode() {
        let chunk = minimal_lua54_chunk(71); // S2-shifted opcode
        let reader = LuaReader::read(&chunk, -1).expect("minimal Lua 5.4 chunk parses");
        assert!(reader.ranges.contains_key(&Vec::new()));
        // Instruction byte at 32 + 1 + 1 + 1 + 3 + 1 = 39
        assert_eq!(reader.raw[39] & 0x7f, 70);
    }

    #[test]
    fn all_22_s2_assets_refuse_mismatched_bytecode_digest() {
        let catalog = catalog_with(Some("General"));
        let dummy = minimal_lua54_chunk(1);
        for spec in METHODS {
            assert!(
                extra_text::rewrite_script(spec.asset, &dummy, &catalog).is_none(),
                "{:016X} should refuse mismatched digest",
                spec.asset
            );
        }
    }

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> std::io::Result<Self> {
            let path = std::env::temp_dir().join(format!(
                "hokace-check-s2-lua-{}",
                hokace_core::pyos::random_hex()
            ));
            fs::create_dir_all(&path)?;
            Ok(Self(path))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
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

    fn one_leaf_shard(path: &Path) -> std::io::Result<()> {
        use hokace_core::qts_relocate::{LEAF_TYPE, PAGE};
        const NIL: u32 = u32::MAX;
        const TABLE: usize = 0x1a000;
        const TABLE_SIZE: u32 = 0x318;
        const DATA: u32 = 0x1b000;
        let page_bytes = PAGE as usize;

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
                offset + page_bytes - 16,
                &[0x1000, NIL, NIL, LEAF_TYPE << 16],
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
    ) -> Check<()> {
        use hokace_core::qts_insert::{self, CHUNK_SIZE_AT, RAW_LENGTH_AT};
        use hokace_core::qts_relocate::Shard;

        fs::create_dir_all(package_dir)?;
        let index_path = package_dir.join(format!("{package_id}.db"));
        let shard_path = package_dir.join(format!("{package_id}_0.db"));
        one_leaf_shard(&index_path)?;
        one_leaf_shard(&shard_path)?;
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
            let key = read_u32(&rec, 12);
            index.append_record(&rec, key)?;
        }
        shard.save()?;
        index.save()?;
        Ok(())
    }

    #[test]
    fn dump_scripts_extracts_matching_lua_chunks_from_synthetic_package() {
        let scratch = Scratch::new().expect("create scratch dir");
        let pkg_dir = scratch.0.join("10");
        let out_dir = scratch.0.join("out");

        let chunk_filter = minimal_lua54_chunk(71);
        let chunk_rank = minimal_lua54_chunk(72);
        let missing_hash = 0xDEAD_BEEF_0000_0001u64;

        build_synthetic_package(
            &pkg_dir,
            "10",
            &[
                (FILTER, 0x0001_0001_0001_0001, 1, &chunk_filter),
                (RANK, 0x0002_0002_0002_0002, 1, &chunk_rank),
            ],
        )
        .expect("build synthetic QtsVFS package");

        let count = dump_scripts(&pkg_dir, &out_dir, &[FILTER, RANK, missing_hash])
            .expect("dump_scripts succeeds");
        assert_eq!(count, 2);

        let filter_hex = format!("{FILTER:016X}");
        let rank_hex = format!("{RANK:016X}");
        assert_eq!(
            fs::read(out_dir.join(format!("{filter_hex}.luac"))).expect("read FILTER.luac"),
            chunk_filter
        );
        assert_eq!(
            fs::read(out_dir.join(format!("{rank_hex}.luac"))).expect("read RANK.luac"),
            chunk_rank
        );
        assert!(!out_dir.join(format!("{missing_hash:016X}.luac")).exists());

        let manifest_text =
            fs::read_to_string(out_dir.join("manifest.json")).expect("read manifest.json");
        let manifest: Value = serde_json::from_str(&manifest_text).expect("parse manifest.json");
        assert_eq!(manifest[&filter_hex]["file"], format!("{filter_hex}.luac"));
        assert_eq!(manifest[&filter_hex]["size"], chunk_filter.len());
        assert_eq!(manifest[&rank_hex]["file"], format!("{rank_hex}.luac"));
        assert_eq!(manifest[&rank_hex]["size"], chunk_rank.len());
        assert!(manifest.get(format!("{missing_hash:016X}")).is_none());
    }
}
