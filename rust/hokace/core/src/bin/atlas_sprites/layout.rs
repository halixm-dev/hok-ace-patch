//! Repack the Secret Technique title atlas from a pristine package 19.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use hokace_core::{
    card_titles::{LAYOUT_FILE, RECT_TRANSFORM_CLASS, SPRITE_CLASS, TITLE_ATLAS, sprite_fields},
    mobile_graphics::label_atlas_size,
    qts_relocate::read_raw,
    scan::{Package, Slot, build_slot_map, python_path},
    sprite_table::REGION_SPRITE_ASSETS,
    unity_text::{MONO_BEHAVIOUR, Object, SerializedFile, UNSUPPORTED_FILE},
};
use regex::bytes::Regex;
use serde_json::{Value, json};

use super::{
    ART, Result, json_text,
    labels::{SECRET, TITLES},
    write_text,
};

const TITLE_PATH: &str = r"UIResources/CardComponent/LordSkillCard\x00";
const ART_GAP: f64 = 1.0;
type Slots = HashMap<u64, BTreeMap<u32, Slot>>;

pub(super) struct TitleMetrics {
    pub points: i64,
    pub titles: BTreeMap<String, (String, [i64; 2])>,
}

impl TitleMetrics {
    pub(super) fn read() -> Result<Self> {
        let mut recorded: Value =
            serde_json::from_str(include_str!("../../../data/title_sizes.json"))?;
        let metrics = Self {
            points: serde_json::from_value(recorded["points"].take())?,
            titles: serde_json::from_value(recorded["titles"].take())?,
        };
        if metrics.titles.len() != TITLES.len()
            || TITLES.iter().any(|&(name, title)| {
                metrics
                    .titles
                    .get(name)
                    .is_none_or(|entry| entry.0 != title)
            })
        {
            return Err("Title sizes are out of date. Update rust/hokace/core/data/title_sizes.json directly.".into());
        }
        Ok(metrics)
    }
}

struct Gap {
    x: i64,
    y: i64,
    width: i64,
}

fn pack(
    sizes: &BTreeMap<String, [i64; 2]>,
    art: &BTreeMap<String, [f64; 4]>,
    side: i64,
) -> Result<BTreeMap<String, [i64; 4]>> {
    let down = |v: f64| (v as i64).div_euclid(4) * 4;
    let up = |v: f64| (v.ceil() as i64 + 3).div_euclid(4) * 4;
    let obstacles: Vec<_> = art
        .values()
        .map(|&[x, y, w, h]| {
            [
                down(x - ART_GAP),
                down(y - ART_GAP),
                up(x + w + ART_GAP),
                up(y + h + ART_GAP),
            ]
        })
        .collect();
    let heights: BTreeSet<_> = sizes.values().map(|&[_, height]| height).collect();
    let mut y = 0;
    let mut placed = BTreeMap::new();
    for height in heights.into_iter().rev() {
        let mut remaining: Vec<_> = sizes.iter().filter(|(_, size)| size[1] == height).collect();
        remaining.sort_by_key(|(name, size)| (std::cmp::Reverse(size[0]), *name));
        let mut gaps: Vec<Gap> = Vec::new();
        while !remaining.is_empty() {
            if y + height > side {
                return Err(
                    format!("{} titles left over: the atlas is full", remaining.len()).into(),
                );
            }
            let mut cuts: Vec<_> = obstacles
                .iter()
                .filter(|rect| rect[1] < y + height && rect[3] > y)
                .map(|rect| (rect[0], rect[2]))
                .collect();
            cuts.sort_unstable();
            let mut x = 0;
            for (left, right) in cuts.into_iter().chain([(side, side)]) {
                if left - x >= 40 {
                    gaps.push(Gap {
                        x,
                        y,
                        width: left - x,
                    });
                }
                x = x.max(right);
            }
            y += height;
            remaining.retain(|(name, size)| {
                let width = size[0];
                let Some(gap) = gaps
                    .iter_mut()
                    .filter(|gap| gap.width >= width)
                    .min_by_key(|gap| (gap.width - width, gap.y, gap.x))
                else {
                    return true;
                };
                placed.insert((*name).clone(), [gap.x, gap.y, width, height]);
                gap.x += width;
                gap.width -= width;
                false
            });
        }
    }
    Ok(placed)
}

