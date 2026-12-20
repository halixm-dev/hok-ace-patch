//! Read-only validation of the approved PNG art in atlas_sprites.py.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hokace_codecs::png::decode_rgba;
use hokace_core::{
    languages::{ENGLISH, LANGUAGES},
    mobile_graphics::{
        ATLAS_WORDING, GREY_LABELS, LABEL_TEXTURES, SECRET_TITLES, SHADED_LABELS, png_stem,
    },
};

use super::{CAREER, Result};

const LOBBY: &str = "C9F49510F2F67402";
const READY: &str = "E86DF43167CA2143";
const LORD_ATLAS: &str = "8DDCE9D259B27700";
pub const SECRET: &str = "0B4DA7A85D27E87A";
pub const TITLES: &[(&str, &str)] = SECRET_TITLES;

fn entries(path: &Path) -> Result<Vec<PathBuf>> {
    match fs::read_dir(path) {
        Ok(entries) => entries.map(|entry| Ok(entry?.path())).collect(),
        Err(error)
            if error.kind() == ErrorKind::NotFound || error.kind() == ErrorKind::NotADirectory =>
        {
            Ok(Vec::new())
        }
        Err(error) => Err(error.into()),
    }
}

fn image_files(path: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut found = Vec::new();
    for path in entries(path)? {
        let Some(filename) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let prefix = if cfg!(windows) { "image_" } else { "Image_" };
        if let Some(stem) = png_stem(filename, prefix) {
            found.push((stem.to_owned(), path));
        }
    }
    Ok(found)
}

struct Label {
    mode: &'static str,
    size: (usize, usize),
    pixels: Vec<u8>,
}

impl Label {
    #[cfg(test)]
    fn from_rgba(mode: &'static str, width: usize, height: usize, pixels: Vec<u8>) -> Self {
        Self {
            mode,
            size: (width, height),
            pixels,
        }
    }

    fn open(path: &Path) -> Result<Self> {
        let raw = fs::read(path)?;
        let (width, height, pixels) =
            decode_rgba(&raw).map_err(|error| format!("{}: {error}", path.display()))?;
        let mode = match (raw[24], raw[25]) {
            (1, 0) => "1",
            (16, 0) => "I;16",
            (_, 0) => "L",
            (_, 2) => "RGB",
            (_, 3) => "P",
            (_, 4) => "LA",
            (_, 6) => "RGBA",
            _ => return Err("unsupported PNG color type".into()),
        };
        Ok(Self {
            mode,
            size: (width as usize, height as usize),
            pixels,
        })
    }

    fn format_faults(&self) -> Vec<String> {
        if self.mode == "RGBA" {
            Vec::new()
        } else {
            vec![format!("mode {}, not RGBA", self.mode)]
        }
    }

    fn edge_fault(&self, faults: &mut Vec<String>) {
        let (width, height) = self.size;
        let edge = self
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                i % width == 0
                    || i % width == width - 1
                    || i / width == 0
                    || i / width == height - 1
            })
            .map(|(_, p)| p[3])
            .max()
            .unwrap_or_default();
        if edge > 16 {
            faults.push(format!("outermost ring not transparent (alpha {edge})"));
        }
    }

    fn atlas_faults(&self, atlas: &str, name: &str) -> Vec<String> {
        let mut faults = self.format_faults();
        let pixels = self.pixels.as_chunks::<4>().0;
        if atlas == CAREER {
            if !SHADED_LABELS.contains(&name) {
                let tinted = pixels
                    .iter()
                    .filter(|[r, g, b, a]| *a >= 30 && (*r < 245 || *g < 245 || *b < 245))
                    .count();
                if tinted != 0 {
                    faults.push(format!(
                        "{tinted} tinted pixels (labels are white, shaped by alpha)"
                    ));
                }
            }
        } else {
            let solid = pixels.iter().filter(|p| p[3] >= 240);
            let total = solid.clone().count().max(1);
            if matches!(atlas, LOBBY | READY | LORD_ATLAS) {
                if GREY_LABELS.contains(&name) {
                    let grey = solid
                        .filter(|[r, g, b, _]| {
                            let low = (*r).min(*g).min(*b);
                            let high = (*r).max(*g).max(*b);
                            high - low <= 40
                        })
                        .count();
                    let share = grey as f64 / total as f64;
                    if share < 0.6 {
                        faults.push(format!(
                            "{:.0}% of the solid pixels grey (this label is grey in the game's art)",
                            100.0 * share
                        ));
                    }
                } else {
                    let light = solid.filter(|p| p[..3].iter().all(|&c| c >= 180)).count();
                    let kind = if atlas == LORD_ATLAS {
                        "the LordAtlas labels are white with a dark edge"
                    } else {
                        "the event labels are cream"
                    };
                    let share = light as f64 / total as f64;
                    if share < 0.6 {
                        faults.push(format!(
                            "{:.0}% of the solid pixels light ({kind})",
                            100.0 * share
                        ));
                    }
                }
            } else {
                let black = solid.filter(|p| p[..3].iter().all(|&c| c < 50)).count();
                let share = black as f64 / total as f64;
                if share < 0.6 {
                    faults.push(format!("{:.0}% of the solid pixels black (a title is black with an edge; the Chinese art measures 66-95 %)",
                        100.0 * share));
                }
            }
        }
        self.edge_fault(&mut faults);
        faults
    }
}

