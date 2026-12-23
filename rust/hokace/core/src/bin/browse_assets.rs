//! Browse the device's texture assets as images, so a texture can be found by eye.
//!
//! Port of `tools/research/browse_assets.py`. Builds/caches an index of
//! `(package, hash, uncompressed size)` across `WXQ_Data/Package/builtin` using only
//! QtsVFS package indexes (no shard blob reads), enumerates plausible ASTC block
//! geometries respecting aspect ratio bounds, scores spatial coherence for `--guess`,
//! reports `--sizes` / `--packages` / `--diagnose`, and writes rendered PNG contact
//! sheets (with `.ids` sidecars for `--resume`) and optional CSV manifests.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::error::Error;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use flate2::{Compression, Crc, write::ZlibEncoder};
use hokace_core::{
    catalog::{self, CatalogData},
    mobile_graphics,
    qts_relocate::read_raw,
    scan::{self, Package, Slot},
};
use serde_json::{Value, json};

type Check<T> = Result<T, Box<dyn Error>>;
type SlotMap = HashMap<u64, BTreeMap<u32, Slot>>;
type Footprint = (usize, usize);

const DEFAULT_INDEX_REL: &str = "dist/graphics-diagnosis/asset_index.json";
const DEFAULT_CELL: (usize, usize) = (220, 140);
const CAPTION_HEIGHT: usize = 13;
const DEFAULT_FOOTPRINT: Footprint = (4, 4);
const MIN_ASPECT: f64 = 0.3;
const MAX_ASPECT: f64 = 3.5;

const HELP: &str = "\
Browse the device's texture assets as images, so a texture can be found by eye.

Usage:
  browse_assets --game <DIR> [OPTIONS]

Options:
  --game <DIR>          Dumped game directory holding WXQ_Data/Package/builtin (required)
  --index <JSON>        JSON index cache (default dist/graphics-diagnosis/asset_index.json)
  --rebuild             Rebuild the index cache
  --rebuild-index       Alias for --rebuild
  --catalog <DIR>       Catalog directory containing catalog.json.gz (default resources/catalog)
  --sizes               List raw sizes and their asset counts
  --packages            List packages and their asset counts
  --diagnose            Report how device geometry relates to raw size
  --top <N>             Rows in the --sizes listing (default 25)
  --footprint <WxH|all> ASTC block footprint to assume, or 'all' (default 4x4)
  --size <BYTES>        Select this raw size (repeatable)
  --package <ID>        Select this package id (repeatable)
  --all                 Select every asset
  --candidates <SIZE>   Render one asset of this raw size at every plausible geometry
  --geometry <WxH@BxB>  Render at explicit WxH@BXxBY
  --guess               Pick the geometry by catalog match or pixel coherence
  --render              Render the selected assets to contact sheets
  --limit <N>           Maximum number of assets to render
  --min-size <BYTES>    Only assets at least this many uncompressed bytes
  --max-size <BYTES>    Only assets at most this many uncompressed bytes
  --columns <N>         Cells per sheet row (default 6)
  --per-sheet <N>       Cells per sheet (default 48)
  --cell <WxH>          Cell size WxH (default 220x140)
  --out <DIR>           Directory for contact sheets
  --manifest <CSV>      Write a CSV inventory of selected assets (ignores --limit)
  --order <ORDER>       Render order: size-desc, size-asc, or id (default size-desc)
  --resume              Skip assets already listed in a sheet sidecar under --out
  --trace               Log each asset id to stderr just before decoding it
  --skip <ID>           Never decode this asset id (repeatable)
  -h, --help            Print this help message";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Geometry {
    width: usize,
    height: usize,
    bx: usize,
    by: usize,
}

impl Geometry {
    fn expected_astc_bytes(self) -> Option<usize> {
        self.width
            .div_ceil(self.bx)
            .checked_mul(self.height.div_ceil(self.by))?
            .checked_mul(16)
    }

    fn label(self) -> String {
        format!("{}x{}@{}x{}", self.width, self.height, self.bx, self.by)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct IndexRow {
    package: String,
    hash: String,
    hash_u64: u64,
    size: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortOrder {
    SizeDesc,
    SizeAsc,
    Id,
}

#[derive(Debug, Clone)]
struct CliArgs {
    game: PathBuf,
    index: PathBuf,
    rebuild: bool,
    catalog: Option<PathBuf>,
    sizes: bool,
    packages: bool,
    diagnose: bool,
    top: usize,
    footprint: Option<Footprint>,
    filter_sizes: Vec<usize>,
    filter_packages: Vec<String>,
    all: bool,
    candidates: Option<usize>,
    geometry: Option<Geometry>,
    guess: bool,
    render: bool,
    limit: Option<usize>,
    min_size: Option<usize>,
    max_size: Option<usize>,
    columns: usize,
    per_sheet: usize,
    cell: (usize, usize),
    out: Option<PathBuf>,
    manifest: Option<PathBuf>,
    order: SortOrder,
    resume: bool,
    trace: bool,
    skip: HashSet<String>,
}

fn default_catalog_dir() -> PathBuf {
    let local = PathBuf::from("resources").join("catalog");
    if local.join("catalog.json.gz").is_file() {
        return local;
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../resources/catalog")
}

fn parse_pos_pair(text: &str, flag_label: &str) -> Result<(usize, usize), String> {
    let normalized = text.trim().to_ascii_lowercase();
    let (left, right) = normalized
        .split_once('x')
        .ok_or_else(|| format!("{flag_label} wants WxH, got {text:?}"))?;
    let w: usize = left
        .parse()
        .map_err(|_| format!("{flag_label} wants WxH, got {text:?}"))?;
    let h: usize = right
        .parse()
        .map_err(|_| format!("{flag_label} wants WxH, got {text:?}"))?;
    if w == 0 || h == 0 {
        return Err(format!("{flag_label} dimensions must be > 0, got {text:?}"));
    }
    Ok((w, h))
}

fn parse_footprint(text: &str) -> Result<Option<Footprint>, String> {
    if text.trim().eq_ignore_ascii_case("all") {
        return Ok(None);
    }
    let fp = parse_pos_pair(text, "--footprint")?;
    if !mobile_graphics::ASTC_FOOTPRINTS.contains(&fp) {
        return Err(format!(
            "footprint must be one of {:?}",
            mobile_graphics::ASTC_FOOTPRINTS
        ));
    }
    Ok(Some(fp))
}

fn parse_geometry(text: &str) -> Result<Geometry, String> {
    let normalized = text.trim().to_ascii_lowercase();
    let (dims, fp) = normalized
        .split_once('@')
        .ok_or_else(|| format!("--geometry wants WxH@BXxBY, got {text:?}"))?;
    let (width, height) = parse_pos_pair(dims, "--geometry")?;
    let (bx, by) = parse_pos_pair(fp, "--geometry")?;
    if bx > 12 || by > 12 {
        return Err(format!(
            "ASTC block dimensions must be <= 12 in geometry {text:?}"
        ));
    }
    Ok(Geometry {
        width,
        height,
        bx,
        by,
    })
}

fn parse_hex_hash(text: &str) -> Result<u64, String> {
    let trimmed = text.trim();
    let hex = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    if hex.is_empty() {
        return Err(format!("invalid hex hash {text:?}"));
    }
    u64::from_str_radix(hex, 16).map_err(|_| format!("invalid hex hash {text:?}"))
}

fn build_index(game: &Path) -> Check<Vec<IndexRow>> {
    let root = game.join("WXQ_Data").join("Package").join("builtin");
    let mut dirs: Vec<(String, PathBuf)> = Vec::new();
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        dirs.push((
            entry.file_name().to_string_lossy().into_owned(),
            entry.path(),
        ));
    }
    dirs.sort_by(|a, b| a.0.cmp(&b.0));

    let mut rows = Vec::new();
    for (package_id, directory) in dirs {
        let Ok(package) = Package::open(&directory) else {
            continue;
        };
        let Ok(slots) = scan::build_slot_map(&package, &mut Vec::new()) else {
            continue;
        };
        let mut hashes: Vec<u64> = slots.keys().copied().collect();
        hashes.sort_unstable();
        for file_hash in hashes {
            let chunks = &slots[&file_hash];
            let size: usize = chunks
                .values()
                .map(|slot| slot.slot.uncompressed_size as usize)
                .sum();
            rows.push(IndexRow {
                package: package_id.clone(),
                hash: format!("{file_hash:016X}"),
                hash_u64: file_hash,
                size,
            });
        }
    }
    Ok(rows)
}

fn save_index(rows: &[IndexRow], path: &Path) -> Check<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let payload: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "package": row.package,
                "hash": row.hash,
                "size": row.size,
            })
        })
        .collect();
    let mut writer = BufWriter::new(File::create(path)?);
    serde_json::to_writer(&mut writer, &payload)?;
    writer.flush()?;
    Ok(())
}

