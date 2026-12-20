//! Read-only validation of the approved PNG art in atlas_sprites.py.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hokace_codecs::png::decode_rgba;
use hokace_core::{
    languages::{ENGLISH, LANGUAGES},
    mobile_graphics::LABEL_TEXTURES,
};

use super::{CAREER, Result};

const LOBBY: &str = "C9F49510F2F67402";
const READY: &str = "E86DF43167CA2143";
const LORD_ATLAS: &str = "8DDCE9D259B27700";
pub const SECRET: &str = "0B4DA7A85D27E87A";

// Art exceptions, matching `GREY_LABELS` / `SHADED_LABELS` in tools/mobile_graphics.py.
const GREY_LABELS: &[&str] = &["Image_1109572705"];
const SHADED_LABELS: &[&str] = &["Image_191298207"];

// Wording from mobile_graphics.ATLAS_LABELS, in its order for the first title's index lookup.
pub const TITLES: &[(&str, &str)] = &[
    ("Image_608660137", "SYMPHONY OF TIDES"),
    ("Image_1014755469", "ETERNAL TIME LOOP"),
    ("Image_619949291", "SUPER GACHA MACHINE"),
    ("Image_336894947", "HARNESS MOMENTUM"),
    ("Image_1654187633", "ULTIMATE TREASURE IS HERE"),
    ("Image_15320793", "PARANORMAL DETECTION MOD"),
    ("Image_1758425074", "MAGICAL DEERIE: RESONANCE"),
    ("Image_963511269", "MYRIAD MIRRORS"),
    ("Image_1771257742", "MAGICAL DEERIE: HEAVY ARMOR"),
    ("Image_292161172", "MAGICAL DEERIE: DEVOTION"),
    ("Image_51264393", "MAGICAL DEERIE: TWIN"),
    ("Image_640166584", "MAGICAL DEERIE: TAUNT"),
    ("Image_1172291315", "DEEP FREEZE"),
    ("Image_1145440144", "GRACEFUL STEPS: AFTERGLOW"),
    ("Image_347002481", "GRACEFUL STEPS: CHARGE"),
    ("Image_35289587", "GRACEFUL STEPS: EVOLUTION"),
    ("Image_294352053", "WEAPON MODIFICATION"),
    ("Image_556948639", "GRACEFUL STEPS: REBIRTH"),
    ("Image_578928937", "GRACEFUL STEPS: FLOW"),
    ("Image_227256137", "BUNNY'S BLESSING"),
    ("Image_1183072799", "PUFFERFISH BACKPACK"),
    ("Image_123291907", "CONSTRUCT UPGRADE"),
    ("Image_1895375504", "DREAM ILLUSION"),
    ("Image_1416583751", "MAKE IT MY WAY"),
    ("Image_1003624714", "MOMENT OF SANCTIFICATION"),
    ("Image_1554394989", "TAOTIE APOCALYPSE"),
    ("Image_1012260797", "FATE'S FAVOR"),
    ("Image_13884294", "HEART'S GRAVITY"),
    ("Image_2140060307", "ULTIMATE DECREE"),
    ("Image_68423477", "FRIENDS GALORE"),
    ("Image_753932360", "TIME LOOP"),
    ("Image_115131202", "JING HONG DIAO"),
];

const WORDING: &[(&str, &[(&str, &str)])] = &[
    (
        CAREER,
        &[
            ("Image_410780920", "MY SKINS"),
            ("Image_920603129", "TOTAL PROFIT"),
            ("Image_1527400645", "ACHIEVEMENT POINTS"),
            ("Image_819182928", "TOP CHESSPLAYERS"),
            ("Image_60939393", "TOTAL COLLECTION"),
            ("Image_191298207", "ACHIEVEMENT POINTS"),
        ],
    ),
    (SECRET, TITLES),
    (
        LOBBY,
        &[
            ("Image_2023783232", "START GAME"),
            ("Image_1495219937", "SUPER WEEKEND"),
        ],
    ),
    (
        READY,
        &[
            ("Image_1495219937", "SUPER WEEKEND"),
            ("Image_1015699062", "CONTINUE GAME"),
            ("Image_1065242058", "CANCEL READY"),
            ("Image_1109572705", "RANK MISMATCH"),
            ("Image_627570639", "MATCHING"),
        ],
    ),
    (
        LORD_ATLAS,
        &[
            ("Image_1310516559", "Exclusive Idle Animation"),
            ("Image_1883375307", "Exclusive Teleport Effect"),
            ("Image_1974095627", "Exclusive Attack Effect"),
            ("Image_2136035583", "Exclusive Elimination Effect"),
            ("Image_281667103", "Exclusive Pre-Battle Performance"),
        ],
    ),
];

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
        let matched = if cfg!(windows) {
            filename.to_ascii_lowercase()
        } else {
            filename.to_owned()
        };
        let prefix = if cfg!(windows) { "image_" } else { "Image_" };
        if matched.starts_with(prefix) && matched.ends_with(".png") {
            found.push((filename[..filename.len() - 4].to_owned(), path));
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
    let mut folders: BTreeMap<PathBuf, &[(&str, &str)]> = WORDING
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
            for code in &codes {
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
    let mut textures = LABEL_TEXTURES;
    textures.sort_unstable_by_key(|&(texture, _)| texture);
    for (texture, (width, height, name)) in textures {
        for code in &codes {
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
    Ok(if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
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
