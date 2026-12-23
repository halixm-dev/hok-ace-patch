//! Offline invariants for the catalog's graphics edits and the mobile and PC texture ports.

#[path = "check_graphics/atlases.rs"]
mod atlases;
#[path = "check_graphics/catalog_checks.rs"]
mod catalog_checks;
#[path = "check_graphics/device.rs"]
mod device;

use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Instant,
};

use hokace_core::{
    catalog::{load_catalog, py_repr},
    mobile_graphics as mg,
    sprite_table::REGION_SPRITE_ASSETS,
};
use mg::{Graphic, Sprites};
use serde_json::Value;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const CAREER: i128 = 0x13C1_9E4E_4486_B31C;
const READY: i128 = 0xE86D_F431_67CA_2143;
const TITLE: &str = "0B4DA7A85D27E87A";
const CATALOG: &str = "resources/catalog";
const ID_CATALOG: &str = "resources/catalog_id";
const FIXTURES: &str = "rust/hokace/core/fixtures/graphics";

#[derive(Default)]
struct Report {
    failures: Vec<String>,
}

impl Report {
    fn check(&mut self, label: impl AsRef<str>, ok: bool, detail: impl AsRef<str>) {
        let (label, detail) = (label.as_ref(), detail.as_ref());
        let result = if ok { "PASS" } else { "FAIL" };
        if detail.is_empty() {
            println!("  {result}  {label}");
        } else {
            println!("  {result}  {label}  {detail}");
        }
        if !ok {
            self.failures.push(label.to_owned());
        }
    }

    fn test(&mut self, label: &str, ok: bool) {
        self.check(label, ok, "");
    }
}

fn text<'a>(value: &'a Value, fallback: &'a str) -> &'a str {
    value.as_str().filter(|s| !s.is_empty()).unwrap_or(fallback)
}

fn field<'a>(graphic: &'a Graphic, key: &str) -> &'a str {
    graphic.get(key).map_or("", |value| text(value, ""))
}

fn regions(graphic: &Graphic) -> &[Value] {
    graphic
        .get("regions")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn rect(value: &Value) -> [i64; 4] {
    std::array::from_fn(|i| value[i].as_i64().unwrap_or_default())
}

fn ranges(graphic: &Graphic) -> Vec<[usize; 2]> {
    graphic
        .get("patch_ranges")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|range| {
            [
                range[0].as_u64().unwrap_or_default() as usize,
                range[1].as_u64().unwrap_or_default() as usize,
            ]
        })
        .collect()
}

fn payload(graphic: &Graphic) -> Result<Vec<u8>> {
    Ok(fs::read(
        Path::new(CATALOG).join(field(graphic, "payload")),
    )?)
}

fn device_bytes(width: usize, height: usize, bx: usize, by: usize) -> Result<Vec<u8>> {
    Ok(mg::encode_astc(
        &[7, 38, 69, 255].repeat(width * height),
        width,
        height,
        bx,
        by,
    )?)
}

fn english(raw: &[u8], graphic: &Graphic, sprites: Option<&Sprites>) -> Result<Option<Vec<u8>>> {
    Ok(mg::english_raw(raw, graphic, Path::new(CATALOG), sprites)?)
}

fn vertical_flip(rgba: &[u8], width: usize) -> Vec<u8> {
    rgba.chunks_exact(width * 4)
        .rev()
        .flatten()
        .copied()
        .collect()
}

fn mean_diff(a: &[u8], b: &[u8]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(&a, &b)| u64::from(a.abs_diff(b)))
        .sum::<u64>() as f64
        / a.len() as f64
}

fn pixel_diff(a: &[u8], b: &[u8]) -> u64 {
    let (alpha, beta) = (u32::from(a[3]), u32::from(b[3]));
    let mut worst = alpha.abs_diff(beta);
    for channel in 0..3 {
        worst =
            worst.max((u32::from(a[channel]) * alpha).abs_diff(u32::from(b[channel]) * beta) / 255);
    }
    u64::from(worst)
}

fn sprite_diff(data: &[u8], w: usize, h: usize, bounds: [i64; 4], pixels: &[u8]) -> f64 {
    let data = crop(data, w, h, bounds);
    premultiplied_mean(&data, pixels)
}

fn premultiplied_mean(a: &[u8], b: &[u8]) -> f64 {
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .map(|(a, b)| pixel_diff(a, b))
        .sum::<u64>() as f64
        / (a.len() / 4) as f64
}

fn crop(data: &[u8], width: usize, height: usize, [x0, y0, x1, y1]: [i64; 4]) -> Vec<u8> {
    let bytes = ((x1 - x0) * 4) as usize;
    (y0..y1)
        .flat_map(|y| {
            let at = ((height - 1 - y as usize) * width + x0 as usize) * 4;
            data[at..at + bytes].iter().copied()
        })
        .collect()
}