fn read_index_json(path: &Path) -> Check<Vec<IndexRow>> {
    let text = fs::read_to_string(path)?;
    let value: Value = serde_json::from_str(&text)?;
    let array = value
        .as_array()
        .ok_or_else(|| format!("index {} must be a JSON array", path.display()))?;
    let mut rows = Vec::with_capacity(array.len());
    for entry in array {
        let package = entry
            .get("package")
            .and_then(Value::as_str)
            .ok_or("index entry missing string 'package'")?
            .to_owned();
        let raw_hash = entry
            .get("hash")
            .and_then(Value::as_str)
            .ok_or("index entry missing string 'hash'")?;
        let hash_u64 = parse_hex_hash(raw_hash)?;
        let size_u64 = entry
            .get("size")
            .and_then(Value::as_u64)
            .ok_or("index entry missing integer 'size'")?;
        rows.push(IndexRow {
            package,
            hash: format!("{hash_u64:016X}"),
            hash_u64,
            size: usize::try_from(size_u64)?,
        });
    }
    Ok(rows)
}

fn load_index(game: &Path, path: &Path, rebuild: bool) -> Check<Vec<IndexRow>> {
    if path.exists() && !rebuild {
        let rows = read_index_json(path)?;
        println!("index: {} assets ({})", rows.len(), path.display());
        return Ok(rows);
    }
    let rows = build_index(game)?;
    save_index(&rows, path)?;
    println!("index: {} assets -> {}", rows.len(), path.display());
    Ok(rows)
}

fn catalog_dimensions(catalog: &CatalogData) -> HashMap<(usize, usize), usize> {
    let mut counts = HashMap::new();
    for graphic in catalog.graphics.values() {
        let (width, height, _fmt) = mobile_graphics::dimensions(graphic);
        if width > 0 && height > 0 {
            *counts.entry((width, height)).or_insert(0) += 1;
        }
    }
    counts
}

fn load_optional_catalog(explicit: Option<&Path>, needed: bool) -> Check<CatalogData> {
    let dir = explicit.map(Path::to_path_buf).unwrap_or_else(default_catalog_dir);
    if !needed && explicit.is_none() && !dir.join("catalog.json.gz").is_file() {
        return Ok(CatalogData::default());
    }
    Ok(catalog::load_catalog(&dir)?)
}

fn candidate_geometries(size: usize, footprint: Option<Footprint>) -> Vec<Geometry> {
    if size == 0 || !size.is_multiple_of(16) {
        return Vec::new();
    }
    let blocks = size / 16;
    let mut divisors = BTreeSet::new();
    divisors.insert(1usize);
    divisors.insert(blocks);
    let mut step = 2usize;
    while step.checked_mul(step).is_some_and(|sq| sq <= blocks) {
        if blocks.is_multiple_of(step) {
            divisors.insert(step);
            divisors.insert(blocks / step);
        }
        step += 1;
    }

    let footprints: &[Footprint] = match footprint {
        Some(ref single) => std::slice::from_ref(single),
        None => &mobile_graphics::ASTC_FOOTPRINTS,
    };

    let mut found = BTreeSet::new();
    for &(bx, by) in footprints {
        for &grid_x in &divisors {
            let grid_y = blocks / grid_x;
            let (Some(width), Some(height)) = (grid_x.checked_mul(bx), grid_y.checked_mul(by))
            else {
                continue;
            };
            if width < 16 || height < 16 {
                continue;
            }
            let aspect = width as f64 / height as f64;
            if !(MIN_ASPECT..=MAX_ASPECT).contains(&aspect) {
                continue;
            }
            found.insert(Geometry {
                width,
                height,
                bx,
                by,
            });
        }
    }

    let mut sorted: Vec<Geometry> = found.into_iter().collect();
    sorted.sort_by_key(|g| {
        let area = g.width.saturating_mul(g.height);
        (std::cmp::Reverse(area), g.bx, g.by, g.width, g.height)
    });
    sorted
}

/// Mean absolute difference between neighbouring luminance pixels in both directions.
fn coherence(top_down_rgba: &[u8], width: usize, height: usize) -> f64 {
    if width < 2 || height < 2 {
        return 0.0;
    }
    let mut grey = Vec::with_capacity(width * height);
    for px in top_down_rgba.as_chunks::<4>().0 {
        let luma = (u32::from(px[0]) * 299 + u32::from(px[1]) * 587 + u32::from(px[2]) * 114 + 500)
            / 1000;
        grey.push(luma as u8);
    }

    let step_x = (width / 256).max(1);
    let step_y = (height / 48).max(1);
    let mut total: u64 = 0;
    let mut count: u64 = 0;
    let mut y = 0usize;
    while y < height {
        let base = y * width;
        let below = base + step_y * width;
        let mut x = 0usize;
        while x + step_x < width {
            let current = grey[base + x];
            total += u64::from(current.abs_diff(grey[base + x + step_x]));
            count += 1;
            if below + x < grey.len() {
                total += u64::from(current.abs_diff(grey[below + x]));
                count += 1;
            }
            x += step_x;
        }
        y += step_y;
    }
    if count == 0 {
        0.0
    } else {
        total as f64 / count as f64
    }
}

