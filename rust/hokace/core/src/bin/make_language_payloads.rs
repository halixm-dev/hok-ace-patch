//! Rebuild Indonesian catalog textures from the shared English payloads and the review PNG.

#[path = "make_language_payloads/mode6.rs"]
mod mode6;

use std::collections::HashMap;
use std::fs;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use flate2::bufread::GzDecoder;
use hokace_codecs::{png::decode_rgba, texture::decode_bc7};
use serde_json::Value;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Texel = [u8; 4];
const CATALOG: &str = "catalog_id";
const TARGETS: [(&str, &str, &str); 2] = [
    ("863114A42F12EF76", "start_game", "863114A42F12EF76"),
    ("C9F49510F2F67402", "start_game", "863114A42F12EF76"),
];

struct Sprite {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl Sprite {
    fn read(
        graphic: &Value,
        label: &str,
        path: &Path,
        width: usize,
        height: usize,
    ) -> Result<Self> {
        let region = graphic["regions"]
            .as_array()
            .and_then(|regions| regions.iter().find(|region| region["label"] == label))
            .ok_or_else(|| format!("{}: missing region {label}", graphic["hash"]))?;
        let [left, top, right, bottom]: [usize; 4] = serde_json::from_value(region["box"].clone())?;
        if left >= right || top >= bottom || right > width || bottom > height {
            return Err(format!(
                "{} {label}: sprite box is outside the texture",
                graphic["hash"]
            )
            .into());
        }
        let (png_width, png_height, pixels) = decode_rgba(&fs::read(path)?)?;
        let (width, sprite_height) = (right - left, bottom - top);
        if (png_width as usize, png_height as usize) != (width, sprite_height) {
            return Err(format!(
                "{} {label}: render is ({png_width}, {png_height}), sprite is {width}x{sprite_height}",
                graphic["hash"].as_str().unwrap_or_default()
            ).into());
        }
        Ok(Self {
            x: left,
            y: height - bottom,
            width,
            height: sprite_height,
            pixels,
        })
    }

    fn texel(&self, x: usize, y: usize) -> Option<Texel> {
        let x = x.checked_sub(self.x)?;
        let y = y.checked_sub(self.y)?;
        if x >= self.width || y >= self.height {
            return None;
        }
        // PNG rows are top-down. Texture rows are bottom-up.
        let index = ((self.height - 1 - y) * self.width + x) * 4;
        self.pixels.get(index..index + 4)?.try_into().ok()
    }

    fn texels(&self) -> impl Iterator<Item = ((usize, usize), Texel)> + '_ {
        self.pixels
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .enumerate()
            .map(|(index, pixel)| {
                let x = self.x + index % self.width;
                let y = self.y + self.height - 1 - index / self.width;
                ((x, y), pixel)
            })
    }
}

struct Payload {
    name: String,
    bytes: Vec<u8>,
    mean_error: Option<f64>,
}

struct Ranges<'a> {
    ranges: Vec<[usize; 2]>,
    english: &'a [u8],
}

impl<'a> Ranges<'a> {
    fn new(graphic: &Value, english: &'a [u8], image_size: usize) -> Result<Self> {
        let ranges: Vec<[usize; 2]> = serde_json::from_value(graphic["patch_ranges"].clone())?;
        let mut size = 0usize;
        for &[offset, length] in &ranges {
            if offset
                .checked_add(length)
                .is_none_or(|end| end > image_size)
            {
                return Err("patch range outside the texture".into());
            }
            size = size.checked_add(length).ok_or("patch ranges overflow")?;
        }
        if size != english.len() {
            return Err("patch ranges do not match the English payload size".into());
        }
        Ok(Self { ranges, english })
    }

    // Offsets address a complete texture. Cursor offsets address the compact payload.
    fn offsets(&self) -> impl Iterator<Item = (usize, usize, usize)> + '_ {
        self.ranges.iter().scan(0, |cursor, &[offset, length]| {
            let entry = (offset, length, *cursor);
            *cursor += length;
            Some(entry)
        })
    }

    fn rgba(&self, image_size: usize, width: usize, sprite: &Sprite) -> Result<Vec<u8>> {
        let mut image = vec![0; image_size];
        let mut covered = vec![false; image_size / 4];
        for (offset, length, cursor) in self.offsets() {
            image[offset..offset + length].copy_from_slice(&self.english[cursor..cursor + length]);
            covered[offset / 4..(offset + length) / 4].fill(true);
        }
        for ((x, y), texel) in sprite.texels() {
            let pixel = y * width + x;
            if !covered[pixel] {
                return Err(format!("sprite pixel {x},{y} lies outside the patch ranges").into());
            }
            image[pixel * 4..pixel * 4 + 4].copy_from_slice(&texel);
        }
        Ok(self
            .offsets()
            .flat_map(|(offset, length, _)| image[offset..offset + length].iter().copied())
            .collect())
    }

    fn bc7(&self, blocks_x: usize, sprite: &Sprite) -> Result<(Vec<u8>, f64)> {
        let mut locations = HashMap::new();
        for (offset, length, cursor) in self.offsets() {
            if !offset.is_multiple_of(16) || !length.is_multiple_of(16) {
                return Err("patch ranges are not aligned to BC7 blocks".into());
            }
            for at in (offset..offset + length).step_by(16) {
                locations.insert(at / 16, cursor + at - offset);
            }
        }
        let mut output = self.english.to_vec();
        let mut total = 0u64;
        for bx in sprite.x / 4..=(sprite.x + sprite.width - 1) / 4 {
            for by in sprite.y / 4..=(sprite.y + sprite.height - 1) / 4 {
                let &at = locations.get(&(by * blocks_x + bx)).ok_or_else(|| {
                    format!("sprite block ({bx}, {by}) lies outside the patch ranges")
                })?;
                let old = decode_bc7(&self.english[at..at + 16], 4, 4)?;
                let old = old.as_chunks::<4>().0;
                let replacements: [Option<Texel>; 16] =
                    std::array::from_fn(|i| sprite.texel(bx * 4 + i % 4, by * 4 + i / 4));
                let texels = std::array::from_fn(|i| replacements[i].unwrap_or(old[i]));
                let block = mode6::encode(&texels);
                output[at..at + 16].copy_from_slice(&block);
                let decoded = decode_bc7(&block, 4, 4)?;
                for (actual, wanted) in decoded.as_chunks::<4>().0.iter().zip(replacements) {
                    if let Some(wanted) = wanted {
                        total += actual
                            .iter()
                            .zip(wanted)
                            .map(|(&a, b)| u64::from(a.abs_diff(b)))
                            .sum::<u64>();
                    }
                }
            }
        }
        Ok((output, total as f64 / (sprite.pixels.len() as f64)))
    }
}

