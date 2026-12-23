//! Render a catalog payload or a device ASTC texture to PNG, so a texture can be identified by eye.
//!
//! Port of `tools/research/render_texture.py`:
//! - Catalog payload at declared PC geometry:
//!   `render_texture --hash <HEX> --out <DIR> [--catalog <DIR>]`
//! - Device ASTC textures by hash or exact uncompressed byte size:
//!   `render_texture --game <DIR> (--hash <HEX> | --size <BYTES>) [--geometry <WxH@BxB>] [--catalog <DIR>] --out <DIR>`

use std::collections::{BTreeMap, HashMap};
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
use serde_json::Value;

type Check<T> = Result<T, Box<dyn Error>>;
type SlotMap = HashMap<u64, BTreeMap<u32, Slot>>;

const HELP: &str = "\
Render a catalog payload or a device ASTC texture to PNG, so a texture can be identified by eye.

Usage:
  render_texture --hash <HEX> --out <DIR> [--catalog <DIR>]
  render_texture --game <DIR> (--hash <HEX> | --size <BYTES>) [--geometry <WxH@BxB>] [--catalog <DIR>] --out <DIR>

Options:
  --game <DIR>          Dumped game directory holding WXQ_Data/Package/builtin
  --hash <HEX>          Catalog hash (renders its payload) or device asset hash
  --size <BYTES>        Render every device asset whose uncompressed size is exactly this
  --geometry <WxH@BxB>  Decode the device asset as WxH@BXxBY, e.g. 592x824@8x8
  --catalog <DIR>       Catalog directory containing catalog.json.gz (default: resources/catalog)
  --out <DIR>           Output directory for rendered PNGs (required)
  -h, --help            Print this help message";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DeviceAsset {
    package_id: String,
    file_hash: u64,
    uncompressed_size: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliArgs {
    game: Option<PathBuf>,
    hash: Option<String>,
    size: Option<usize>,
    geometry: Option<Geometry>,
    catalog: Option<PathBuf>,
    out: PathBuf,
}