fn guess_candidates(
    size: usize,
    counts: &HashMap<(usize, usize), usize>,
    footprint: Option<Footprint>,
    limit: usize,
) -> (Vec<Geometry>, String) {
    let mut best_match: Option<((usize, usize, usize), Geometry)> = None;
    for candidate in candidate_geometries(size, None) {
        let exact = counts.get(&(candidate.width, candidate.height)).copied().unwrap_or(0);
        let swapped = counts.get(&(candidate.height, candidate.width)).copied().unwrap_or(0);
        if exact > 0 || swapped > 0 {
            let rank = (exact, swapped, candidate.width.saturating_mul(candidate.height));
            if best_match.is_none_or(|(best_rank, _)| rank > best_rank) {
                best_match = Some((rank, candidate));
            }
        }
    }
    if let Some((_, candidate)) = best_match {
        let declared = counts
            .get(&(candidate.width, candidate.height))
            .copied()
            .unwrap_or(0);
        return (
            vec![candidate],
            format!(
                "matches catalogued {}x{}, which {declared} catalog entries declare",
                candidate.width, candidate.height
            ),
        );
    }

    let fp_label = footprint
        .map(|(bx, by)| format!("({bx}, {by})"))
        .unwrap_or_else(|| "any footprint".to_owned());
    let mut candidates = candidate_geometries(size, footprint);
    if candidates.is_empty() {
        return (
            Vec::new(),
            format!("no geometry at {fp_label} admits this size"),
        );
    }
    if candidates.len() == 1 {
        return (candidates, format!("the only geometry at {fp_label}"));
    }
    candidates.truncate(limit);
    let n = candidates.len();
    (candidates, format!("most coherent of {n} at {fp_label}"))
}

fn flip_bottom_up_to_top_down(rgba: &[u8], width: usize, height: usize) -> Result<Vec<u8>, String> {
    let row_bytes = width
        .checked_mul(4)
        .ok_or_else(|| "image row byte width overflows".to_owned())?;
    let expected = row_bytes
        .checked_mul(height)
        .ok_or_else(|| "image byte size overflows".to_owned())?;
    if width == 0 || height == 0 {
        return Err("cannot render an empty image".to_owned());
    }
    if rgba.len() != expected {
        return Err(format!(
            "RGBA buffer length {} does not match {width}x{height} ({expected} bytes)",
            rgba.len()
        ));
    }
    let mut flipped = Vec::with_capacity(expected);
    for row in rgba.chunks_exact(row_bytes).rev() {
        flipped.extend_from_slice(row);
    }
    Ok(flipped)
}

fn write_png_chunk(writer: &mut impl Write, kind: &[u8; 4], data: &[u8]) -> Check<()> {
    let mut crc = Crc::new();
    crc.update(kind);
    crc.update(data);
    writer.write_all(&u32::try_from(data.len())?.to_be_bytes())?;
    writer.write_all(kind)?;
    writer.write_all(data)?;
    writer.write_all(&crc.sum().to_be_bytes())?;
    Ok(())
}

fn write_rgb_png(path: &Path, width: usize, height: usize, rgb: &[u8]) -> Check<()> {
    let w = u32::try_from(width)?;
    let h = u32::try_from(height)?;
    if w == 0 || h == 0 {
        return Err("cannot write an empty PNG".into());
    }
    let mut header = [0u8; 13];
    header[..4].copy_from_slice(&w.to_be_bytes());
    header[4..8].copy_from_slice(&h.to_be_bytes());
    header[8..10].copy_from_slice(&[8, 2]); // 8-bit RGB

    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    for row in rgb.chunks_exact(width * 3) {
        encoder.write_all(&[0])?; // filter type 0 (None)
        encoder.write_all(row)?;
    }
    let compressed = encoder.finish()?;

    let mut writer = BufWriter::new(File::create(path)?);
    writer.write_all(b"\x89PNG\r\n\x1a\n")?;
    write_png_chunk(&mut writer, b"IHDR", &header)?;
    write_png_chunk(&mut writer, b"IDAT", &compressed)?;
    write_png_chunk(&mut writer, b"IEND", &[])?;
    writer.flush()?;
    Ok(())
}

fn thumbnail_rgb(
    top_down_rgba: &[u8],
    src_w: usize,
    src_h: usize,
    max_w: usize,
    max_h: usize,
) -> (Vec<u8>, usize, usize) {
    if src_w == 0 || src_h == 0 || max_w == 0 || max_h == 0 {
        return (Vec::new(), 0, 0);
    }
    let scale = (max_w as f64 / src_w as f64)
        .min(max_h as f64 / src_h as f64)
        .min(1.0);
    let dst_w = ((src_w as f64 * scale).round() as usize).max(1).min(max_w);
    let dst_h = ((src_h as f64 * scale).round() as usize).max(1).min(max_h);

    let mut rgb = vec![0u8; dst_w * dst_h * 3];
    for dy in 0..dst_h {
        let sy0 = (dy * src_h) / dst_h;
        let sy1 = (((dy + 1) * src_h) / dst_h).max(sy0 + 1).min(src_h);
        for dx in 0..dst_w {
            let sx0 = (dx * src_w) / dst_w;
            let sx1 = (((dx + 1) * src_w) / dst_w).max(sx0 + 1).min(src_w);
            let mut sum_r: u64 = 0;
            let mut sum_g: u64 = 0;
            let mut sum_b: u64 = 0;
            let mut count: u64 = 0;
            for sy in sy0..sy1 {
                for sx in sx0..sx1 {
                    let off = (sy * src_w + sx) * 4;
                    sum_r += u64::from(top_down_rgba[off]);
                    sum_g += u64::from(top_down_rgba[off + 1]);
                    sum_b += u64::from(top_down_rgba[off + 2]);
                    count += 1;
                }
            }
            let out = (dy * dst_w + dx) * 3;
            rgb[out] = (sum_r / count) as u8;
            rgb[out + 1] = (sum_g / count) as u8;
            rgb[out + 2] = (sum_b / count) as u8;
        }
    }
    (rgb, dst_w, dst_h)
}

/// Compact 5x7 uppercase/symbol bitmap glyph for readable contact-sheet captions.
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '@' => [0b01110, 0b10001, 0b10111, 0b10101, 0b10111, 0b10000, 0b01110],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '_' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        ':' => [0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b01100, 0b00000],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        ' ' => [0; 7],
        _ => [0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11111],
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_text_rgb(
    canvas: &mut [u8],
    canvas_w: usize,
    canvas_h: usize,
    start_x: usize,
    start_y: usize,
    max_x: usize,
    text: &str,
    color: [u8; 3],
) {
    let mut cursor_x = start_x;
    for ch in text.chars() {
        if cursor_x + 5 > max_x || cursor_x + 5 > canvas_w {
            break;
        }
        let rows = glyph_5x7(ch);
        for (ry, bits) in rows.iter().enumerate() {
            let py = start_y + ry;
            if py >= canvas_h {
                break;
            }
            for rx in 0..5 {
                if (bits >> (4 - rx)) & 1 == 1 {
                    let off = (py * canvas_w + cursor_x + rx) * 3;
                    canvas[off..off + 3].copy_from_slice(&color);
                }
            }
        }
        cursor_x += 6;
    }
}

