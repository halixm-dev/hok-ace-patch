//! Inspect real downloaded-layer textures without writing the package.

use super::*;
use hokace_core::{
    catalog::CatalogData,
    qts_relocate::read_raw,
    scan::{Slot, build_slot_map, discover},
    sprite_table::sprite_rects,
};
use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::{Read, Seek, SeekFrom},
};

fn geometry_delta(size: usize, width: usize, height: usize) -> String {
    if !size.is_multiple_of(16) {
        return format!("{size} B is not a whole number of 16-byte blocks");
    }
    let blocks = size / 16;
    let mut divisors = Vec::new();
    for x in 1..=blocks.isqrt() {
        if blocks.is_multiple_of(x) {
            divisors.push(x);
            if x != blocks / x {
                divisors.push(blocks / x);
            }
        }
    }
    divisors.sort_unstable();
    let mut best: Option<(usize, String)> = None;
    for (bx, by) in mg::ASTC_FOOTPRINTS {
        let (cat_x, cat_y) = (width.div_ceil(bx), height.div_ceil(by));
        if cat_x * cat_y == blocks {
            return format!("{blocks} blocks at {bx}x{by} is exactly the catalog geometry");
        }
        for &nx in &divisors {
            let ny = blocks / nx;
            let (low_w, high_w) = ((nx - 1) * bx + 1, nx * bx);
            let (low_h, high_h) = ((ny - 1) * by + 1, ny * by);
            if !((low_w..=high_w).contains(&width) || (low_h..=high_h).contains(&height)) {
                continue;
            }
            let cost = nx.abs_diff(cat_x) + ny.abs_diff(cat_y);
            if best.as_ref().is_none_or(|(old, _)| cost < *old) {
                best = Some((
                    cost,
                    format!(
                        "{blocks} blocks at {bx}x{by} = {low_w}..{high_w} x {low_h}..{high_h} px ({nx}x{ny} blocks; catalog geometry is {cat_x}x{cat_y})"
                    ),
                ));
            }
        }
    }
    best.map_or_else(
        || format!("{blocks} blocks fit no geometry near {width}x{height}"),
        |(_, detail)| detail,
    )
}

fn skip_reason(graphic: &Graphic, size: usize, sprites: Option<&Sprites>) -> String {
    let (w, h, format) = mg::dimensions(graphic);
    let Some(format) = format.filter(|format| mg::PC_FORMATS.contains(&format.as_str())) else {
        return "no declared metadata".to_owned();
    };
    if w == 0 || h == 0 {
        return "no declared metadata".to_owned();
    }
    let payload = field(graphic, "payload");
    let Some((bx, by)) = mg::astc_layout(size, w, h) else {
        let mut detail = format!("geometry: {}", geometry_delta(size, w, h));
        if payload.ends_with(".assets") {
            detail.push_str(
                "; the label splice did not land (no label_box, or the two images did not align)",
            );
        }
        return detail;
    };
    if payload.ends_with(".blocks") {
        if format == "bc7"
            && (bx, by) == (4, 4)
            && let Some(sprites) = sprites
        {
            let mut refused = Vec::new();
            let regions = regions(graphic);
            let mut present = 0;
            for region in regions {
                let name = text(&region["sprite"], "");
                if let Some(&[x0, y0, x1, y1]) = sprites.get(name) {
                    present += 1;
                    let [left, top, right, bottom] = rect(&region["box"]);
                    if (x1 - x0, y1 - y0) != (right - left, bottom - top) {
                        refused.push(format!(
                            "{name} ({}) resized on the device",
                            text(&region["label"], "")
                        ));
                    }
                }
            }
            if present == 0 && !regions.is_empty() {
                refused.push("no region's sprite is in the device's sprite table".to_owned());
            }
            if !refused.is_empty() {
                return format!("regioned atlas refused: {}", refused.join("; "));
            }
        }
        if format == "bc7" && (bx, by) != (4, 4) {
            return format!("{format} .blocks on a {bx}x{by} texture");
        }
    }
    "english_raw returned nothing for a texture it should have replaced".to_owned()
}

fn read_texture(chunks: &BTreeMap<u32, Slot>) -> Result<Vec<u8>> {
    let mut raw = Vec::new();
    for Slot { shard_path, slot } in chunks.values() {
        let mut file = File::open(shard_path)?;
        file.seek(SeekFrom::Start(slot.payload_offset))?;
        let mut chunk = Vec::with_capacity(slot.compressed_size as usize);
        file.take(u64::from(slot.compressed_size))
            .read_to_end(&mut chunk)?;
        raw.extend(mg::oodle_decompress(
            &chunk,
            slot.uncompressed_size as usize,
        )?);
    }
    Ok(raw)
}

struct Row<'a> {
    hash: String,
    label: &'a str,
    kind: &'a str,
    geometry: String,
    declared: String,
    owner: String,
    raw_size: Option<usize>,
    outcome: &'static str,
    detail: String,
    outside: Option<usize>,
    idempotent: bool,
    from_damaged: Option<(usize, f64)>,
}

