//! Offline atlas inspection, pristine crop extraction and label drafts.

#[path = "atlas_sprites/drafts.rs"]
mod drafts;
#[path = "atlas_sprites/image.rs"]
mod image;
#[path = "atlas_sprites/labels.rs"]
mod labels;
#[path = "atlas_sprites/layout.rs"]
mod layout;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::env;
use std::fs::{self, File};
use std::io::{BufReader, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use flate2::bufread::GzDecoder;
use hokace_core::{
    catalog::py_repr,
    mobile_graphics::{Sprites, atlas_labels, decode_astc},
    qts_relocate::read_raw,
    scan::{Package, build_slot_map},
    sprite_table::{REGION_SPRITE_ASSETS, sprite_rects},
};
use serde::Serialize;
use serde_json::{Serializer, Value, ser::PrettyFormatter};

use image::{Image, Rect};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const CAREER: &str = "13C19E4E4486B31C";
const ART: &str = "resources/sprites";
const USAGE: &str = "Usage: atlas_sprites table --package <pkg19> [--out <dir>]
       atlas_sprites restore --pristine <pkg19> [--layout <pkg19> ...] [--out <crop-dir>] [--check]
       atlas_sprites layout --pristine <pkg19> [--out <file>] [--check]
       atlas_sprites labels [--out <dir>] [--check] [--art <dir>]

Run from the repository root. Restore and layout require --out when writing.
With --check and no --out, they read the repository's art.
Labels writes drafts only to --out. --check validates the approved PNGs.";

struct Graphic {
    width: i64,
    height: i64,
    ranges: Vec<[i64; 2]>,
    regions: Vec<Region>,
}

struct Region {
    sprite: String,
    label: String,
    rect: Rect,
}

impl Graphic {
    fn from_catalog(value: &Value) -> Result<Self> {
        fn dimension(value: &Value) -> Result<i64> {
            let size = match value.as_str() {
                Some(text) => text.trim().parse()?,
                None => serde_json::from_value(value.clone())?,
            };
            if size < 4 {
                return Err("atlas dimension is smaller than one block".into());
            }
            Ok(size)
        }

        let regions = value["regions"]
            .as_array()
            .ok_or("expected an array of regions")?
            .iter()
            .map(|region| {
                Ok(Region {
                    sprite: serde_json::from_value(region["sprite"].clone())?,
                    label: serde_json::from_value(region["label"].clone())?,
                    rect: serde_json::from_value(region["box"].clone())?,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            width: dimension(&value["width"])?,
            height: dimension(&value["height"])?,
            ranges: serde_json::from_value(value["patch_ranges"].clone())?,
            regions,
        })
    }

    fn read_atlas(&self, package_dir: &Path, texture: u64, table: u64) -> Result<(Image, Sprites)> {
        let package = Package::open(package_dir)?;
        let slots = build_slot_map(&package, &mut Vec::new())?;
        let raw = read_raw(&package, &slots, texture)?
            .ok_or_else(|| format!("missing atlas pixels for {texture:016X}"))?;
        let table = read_raw(&package, &slots, table)?
            .ok_or_else(|| format!("missing sprite table for {texture:016X}"))?;
        let rects = sprite_rects(&table, self.width, Some(self.height));
        let (width, height) = (usize::try_from(self.width)?, usize::try_from(self.height)?);
        let rgba = decode_astc(&raw, width, height, 4, 4)?;
        Ok((
            Image::from_bottom_up(width, height, &rgba),
            rects.into_iter().collect(),
        ))
    }

    fn overwritten<'a>(&self, texture: &str, rects: &'a Sprites) -> Vec<(&'a str, usize)> {
        let blocks_x = self.width / 4;
        let mut damaged = HashSet::new();
        for &[offset, length] in &self.ranges {
            for block in offset.div_euclid(16)..(offset + length).div_euclid(16) {
                damaged.insert((
                    block.rem_euclid(blocks_x),
                    self.height / 4 - 1 - block.div_euclid(blocks_x),
                ));
            }
        }
        let labels = atlas_labels(texture);
        let mut hits = Vec::new();
        for (name, &[left, top, right, bottom]) in rects {
            if labels.iter().any(|&label| label == name)
                || self.regions.iter().any(|r| r.sprite == *name)
            {
                continue;
            }
            let count = (top..bottom)
                .flat_map(|y| (left..right).map(move |x| (x.div_euclid(4), y.div_euclid(4))))
                .filter(|block| damaged.contains(block))
                .count();
            if count != 0 {
                hits.push((name.as_str(), count));
            }
        }
        hits
    }
}

fn graphics() -> Result<HashMap<String, Value>> {
    let catalog = GzDecoder::new(BufReader::new(File::open(
        "resources/catalog/catalog.json.gz",
    )?));
    let mut catalog: Value = serde_json::from_reader(catalog)?;
    let graphics: Vec<Value> = serde_json::from_value(catalog["graphics"].take())?;
    graphics
        .into_iter()
        .map(|graphic| {
            let hash = graphic["hash"].as_str().ok_or("graphic has no hash")?;
            Ok((hash.to_owned(), graphic))
        })
        .collect()
}

fn tuple([x0, y0, x1, y1]: Rect) -> String {
    format!("({x0}, {y0}, {x1}, {y1})")
}

fn json_text(value: &impl Serialize) -> Result<String> {
    let mut bytes = Vec::new();
    value.serialize(&mut Serializer::with_formatter(
        &mut bytes,
        PrettyFormatter::with_indent(b" "),
    ))?;
    Ok(String::from_utf8(bytes)?)
}

fn write_text(path: &Path, text: String) -> Result<()> {
    // Match Path.write_text's platform line endings.
    if cfg!(windows) {
        fs::write(path, text.replace('\n', "\r\n"))?;
    } else {
        fs::write(path, text)?;
    }
    Ok(())
}

fn table(package: &Path, out: Option<&Path>) -> Result<ExitCode> {
    let graphics = graphics()?;
    for (texture, sprite_table) in REGION_SPRITE_ASSETS {
        let hash = format!("{texture:016X}");
        let Some(record) = graphics.get(&hash) else {
            continue;
        };
        let graphic = Graphic::from_catalog(record)?;
        let (image, rects) = graphic.read_atlas(package, texture, sprite_table)?;
        println!("{hash}: {} sprites", rects.len());
        let mut moved = 0;
        for region in &graphic.regions {
            let device = rects.get(&region.sprite).copied();
            let state = match device {
                None => "ABSENT",
                Some(rect) if rect == region.rect => "same",
                Some(_) => "MOVED",
            };
            moved += usize::from(state != "same");
            println!(
                "  {:26} {:18} catalog {} device {} {state}",
                region.label,
                region.sprite,
                tuple(region.rect),
                device.map_or_else(|| "None".to_owned(), tuple),
            );
        }
        let mut hits = graphic.overwritten(&hash, &rects);
        hits.sort_by_key(|&(_, count)| std::cmp::Reverse(count));
        let hit_list = hits
            .iter()
            .map(|(name, count)| format!("{name} ({count} px)"))
            .collect::<Vec<_>>()
            .join(", ");
        println!(
            "  {moved} of {} regions not at their catalog box; {} other sprites meet a patched block: {hit_list}",
            graphic.regions.len(),
            hits.len(),
        );
        if let Some(out) = out {
            fs::create_dir_all(out)?;
            let mut canvas = image.on_background([40, 40, 60]);
            for &rect in rects.values() {
                canvas.outline(rect, [255, 0, 0, 255], 1)?;
            }
            for region in &graphic.regions {
                canvas.outline(region.rect, [255, 255, 0, 255], 2)?;
            }
            canvas.save(&out.join(format!("{hash}_rects.png")))?;

            let json: serde_json::Map<String, Value> = rects
                .into_iter()
                .map(|(name, rect)| (name, serde_json::json!(rect)))
                .collect();
            write_text(&out.join(format!("{hash}_rects.json")), json_text(&json)?)?;
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn restore(
    pristine: &Path,
    layouts: &[PathBuf],
    out: Option<&Path>,
    check: bool,
) -> Result<ExitCode> {
    let (texture, sprite_table) = REGION_SPRITE_ASSETS[0];
    let graphics = graphics()?;
    let graphic = Graphic::from_catalog(graphics.get(CAREER).ok_or("missing Career atlas")?)?;
    let (image, rects) = graphic.read_atlas(pristine, texture, sprite_table)?;
    let mut wanted: BTreeMap<String, usize> = graphic
        .overwritten(CAREER, &rects)
        .into_iter()
        .map(|(name, count)| (name.to_owned(), count))
        .collect();
    for layout in layouts {
        let (_, layout_rects) = graphic.read_atlas(layout, texture, sprite_table)?;
        for (name, count) in graphic.overwritten(CAREER, &layout_rects) {
            let most = wanted.entry(name.to_owned()).or_default();
            *most = (*most).max(count);
        }
    }
    let shipped = Path::new(ART).join(CAREER).join("restore");
    let target = out.unwrap_or(&shipped);
    let mut stale = Vec::new();
    for (name, count) in &wanted {
        let Some(&rect) = rects.get(name) else {
            println!("  {name}: not in the pristine table, no crop");
            continue;
        };
        let crop = image.crop(rect)?;
        let path = target.join(format!("{name}.png"));
        if check {
            if !crop.matches(&path)? {
                stale.push(name.clone());
            }
        } else {
            fs::create_dir_all(target)?;
            crop.save(&path)?;
        }
        println!(
            "  {name} {}x{} (up to {count} px overwritten)",
            crop.width, crop.height
        );
    }
    let mut extra = Vec::new();
    match fs::read_dir(target) {
        Ok(entries) => {
            for entry in entries {
                let path = entry?.path();
                let Some(filename) = path.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                let (stem, extension) = filename.rsplit_once('.').unwrap_or((filename, ""));
                let png = if cfg!(windows) {
                    extension.eq_ignore_ascii_case("png")
                } else {
                    extension == "png"
                };
                let name = if stem.is_empty() { filename } else { stem };
                if png && !wanted.contains_key(name) {
                    extra.push(name.to_owned());
                }
            }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    extra.sort();
    if check {
        if !stale.is_empty() || !extra.is_empty() {
            println!(
                "FAILED: stale {}, unexpected {}",
                list_repr(&stale),
                list_repr(&extra)
            );
            return Ok(ExitCode::FAILURE);
        }
        println!("restore crops current ({})", wanted.len());
    } else if !extra.is_empty() {
        println!(
            "note: {} also holds {}, which no given layout needs",
            target.display(),
            list_repr(&extra)
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn list_repr(names: &[String]) -> String {
    format!(
        "[{}]",
        names
            .iter()
            .map(|name| py_repr(name))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn run() -> Result<ExitCode> {
    let mut args = env::args_os().skip(1);
    let command = args.next().ok_or("expected a subcommand")?;
    let command = match command.to_str() {
        Some(command @ ("table" | "restore" | "layout" | "labels")) => command,
        Some("--help" | "-h") => {
            println!("{USAGE}");
            return Ok(ExitCode::SUCCESS);
        }
        _ => return Err(format!("unknown subcommand {command:?}").into()),
    };
    let mut source = None;
    let mut out = None;
    let mut layouts = Vec::new();
    let mut check = false;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--help" | "-h") => {
                println!("{USAGE}");
                return Ok(ExitCode::SUCCESS);
            }
            Some("--pristine") if matches!(command, "restore" | "layout") => {
                source = Some(next_path(&mut args, "--pristine")?);
            }
            Some("--package") if command == "table" => {
                source = Some(next_path(&mut args, "--package")?)
            }
            Some("--art") if command == "labels" => source = Some(next_path(&mut args, "--art")?),
            Some("--out") => out = Some(next_path(&mut args, "--out")?),
            Some("--layout") if command == "restore" => {
                layouts.push(next_path(&mut args, "--layout")?)
            }
            Some("--check") if command != "table" => check = true,
            _ => return Err(format!("unknown argument {arg:?}").into()),
        }
    }
    let out = out.as_deref();
    match command {
        "table" => table(&source.ok_or("table requires --package")?, out),
        "labels" => {
            let art = source.as_deref().unwrap_or(Path::new(ART));
            if let Some(out) = out {
                drafts::write(out, art)?;
            }
            if check {
                labels::check(art)
            } else if out.is_some() {
                Ok(ExitCode::SUCCESS)
            } else {
                Err("labels requires --out or --check".into())
            }
        }
        "restore" | "layout" => {
            let pristine = source.ok_or_else(|| format!("{command} requires --pristine"))?;
            if !check && out.is_none() {
                return Err(format!("{command} requires --out when writing").into());
            }
            if command == "restore" {
                restore(&pristine, &layouts, out, check)
            } else {
                layout::run(&pristine, out, check)
            }
        }
        _ => unreachable!(),
    }
}

fn next_path(args: &mut impl Iterator<Item = std::ffi::OsString>, option: &str) -> Result<PathBuf> {
    args.next()
        .filter(|arg| !arg.as_encoded_bytes().starts_with(b"--"))
        .map(PathBuf::from)
        .ok_or_else(|| format!("{option} requires a path").into())
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("atlas_sprites: {error}");
            ExitCode::from(2)
        }
    }
}