struct SheetEntry {
    caption: String,
    thumb: Vec<u8>,
    width: usize,
    height: usize,
}

struct Sheets {
    out: PathBuf,
    prefix: String,
    cell: (usize, usize),
    columns: usize,
    per_sheet: usize,
    page: Vec<SheetEntry>,
    keys: Vec<String>,
    written: usize,
}

impl Sheets {
    fn new(
        out: PathBuf,
        prefix: String,
        cell: (usize, usize),
        columns: usize,
        per_sheet: usize,
    ) -> Self {
        let mut written = 0usize;
        let head = format!("{prefix}_");
        if let Ok(entries) = fs::read_dir(&out) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|s| s.to_str()) != Some("png") {
                    continue;
                }
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                    && let Some(suffix) = stem.strip_prefix(&head)
                        && let Ok(num) = suffix.parse::<usize>() {
                            written = written.max(num);
                        }
            }
        }
        Self {
            out,
            prefix,
            cell,
            columns: columns.max(1),
            per_sheet: per_sheet.max(1),
            page: Vec::new(),
            keys: Vec::new(),
            written,
        }
    }

    fn add(
        &mut self,
        caption: String,
        top_down_rgba: &[u8],
        src_w: usize,
        src_h: usize,
        key: String,
    ) -> Check<()> {
        let (thumb, width, height) =
            thumbnail_rgb(top_down_rgba, src_w, src_h, self.cell.0, self.cell.1);
        self.page.push(SheetEntry {
            caption,
            thumb,
            width,
            height,
        });
        self.keys.push(key);
        if self.page.len() >= self.per_sheet {
            self.flush()?;
        }
        Ok(())
    }

    fn flush(&mut self) -> Check<Option<PathBuf>> {
        if self.page.is_empty() {
            return Ok(None);
        }
        fs::create_dir_all(&self.out)?;
        let rows = self.page.len().div_ceil(self.columns);
        let row_height = self.cell.1 + CAPTION_HEIGHT;
        let canvas_w = self.cell.0 * self.columns;
        let canvas_h = row_height * rows;
        let mut canvas = vec![0u8; canvas_w * canvas_h * 3];
        for px in canvas.as_chunks_mut::<3>().0 {
            *px = [24, 24, 28];
        }

        for (index, entry) in self.page.iter().enumerate() {
            let cell_x = (index % self.columns) * self.cell.0;
            let cell_y = (index / self.columns) * row_height;
            let paste_x = cell_x + (self.cell.0 - entry.width) / 2;
            let paste_y = cell_y + (self.cell.1 - entry.height) / 2;
            for ty in 0..entry.height {
                let src_off = ty * entry.width * 3;
                let dst_off = ((paste_y + ty) * canvas_w + paste_x) * 3;
                let len = entry.width * 3;
                canvas[dst_off..dst_off + len].copy_from_slice(&entry.thumb[src_off..src_off + len]);
            }
            draw_text_rgb(
                &mut canvas,
                canvas_w,
                canvas_h,
                cell_x + 3,
                cell_y + self.cell.1 + 3,
                cell_x + self.cell.0,
                &entry.caption,
                [215, 215, 215],
            );
        }

        self.written += 1;
        let png_path = self
            .out
            .join(format!("{}_{:04}.png", self.prefix, self.written));
        write_rgb_png(&png_path, canvas_w, canvas_h, &canvas)?;

        let ids_path = self
            .out
            .join(format!("{}_{:04}.ids", self.prefix, self.written));
        fs::write(&ids_path, self.keys.join("\n"))?;

        println!(
            "  {}  {canvas_w}x{canvas_h}  {} cells",
            png_path.display(),
            self.page.len()
        );
        self.page.clear();
        self.keys.clear();
        Ok(Some(png_path))
    }
}

fn rendered_ids(out: &Path, prefix: &str) -> HashSet<String> {
    let mut done = HashSet::new();
    let head = format!("{prefix}_");
    let Ok(entries) = fs::read_dir(out) else {
        return done;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("ids") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if !stem.starts_with(&head) {
            continue;
        }
        if let Ok(content) = fs::read_to_string(&path) {
            for line in content.lines() {
                let trimmed = line.trim();
                if !trimmed.is_empty() {
                    done.insert(trimmed.to_owned());
                }
            }
        }
    }
    done
}

struct AssetReader {
    builtin_root: PathBuf,
    cache: HashMap<String, Option<(Package, SlotMap)>>,
}

impl AssetReader {
    fn new(game: &Path) -> Self {
        Self {
            builtin_root: game.join("WXQ_Data").join("Package").join("builtin"),
            cache: HashMap::new(),
        }
    }

    fn read(&mut self, package_id: &str, file_hash: u64) -> Option<Vec<u8>> {
        if !self.cache.contains_key(package_id) {
            let dir = self.builtin_root.join(package_id);
            let loaded = match Package::open(&dir) {
                Ok(package) => match scan::build_slot_map(&package, &mut Vec::new()) {
                    Ok(slots) => Some((package, slots)),
                    Err(error) => {
                        println!("      pkg {package_id}: {error}");
                        None
                    }
                },
                Err(error) => {
                    println!("      pkg {package_id}: {error}");
                    None
                }
            };
            self.cache.insert(package_id.to_owned(), loaded);
        }
        let (package, slots) = self.cache.get(package_id)?.as_ref()?;
        match read_raw(package, slots, file_hash) {
            Ok(raw) => raw,
            Err(error) => {
                println!("      {package_id}/{file_hash:016X}: {error}");
                None
            }
        }
    }

    fn render(&mut self, row: &IndexRow, geometry: Geometry) -> Option<Vec<u8>> {
        let raw = self.read(&row.package, row.hash_u64)?;
        let expected = geometry.expected_astc_bytes()?;
        if raw.len() != expected {
            println!(
                "      {}/{}: {} B is not {}",
                row.package,
                row.hash,
                raw.len(),
                geometry.label()
            );
            return None;
        }
        let bottom_up = match mobile_graphics::decode_astc(
            &raw,
            geometry.width,
            geometry.height,
            geometry.bx,
            geometry.by,
        ) {
            Ok(bytes) => bytes,
            Err(error) => {
                println!("      {}/{}: decode error: {error}", row.package, row.hash);
                return None;
            }
        };
        flip_bottom_up_to_top_down(&bottom_up, geometry.width, geometry.height).ok()
    }

    fn render_best(
        &mut self,
        row: &IndexRow,
        candidates: &[Geometry],
    ) -> (Geometry, Option<Vec<u8>>) {
        if candidates.len() == 1 {
            return (candidates[0], self.render(row, candidates[0]));
        }
        let mut best: Option<(f64, Geometry, Vec<u8>)> = None;
        for &geometry in candidates {
            let Some(rgba) = self.render(row, geometry) else {
                continue;
            };
            let score = coherence(&rgba, geometry.width, geometry.height);
            if best.as_ref().is_none_or(|(best_score, _, _)| score < *best_score) {
                best = Some((score, geometry, rgba));
            }
        }
        match best {
            Some((_, geometry, rgba)) => (geometry, Some(rgba)),
            None => (candidates[0], None),
        }
    }
}