fn device_rows<'a>(catalog: &'a CatalogData, game: &Path) -> Result<Vec<Row<'a>>> {
    let (packages, _) = discover(game, catalog)?;
    let slots: Vec<_> = packages
        .iter()
        .map(|pkg| build_slot_map(pkg, &mut Vec::new()))
        .collect::<std::result::Result<_, _>>()?;
    let mut present = HashMap::new();
    for (i, (package, slots)) in packages.iter().zip(&slots).enumerate() {
        for (&hash, chunks) in slots {
            if package.entries.contains_key(&hash)
                && catalog.graphics.contains_key(&i128::from(hash))
            {
                present.entry(i128::from(hash)).or_insert((i, chunks));
            }
        }
    }
    let mut rows = Vec::new();
    for (&hash, graphic) in &catalog.graphics {
        let (w, h, format) = mg::dimensions(graphic);
        let declared = graphic
            .get("package")
            .filter(|v| !v.is_null() && **v != Value::from(0))
            .map_or_else(
                || "-".to_owned(),
                |v| v.as_str().map_or_else(|| v.to_string(), ToOwned::to_owned),
            );
        let payload_file = field(graphic, "payload");
        let mut row = Row {
            hash: format!("{hash:016X}"),
            label: graphic.get("label").map_or("?", |v| text(v, "?")),
            kind: payload_file.rsplit('.').next().unwrap_or_default(),
            geometry: if w != 0 && h != 0 {
                format!("{w}x{h} {}", format.as_deref().unwrap_or("None"))
            } else {
                "no metadata".to_owned()
            },
            declared: if declared.is_empty() {
                "-".to_owned()
            } else {
                declared
            },
            owner: "-".to_owned(),
            raw_size: None,
            outcome: "absent",
            detail: String::new(),
            outside: None,
            idempotent: false,
            from_damaged: None,
        };
        if let Some(&(index, chunks)) = present.get(&hash) {
            let package = &packages[index];
            row.owner.clone_from(&package.package_id);
            let raw = read_texture(chunks)
                .map_err(|error| format!("{} {}: {error}", package.package_id, row.hash))?;
            row.raw_size = Some(raw.len());
            let sprite_hash = REGION_SPRITE_ASSETS
                .iter()
                .find(|&&(texture, _)| i128::from(texture) == hash)
                .map(|&(_, table)| table);
            let sprites =
                if let Some(table) = sprite_hash.filter(|h| package.entries.contains_key(h)) {
                    read_raw(package, &slots[index], table)?
                        .filter(|b| !b.is_empty())
                        .map(|bytes| {
                            sprite_rects(&bytes, w as i64, Some(h as i64))
                                .into_iter()
                                .collect::<Sprites>()
                        })
                } else {
                    None
                };
            let result = english(&raw, graphic, sprites.as_ref())?;
            if let Some(new) = result.filter(|n| n.len() == raw.len()) {
                if new == raw {
                    row.outcome = "already English";
                } else if let Some(sprites) = &sprites {
                    row.outcome = "ported by sprite";
                    row.outside = Some(blocks_outside(&raw, &new, &atlas_blocks(graphic, sprites)));
                    row.idempotent = english(&new, graphic, Some(sprites))?.as_ref() == Some(&new);
                    let old = patch_blocks(&raw, graphic, &payload(graphic)?, true)?;
                    let other =
                        english(&old, graphic, Some(sprites))?.ok_or("old offset port refused")?;
                    let different = blocks_outside(&new, &other, &HashSet::new());
                    let mean = premultiplied_mean(
                        &mg::decode_astc(&new, w, h, 4, 4)?,
                        &mg::decode_astc(&other, w, h, 4, 4)?,
                    );
                    row.from_damaged = Some((different, mean));
                } else if payload_file.ends_with(".blocks") {
                    row.outcome = "ported";
                    row.outside = Some(outside_ranges(&raw, &new, graphic));
                } else if mg::astc_layout(raw.len(), w, h).is_some() {
                    row.outcome = "replaced";
                } else {
                    row.outcome = "spliced";
                    row.outside =
                        mg::offset_layouts(raw.len(), w, h)
                            .first()
                            .and_then(|&(_, bx, _)| {
                                atlases::splice_outside(graphic, &raw, &new, w, bx)
                            });
                    row.idempotent = english(&new, graphic, None)?.as_ref() == Some(&new);
                }
            } else {
                row.outcome = "skipped";
                row.detail = skip_reason(graphic, raw.len(), sprites.as_ref());
            }
        }
        rows.push(row);
    }
    rows.sort_by(|a, b| (a.outcome, a.label, &a.hash).cmp(&(b.outcome, b.label, &b.hash)));
    Ok(rows)
}