fn py_list<'a>(words: impl IntoIterator<Item = &'a str>) -> String {
    format!(
        "[{}]",
        words
            .into_iter()
            .map(py_repr)
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn catalog_sprites(graphic: &Graphic) -> Option<Sprites> {
    let hash = u64::from_str_radix(field(graphic, "hash"), 16).ok()?;
    REGION_SPRITE_ASSETS.iter().any(|r| r.0 == hash).then(|| {
        regions(graphic)
            .iter()
            .map(|r| (text(&r["sprite"], "").to_owned(), rect(&r["box"])))
            .collect()
    })
}

fn box_blocks(
    boxes: impl IntoIterator<Item = [i64; 4]>,
    width: usize,
    height: usize,
) -> HashSet<usize> {
    let mut allowed = HashSet::new();
    for [left, top, right, bottom] in boxes {
        if left >= right || top >= bottom {
            continue;
        }
        for y in (height as i64 - bottom).div_euclid(4)..=(height as i64 - 1 - top).div_euclid(4) {
            for x in left.div_euclid(4)..=(right - 1).div_euclid(4) {
                allowed.insert((y * (width / 4) as i64 + x) as usize);
            }
        }
    }
    allowed
}

fn atlas_blocks(graphic: &Graphic, sprites: &Sprites) -> HashSet<usize> {
    let (width, height, _) = mg::dimensions(graphic);
    let names = regions(graphic)
        .iter()
        .map(|r| text(&r["sprite"], ""))
        .chain(mg::atlas_labels(field(graphic, "hash")).iter().copied());
    let mut allowed = box_blocks(
        names.filter_map(|name| sprites.get(name).copied()),
        width,
        height,
    );
    allowed.extend(
        ranges(graphic)
            .into_iter()
            .flat_map(|[offset, n]| offset / 16..(offset + n) / 16),
    );
    allowed
}

fn blocks_outside(raw: &[u8], new: &[u8], allowed: &HashSet<usize>) -> usize {
    raw.chunks(16)
        .enumerate()
        .filter(|(i, bytes)| {
            let start = i * 16;
            Some(*bytes) != new.get(start..(start + 16).min(new.len())) && !allowed.contains(i)
        })
        .count()
}

fn outside_ranges(raw: &[u8], new: &[u8], graphic: &Graphic) -> usize {
    let patches = ranges(graphic);
    raw.iter()
        .zip(new)
        .enumerate()
        .filter(|&(i, (a, b))| a != b && !patches.iter().any(|&[at, n]| (at..at + n).contains(&i)))
        .count()
}

// Independent old offset port, without the sprite-aware branch under test.
fn patch_blocks(raw: &[u8], graphic: &Graphic, payload: &[u8], astc: bool) -> Result<Vec<u8>> {
    let mut out = raw.to_vec();
    let mut cursor = 0;
    for [at, len] in ranges(graphic) {
        let piece = payload
            .get(cursor..cursor + len)
            .ok_or("short block payload")?;
        let target = out
            .get_mut(at..at + len)
            .ok_or("block range outside texture")?;
        if astc {
            let rgba = mg::decode_pc(piece, len / 4, 4, "bc7")?;
            target.copy_from_slice(&mg::encode_astc(&rgba, len / 4, 4, 4, 4)?);
        } else {
            target.copy_from_slice(piece);
        }
        cursor += len;
    }
    Ok(out)
}

fn run() -> Result<ExitCode> {
    let mut game = None;
    let mut table = false;
    let mut skip_slow = false;
    let mut args = env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("Usage: check_graphics [--skip-slow] [--game <dump> [--table]]");
                return Ok(ExitCode::SUCCESS);
            }
            Some("--game") => {
                game = Some(PathBuf::from(args.next().ok_or("--game requires a path")?))
            }
            Some("--table") => table = true,
            Some("--skip-slow") => skip_slow = true,
            _ => return Err(format!("unexpected argument {arg:?}").into()),
        }
    }
    let start = Instant::now();
    let catalog = load_catalog(Path::new(CATALOG))?;
    let previews = catalog_checks::preview_paths()?;
    println!(
        "catalog: {} graphics entries, {} previews",
        catalog.graphics.len(),
        previews.len()
    );
    let mut report = Report::default();
    catalog_checks::previews(&mut report, &catalog, &previews)?;
    catalog_checks::metadata(&mut report, &catalog)?;
    catalog_checks::codec(&mut report)?;
    catalog_checks::layout(&mut report, &catalog);
    atlases::splice(&mut report, &catalog)?;
    atlases::career(&mut report, &catalog)?;
    atlases::label_atlas(&mut report)?;
    atlases::label_texture(&mut report)?;
    atlases::relayout(&mut report)?;
    atlases::hand_card_titles(&mut report)?;
    atlases::bc7(&mut report, &catalog)?;
    if skip_slow {
        println!("\n[5][6][7] skipped (--skip-slow)");
    } else {
        catalog_checks::block_patch(&mut report, &catalog)?;
        catalog_checks::full_replacement(&mut report, &catalog)?;
        catalog_checks::unsupported(&mut report, &catalog)?;
    }
    if let Some(game) = game {
        device::check_game(&mut report, &catalog, &game, table)?;
    }
    println!("\n{:.1}s", start.elapsed().as_secs_f64());
    if report.failures.is_empty() {
        println!("all checks passed");
        Ok(ExitCode::SUCCESS)
    } else {
        println!(
            "FAILED ({}): {}",
            report.failures.len(),
            report.failures.join("; ")
        );
        Ok(ExitCode::FAILURE)
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(status) => status,
        Err(error) => {
            eprintln!("check_graphics: {error}");
            ExitCode::from(2)
        }
    }
}