pub fn check(art: &Path) -> Result<ExitCode> {
    let mut codes: Vec<_> = LANGUAGES.iter().map(|language| language.code).collect();
    codes.sort_unstable();
    let failed_atlases = check_atlas_labels(art, &codes)?;
    let failed_textures = check_label_textures(art, &codes)?;
    Ok(if failed_atlases || failed_textures {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

/// First pass: every `ATLAS_WORDING` folder and the `labels*` folders under `art`.
fn check_atlas_labels(art: &Path, codes: &[&str]) -> Result<bool> {
    let mut folders: BTreeMap<PathBuf, &[(&str, &str)]> = ATLAS_WORDING
        .iter()
        .map(|&(atlas, wording)| (Path::new(atlas).join("labels"), wording))
        .collect();
    for atlas in entries(art)? {
        for folder in entries(&atlas)? {
            let Some(name) = folder.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let labels = if cfg!(windows) {
                name.to_ascii_lowercase().starts_with("labels")
            } else {
                name.starts_with("labels")
            };
            if labels && !image_files(&folder)?.is_empty() {
                folders
                    .entry(folder.strip_prefix(art)?.to_owned())
                    .or_default();
            }
        }
    }
    let mut failed = false;
    for (folder, wording) in folders {
        let atlas = folder
            .parent()
            .and_then(Path::to_str)
            .ok_or("missing atlas name")?;
        let directory = art.join(&folder);
        let wording: BTreeMap<_, _> = wording.iter().copied().collect();
        let mut shipped: BTreeMap<String, Vec<PathBuf>> = image_files(&directory)?
            .into_iter()
            .map(|(name, path)| (name, vec![path]))
            .collect();
        if folder.ends_with("labels") {
            for code in codes {
                for (name, path) in image_files(&directory.join(code))? {
                    shipped.entry(name).or_default().push(path);
                }
            }
        }
        let names: BTreeSet<_> = shipped
            .keys()
            .map(String::as_str)
            .chain(wording.keys().copied())
            .collect();
        let relative = folder
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/");
        for name in names {
            let png = format!("{name}.png");
            let english = directory.join(ENGLISH.code).join(&png);
            let shared = directory.join(&png);
            let reason = match (wording.get(name), shipped.get(name)) {
                (None, _) => Some("no wording for it"),
                (Some(_), None) => Some("no shared or English PNG"),
                (Some(_), Some(_)) if !(shared.is_file() || english.is_file()) => {
                    Some("no shared or English PNG")
                }
                _ => None,
            };
            if let Some(reason) = reason {
                println!("  FAIL {relative}/{name}: {reason}");
                failed = true;
                continue;
            }
            for path in &shipped[name] {
                let label = Label::open(path)?;
                let faults = label.atlas_faults(atlas, &name);
                let (width, height) = label.size;
                let path = path
                    .strip_prefix(art)?
                    .to_string_lossy()
                    .replace(std::path::MAIN_SEPARATOR, "/");
                print_result(&path, width, height, Some(wording[name]), &faults);
                failed |= !faults.is_empty();
            }
        }
    }
    Ok(failed)
}

/// Second pass: the standalone `LABEL_TEXTURES` labels.
fn check_label_textures(art: &Path, codes: &[&str]) -> Result<bool> {
    let mut failed = false;
    let mut textures = LABEL_TEXTURES;
    textures.sort_unstable_by_key(|&(texture, _)| texture);
    for (texture, (width, height, name)) in textures {
        for code in codes {
            let base = format!("{texture:016X}/labels/{code}/{name}");
            let path = art.join(format!("{base}.png"));
            if !path.is_file() {
                let fault = *code == ENGLISH.code;
                let (state, detail) = if fault {
                    ("FAIL", "no PNG")
                } else {
                    ("ok  ", "no PNG, draws the English art")
                };
                println!("  {state} {base}: {detail}");
                failed |= fault;
                continue;
            }
            let label = Label::open(&path)?;
            let mut faults = Vec::new();
            let (w, h) = label.size;
            if label.size != (width, height) {
                faults.push(format!("({w}, {h}), not ({width}, {height})"));
            }
            faults.extend(label.format_faults());
            label.edge_fault(&mut faults);
            print_result(&base, w, h, None, &faults);
            failed |= !faults.is_empty();
        }
    }
    Ok(failed)
}

fn print_result(path: &str, width: usize, height: usize, wording: Option<&str>, faults: &[String]) {
    let state = if faults.is_empty() { "ok  " } else { "FAIL" };
    let wording = wording.map_or_else(String::new, |text| format!(": {text}"));
    let details = if faults.is_empty() {
        String::new()
    } else {
        format!(" -- {}", faults.join("; "))
    };
    println!("  {state} {path} {width}x{height}{wording}{details}");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn white_ring_label(width: usize, height: usize) -> Label {
        // Transparent 1px ring, solid white interior (alpha 255).
        let mut pixels = vec![0u8; width * height * 4];
        for y in 1..height - 1 {
            for x in 1..width - 1 {
                let at = (y * width + x) * 4;
                pixels[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        Label::from_rgba("RGBA", width, height, pixels)
    }

    #[test]
    fn edge_fault_trips_only_above_sixteen() {
        let mut clean = white_ring_label(16, 16);
        let mut faults = Vec::new();
        clean.edge_fault(&mut faults);
        assert!(faults.is_empty(), "transparent ring passes: {faults:?}");

        let at = 0;
        clean.pixels[at + 3] = 17;
        let mut faults = Vec::new();
        clean.edge_fault(&mut faults);
        assert_eq!(faults.len(), 1, "alpha 17 on the ring fails: {faults:?}");
        assert!(faults[0].starts_with("outermost ring not transparent"));

        clean.pixels[at + 3] = 16;
        let mut faults = Vec::new();
        clean.edge_fault(&mut faults);
        assert!(faults.is_empty(), "alpha 16 on the ring passes: {faults:?}");
    }

    #[test]
    fn career_tint_check_allows_shaded_and_rejects_tinted() {
        let white = white_ring_label(16, 16);
        assert!(white.atlas_faults(CAREER, "Image_191298207").is_empty());
        let faults = white.atlas_faults(CAREER, "Image_410780920");
        assert!(faults.is_empty(), "white Career label passes: {faults:?}");

        let mut tinted = white;
        let at = (8 * 16 + 8) * 4;
        tinted.pixels[at] = 200;
        let faults = tinted.atlas_faults(CAREER, "Image_410780920");
        assert!(
            faults.iter().any(|f| f.contains("tinted pixels")),
            "{faults:?}"
        );
        assert!(tinted.atlas_faults(CAREER, "Image_191298207").is_empty());
    }

    #[test]
    fn grey_label_requires_dominant_grey() {
        let grey = white_ring_label(16, 16); // white has spread 0 -> counts as grey
        assert!(grey.atlas_faults(READY, "Image_1109572705").is_empty());
        assert!(grey.atlas_faults(LOBBY, "Image_1109572705").is_empty());

        // A non-grey dominant label (saturated colour) must fail the grey check.
        let mut colorful = white_ring_label(16, 16);
        for chunk in colorful.pixels.chunks_exact_mut(4) {
            if chunk[3] == 255 {
                chunk.copy_from_slice(&[255, 0, 0, 255]);
            }
        }
        let faults = colorful.atlas_faults(READY, "Image_1109572705");
        assert!(faults.iter().any(|f| f.contains("grey")), "{faults:?}");
    }

    #[test]
    fn wording_lists_match_mobile_graphics() {
        // Every atlas in ATLAS_WORDING has a TITLES-compatible shape and the Secret slice matches.
        let secret = ATLAS_WORDING
            .iter()
            .find(|&&(atlas, _)| atlas == SECRET)
            .map(|&(_, labels)| labels)
            .expect("Secret Technique slice present");
        assert_eq!(secret, SECRET_TITLES);
        for &(atlas, labels) in ATLAS_WORDING {
            assert!(!labels.is_empty(), "{atlas} has wording");
        }
    }
}