pub fn check_game(
    report: &mut Report,
    catalog: &CatalogData,
    game: &Path,
    table: bool,
) -> Result<()> {
    println!("\n[8] real device bytes from {}", game.display());
    let rows = device_rows(catalog, game)?;
    let mut by_outcome: HashMap<_, Vec<_>> = HashMap::new();
    for row in &rows {
        by_outcome.entry(row.outcome).or_default().push(row);
    }
    let group = |outcome| by_outcome.get(outcome).map_or(&[][..], Vec::as_slice);
    let reachable = rows.iter().filter(|r| r.raw_size.is_some()).count();
    let total = rows.len();
    report.check(
        "the dump carries catalog textures",
        reachable != 0,
        format!("{reachable} of {total}"),
    );
    let shown: Vec<_> = rows
        .iter()
        .filter(|r| table || matches!(r.outcome, "absent" | "skipped"))
        .collect();
    if !shown.is_empty() {
        println!(
            "  {:<17}{:<8}{:<18}{:<6}{:<7}{:>8}  label",
            "hash", "kind", "catalog geometry", "decl", "owner", "raw"
        );
        for row in shown {
            let Row {
                hash,
                label,
                kind,
                geometry,
                declared,
                owner,
                raw_size,
                outcome,
                detail,
                ..
            } = row;
            let raw = raw_size
                .filter(|&n| n != 0)
                .map_or_else(|| "-".to_owned(), |n| n.to_string());
            println!("  {hash:<17}{kind:<8}{geometry:<18}{declared:<6}{owner:<7}{raw:>8}  {label}");
            if !detail.is_empty() {
                println!("      {outcome}: {detail}");
            }
        }
    }
    let outcomes = [
        "ported",
        "ported by sprite",
        "replaced",
        "spliced",
        "already English",
        "skipped",
        "absent",
    ];
    for outcome in outcomes {
        let count = group(outcome).len();
        if count > 0 {
            println!("  {outcome}: {count}");
        }
    }
    let (ported, sprites, replaced, spliced, already, skipped, absent) = (
        group("ported"),
        group("ported by sprite"),
        group("replaced").len(),
        group("spliced"),
        group("already English").len(),
        group("skipped").len(),
        group("absent").len(),
    );
    report.check(
        "patch textures change nothing outside patch_ranges",
        ported.iter().all(|r| r.outside == Some(0)),
        format!("{} ported, {replaced} replaced wholesale", ported.len()),
    );
    let stray: Vec<_> = spliced
        .iter()
        .filter(|r| r.outside != Some(0))
        .map(|r| r.hash.as_str())
        .collect();
    let suffix = |hashes: &[&str], first, last| {
        if hashes.is_empty() {
            String::new()
        } else {
            format!("{first}{}{last}", py_list(hashes.iter().copied()))
        }
    };
    report.check(
        "a label splice touches only the label's blocks",
        stray.is_empty(),
        format!(
            "{} spliced{}",
            spliced.len(),
            suffix(&stray, ", stray bytes in ", "")
        ),
    );
    let not_idempotent: Vec<_> = spliced
        .iter()
        .filter(|r| !r.idempotent)
        .map(|r| r.hash.as_str())
        .collect();
    report.check(
        "a label splice over its own output changes nothing",
        not_idempotent.is_empty(),
        format!(
            "{} spliced{}",
            spliced.len(),
            suffix(&not_idempotent, ", ", " not idempotent")
        ),
    );
    let stray: Vec<_> = sprites
        .iter()
        .filter(|r| r.outside != Some(0))
        .map(|r| r.hash.as_str())
        .collect();
    report.check(
        "a sprite-aware atlas port touches only the old offsets and its drawn boxes",
        stray.is_empty(),
        format!(
            "{} atlases{}",
            sprites.len(),
            suffix(&stray, ", stray blocks in ", "")
        ),
    );
    let not_idempotent: Vec<_> = sprites
        .iter()
        .filter(|r| !r.idempotent)
        .map(|r| r.hash.as_str())
        .collect();
    report.check(
        "a sprite-aware atlas port over its own output changes nothing",
        not_idempotent.is_empty(),
        format!(
            "{} atlases{}",
            sprites.len(),
            suffix(&not_idempotent, ", ", " not idempotent")
        ),
    );
    let apart: Vec<_> = sprites
        .iter()
        .filter_map(|r| r.from_damaged.map(|diff| (&r.hash, diff)))
        .collect();
    report.check(
        "the same atlas carrying the old offset port ends where this one does",
        apart.iter().all(|(_, (_, mean))| *mean <= 0.1),
        apart
            .iter()
            .map(|(hash, (n, mean))| format!("{hash}: {n} blocks differ, decoded mean {mean:.3}"))
            .collect::<Vec<_>>()
            .join("; "),
    );
    let accounted = outcomes[..6]
        .iter()
        .map(|name| group(name).len())
        .sum::<usize>();
    report.check("every texture the dump carries is ported, already English, or a documented skip",accounted==reachable,
        format!("{} ported, {} ported by sprite, {replaced} replaced, {} spliced, {already} already English, {skipped} skipped; {absent} of {total} catalog entries are not in this dump (the downloaded layer -- run prime_probe.py for the APK's layer before calling any of them unreachable)",
            ported.len(),sprites.len(),spliced.len()));
    Ok(())
}