fn default_catalog_dir() -> PathBuf {
    let local = PathBuf::from("resources").join("catalog");
    if local.join("catalog.json.gz").is_file() {
        return local;
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../resources/catalog")
}

/// Parse `592x824@8x8` into `Geometry { width: 592, height: 824, bx: 8, by: 8 }`.
fn parse_geometry(text: &str) -> Result<Geometry, String> {
    let normalized = text.trim().to_ascii_lowercase();
    let (size, footprint) = normalized
        .split_once('@')
        .ok_or_else(|| format!("invalid geometry {text:?}: expected WxH@BXxBY"))?;
    let (w_str, h_str) = size
        .split_once('x')
        .ok_or_else(|| format!("invalid geometry {text:?}: expected WxH@BXxBY"))?;
    let (bx_str, by_str) = footprint
        .split_once('x')
        .ok_or_else(|| format!("invalid geometry {text:?}: expected WxH@BXxBY"))?;

    let parse_pos = |part: &str, label: &str| -> Result<usize, String> {
        let value: usize = part
            .parse()
            .map_err(|_| format!("invalid {label} in geometry {text:?}"))?;
        if value == 0 {
            return Err(format!("{label} must be > 0 in geometry {text:?}"));
        }
        Ok(value)
    };

    let width = parse_pos(w_str, "width")?;
    let height = parse_pos(h_str, "height")?;
    let bx = parse_pos(bx_str, "block width")?;
    let by = parse_pos(by_str, "block height")?;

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

fn sanitize_label(label: Option<&str>, fallback: &str) -> String {
    let raw = label.filter(|s| !s.is_empty()).unwrap_or(fallback);
    raw.replace([' ', '/'], "-")
}

/// Flip bottom-up Unity/PC/ASTC RGBA8 rows to top-down PNG row order.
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
            "RGBA buffer length {} does not match {}x{} ({expected} bytes)",
            rgba.len(),
            width,
            height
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

/// Encode bottom-up RGBA8 pixels as a top-down RGBA8 PNG byte vector.
fn encode_bottom_up_as_png(rgba: &[u8], width: usize, height: usize) -> Check<Vec<u8>> {
    let top_down = flip_bottom_up_to_top_down(rgba, width, height)?;
    let w = u32::try_from(width)?;
    let h = u32::try_from(height)?;

    let mut header = [0u8; 13];
    header[..4].copy_from_slice(&w.to_be_bytes());
    header[4..8].copy_from_slice(&h.to_be_bytes());
    header[8..10].copy_from_slice(&[8, 6]); // 8-bit RGBA

    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    for row in top_down.chunks_exact(width * 4) {
        encoder.write_all(&[0])?; // filter type 0 (None)
        encoder.write_all(row)?;
    }
    let compressed = encoder.finish()?;

    let mut png_bytes = Vec::new();
    png_bytes.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    write_png_chunk(&mut png_bytes, b"IHDR", &header)?;
    write_png_chunk(&mut png_bytes, b"IDAT", &compressed)?;
    write_png_chunk(&mut png_bytes, b"IEND", &[])?;
    Ok(png_bytes)
}

fn save_png(rgba: &[u8], width: usize, height: usize, out: &Path, name: &str) -> Check<PathBuf> {
    fs::create_dir_all(out)?;
    let path = out.join(format!("{name}.png"));
    let bytes = encode_bottom_up_as_png(rgba, width, height)?;
    let mut writer = BufWriter::new(File::create(&path)?);
    writer.write_all(&bytes)?;
    writer.flush()?;
    println!("  {}  {width}x{height}", path.display());
    Ok(path)
}

fn render_catalog(
    catalog: &CatalogData,
    catalog_dir: &Path,
    hexhash: &str,
    out: &Path,
) -> Check<Option<PathBuf>> {
    let file_hash = parse_hex_hash(hexhash)?;
    let canonical = format!("{file_hash:016X}");
    let Some(graphic) = catalog.graphics.get(&i128::from(file_hash)) else {
        println!("  {canonical} is not in the catalog");
        return Ok(None);
    };
    let (width, height, fmt) = mobile_graphics::dimensions(graphic);
    let Some(fmt) = fmt.filter(|f| mobile_graphics::PC_FORMATS.contains(&f.as_str())) else {
        println!("  {canonical} declares no usable geometry");
        return Ok(None);
    };
    if width == 0 || height == 0 {
        println!("  {canonical} declares no usable geometry");
        return Ok(None);
    }
    let payload_rel = graphic
        .get("payload")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{canonical} is missing a catalog payload path"))?;
    let payload = fs::read(catalog_dir.join(payload_rel))?;
    let label = sanitize_label(graphic.get("label").and_then(Value::as_str), "?");
    let rgba = mobile_graphics::decode_pc(&payload, width, height, &fmt)?;
    let path = save_png(
        &rgba,
        width,
        height,
        out,
        &format!("catalog_{canonical}_{label}_{width}x{height}"),
    )?;
    Ok(Some(path))
}

/// Find `(package id, file hash, uncompressed size)` for every asset matching the selector.
fn device_assets(
    game: &Path,
    size: Option<usize>,
    wanted: Option<u64>,
) -> Check<Vec<DeviceAsset>> {
    let root = game.join("WXQ_Data").join("Package").join("builtin");
    let mut dirs: Vec<(String, PathBuf)> = Vec::new();
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        dirs.push((name, entry.path()));
    }
    dirs.sort_by(|a, b| a.0.cmp(&b.0));

    let mut found = Vec::new();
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
            if wanted.is_some_and(|w| file_hash != w) {
                continue;
            }
            let chunks = &slots[&file_hash];
            let total: usize = chunks
                .values()
                .map(|slot| slot.slot.uncompressed_size as usize)
                .sum();
            if wanted.is_none() && Some(total) != size {
                continue;
            }
            found.push(DeviceAsset {
                package_id: package_id.clone(),
                file_hash,
                uncompressed_size: total,
            });
        }
    }
    Ok(found)
}