fn csv_escape(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_owned()
    }
}

fn write_manifest(
    rows: &[&IndexRow],
    out: &Path,
    counts: &HashMap<(usize, usize), usize>,
    footprint: Option<Footprint>,
) -> Check<()> {
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let mut sorted: Vec<&IndexRow> = rows.to_vec();
    sorted.sort_by(|a, b| a.hash.cmp(&b.hash));

    let mut writer = BufWriter::new(File::create(out)?);
    writeln!(writer, "package,id,uncompressed_bytes,geometry,basis")?;
    for row in &sorted {
        let (candidates, why) = guess_candidates(row.size, counts, footprint, 8);
        let geometry = candidates
            .first()
            .map(|g| g.label())
            .unwrap_or_default();
        writeln!(
            writer,
            "{},{},{},{},{}",
            csv_escape(&row.package),
            row.hash,
            row.size,
            geometry,
            csv_escape(&why),
        )?;
    }
    writer.flush()?;
    println!("  manifest: {} assets -> {}", sorted.len(), out.display());
    Ok(())
}

fn select_rows<'a>(rows: &'a [IndexRow], args: &CliArgs) -> Vec<&'a IndexRow> {
    let mut chosen: Vec<&'a IndexRow> = if args.all {
        rows.iter().collect()
    } else {
        let packages: HashSet<&str> = args.filter_packages.iter().map(String::as_str).collect();
        let sizes: HashSet<usize> = args.filter_sizes.iter().copied().collect();
        rows.iter()
            .filter(|row| packages.contains(row.package.as_str()) || sizes.contains(&row.size))
            .collect()
    };

    if let Some(min_size) = args.min_size {
        chosen.retain(|row| row.size >= min_size);
    }
    if let Some(max_size) = args.max_size {
        chosen.retain(|row| row.size <= max_size);
    }

    match args.order {
        SortOrder::SizeDesc => chosen.sort_by(|a, b| {
            b.size
                .cmp(&a.size)
                .then_with(|| a.package.cmp(&b.package))
                .then_with(|| a.hash.cmp(&b.hash))
        }),
        SortOrder::SizeAsc => chosen.sort_by(|a, b| {
            a.size
                .cmp(&b.size)
                .then_with(|| a.package.cmp(&b.package))
                .then_with(|| a.hash.cmp(&b.hash))
        }),
        SortOrder::Id => chosen.sort_by(|a, b| a.hash.cmp(&b.hash)),
    }
    chosen
}

fn report_sizes(rows: &[IndexRow], top: usize, footprint: Option<Footprint>) {
    let mut counts: HashMap<usize, usize> = HashMap::new();
    for row in rows {
        *counts.entry(row.size).or_insert(0) += 1;
    }
    let texture_sizes = counts
        .keys()
        .filter(|&&size| !candidate_geometries(size, footprint).is_empty())
        .count();
    let fp_label = footprint
        .map(|(bx, by)| format!("({bx}, {by})"))
        .unwrap_or_else(|| "any footprint".to_owned());

    println!(
        "\n{} distinct uncompressed sizes across {} assets; {} of them admit a texture at {}",
        counts.len(),
        rows.len(),
        texture_sizes,
        fp_label
    );
    println!("  {:>9}{:>8}  geometries  candidates", "size", "count");

    let mut ranked: Vec<(usize, usize)> = counts.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
    for (size, count) in ranked.into_iter().take(top) {
        let geometries = candidate_geometries(size, footprint);
        let summary = if geometries.is_empty() {
            "not a texture at this footprint".to_owned()
        } else {
            let shown = geometries
                .iter()
                .take(3)
                .map(|g| g.label())
                .collect::<Vec<_>>()
                .join(", ");
            if geometries.len() > 3 {
                format!("{shown} ...")
            } else {
                shown
            }
        };
        println!(
            "  {:>9}{:>8}{:>12}  {summary}",
            size,
            count,
            geometries.len()
        );
    }
}

fn report_packages(rows: &[IndexRow]) {
    let mut stats: HashMap<&str, (usize, usize)> = HashMap::new();
    for row in rows {
        let entry = stats.entry(row.package.as_str()).or_insert((0, 0));
        entry.0 += 1;
        entry.1 = entry.1.max(row.size);
    }
    let mut ranked: Vec<(&str, usize, usize)> = stats
        .into_iter()
        .map(|(pkg, (count, biggest))| (pkg, count, biggest))
        .collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));

    println!("\n{} packages carrying assets", ranked.len());
    for (pkg, count, biggest) in ranked {
        println!("  pkg {pkg:<12}{count:>7} assets, largest {biggest} B");
    }
}

fn report_diagnose(rows: &[IndexRow], catalog: &CatalogData) {
    let device_size: HashMap<u64, usize> = rows.iter().map(|r| (r.hash_u64, r.size)).collect();

    println!("\n[1] the footprints the device encodes at, for the catalogued textures it carries");
    let mut footprints: HashMap<String, usize> = HashMap::new();
    let mut ambiguous: Vec<String> = Vec::new();
    let mut absent = 0usize;

    for graphic in catalog.graphics.values() {
        let (width, height, _fmt) = mobile_graphics::dimensions(graphic);
        if width == 0 || height == 0 {
            continue;
        }
        let Some(hash_str) = graphic.get("hash").and_then(Value::as_str) else {
            continue;
        };
        let Ok(file_hash) = parse_hex_hash(hash_str) else {
            continue;
        };
        let Some(&size) = device_size.get(&file_hash) else {
            absent += 1;
            continue;
        };
        let hits: Vec<String> = mobile_graphics::ASTC_FOOTPRINTS
            .iter()
            .filter(|&&(bx, by)| width.div_ceil(bx) * height.div_ceil(by) * 16 == size)
            .map(|&(bx, by)| format!("{bx}x{by}"))
            .collect();
        if hits.len() == 1 {
            *footprints.entry(hits[0].clone()).or_insert(0) += 1;
        } else if hits.len() > 1 {
            ambiguous.push(format!("{hash_str} {width}x{height} {size} B -> {hits:?}"));
        } else {
            absent += 1;
        }
    }

    let mut ranked_fp: Vec<(String, usize)> = footprints.into_iter().collect();
    ranked_fp.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    for (fp, count) in ranked_fp {
        println!("    {fp:<8}{count} catalogued textures");
    }
    println!("    carrying a size no footprint of their own dimensions explains: {absent}");
    println!("    explaining more than one footprint: {}", ambiguous.len());
    for detail in ambiguous.iter().take(4) {
        println!("      {detail}");
    }

    println!("\n[2] how ambiguous a blind render is, per footprint");
    let mut counts: HashMap<usize, usize> = HashMap::new();
    for row in rows {
        *counts.entry(row.size).or_insert(0) += 1;
    }
    for (fp, label) in [(Some(DEFAULT_FOOTPRINT), "(4, 4)"), (None, "any")] {
        let mut buckets: BTreeMap<usize, usize> = BTreeMap::new();
        for &size in counts.keys() {
            let bucket = candidate_geometries(size, fp).len().min(4);
            *buckets.entry(bucket).or_insert(0) += 1;
        }
        println!("    at {label}: sizes by geometry count {buckets:?}   (4 means 4 or more)");
    }

    println!("    the most ambiguous sizes at all six footprints:");
    let mut worst: Vec<(usize, usize, usize)> = counts
        .iter()
        .map(|(&size, &assets)| (candidate_geometries(size, None).len(), size, assets))
        .collect();
    worst.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    for (count, size, assets) in worst.into_iter().take(5) {
        let options = candidate_geometries(size, None)
            .into_iter()
            .take(3)
            .map(|g| g.label())
            .collect::<Vec<_>>()
            .join(", ");
        println!("      {size:>9} B  {assets:>6} assets  {count:>3} geometries: {options}");
    }
}

