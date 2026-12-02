//! Catalog, codec and whole-catalog replay checks.

use super::*;
use hokace_core::catalog::CatalogData;
use indexmap::IndexMap;

pub fn preview_paths() -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(Path::new(CATALOG).join("previews"))? {
        let path = entry?.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("png") {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

pub fn previews(report: &mut Report, catalog: &CatalogData, paths: &[PathBuf]) -> Result<()> {
    println!("\n[1] review renders reproduce from the catalog payloads");
    report.check(
        "44 previews are shipped",
        paths.len() == 44,
        paths.len().to_string(),
    );
    let mut worst = (0.0, "");
    let mut compared = 0;
    for path in paths {
        let hash = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("preview without a hash")?;
        let Some(graphic) = catalog.graphics.get(&i128::from_str_radix(hash, 16)?) else {
            report.check(format!("{hash}: in catalog"), false, "");
            continue;
        };
        let (width, height, format) = mg::dimensions(graphic);
        let decoded = mg::decode_pc(
            &payload(graphic)?,
            width,
            height,
            format.as_deref().unwrap_or(""),
        )?;
        let (_, _, rgba) = hokace_codecs::png::decode_rgba(&fs::read(path)?)?;
        let diff = mean_diff(&vertical_flip(&decoded, width), &rgba);
        compared += 1;
        if diff > worst.0 {
            worst = (diff, hash);
        }
    }
    report.check(
        format!("all {compared} previews decode at zero difference"),
        worst.0 == 0.0,
        format!("worst {:.6} ({})", worst.0, worst.1),
    );
    Ok(())
}

pub fn metadata(report: &mut Report, catalog: &CatalogData) -> Result<()> {
    println!("\n[2] entries with no declared format/width/height");
    let count = mg::MISSING_METADATA.len();
    report.check(
        "exactly six entries need the table",
        count == 6,
        count.to_string(),
    );
    for (hash, (format, width, height)) in mg::MISSING_METADATA {
        let Some(graphic) = catalog.graphics.get(&i128::from_str_radix(hash, 16)?) else {
            report.check(format!("{hash}: in catalog"), false, "");
            continue;
        };
        let size = payload(graphic)?.len();
        report.check(
            format!("{hash} -> {format} {width}x{height}"),
            mg::dimensions(graphic) == (width, height, Some(format.to_owned()))
                && width * height * 4 == size,
            format!("payload {size} bytes"),
        );
    }
    Ok(())
}

pub fn codec(report: &mut Report) -> Result<()> {
    println!("\n[3] ASTC encode/decode round trip");
    let rgba: Vec<_> = (0..64)
        .flat_map(|y| {
            (0..64).flat_map(move |x| [(x * 4) as u8, (y * 4) as u8, ((x + y) * 2) as u8, 255])
        })
        .collect();
    let packed = mg::encode_astc(&rgba, 64, 64, 4, 4)?;
    report.check(
        "packed size is the ASTC footprint",
        packed.len() == 4096,
        packed.len().to_string(),
    );
    let back = mg::decode_astc(&packed, 64, 64, 4, 4)?;
    let mean = mean_diff(&rgba, &back);
    let worst = rgba
        .iter()
        .zip(back)
        .map(|(&a, b)| a.abs_diff(b))
        .max()
        .unwrap_or_default();
    report.check(
        "round trip stays inside ASTC quantisation",
        mean <= 2.0 && worst <= 48,
        format!("mean {mean:.3} max {worst}"),
    );
    report.test(
        "encode is deterministic",
        mg::encode_astc(&rgba, 64, 64, 4, 4)? == packed,
    );
    Ok(())
}

pub fn layout(report: &mut Report, catalog: &CatalogData) {
    println!("\n[4] astc_layout inverts the size calculation");
    report.test(
        "a raw size no footprint fits returns None",
        mg::astc_layout(12345, 404, 564).is_none(),
    );
    let mut usable = 0;
    let mut mismatches = Vec::new();
    for graphic in catalog.graphics.values() {
        let dimensions = (
            graphic.get("width").and_then(Value::as_u64),
            graphic.get("height").and_then(Value::as_u64),
        );
        let (Some(width), Some(height)) = dimensions else {
            continue;
        };
        let (width, height) = (width as usize, height as usize);
        if width == 0 || height == 0 {
            continue;
        }
        usable += 1;
        for (bx, by) in mg::ASTC_FOOTPRINTS {
            let size = width.div_ceil(bx) * height.div_ceil(by) * 16;
            if mg::astc_layout(size, width, height) != Some((bx, by)) {
                mismatches.push(format!("{bx}x{by}@{width}x{height}"));
            }
        }
    }
    let top = if mismatches.is_empty() {
        String::new()
    } else {
        format!(
            " {}",
            py_list(mismatches.iter().take(4).map(String::as_str))
        )
    };
    report.check(
        format!("all {usable} declared entries round-trip at all six footprints"),
        mismatches.is_empty(),
        format!("{} mismatches{top}", mismatches.len()),
    );
}

pub fn block_patch(report: &mut Report, catalog: &CatalogData) -> Result<()> {
    println!("\n[5] .blocks patches change nothing outside patch_ranges");
    let mut total = 0;
    let mut by_format = IndexMap::<String, usize>::new();
    let (mut bad_outside, mut not_ported, mut nondeterministic, mut not_idempotent) = (0, 0, 0, 0);
    for graphic in catalog
        .graphics
        .values()
        .filter(|g| field(g, "payload").ends_with(".blocks"))
    {
        total += 1;
        let (width, height, format) = mg::dimensions(graphic);
        let raw = device_bytes(width, height, 4, 4)?;
        let sprites = catalog_sprites(graphic);
        let Some(new) = english(&raw, graphic, sprites.as_ref())? else {
            not_ported += 1;
            continue;
        };
        *by_format
            .entry(format.unwrap_or_else(|| "?".to_owned()))
            .or_default() += 1;
        if new.len() != raw.len() {
            bad_outside += 1;
            continue;
        }
        bad_outside += usize::from(outside_ranges(&raw, &new, graphic) != 0);
        nondeterministic +=
            usize::from(english(&raw, graphic, sprites.as_ref())?.as_ref() != Some(&new));
        not_idempotent +=
            usize::from(english(&new, graphic, sprites.as_ref())?.as_ref() != Some(&new));
    }
    let formats = by_format
        .iter()
        .map(|(format, n)| format!("{}: {n}", py_repr(format)))
        .collect::<Vec<_>>()
        .join(", ");
    report.check(
        format!("every .blocks entry ports ({}/{total})", total - not_ported),
        not_ported == 0,
        format!("{{{formats}}}"),
    );
    report.check(
        "no byte outside patch_ranges changes",
        bad_outside == 0,
        format!("{bad_outside} entries"),
    );
    report.check(
        "the port is deterministic",
        nondeterministic == 0,
        format!("{nondeterministic} entries"),
    );
    report.check(
        "a re-run over its own output changes nothing",
        not_idempotent == 0,
        format!("{not_idempotent} entries"),
    );
    Ok(())
}

pub fn full_replacement(report: &mut Report, catalog: &CatalogData) -> Result<()> {
    println!("\n[6] .assets replacements rebuild the whole texture");
    let (mut total, mut good, mut nondeterministic, mut not_idempotent) = (0, 0, 0, 0);
    for graphic in catalog
        .graphics
        .values()
        .filter(|g| field(g, "payload").ends_with(".assets"))
    {
        total += 1;
        let (width, height, _) = mg::dimensions(graphic);
        let raw = device_bytes(width, height, 4, 4)?;
        let Some(new) = english(&raw, graphic, None)?.filter(|n| n.len() == raw.len() && *n != raw)
        else {
            continue;
        };
        good += 1;
        nondeterministic += usize::from(english(&raw, graphic, None)?.as_ref() != Some(&new));
        not_idempotent += usize::from(english(&new, graphic, None)?.as_ref() != Some(&new));
    }
    report.check(
        format!("every .assets entry replays ({good}/{total})"),
        good == total,
        "",
    );
    report.check(
        "the replay is deterministic",
        nondeterministic == 0,
        nondeterministic.to_string(),
    );
    report.check(
        "a re-run over its own output changes nothing",
        not_idempotent == 0,
        not_idempotent.to_string(),
    );
    Ok(())
}

pub fn unsupported(report: &mut Report, catalog: &CatalogData) -> Result<()> {
    println!("\n[7] unsupported textures are skipped, never raised");
    let is_blocks = |g: &Graphic| field(g, "payload").ends_with(".blocks");
    let sample = catalog
        .graphics
        .values()
        .find(|g| is_blocks(g))
        .ok_or("no block edits")?;
    let mut unknown = sample.clone();
    unknown.insert("format".to_owned(), Value::from("astc"));
    report.test(
        "unknown format returns None",
        english(&device_bytes(64, 64, 4, 4)?, &unknown, None)?.is_none(),
    );
    report.test(
        "unresolvable raw size returns None",
        english(&[0; 7], sample, None)?.is_none(),
    );
    let wide = catalog
        .graphics
        .values()
        .find(|g| is_blocks(g) && field(g, "format") == "bc7" && mg::dimensions(g).0 >= 64)
        .ok_or("no wide BC7 entry")?;
    let (width, height, _) = mg::dimensions(wide);
    report.test(
        "a BC7 patch on a non-4x4 device texture returns None",
        english(&device_bytes(width, height, 8, 8)?, wide, None)?.is_none(),
    );
    let raw = device_bytes(1024, 1024, 4, 4)?;
    report.test(
        "a regioned atlas without the device's sprite table returns None, never the PC offsets",
        english(&raw, &catalog.graphics[&CAREER], None)?.is_none(),
    );
    let ready = &catalog.graphics[&READY];
    let sprites = catalog_sprites(ready).ok_or("missing ready atlas")?;
    let dropped = regions(ready)
        .iter()
        .find(|r| r["label"] == "confirm_choice")
        .ok_or("missing Confirm Choice region")?;
    let mut partial = sprites.clone();
    partial.shift_remove(text(&dropped["sprite"], ""));
    let kept: Vec<_> = regions(ready).iter().filter(|r| *r != dropped).collect();
    let mut same = false;
    if let Some(partial) = english(&raw, ready, Some(&partial))? {
        let full = english(&raw, ready, Some(&sprites))?.ok_or("ready atlas did not port")?;
        let left = mg::decode_astc(&partial, 1024, 1024, 4, 4)?;
        let right = mg::decode_astc(&full, 1024, 1024, 4, 4)?;
        same = kept.iter().all(|r| {
            let bounds = rect(&r["box"]);
            sprite_diff(&left, 1024, 1024, bounds, &crop(&right, 1024, 1024, bounds))
                <= mg::BLOCK_MATCH_MEAN
        });
    }
    report.check(
        "a region the device dropped is left out and the others still port",
        same,
        format!("left out {}", text(&dropped["label"], "")),
    );
    let unrelated = Sprites::from([("Image_0".to_owned(), [0, 0, 4, 4])]);
    report.test(
        "a table with none of the regions returns None",
        english(&raw, ready, Some(&unrelated))?.is_none(),
    );
    let mut smaller = sprites;
    smaller[text(&kept[0]["sprite"], "")][2] -= 4;
    report.test(
        "a region at another size still refuses the atlas",
        english(&raw, ready, Some(&smaller))?.is_none(),
    );
    Ok(())
}