fn render_device(
    game: &Path,
    out: &Path,
    size: Option<usize>,
    hexhash: Option<&str>,
    geometry: Option<Geometry>,
    catalog: &CatalogData,
) -> Check<Vec<PathBuf>> {
    let wanted = hexhash.map(parse_hex_hash).transpose()?;
    let assets = device_assets(game, size, wanted)?;
    let builtin_root = game.join("WXQ_Data").join("Package").join("builtin");
    let mut package_cache: HashMap<String, (Package, SlotMap)> = HashMap::new();
    let mut written = Vec::new();

    for asset in assets {
        let graphic = catalog.graphics.get(&i128::from(asset.file_hash));
        let resolved = if let Some(explicit) = geometry {
            explicit
        } else if let Some(graphic) = graphic {
            let (width, height, _fmt) = mobile_graphics::dimensions(graphic);
            let Some((bx, by)) = mobile_graphics::astc_layout(asset.uncompressed_size, width, height)
            else {
                println!(
                    "  {:016X} @ {} B: the catalog geometry {width}x{height} does not fit it; pass --geometry",
                    asset.file_hash, asset.uncompressed_size
                );
                continue;
            };
            Geometry {
                width,
                height,
                bx,
                by,
            }
        } else {
            println!(
                "  {:016X} @ {} B: not in the catalog; pass --geometry",
                asset.file_hash, asset.uncompressed_size
            );
            continue;
        };

        let Some(expected) = resolved.expected_astc_bytes() else {
            println!(
                "  {:016X}: geometry {}x{}@{}x{} overflows; skipping",
                asset.file_hash, resolved.width, resolved.height, resolved.bx, resolved.by
            );
            continue;
        };
        if expected != asset.uncompressed_size {
            println!(
                "  {:016X}: {}x{}@{}x{} needs {expected} B, the asset is {} B; skipping",
                asset.file_hash,
                resolved.width,
                resolved.height,
                resolved.bx,
                resolved.by,
                asset.uncompressed_size
            );
            continue;
        }

        if !package_cache.contains_key(&asset.package_id) {
            let pkg_dir = builtin_root.join(&asset.package_id);
            let package = Package::open(&pkg_dir)?;
            let slots = scan::build_slot_map(&package, &mut Vec::new())?;
            package_cache.insert(asset.package_id.clone(), (package, slots));
        }
        let (package, slots) = &package_cache[&asset.package_id];
        let Some(raw) = read_raw(package, slots, asset.file_hash)? else {
            println!(
                "  {:016X}: could not read/decompress raw bytes from package {}; skipping",
                asset.file_hash, asset.package_id
            );
            continue;
        };

        let label = sanitize_label(
            graphic.and_then(|g| g.get("label")).and_then(Value::as_str),
            "unknown",
        );
        let rgba = mobile_graphics::decode_astc(
            &raw,
            resolved.width,
            resolved.height,
            resolved.bx,
            resolved.by,
        )?;
        let path = save_png(
            &rgba,
            resolved.width,
            resolved.height,
            out,
            &format!(
                "device_pkg{}_{:016X}_{}_{}x{}@{}x{}",
                asset.package_id,
                asset.file_hash,
                label,
                resolved.width,
                resolved.height,
                resolved.bx,
                resolved.by
            ),
        )?;
        written.push(path);
    }

    Ok(written)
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

fn parse_args<I>(args: I) -> Result<Option<CliArgs>, String>
where
    I: IntoIterator<Item = OsString>,
{
    let mut iter = args.into_iter();
    let mut game: Option<PathBuf> = None;
    let mut hash: Option<String> = None;
    let mut size: Option<usize> = None;
    let mut geometry: Option<Geometry> = None;
    let mut catalog: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;

    while let Some(raw_flag) = iter.next() {
        let Some(flag_str) = raw_flag.to_str() else {
            return Err("arguments must be valid UTF-8 flags".to_owned());
        };
        let (flag, inline) = match flag_str.split_once('=') {
            Some((k, v)) if k.starts_with("--") => (k, Some(v)),
            _ => (flag_str, None),
        };
        match flag {
            "-h" | "--help" => return Ok(None),
            "--game" => game = Some(PathBuf::from(next_value(flag, inline, &mut iter)?)),
            "--hash" => {
                let value = next_value(flag, inline, &mut iter)?
                    .into_string()
                    .map_err(|_| "--hash must be valid UTF-8".to_owned())?;
                parse_hex_hash(&value)?;
                hash = Some(value);
            }
            "--size" => {
                let value = next_value(flag, inline, &mut iter)?
                    .into_string()
                    .map_err(|_| "--size must be valid UTF-8".to_owned())?;
                let parsed: usize = value
                    .trim()
                    .parse()
                    .map_err(|_| format!("invalid --size {value:?}"))?;
                size = Some(parsed);
            }
            "--geometry" => {
                let value = next_value(flag, inline, &mut iter)?
                    .into_string()
                    .map_err(|_| "--geometry must be valid UTF-8".to_owned())?;
                geometry = Some(parse_geometry(&value)?);
            }
            "--catalog" => catalog = Some(PathBuf::from(next_value(flag, inline, &mut iter)?)),
            "--out" => out = Some(PathBuf::from(next_value(flag, inline, &mut iter)?)),
            other => return Err(format!("unrecognized argument: {other}")),
        }
    }

    let out = out.ok_or_else(|| "the following required argument was not provided: --out".to_owned())?;

    if game.is_some() {
        if hash.is_none() && size.is_none() {
            return Err("--game needs --hash or --size to know which assets to render".to_owned());
        }
    } else if hash.is_none() {
        return Err(
            "pass --hash (catalog payload), or --game with --hash/--size (device texture)"
                .to_owned(),
        );
    }

    Ok(Some(CliArgs {
        game,
        hash,
        size,
        geometry,
        catalog,
        out,
    }))
}

fn load_catalog_for_args(args: &CliArgs) -> Check<(CatalogData, PathBuf)> {
    let explicit = args.catalog.is_some();
    let dir = args.catalog.clone().unwrap_or_else(default_catalog_dir);
    if !explicit
        && args.game.is_some()
        && args.geometry.is_some()
        && !dir.join("catalog.json.gz").is_file()
    {
        return Ok((CatalogData::default(), dir));
    }
    let loaded = catalog::load_catalog(&dir)?;
    Ok((loaded, dir))
}

fn run() -> ExitCode {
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

    let result: Check<()> = (|| {
        let (catalog, catalog_dir) = load_catalog_for_args(&args)?;
        if let Some(game) = &args.game {
            render_device(
                game,
                &args.out,
                args.size,
                args.hash.as_deref(),
                args.geometry,
                &catalog,
            )?;
        } else if let Some(hash) = &args.hash {
            render_catalog(&catalog, &catalog_dir, hash, &args.out)?;
        }
        Ok(())
    })();

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(1)
        }
    }
}