fn objects<'a>(
    parsed: &'a SerializedFile<'a>,
) -> impl Iterator<Item = (i32, &'a Object, &'a [u8])> {
    // SerializedFile::parse has checked all type indexes and object ranges.
    parsed.objects.iter().map(|obj| {
        let start = (parsed.data_offset + obj.start) as usize;
        let data = &parsed.data[start..start + obj.size as usize];
        (parsed.class_ids[obj.type_index as usize], obj, data)
    })
}

fn bytes<const N: usize>(data: &[u8], at: usize) -> Result<[u8; N]> {
    data.get(at..at + N)
        .and_then(|value| value.try_into().ok())
        .ok_or_else(|| "truncated title prefab object".into())
}

fn title_boxes(
    package: &Package,
    slots: &Slots,
    hashes: &[u64],
    skip: [u64; 3],
    titles: &BTreeMap<&str, &str>,
) -> Result<(BTreeMap<String, Value>, Vec<String>)> {
    let mut boxes = BTreeMap::new();
    let mut shared = Vec::new();
    let marker = Regex::new(TITLE_PATH)?;
    for &hash in hashes {
        if skip.contains(&hash) {
            continue;
        }
        let Ok(Some(raw)) = read_raw(package, slots, hash) else {
            continue;
        };
        if !marker.is_match(&raw) {
            continue;
        }
        let parsed = match SerializedFile::parse(&raw) {
            Ok(file) => file,
            Err(error) if error.class == UNSUPPORTED_FILE => continue,
            Err(error) => return Err(format!("{}: {}", error.class, error.message).into()),
        };
        let mut frames = HashMap::new();
        let mut uses = Vec::new();
        for (class, object, data) in objects(&parsed) {
            if !matches!(class, RECT_TRANSFORM_CLASS | MONO_BEHAVIOUR) {
                continue;
            }
            let owner = i64::from_le_bytes(bytes(data, 4)?);
            if class == RECT_TRANSFORM_CLASS {
                let children = usize::try_from(i32::from_le_bytes(bytes(data, 52)?))?;
                let at = 52 + 4 + 12 * children + 12 + 24;
                let size: [f64; 2] = [
                    f32::from_le_bytes(bytes(data, at)?).into(),
                    f32::from_le_bytes(bytes(data, at + 4)?).into(),
                ];
                frames.insert(owner, (object.path_id, size));
                continue;
            }
            for found in marker.find_iter(data) {
                let at = (found.end() + 3) & !3;
                let length = i32::from_le_bytes(bytes(data, at)?);
                if let Ok(length) = usize::try_from(length) {
                    let end = (at + 4 + length).min(data.len());
                    let name = String::from_utf8_lossy(&data[at + 4..end]);
                    if let Some((&name, _)) = titles.get_key_value(name.as_ref()) {
                        uses.push((owner, name));
                    }
                }
            }
        }
        if uses.len() > 1 {
            shared.push(format!("{hash:016X}"));
        } else if let [(owner, sprite)] = uses.as_slice() {
            let (id, size) = frames
                .get(owner)
                .ok_or_else(|| format!("{hash:016X} has no RectTransform for title {sprite}"))?;
            boxes.insert(
                format!("{hash:016X}"),
                json!({"path_id": id, "sprite": sprite, "was": size}),
            );
        }
    }
    Ok((boxes, shared))
}

fn find_index(package: &Package, slots: &Slots, hashes: &[u64], table: u64) -> Result<u64> {
    let atlas = Regex::new("LordSkillCardAtlas")?;
    let first = TITLES[0].0.as_bytes();
    let key = [i32::try_from(first.len())?.to_le_bytes().as_slice(), first].concat();
    for &hash in hashes {
        if hash != TITLE_ATLAS
            && hash != table
            && let Some(raw) = read_raw(package, slots, hash)?
            && atlas.is_match(&raw)
            && raw.windows(key.len()).any(|part| part == key)
        {
            return Ok(hash);
        }
    }
    Err("package has no LordSkillCardAtlas TimiAtlas index".into())
}