fn next_value(
    flag: &str,
    inline: Option<&str>,
    iter: &mut impl Iterator<Item = OsString>,
) -> Result<OsString, String> {
    if let Some(value) = inline {
        return Ok(OsString::from(value));
    }
    iter.next()
        .ok_or_else(|| format!("missing value for {flag}"))
}

fn next_utf8(
    flag: &str,
    inline: Option<&str>,
    iter: &mut impl Iterator<Item = OsString>,
) -> Result<String, String> {
    next_value(flag, inline, iter)?
        .into_string()
        .map_err(|_| format!("{flag} must be valid UTF-8"))
}

fn next_usize(
    flag: &str,
    inline: Option<&str>,
    iter: &mut impl Iterator<Item = OsString>,
) -> Result<usize, String> {
    let raw = next_utf8(flag, inline, iter)?;
    raw.trim()
        .parse::<usize>()
        .map_err(|_| format!("invalid {flag} value {raw:?}"))
}

fn parse_args<I>(args: I) -> Result<Option<CliArgs>, String>
where
    I: IntoIterator<Item = OsString>,
{
    let mut iter = args.into_iter();
    let mut game: Option<PathBuf> = None;
    let mut index = PathBuf::from(DEFAULT_INDEX_REL);
    let mut rebuild = false;
    let mut catalog: Option<PathBuf> = None;
    let mut sizes = false;
    let mut packages = false;
    let mut diagnose = false;
    let mut top = 25usize;
    let mut footprint: Option<Footprint> = Some(DEFAULT_FOOTPRINT);
    let mut filter_sizes = Vec::new();
    let mut filter_packages = Vec::new();
    let mut all = false;
    let mut candidates: Option<usize> = None;
    let mut geometry: Option<Geometry> = None;
    let mut guess = false;
    let mut render = false;
    let mut limit: Option<usize> = None;
    let mut min_size: Option<usize> = None;
    let mut max_size: Option<usize> = None;
    let mut columns = 6usize;
    let mut per_sheet = 48usize;
    let mut cell = DEFAULT_CELL;
    let mut out: Option<PathBuf> = None;
    let mut manifest: Option<PathBuf> = None;
    let mut order = SortOrder::SizeDesc;
    let mut resume = false;
    let mut trace = false;
    let mut skip = HashSet::new();

    while let Some(raw_flag) = iter.next() {
        let Some(flag_str) = raw_flag.to_str() else {
            return Err("arguments must be valid UTF-8".to_owned());
        };
        let (flag, inline) = match flag_str.split_once('=') {
            Some((k, v)) if k.starts_with("--") => (k, Some(v)),
            _ => (flag_str, None),
        };
        match flag {
            "-h" | "--help" => return Ok(None),
            "--game" => game = Some(PathBuf::from(next_value(flag, inline, &mut iter)?)),
            "--index" => index = PathBuf::from(next_value(flag, inline, &mut iter)?),
            "--rebuild" | "--rebuild-index" => rebuild = true,
            "--catalog" => catalog = Some(PathBuf::from(next_value(flag, inline, &mut iter)?)),
            "--sizes" => sizes = true,
            "--packages" => packages = true,
            "--diagnose" => diagnose = true,
            "--top" => top = next_usize(flag, inline, &mut iter)?,
            "--footprint" => {
                let raw = next_utf8(flag, inline, &mut iter)?;
                footprint = parse_footprint(&raw)?;
            }
            "--size" => filter_sizes.push(next_usize(flag, inline, &mut iter)?),
            "--package" => filter_packages.push(next_utf8(flag, inline, &mut iter)?),
            "--all" => all = true,
            "--candidates" => candidates = Some(next_usize(flag, inline, &mut iter)?),
            "--geometry" => {
                let raw = next_utf8(flag, inline, &mut iter)?;
                geometry = Some(parse_geometry(&raw)?);
            }
            "--guess" => guess = true,
            "--render" => render = true,
            "--limit" => limit = Some(next_usize(flag, inline, &mut iter)?),
            "--min-size" => min_size = Some(next_usize(flag, inline, &mut iter)?),
            "--max-size" => max_size = Some(next_usize(flag, inline, &mut iter)?),
            "--columns" => columns = next_usize(flag, inline, &mut iter)?,
            "--per-sheet" => per_sheet = next_usize(flag, inline, &mut iter)?,
            "--cell" => {
                let raw = next_utf8(flag, inline, &mut iter)?;
                cell = parse_pos_pair(&raw, "--cell")?;
            }
            "--out" => out = Some(PathBuf::from(next_value(flag, inline, &mut iter)?)),
            "--manifest" => manifest = Some(PathBuf::from(next_value(flag, inline, &mut iter)?)),
            "--order" => {
                let raw = next_utf8(flag, inline, &mut iter)?;
                order = match raw.as_str() {
                    "size-desc" => SortOrder::SizeDesc,
                    "size-asc" => SortOrder::SizeAsc,
                    "id" => SortOrder::Id,
                    _ => {
                        return Err(format!(
                            "invalid --order {raw:?}: expected size-desc, size-asc, or id"
                        ));
                    }
                };
            }
            "--resume" => resume = true,
            "--trace" => trace = true,
            "--skip" => {
                skip.insert(next_utf8(flag, inline, &mut iter)?.to_ascii_uppercase());
            }
            other => return Err(format!("unrecognized argument: {other}")),
        }
    }

    let game = game.ok_or_else(|| "--game is required".to_owned())?;
    Ok(Some(CliArgs {
        game,
        index,
        rebuild,
        catalog,
        sizes,
        packages,
        diagnose,
        top,
        footprint,
        filter_sizes,
        filter_packages,
        all,
        candidates,
        geometry,
        guess,
        render,
        limit,
        min_size,
        max_size,
        columns,
        per_sheet,
        cell,
        out,
        manifest,
        order,
        resume,
        trace,
        skip,
    }))
}

