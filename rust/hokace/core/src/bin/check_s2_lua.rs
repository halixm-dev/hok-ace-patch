//! Rust counterpart to the package-10 S2 Lua 5.4 rewrite checks in `tools/research/check_s2_lua.py`.
//!
//! Covers rewriting all 21 S2 Lua 5.4 scripts from pristine package 10 via `extra_text::rewrite_script`,
//! idempotency and digest-guard checks, `FILTER` locale/empty-catalog behavior, and structural Lua 5.4
//! bytecode prototype walking with `-1` opcode translation.
//!
//! Lupa Lua 5.4 hook compilation (`--emit-hooks`, `hooks == s2_lua._HOOKS`) and Lua VM mock execution
//! (`_ATLAS_MOCK`, `_MOCKS`) remain in `tools/research/check_s2_lua.py`.

use std::collections::BTreeMap;
use std::error::Error;
use std::path::PathBuf;
use std::process::ExitCode;

use hokace_core::catalog::CatalogData;
use hokace_core::extra_text;
use hokace_core::qts_relocate::read_raw;
use hokace_core::scan::{self, Package};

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

const ATLAS_ITEMS: [u64; 4] = [ATLAS_EFFECT, ATLAS_HERO, ATLAS_EQUIPMENT, ATLAS_TALENT];

struct MethodSpec {
    asset: u64,
    paths: &'static [&'static [usize]],
}

const METHODS: &[MethodSpec] = &[
    MethodSpec {
        asset: CAMP_ITEM,
        paths: &[&[5]],
    },
    MethodSpec {
        asset: CAMP_BAR,
        paths: &[&[1, 0]],
    },
    MethodSpec {
        asset: TOP_CAMP_ITEM,
        paths: &[&[5]],
    },
    MethodSpec {
        asset: PREFAB,
        paths: &[&[8]],
    },
    MethodSpec {
        asset: FILTER,
        paths: &[&[2]],
    },
    MethodSpec {
        asset: RANK,
        paths: &[&[32], &[34]],
    },
    MethodSpec {
        asset: ATLAS_EFFECT,
        paths: &[&[6]],
    },
    MethodSpec {
        asset: ATLAS_HERO,
        paths: &[&[5]],
    },
    MethodSpec {
        asset: ATLAS_EQUIPMENT,
        paths: &[&[6]],
    },
    MethodSpec {
        asset: ATLAS_TALENT,
        paths: &[&[5]],
    },
    MethodSpec {
        asset: LOBBY_BTN,
        paths: &[&[6]],
    },
    MethodSpec {
        asset: LORD_LIST,
        paths: &[&[1]],
    },
    MethodSpec {
        asset: MAIN_MENU,
        paths: &[&[6]],
    },
    MethodSpec {
        asset: CAREER,
        paths: &[&[63]],
    },
    MethodSpec {
        asset: CAREER_STAT,
        paths: &[&[5]],
    },
    MethodSpec {
        asset: CAREER_RANK,
        paths: &[&[8], &[26]],
    },
    MethodSpec {
        asset: PRIVILEGE,
        paths: &[&[6]],
    },
    MethodSpec {
        asset: LORD_DETAIL,
        paths: &[&[8]],
    },
    MethodSpec {
        asset: HERO_DETAIL,
        paths: &[&[5]],
    },
    MethodSpec {
        asset: HERO_DETAIL_PAGE,
        paths: &[&[9]],
    },
    MethodSpec {
        asset: ATLAS_TABS,
        paths: &[&[15]],
    },
];

/// Port of `_Reader` from `tools/research/check_s2_lua.py`: walks Lua 5.4 prototype boundaries
/// and validates opcode translation to stock Lua 5.4 opcodes.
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
}

fn catalog_with(general: Option<&str>) -> CatalogData {
    let mut catalog = CatalogData::default();
    if let Some(value) = general {
        catalog.unique.insert("通用".to_owned(), value.to_owned());
    }
    catalog
}

fn run() -> Check<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [package_dir] = args.as_slice() else {
        return Err("Usage: check_s2_lua <pristine-package-10-dir>".into());
    };
    let package_dir = PathBuf::from(package_dir);
    let package = Package::open(&package_dir)?;
    let slots = scan::build_slot_map(&package, &mut Vec::new())?;

    let en_catalog = catalog_with(Some("General"));
    let id_catalog = catalog_with(Some("Umum"));
    let empty_catalog = catalog_with(None);

    for spec in METHODS {
        let asset = spec.asset;
        let raw = read_raw(&package, &slots, asset)?
            .ok_or_else(|| format!("{asset:016X}: missing from package"))?;
        let new = extra_text::rewrite_script(asset, &raw, &en_catalog)
            .ok_or_else(|| format!("{asset:016X}: rewrite_script returned None"))?;
        if new == raw {
            return Err(format!("{asset:016X}: rewrite_script returned unchanged bytes").into());
        }
        if extra_text::rewrite_script(asset, &new, &en_catalog).is_some() {
            return Err(format!("{asset:016X}: rewrite_script is not idempotent").into());
        }
        let mut tampered = raw.clone();
        tampered.push(0);
        if extra_text::rewrite_script(asset, &tampered, &en_catalog).is_some() {
            return Err(format!("{asset:016X}: rewrite_script accepted mismatched digest").into());
        }
        if asset == FILTER {
            let umum = extra_text::rewrite_script(asset, &raw, &id_catalog)
                .ok_or("FILTER: rewrite_script returned None for Umum")?;
            if umum == raw || umum == new {
                return Err("FILTER: Umum rewrite did not differ from raw/General".into());
            }
            if extra_text::rewrite_script(asset, &raw, &empty_catalog).is_some() {
                return Err("FILTER: rewrite_script should return None for empty catalog".into());
            }
        }
        let reader = LuaReader::read(&new, -1)?;
        for path in spec.paths {
            let key = path.to_vec();
            if !reader.ranges.contains_key(&key) {
                return Err(
                    format!("{asset:016X}: missing expected prototype path {path:?}").into(),
                );
            }
            if ATLAS_ITEMS.contains(&asset) {
                let mut hook_path = key;
                hook_path.push(0);
                if !reader.ranges.contains_key(&hook_path) {
                    return Err(format!(
                        "{asset:016X}: missing inserted atlas hook prototype {hook_path:?}"
                    )
                    .into());
                }
            }
        }
        println!("{asset:016X} passed");
    }
    Ok(())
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
    fn all_21_s2_assets_refuse_mismatched_bytecode_digest() {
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
}