fn make_layout(pristine: &Path) -> Result<Value> {
    let package = Package::open(pristine)?;
    let slots = build_slot_map(&package, &mut Vec::new())?;
    let mut hashes: Vec<_> = package.entries.keys().copied().collect();
    hashes.sort_unstable();
    let titles: BTreeMap<_, _> = TITLES.iter().copied().collect();
    let (_, table_hash) = REGION_SPRITE_ASSETS
        .iter()
        .find(|&&(atlas, _)| atlas == TITLE_ATLAS)
        .copied()
        .ok_or("missing title atlas table mapping")?;
    let table = read_raw(&package, &slots, table_hash)?.ok_or("missing title sprite table data")?;
    let index_hash = find_index(&package, &slots, &hashes, table_hash)?;
    let parsed = SerializedFile::parse(&table)
        .map_err(|error| format!("{}: {}", error.class, error.message))?;
    let mut rects = BTreeMap::new();
    for (class, _, data) in objects(&parsed) {
        if class == SPRITE_CLASS {
            let (name, _, rect) = sprite_fields(data)
                .map_err(|error| format!("{}: {}", error.class, error.message))?;
            rects.insert(name, rect);
        }
    }
    let art = rects
        .iter()
        .filter(|(name, _)| !titles.contains_key(name.as_str()))
        .map(|(name, rect)| (name.clone(), *rect))
        .collect();
    let (side, _) = label_atlas_size(TITLE_ATLAS).ok_or("missing title atlas size")?;
    let metrics = TitleMetrics::read()?;
    let sizes = metrics
        .titles
        .into_iter()
        .map(|(name, (_, size))| (name, size))
        .collect();
    let placed = pack(&sizes, &art, i64::try_from(side)?)?;
    let title_data = titles
        .iter()
        .map(|(&name, text)| {
            let was = rects
                .get(name)
                .ok_or_else(|| format!("missing pristine sprite {name}"))?;
            let now = placed[name].map(|field| field as f64);
            Ok((name, json!({"text": text, "was": was, "now": now})))
        })
        .collect::<Result<BTreeMap<_, _>>>()?;
    let (boxes, shared) = title_boxes(
        &package,
        &slots,
        &hashes,
        [TITLE_ATLAS, table_hash, index_hash],
        &titles,
    )?;
    Ok(json!({
        "atlas": SECRET,
        "sprite_table": format!("{table_hash:016X}"),
        "timi_atlas": format!("{index_hash:016X}"),
        "points": metrics.points,
        "art": art,
        "titles": title_data,
        "boxes": boxes,
        "shared_left_alone": shared,
    }))
}

pub fn run(pristine: &Path, out: Option<&Path>, check: bool) -> Result<ExitCode> {
    let data = make_layout(pristine)?;
    let count = |key: &str| data[key].as_object().map_or(0, serde_json::Map::len);
    let shared = data["shared_left_alone"].as_array().map_or(0, Vec::len);
    println!(
        "  {} titles, {} art sprites, {} card boxes, {shared} shared prefab(s) left alone",
        count("titles"),
        count("art"),
        count("boxes")
    );
    let shipped = std::env::current_dir()?
        .join(python_path(Path::new(ART)))
        .join(SECRET)
        .join(LAYOUT_FILE);
    let path = out.unwrap_or(&shipped);
    let text = json_text(&data)? + "\n";
    if check {
        let matches = path.is_file()
            && fs::read_to_string(path)?
                .replace("\r\n", "\n")
                .replace('\r', "\n")
                == text;
        if matches {
            println!("layout current");
            return Ok(ExitCode::SUCCESS);
        }
        println!("FAILED: {} differs from a fresh layout", path.display());
        return Ok(ExitCode::FAILURE);
    }
    write_text(path, text)?;
    println!("wrote {}", path.display());
    Ok(ExitCode::SUCCESS)
}