fn execute(args: &CliArgs) -> Check<ExitCode> {
    let rows = load_index(&args.game, &args.index, args.rebuild)?;

    if args.sizes {
        report_sizes(&rows, args.top, args.footprint);
    }
    if args.packages {
        report_packages(&rows);
    }

    let needs_catalog = args.diagnose || args.manifest.is_some() || args.render;
    let catalog = load_optional_catalog(args.catalog.as_deref(), args.diagnose)?;
    if args.diagnose {
        report_diagnose(&rows, &catalog);
    }
    let dimensions = if needs_catalog {
        catalog_dimensions(&catalog)
    } else {
        HashMap::new()
    };

    let mut reader = AssetReader::new(&args.game);

    if let Some(target_size) = args.candidates {
        let Some(chosen) = rows.iter().find(|row| row.size == target_size) else {
            println!("\nno asset has an uncompressed size of {target_size} B");
            return Ok(ExitCode::from(1));
        };
        let options = candidate_geometries(target_size, args.footprint);
        println!(
            "\n{target_size} B ({} plausible geometries), rendering one asset at each:",
            options.len()
        );
        let mut writer = args.out.as_ref().map(|out| {
            Sheets::new(out.clone(), format!("candidates_{target_size}"), args.cell, 2, 12)
        });
        for geometry in options.into_iter().take(12) {
            if let Some(rgba) = reader.render(chosen, geometry)
                && let Some(ref mut sheets) = writer {
                    sheets.add(
                        geometry.label(),
                        &rgba,
                        geometry.width,
                        geometry.height,
                        chosen.hash.clone(),
                    )?;
                }
        }
        if let Some(ref mut sheets) = writer {
            sheets.flush()?;
        }
    }

    if let Some(manifest_path) = &args.manifest {
        let chosen = select_rows(&rows, args);
        if chosen.is_empty() {
            return Err("--manifest needs --size, --package or --all".into());
        }
        write_manifest(&chosen, manifest_path, &dimensions, args.footprint)?;
    }

    if args.render {
        let mut selection = select_rows(&rows, args);
        if selection.is_empty() {
            return Err("--render needs --size, --package or --all".into());
        }
        if args.all && args.limit.is_none() {
            println!(
                "  --all with no --limit: rendering every one of {} assets",
                selection.len()
            );
        }
        if args.resume
            && let Some(out) = &args.out {
                let done = rendered_ids(out, "assets");
                let before = selection.len();
                selection.retain(|row| !done.contains(&row.hash));
                println!(
                    "  resume: {} already on a sheet, {} to go",
                    before - selection.len(),
                    selection.len()
                );
            }
        if let Some(limit) = args.limit {
            selection.truncate(limit);
        }
        println!("\nrendering {} assets", selection.len());
        if args.geometry.is_none() && !args.guess {
            return Err("pass --geometry, or --guess to use the rule of thumb".into());
        }

        let mut writer = args
            .out
            .as_ref()
            .map(|out| Sheets::new(out.clone(), "assets".to_owned(), args.cell, args.columns, args.per_sheet));
        let mut reasons: HashMap<String, usize> = HashMap::new();
        let mut not_textures = 0usize;
        let mut rendered = 0usize;

        for row in selection {
            if args.skip.contains(&row.hash) {
                continue;
            }
            if args.trace {
                eprintln!("TRACE {} {} {}", row.package, row.hash, row.size);
            }
            let result = if let Some(fixed) = args.geometry {
                (fixed, reader.render(row, fixed))
            } else {
                let (candidates, why) = guess_candidates(row.size, &dimensions, args.footprint, 8);
                if candidates.is_empty() {
                    not_textures += 1;
                    continue;
                }
                let (chosen_geom, img) = reader.render_best(row, &candidates);
                let reason = format!("{}  ({why})", chosen_geom.label());
                *reasons.entry(reason).or_insert(0) += 1;
                (chosen_geom, img)
            };
            if let (geometry, Some(rgba)) = result {
                rendered += 1;
                if let Some(ref mut sheets) = writer {
                    sheets.add(
                        format!("{} pkg {}", row.hash, row.package),
                        &rgba,
                        geometry.width,
                        geometry.height,
                        row.hash.clone(),
                    )?;
                }
            }
        }
        if let Some(ref mut sheets) = writer {
            sheets.flush()?;
        }
        println!("  rendered {rendered} assets, {not_textures} were not textures");
        if !reasons.is_empty() {
            println!("  geometries chosen by the rule of thumb:");
            let mut ranked: Vec<(String, usize)> = reasons.into_iter().collect();
            ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            for (reason, count) in ranked {
                println!("    {count:>6} assets  {reason}");
            }
        }
    }

    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    let args = match parse_args(std::env::args_os().skip(1)) {
        Ok(Some(args)) => args,
        Ok(None) => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("error: {message}\n\n{HELP}");
            return ExitCode::from(2);
        }
    };

    match execute(&args) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hokace_codecs::png;
    use hokace_core::qts_insert::{self, CHUNK_SIZE_AT, RAW_LENGTH_AT};
    use hokace_core::qts_relocate::{LEAF_TYPE, PAGE, Shard};

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> std::io::Result<Self> {
            let path = std::env::temp_dir().join(format!(
                "hokace-browse-assets-{}",
                hokace_core::pyos::random_hex()
            ));
            fs::create_dir_all(&path)?;
            Ok(Self(path))
        }

        fn path(&self) -> &Path {
            &self.0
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
            let payload = if compression == 0 {
                raw.to_vec()
            } else if compression == 4 {
                mobile_graphics::oodle_stored(raw)
            } else {
                qts_insert::encode(raw, compression)?
                    .ok_or("unsupported compression in synthetic fixture")?
            };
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

    fn astc_void_extent_block(r: u8, g: u8, b: u8, a: u8) -> [u8; 16] {
        [
            0xfc, 0xfd, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0, r, 0, g, 0, b, 0, a,
        ]
    }

    #[test]
    fn parse_geometry_footprint_and_args() {
        assert_eq!(
            parse_geometry("568x324@12x12").unwrap(),
            Geometry {
                width: 568,
                height: 324,
                bx: 12,
                by: 12,
            }
        );
        assert_eq!(parse_footprint("4x4").unwrap(), Some((4, 4)));
        assert_eq!(parse_footprint("all").unwrap(), None);
        assert!(parse_footprint("7x7").is_err());
        assert!(parse_geometry("568x324").is_err());
        assert!(parse_geometry("0x324@4x4").is_err());

        let to_os = |items: &[&str]| items.iter().map(OsString::from).collect::<Vec<_>>();
        assert!(parse_args(to_os(&["--help"])).unwrap().is_none());
        assert!(parse_args(to_os(&["--sizes"])).is_err());

        let parsed = parse_args(to_os(&[
            "--game=dump",
            "--sizes",
            "--diagnose",
            "--rebuild-index",
            "--candidates=256",
            "--package=19",
            "--geometry=16x16@4x4",
            "--guess",
            "--index=idx.json",
            "--out=out_dir",
            "--skip=abcd",
        ]))
        .unwrap()
        .unwrap();
        assert!(parsed.sizes);
        assert!(parsed.diagnose);
        assert!(parsed.rebuild);
        assert_eq!(parsed.candidates, Some(256));
        assert_eq!(parsed.filter_packages, vec!["19"]);
        assert_eq!(parsed.index, PathBuf::from("idx.json"));
        assert!(parsed.skip.contains("ABCD"));
    }

    #[test]
    fn candidate_geometries_factorization_and_aspect_filter() {
        assert!(candidate_geometries(0, Some((4, 4))).is_empty());
        assert!(candidate_geometries(17, Some((4, 4))).is_empty());

        // 16 blocks * 16 B = 256 B at 4x4 => 4x4 blocks => 16x16 pixels (aspect 1.0)
        // 2x8 blocks => 8x32 (filtered out, width < 16)
        let c4 = candidate_geometries(256, Some((4, 4)));
        assert_eq!(
            c4,
            vec![Geometry {
                width: 16,
                height: 16,
                bx: 4,
                by: 4,
            }]
        );

        // 16 blocks at 8x8 => 32x32, 64x16 (aspect 4.0 -> filtered out), 16x64 (0.25 -> filtered out)
        let c8 = candidate_geometries(256, Some((8, 8)));
        assert_eq!(
            c8,
            vec![Geometry {
                width: 32,
                height: 32,
                bx: 8,
                by: 8,
            }]
        );

        // All footprints include 12x12 (highest area first)
        let all = candidate_geometries(256, None);
        assert!(all.len() >= 6);
        assert_eq!(all[0].bx, 12);
        assert_eq!(all[0].by, 12);
        for g in &all {
            assert!(g.width >= 16 && g.height >= 16);
            let aspect = g.width as f64 / g.height as f64;
            assert!((MIN_ASPECT..=MAX_ASPECT).contains(&aspect));
        }
    }

    #[test]
    fn coherence_and_guess_candidates_work_as_expected() {
        // Smooth solid image has 0.0 coherence.
        let solid = vec![128u8; 32 * 32 * 4];
        assert_eq!(coherence(&solid, 32, 32), 0.0);

        // Alternating vertical stripes have high horizontal difference.
        let mut stripes = vec![0u8; 32 * 32 * 4];
        for y in 0..32 {
            for x in 0..32 {
                let v = if x % 2 == 0 { 0u8 } else { 255u8 };
                let off = (y * 32 + x) * 4;
                stripes[off..off + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        assert!(coherence(&stripes, 32, 32) > 100.0);

        // Exact catalog dimension match beats swapped orientation.
        let mut counts = HashMap::new();
        counts.insert((32, 16), 5usize);
        counts.insert((16, 32), 1usize);
        let size = (32 / 4) * (16 / 4) * 16;
        let (geoms, why) = guess_candidates(size, &counts, Some((4, 4)), 8);
        assert_eq!(geoms.len(), 1);
        assert_eq!((geoms[0].width, geoms[0].height), (32, 16));
        assert!(why.contains("5 catalog entries declare"));
    }

    #[test]
    fn synthetic_qtsvfs_index_reload_candidates_and_contact_sheets() -> Check<()> {
        let scratch = Scratch::new()?;
        let game = scratch.path().join("game");
        let builtin = game.join("WXQ_Data").join("Package").join("builtin");

        // 4x4 grid of 4x4 ASTC blocks => 16x16 image, 256 bytes uncompressed.
        let mut raw_astc = Vec::with_capacity(256);
        for row in 0..4u8 {
            for col in 0..4u8 {
                let r = if row < 2 { 255 } else { 0 };
                let g = if col < 2 { 255 } else { 0 };
                raw_astc.extend_from_slice(&astc_void_extent_block(r, g, 40, 255));
            }
        }
        let hash_a: u64 = 0x1111_2222_3333_4444;
        let hash_b: u64 = 0xAAAA_BBBB_CCCC_DDDD;
        build_synthetic_package(
            &builtin.join("19"),
            "19",
            &[(hash_a, 0x101, 4, &raw_astc), (hash_b, 0x102, 0, &raw_astc)],
        )?;

        let index_path = scratch.path().join("cache/asset_index.json");
        let rows = load_index(&game, &index_path, false)?;
        assert_eq!(rows.len(), 2);
        assert!(index_path.is_file());

        // Reload from cache without rebuilding.
        let reloaded = load_index(&game, &index_path, false)?;
        assert_eq!(reloaded, rows);

        // Rebuild overwrites cache cleanly.
        let rebuilt = load_index(&game, &index_path, true)?;
        assert_eq!(rebuilt, rows);

        // Render contact sheet and sidecar via AssetReader + Sheets.
        let out_dir = scratch.path().join("out");
        let geom = Geometry {
            width: 16,
            height: 16,
            bx: 4,
            by: 4,
        };
        let mut reader = AssetReader::new(&game);
        let mut sheets = Sheets::new(out_dir.clone(), "assets".to_owned(), (64, 48), 2, 4);
        for row in &reloaded {
            let rgba = reader.render(row, geom).expect("synthetic ASTC should decode");
            sheets.add(
                format!("{} pkg {}", row.hash, row.package),
                &rgba,
                geom.width,
                geom.height,
                row.hash.clone(),
            )?;
        }
        let png_path = sheets.flush()?.expect("sheet should be written");
        assert!(png_path.is_file());

        let (sheet_w, sheet_h, _rgba) = png::decode_rgba(&fs::read(&png_path)?)?;
        assert_eq!(sheet_w, 128);
        assert_eq!(sheet_h, (48 + CAPTION_HEIGHT) as u32);

        let done = rendered_ids(&out_dir, "assets");
        assert!(done.contains("1111222233334444"));
        assert!(done.contains("AAAABBBBCCCCDDDD"));

        // Ensure resumed Sheets instance increments sheet number.
        let resumed = Sheets::new(out_dir.clone(), "assets".to_owned(), (64, 48), 2, 4);
        assert_eq!(resumed.written, 1);

        // Manifest CSV generation works without game dump.
        let manifest_path = scratch.path().join("manifest.csv");
        let row_refs: Vec<&IndexRow> = reloaded.iter().collect();
        write_manifest(&row_refs, &manifest_path, &HashMap::new(), Some((4, 4)))?;
        let csv = fs::read_to_string(&manifest_path)?;
        assert!(csv.starts_with("package,id,uncompressed_bytes,geometry,basis\n"));
        assert!(csv.contains("19,1111222233334444,256,16x16@4x4,"));

        Ok(())
    }

    #[test]
    fn report_helpers_do_not_panic_with_empty_or_sample_data() {
        let rows = vec![IndexRow {
            package: "19".to_owned(),
            hash: "0000000000000001".to_owned(),
            hash_u64: 1,
            size: 256,
        }];
        report_sizes(&rows, 5, Some((4, 4)));
        report_packages(&rows);
        report_diagnose(&rows, &CatalogData::default());
    }
}