fn payload(
    resources: &Path,
    graphics: &[Value],
    target: &str,
    label: &str,
    render: &str,
) -> Result<Payload> {
    let graphic = graphics
        .iter()
        .rev()
        .find(|graphic| graphic["hash"] == target)
        .ok_or_else(|| format!("missing graphic {target}"))?;
    let name = graphic["payload"].as_str().ok_or("missing payload name")?;
    if !name.ends_with(".blocks") || name.contains(['/', '\\', ':']) {
        return Err(format!("{target}: only .blocks payloads are rebuilt from a sprite").into());
    }
    let width: usize = serde_json::from_value(graphic["width"].clone())?;
    let height: usize = serde_json::from_value(graphic["height"].clone())?;
    let preview = resources
        .join(CATALOG)
        .join("previews")
        .join(format!("{render}.png"));
    let sprite = Sprite::read(graphic, label, &preview, width, height)?;
    let english = fs::read(resources.join("catalog").join(name))?;
    let (bytes, mean_error) = match graphic["format"].as_str() {
        Some("rgba32") => {
            let size = width
                .checked_mul(height)
                .and_then(|area| area.checked_mul(4))
                .ok_or("texture size overflows")?;
            (
                Ranges::new(graphic, &english, size)?.rgba(size, width, &sprite)?,
                None,
            )
        }
        Some("bc7") => {
            if !width.is_multiple_of(4) || !height.is_multiple_of(4) {
                return Err(format!("{target}: BC7 dimensions must be multiples of four").into());
            }
            let size = width.checked_mul(height).ok_or("texture size overflows")?;
            let (bytes, error) = Ranges::new(graphic, &english, size)?.bc7(width / 4, &sprite)?;
            (bytes, Some(error))
        }
        _ => return Err(format!("{target}: unsupported format {}", graphic["format"]).into()),
    };
    Ok(Payload {
        name: name.to_owned(),
        bytes,
        mean_error,
    })
}

enum Action {
    Check,
    Output(PathBuf),
}

fn output_directory(resources: &Path, requested: &Path) -> Result<PathBuf> {
    let name = requested
        .file_name()
        .ok_or("output needs a new directory name")?;
    let parent = requested
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent = parent.canonicalize()?;
    if parent.starts_with(resources) {
        return Err("output must be outside the resource catalogs".into());
    }
    let path = parent.join(name);
    fs::create_dir(&path)?;
    let catalog = path.join(CATALOG);
    fs::create_dir(&catalog)?;
    Ok(catalog)
}

fn run() -> Result<u8> {
    let mut args = std::env::args_os().skip(1);
    let mut resources = PathBuf::from("resources");
    let mut action = None;
    const USAGE: &str = "Usage: make_language_payloads (--check | --output <new-directory>) [--resources <directory>]";
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--check") if action.is_none() => action = Some(Action::Check),
            Some("--output") if action.is_none() => {
                action = Some(Action::Output(args.next().ok_or(USAGE)?.into()))
            }
            Some("--resources") => resources = args.next().ok_or(USAGE)?.into(),
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return Ok(0);
            }
            _ => return Err(USAGE.into()),
        }
    }
    let action = action.ok_or(USAGE)?;
    let resources = resources.canonicalize()?;
    let source = fs::File::open(resources.join(CATALOG).join("catalog.json.gz"))?;
    let catalog: Value = serde_json::from_reader(GzDecoder::new(BufReader::new(source)))?;
    let graphics = catalog["graphics"]
        .as_array()
        .ok_or("missing graphics array")?;
    let built =
        TARGETS.map(|(target, label, render)| payload(&resources, graphics, target, label, render));
    let [first, second] = built;
    let built = [first?, second?];
    let dest = match action {
        Action::Check => None,
        Action::Output(path) => Some(output_directory(&resources, &path)?),
    };
    let mut failed = false;
    for Payload {
        name,
        bytes,
        mean_error,
    } in built
    {
        let quality = mean_error.map_or_else(String::new, |error| {
            format!(", BC7 mean error {error:.2}/255")
        });
        let prefix = if let Some(dest) = &dest {
            fs::write(dest.join(&name), &bytes)?;
            "wrote"
        } else {
            let path = resources.join(CATALOG).join(&name);
            match fs::read(path) {
                Ok(shipped) if shipped == bytes => "ok  ",
                Ok(_) => {
                    failed = true;
                    "DIFF"
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    failed = true;
                    "DIFF"
                }
                Err(error) => return Err(error.into()),
            }
        };
        println!("{prefix} {CATALOG}/{name} ({} bytes{quality})", bytes.len());
    }
    Ok(u8::from(failed))
}

fn main() -> ExitCode {
    match run() {
        Ok(status) => ExitCode::from(status),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