fn main() -> ExitCode {
    run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hokace_codecs::{bc7, png};
    use hokace_core::qts_insert::{self, CHUNK_SIZE_AT, RAW_LENGTH_AT};
    use hokace_core::qts_relocate::{LEAF_TYPE, PAGE, Shard};
    use serde_json::json;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> std::io::Result<Self> {
            let path = std::env::temp_dir().join(format!(
                "hokace-render-texture-{}",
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
    fn parse_geometry_valid_and_invalid() {
        assert_eq!(
            parse_geometry("592x824@8x8").unwrap(),
            Geometry {
                width: 592,
                height: 824,
                bx: 8,
                by: 8,
            }
        );
        assert_eq!(
            parse_geometry(" 1024X512@12X10 ").unwrap(),
            Geometry {
                width: 1024,
                height: 512,
                bx: 12,
                by: 10,
            }
        );

        for bad in [
            "",
            "592x824",
            "592@8x8",
            "592x824@8",
            "0x824@8x8",
            "592x0@8x8",
            "592x824@0x8",
            "592x824@8x0",
            "592x824@16x8",
            "592x824@8x13",
            "abcx824@8x8",
            "592x824@8x8x1",
        ] {
            assert!(
                parse_geometry(bad).is_err(),
                "expected invalid geometry to be rejected: {bad:?}"
            );
        }
    }

    #[test]
    fn parse_args_covers_help_modes_and_validation() {
        let to_os = |items: &[&str]| items.iter().map(OsString::from).collect::<Vec<_>>();

        assert!(parse_args(to_os(&["--help"])).unwrap().is_none());
        assert!(parse_args(to_os(&["-h"])).unwrap().is_none());

        let catalog_mode =
            parse_args(to_os(&["--hash", "C9E29F61B9E73713", "--out", "out_dir"]))
                .unwrap()
                .unwrap();
        assert_eq!(catalog_mode.hash.as_deref(), Some("C9E29F61B9E73713"));
        assert_eq!(catalog_mode.out, PathBuf::from("out_dir"));
        assert!(catalog_mode.game.is_none());

        let device_mode = parse_args(to_os(&[
            "--game=dump_dir",
            "--size=121952",
            "--geometry=592x824@8x8",
            "--catalog=my_catalog",
            "--out=out_dir",
        ]))
        .unwrap()
        .unwrap();
        assert_eq!(device_mode.game, Some(PathBuf::from("dump_dir")));
        assert_eq!(device_mode.size, Some(121_952));
        assert_eq!(
            device_mode.geometry,
            Some(Geometry {
                width: 592,
                height: 824,
                bx: 8,
                by: 8,
            })
        );
        assert_eq!(device_mode.catalog, Some(PathBuf::from("my_catalog")));

        assert!(parse_args(to_os(&["--hash", "C9E29F61B9E73713"])).is_err());
        assert!(parse_args(to_os(&["--out", "out_dir"])).is_err());
        assert!(parse_args(to_os(&["--game", "dump", "--out", "out_dir"])).is_err());
        assert!(parse_args(to_os(&["--hash", "not_hex", "--out", "out_dir"])).is_err());
    }

    #[test]
    fn catalog_rgba32_and_bc7_decode_to_top_down_png() -> Check<()> {
        let scratch = Scratch::new()?;
        let catalog_dir = scratch.path().join("catalog");
        let payloads_dir = catalog_dir.join("payloads");
        let out_dir = scratch.path().join("out");
        fs::create_dir_all(&payloads_dir)?;

        // 2x2 RGBA32 payload stored bottom-up: row 0 (bottom) = red, row 1 (top) = green.
        let red = [220u8, 20, 30, 255];
        let green = [40u8, 200, 60, 255];
        let mut rgba32_raw = Vec::new();
        rgba32_raw.extend_from_slice(&red);
        rgba32_raw.extend_from_slice(&red);
        rgba32_raw.extend_from_slice(&green);
        rgba32_raw.extend_from_slice(&green);
        fs::write(payloads_dir.join("rgba32.bin"), &rgba32_raw)?;

        // 4x8 BC7 payload stored bottom-up: bottom 4x4 block = orange, top 4x4 block = blue.
        let orange = [240u8, 120, 16, 255];
        let blue = [24u8, 80, 224, 255];
        let bottom_block: [u8; 64] = std::array::from_fn(|i| orange[i % 4]);
        let top_block: [u8; 64] = std::array::from_fn(|i| blue[i % 4]);
        let mut bc7_raw = Vec::new();
        bc7_raw.extend_from_slice(&bc7::encode_block(&bottom_block)?);
        bc7_raw.extend_from_slice(&bc7::encode_block(&top_block)?);
        fs::write(payloads_dir.join("bc7.bin"), &bc7_raw)?;

        let catalog = CatalogData::from_value(&json!({
            "schema": 1,
            "unique": {},
            "contextual": [],
            "table_hashes": [],
            "graphics": [
                {
                    "hash": "0000000000001111",
                    "width": 2,
                    "height": 2,
                    "format": "rgba32",
                    "payload": "payloads/rgba32.bin",
                    "label": "Test Banner/RGBA"
                },
                {
                    "hash": "0000000000002222",
                    "width": 4,
                    "height": 8,
                    "format": "bc7",
                    "payload": "payloads/bc7.bin",
                    "label": "Test Card"
                }
            ]
        }))?;

        let rgba_png = render_catalog(&catalog, &catalog_dir, "0000000000001111", &out_dir)?
            .expect("RGBA32 PNG written");
        assert_eq!(
            rgba_png.file_name().and_then(|n| n.to_str()),
            Some("catalog_0000000000001111_Test-Banner-RGBA_2x2.png")
        );
        let (w, h, pixels) = png::decode_rgba(&fs::read(&rgba_png)?)?;
        assert_eq!((w, h), (2, 2));
        // Top-down PNG: row 0 must be green (original top), row 1 must be red (original bottom).
        assert_eq!(&pixels[0..8], [green, green].concat());
        assert_eq!(&pixels[8..16], [red, red].concat());

        let bc7_png = render_catalog(&catalog, &catalog_dir, "0000000000002222", &out_dir)?
            .expect("BC7 PNG written");
        assert_eq!(
            bc7_png.file_name().and_then(|n| n.to_str()),
            Some("catalog_0000000000002222_Test-Card_4x8.png")
        );
        let (bw, bh, bc7_pixels) = png::decode_rgba(&fs::read(&bc7_png)?)?;
        assert_eq!((bw, bh), (4, 8));
        // Top half (rows 0..4) should be blue; bottom half (rows 4..8) should be orange
        // (BC7 quantization may differ by at most 1 LSB on a channel).
        let close = |actual: &[u8], expected: &[u8; 4]| {
            actual
                .iter()
                .zip(expected.iter())
                .all(|(&a, &e)| a.abs_diff(e) <= 1)
        };
        assert!(
            close(&bc7_pixels[0..4], &blue),
            "expected top pixel near {blue:?}, got {:?}",
            &bc7_pixels[0..4]
        );
        assert!(
            close(&bc7_pixels[4 * 4 * 4..4 * 4 * 4 + 4], &orange),
            "expected bottom pixel near {orange:?}, got {:?}",
            &bc7_pixels[4 * 4 * 4..4 * 4 * 4 + 4]
        );

        Ok(())
    }

    #[test]
    fn astc_void_extent_decodes_and_flips_to_valid_top_down_png() -> Check<()> {
        // 4x8@4x4 ASTC texture: bottom block (row 0..4) = (18, 52, 86, 120),
        // top block (row 4..8) = (200, 150, 100, 255).
        let bottom_color = [18u8, 52, 86, 120];
        let top_color = [200u8, 150, 100, 255];
        let mut astc_raw = Vec::new();
        astc_raw.extend_from_slice(&astc_void_extent_block(
            bottom_color[0],
            bottom_color[1],
            bottom_color[2],
            bottom_color[3],
        ));
        astc_raw.extend_from_slice(&astc_void_extent_block(
            top_color[0],
            top_color[1],
            top_color[2],
            top_color[3],
        ));

        let decoded = mobile_graphics::decode_astc(&astc_raw, 4, 8, 4, 4)?;
        let png_bytes = encode_bottom_up_as_png(&decoded, 4, 8)?;
        let (w, h, pixels) = png::decode_rgba(&png_bytes)?;
        assert_eq!((w, h), (4, 8));

        let half = 4 * 4 * 4;
        assert_eq!(&pixels[..half], top_color.repeat(16));
        assert_eq!(&pixels[half..], bottom_color.repeat(16));
        Ok(())
    }

    #[test]
    fn synthetic_qtsvfs_lookup_by_hash_and_size_and_render_device() -> Check<()> {
        let scratch = Scratch::new()?;
        let game_dir = scratch.path().join("game");
        let pkg_dir = game_dir
            .join("WXQ_Data")
            .join("Package")
            .join("builtin")
            .join("15");
        let out_dir = scratch.path().join("out");

        let hash_small: u64 = 0x1111_2222_3333_4444;
        let hash_large: u64 = 0x5555_6666_7777_8888;

        // 4x8@4x4 -> 2 ASTC blocks = 32 bytes (stored with Oodle framing, compression = 4).
        let bottom_c = [10u8, 20, 30, 255];
        let top_c = [90u8, 180, 240, 255];
        let mut raw_small = Vec::new();
        raw_small.extend_from_slice(&astc_void_extent_block(
            bottom_c[0],
            bottom_c[1],
            bottom_c[2],
            bottom_c[3],
        ));
        raw_small.extend_from_slice(&astc_void_extent_block(
            top_c[0], top_c[1], top_c[2], top_c[3],
        ));
        assert_eq!(raw_small.len(), 32);

        // 8x8@4x4 -> 4 ASTC blocks = 64 bytes (stored uncompressed, compression = 0).
        let solid_c = [64u8, 128, 192, 255];
        let raw_large = astc_void_extent_block(solid_c[0], solid_c[1], solid_c[2], solid_c[3])
            .repeat(4);
        assert_eq!(raw_large.len(), 64);

        build_synthetic_package(
            &pkg_dir,
            "15",
            &[
                (hash_small, 0x0000_0001_0000_0001, 4, &raw_small),
                (hash_large, 0x0000_0002_0000_0002, 0, &raw_large),
            ],
        )?;

        // Lookup by hash.
        let by_hash = device_assets(&game_dir, None, Some(hash_small))?;
        assert_eq!(
            by_hash,
            vec![DeviceAsset {
                package_id: "15".to_owned(),
                file_hash: hash_small,
                uncompressed_size: 32,
            }]
        );

        // Lookup by raw byte size.
        let by_size = device_assets(&game_dir, Some(64), None)?;
        assert_eq!(
            by_size,
            vec![DeviceAsset {
                package_id: "15".to_owned(),
                file_hash: hash_large,
                uncompressed_size: 64,
            }]
        );

        // Render by hash with geometry inferred from catalog.
        let catalog = CatalogData::from_value(&json!({
            "schema": 1,
            "unique": {},
            "contextual": [],
            "table_hashes": [],
            "graphics": [
                {
                    "hash": "1111222233334444",
                    "width": 4,
                    "height": 8,
                    "format": "bc7",
                    "payload": "unused.bin",
                    "label": "Hero Panel"
                }
            ]
        }))?;
        let inferred_paths = render_device(
            &game_dir,
            &out_dir,
            None,
            Some("1111222233334444"),
            None,
            &catalog,
        )?;
        assert_eq!(inferred_paths.len(), 1);
        assert_eq!(
            inferred_paths[0].file_name().and_then(|n| n.to_str()),
            Some("device_pkg15_1111222233334444_Hero-Panel_4x8@4x4.png")
        );
        let (w, h, pixels) = png::decode_rgba(&fs::read(&inferred_paths[0])?)?;
        assert_eq!((w, h), (4, 8));
        assert_eq!(&pixels[..4], &top_c);
        assert_eq!(&pixels[4 * 4 * 4..4 * 4 * 4 + 4], &bottom_c);

        // Render by size with explicit --geometry (not in catalog).
        let explicit_paths = render_device(
            &game_dir,
            &out_dir,
            Some(64),
            None,
            Some(Geometry {
                width: 8,
                height: 8,
                bx: 4,
                by: 4,
            }),
            &catalog,
        )?;
        assert_eq!(explicit_paths.len(), 1);
        assert_eq!(
            explicit_paths[0].file_name().and_then(|n| n.to_str()),
            Some("device_pkg15_5555666677778888_unknown_8x8@4x4.png")
        );
        let (lw, lh, large_pixels) = png::decode_rgba(&fs::read(&explicit_paths[0])?)?;
        assert_eq!((lw, lh), (8, 8));
        assert_eq!(large_pixels, solid_c.repeat(64));

        Ok(())
    }
}
