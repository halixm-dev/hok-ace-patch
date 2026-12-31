//! Carry the phone's English Secret Technique titles over to the PC edition's hand cards.
//!
//! Both editions hold the same card faces in package `15`, as ASTC 4x4 on the phone and BC7 on PC. Every
//! block that `hand_titles` changes on the phone is decoded and encoded as BC7. All other PC blocks keep
//! their bytes. Both dumps must hold the original game files.
//!
//! `port_hand_titles --phone <dump> --pc <dump> [--out <DIR>] [--preview <DIR>]`

use std::{collections::HashMap, error::Error, fs, path::Path, path::PathBuf, process::ExitCode};

use hokace_codecs::{bc7, texture};
use hokace_core::{
    card_titles::TITLE_ATLAS,
    hand_card_titles::{
        BLOCK_BYTES, HEIGHT, PACKAGE, RAW_SIZE, ROW_BYTES, TitleEdit, WIDTH, load_edits,
    },
    qts_relocate::read_raw,
    scan::{self, Package},
};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const BLOCK: usize = BLOCK_BYTES as usize;
const ROW: usize = ROW_BYTES as usize;
const PIXEL_ROW: usize = WIDTH as usize * 4;
/// The largest mean difference per colour channel between the two editions' original title areas.
const SAME_FACE: f64 = 6.0;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn sha256(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The faces of `game`'s package that `edits` names.
fn faces(game: &Path, edits: &[(u64, TitleEdit)]) -> Result<HashMap<u64, Vec<u8>>> {
    let package = Package::open(&game.join("WXQ_Data/Package/builtin").join(PACKAGE))?;
    let slots = scan::build_slot_map(&package, &mut Vec::new())?;
    let mut found = HashMap::new();
    for (asset, _) in edits {
        if package.entries.contains_key(asset)
            && let Some(raw) = read_raw(&package, &slots, *asset)?
        {
            found.insert(*asset, raw);
        }
    }
    Ok(found)
}

fn block_pixels(image: &[u8], x: usize, y: usize) -> [u8; 64] {
    let mut pixels = [0; 64];
    for (row, line) in pixels.chunks_exact_mut(16).enumerate() {
        let start = (4 * y + row) * PIXEL_ROW + 16 * x;
        line.copy_from_slice(&image[start..start + 16]);
    }
    pixels
}

fn run() -> Result<()> {
    let mut options: HashMap<String, PathBuf> = HashMap::new();
    let mut args = std::env::args().skip(1);
    while let Some(name) = args.next() {
        if !["--phone", "--pc", "--out", "--preview"].contains(&name.as_str()) {
            return Err(format!("unknown argument {name}").into());
        }
        let value = args.next().ok_or_else(|| format!("{name} needs a value"))?;
        options.insert(name, value.into());
    }
    let option = |name: &str| {
        options
            .get(name)
            .ok_or_else(|| format!("{name} is required"))
    };
    let out = options
        .get("--out")
        .cloned()
        .unwrap_or_else(|| Path::new("resources/sprites").join(format!("{TITLE_ATLAS:016X}")));
    let edits = load_edits(Path::new("resources/catalog")).map_err(|e| format!("{e:?}"))?;
    let phone = faces(option("--phone")?, &edits)?;
    let pc = faces(option("--pc")?, &edits)?;
    let (width, height) = (WIDTH as usize, HEIGHT as usize);

    let mut manifest = Map::new();
    let mut payload = Vec::new();
    for (asset, edit) in &edits {
        let Some(source) = pc.get(asset) else {
            continue;
        };
        let name = format!("{asset:016X}");
        let before = phone
            .get(asset)
            .ok_or_else(|| format!("{name}: not in the phone dump"))?;
        if sha256(before) != edit.source || source.len() != RAW_SIZE as usize {
            return Err(format!("{name}: a dump does not hold the original face").into());
        }
        let after = edit
            .apply(before)
            .ok_or_else(|| format!("{name}: title does not apply"))?;
        let original = texture::decode_astc(before, width, height, 4, 4)?;
        let translated = texture::decode_astc(&after, width, height, 4, 4)?;
        let installed = texture::decode_bc7(source, width, height)?;

        let mut patched = source.clone();
        let mut difference = 0_u64;
        let mut changed = 0_u64;
        for start in (0..before.len()).step_by(BLOCK) {
            if before[start..start + BLOCK] == after[start..start + BLOCK] {
                continue;
            }
            let (x, y) = (start % ROW / BLOCK, start / ROW);
            difference += block_pixels(&original, x, y)
                .iter()
                .zip(block_pixels(&installed, x, y))
                .map(|(a, b)| u64::from(a.abs_diff(b)))
                .sum::<u64>();
            changed += 1;
            let block = bc7::encode_block(&block_pixels(&translated, x, y))?;
            patched[start..start + BLOCK].copy_from_slice(&block);
        }
        let mean = difference as f64 / (changed as f64 * 64.0);
        println!("{name}: {changed} title blocks, original faces differ by {mean:.2} per channel");
        if changed == 0 || mean > SAME_FACE {
            return Err(format!("{name}: the PC card does not show the phone's card").into());
        }

        let [x0, y0, x1, y1] = edit.box_.map(|side| side as usize);
        let blocks: Vec<u8> = (y0..y1)
            .flat_map(|row| patched[row * ROW + x0 * BLOCK..row * ROW + x1 * BLOCK].to_vec())
            .collect();
        let target = sha256(&patched);
        let made = TitleEdit {
            source: sha256(source),
            target: target.clone(),
            box_: edit.box_,
            blocks: blocks.clone(),
        };
        if made.apply(source).as_ref() != Some(&patched) {
            return Err(format!("{name}: the title box does not hold every changed block").into());
        }
        manifest.insert(
            name.clone(),
            json!({"source": made.source, "target": target, "box": edit.box_,
                   "offset": payload.len(), "size": blocks.len()}),
        );
        payload.extend(blocks);
        if let Some(folder) = options.get("--preview") {
            fs::create_dir_all(folder)?;
            let rgba = texture::decode_bc7(&patched, width, height)?;
            let upright: Vec<u8> = rgba
                .chunks_exact(PIXEL_ROW)
                .rev()
                .flatten()
                .copied()
                .collect();
            fs::write(folder.join(format!("{name}.rgba")), upright)?;
        }
    }
    if manifest.is_empty() {
        return Err("the PC dump holds none of the titled faces".into());
    }
    println!(
        "{} PC faces, {} bytes of title blocks",
        manifest.len(),
        payload.len()
    );
    let mut text = serde_json::to_string_pretty(&Value::Object(manifest))?;
    text.push('\n');
    fs::write(out.join("pc_hand_titles.json"), text)?;
    fs::write(out.join("pc_hand_titles.blocks"), payload)?;
    Ok(())
}
