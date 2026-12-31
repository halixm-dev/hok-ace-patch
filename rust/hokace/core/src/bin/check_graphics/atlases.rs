//! Synthetic and captured atlas, label and title checks.

use super::*;
use hokace_core::{
    card_titles as ct, catalog::CatalogData, hand_card_titles as hand, pc_catalog::block_runs,
    sprite_table::sprite_rects, unity_text::SerializedFile,
};
use sha2::{Digest, Sha256};

const TABLE: u64 = 0xF86A_7241_DD03_9F73;
const INDEX: u64 = 0xEFF7_C954_C6C3_1786;
const QIAO: u64 = 0x0DC6_5BAE_C80F_297C;

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn label_boxes(graphic: &Graphic, raw_size: usize) -> Vec<(i64, i64, i64, i64)> {
    let (width, height, _) = mg::dimensions(graphic);
    let Some((top, bottom)) = mg::label_rows(graphic, height as i64) else {
        return Vec::new();
    };
    let [left, _, right, _] = rect(&graphic["label_box"]);
    mg::offset_layouts(raw_size, width, height)
        .into_iter()
        .map(|(_, bx, by)| {
            let (bx, by) = (bx as i64, by as i64);
            (
                left.div_euclid(bx),
                (top - mg::ALIGNMENT_SEARCH).max(0) / by,
                (right - 1).div_euclid(bx),
                (bottom - 1 + mg::ALIGNMENT_SEARCH).div_euclid(by),
            )
        })
        .collect()
}

pub fn splice_outside(
    graphic: &Graphic,
    raw: &[u8],
    new: &[u8],
    width: usize,
    bx: usize,
) -> Option<usize> {
    let boxes = label_boxes(graphic, raw.len());
    if boxes.is_empty() {
        return None;
    }
    let blocks_x = width.div_ceil(bx);
    Some(
        raw.chunks(16)
            .zip(new.chunks(16))
            .enumerate()
            .filter(|(i, (before, after))| {
                if before == after {
                    return false;
                }
                let (x, y) = ((i % blocks_x) as i64, (i / blocks_x) as i64);
                !boxes
                    .iter()
                    .any(|&(x0, y0, x1, y1)| (x0..=x1).contains(&x) && (y0..=y1).contains(&y))
            })
            .count(),
    )
}

pub fn splice(report: &mut Report, catalog: &CatalogData) -> Result<()> {
    println!("\n[9] the label splice, on a synthetic device revision");
    let graphic = catalog
        .graphics
        .values()
        .find(|g| {
            field(g, "payload").ends_with(".assets")
                && g.get("label_box").is_some_and(|v| !v.is_null())
                && matches!(mg::dimensions(g), (568, 304, _))
        })
        .ok_or("missing splice fixture")?;
    let (width, height, format) = mg::dimensions(graphic);
    let extra = 8;
    let original = mg::decode_pc(
        &payload(graphic)?,
        width,
        height,
        format.as_deref().unwrap_or(""),
    )?;
    let (lo, hi) = mg::label_rows(graphic, height as i64).ok_or("missing label rows")?;
    let [left, _, right, _] = rect(&graphic["label_box"]);
    let mut expanded = vec![0; extra * width * 4];
    expanded.extend_from_slice(&original);
    for y in lo as usize..hi as usize {
        for x in left as usize..right as usize {
            let at = ((y + extra) * width + x) * 4;
            expanded[at..at + 4].copy_from_slice(&[0, 0, 0, 255]);
        }
    }
    let raw = mg::encode_astc(&expanded, width, height + extra, 8, 8)?;
    report.check(
        "the synthetic revision is a different size from the catalog's",
        mg::astc_layout(raw.len(), width, height).is_none(),
        format!("catalog 568x304, revision {} B", raw.len()),
    );
    let spliced = english(&raw, graphic, None)?;
    report.check(
        "the splice lands a texture astc_layout refuses",
        spliced.is_some(),
        spliced
            .as_ref()
            .map_or_else(|| "None".to_owned(), |p| format!("{} B", p.len())),
    );
    let Some(new) = spliced else { return Ok(()) };
    report.check(
        "the splice keeps the length",
        new.len() == raw.len(),
        format!("{} vs {}", new.len(), raw.len()),
    );
    let outside = mg::offset_layouts(raw.len(), width, height)
        .first()
        .and_then(|&(_, bx, _)| splice_outside(graphic, &raw, &new, width, bx))
        .map_or(-1, |n| n as i64);
    report.check(
        "it touches only the label's blocks",
        outside == 0,
        format!(
            "{outside} stray blocks in {:?}",
            label_boxes(graphic, raw.len())
        ),
    );
    let difference = |decoded: &[u8]| {
        let (mut sum, mut count) = (0_u64, 0);
        for y in (lo as usize..hi as usize).step_by(2) {
            for x in (left as usize..right as usize).step_by(mg::ALIGNMENT_STEP_X) {
                let (a, b) = ((y * width + x) * 4, ((y + extra) * width + x) * 4);
                for c in 0..3 {
                    sum += u64::from(original[a + c].abs_diff(decoded[b + c]));
                    count += 1;
                }
            }
        }
        sum as f64 / f64::from(count)
    };
    let before = difference(&mg::decode_astc(&raw, width, height + extra, 8, 8)?);
    let after = difference(&mg::decode_astc(&new, width, height + extra, 8, 8)?);
    report.check(
        "the spliced label is the catalog's, and the original was not",
        after <= mg::LABEL_MATCH_MEAN && mg::LABEL_MATCH_MEAN < before,
        format!(
            "before {before:.1}, after {after:.1}, threshold {:.1}",
            mg::LABEL_MATCH_MEAN
        ),
    );
    report.test(
        "a re-run over the splice changes nothing",
        english(&new, graphic, None)?.as_ref() == Some(&new),
    );
    report.test(
        "the splice is deterministic",
        english(&raw, graphic, None)?.as_ref() == Some(&new),
    );
    let noise: Vec<u8> = (0..raw.len()).map(|i| (i * 37 + 11) as u8).collect();
    report.test(
        "unrelated bytes at a mismatched geometry are refused",
        english(&noise, graphic, None)?.is_none(),
    );
    let mut no_label = graphic.clone();
    no_label.insert("label_box".to_owned(), Value::Null);
    report.test(
        "a replacement with no label_box is still skipped",
        english(&raw, &no_label, None)?.is_none(),
    );
    Ok(())
}

fn recorded_sprites() -> Result<Sprites> {
    let records: serde_json::Map<String, Value> = serde_json::from_slice(&fs::read(
        Path::new(FIXTURES).join("13C19E4E4486B31C_rects.json"),
    )?)?;
    Ok(records
        .into_iter()
        .map(|(name, bounds)| (name, rect(&bounds)))
        .collect())
}

fn region_worst(
    graphic: &Graphic,
    sprites: &Sprites,
    expected: &[u8],
    actual: &[u8],
    w: usize,
    h: usize,
) -> f64 {
    regions(graphic)
        .iter()
        .map(|r| {
            sprite_diff(
                actual,
                w,
                h,
                sprites[text(&r["sprite"], "")],
                &crop(expected, w, h, rect(&r["box"])),
            )
        })
        .fold(0.0, f64::max)
}

fn label_worst(art: &mg::Art, sprites: &Sprites, actual: &[u8], w: usize, h: usize) -> f64 {
    art.iter()
        .map(|(name, pixels)| sprite_diff(actual, w, h, sprites[name], pixels))
        .reduce(f64::max)
        .unwrap_or(99.0)
}

fn names_match(art: &mg::Art, names: &[&str]) -> bool {
    art.len() == names.len() && names.iter().all(|name| art.contains_key(*name))
}

fn art_names(art: &mg::Art) -> String {
    let mut names: Vec<_> = art.keys().map(String::as_str).collect();
    names.sort_unstable();
    py_list(names)
}

pub fn career(report: &mut Report, catalog: &CatalogData) -> Result<()> {
    println!("\n[10] the Career atlas, ported at a recorded device layout");
    let graphic = &catalog.graphics[&CAREER];
    let (w, h, _) = mg::dimensions(graphic);
    let sprites = recorded_sprites()?;
    let regions = regions(graphic);
    let moved = regions
        .iter()
        .filter(|r| sprites.get(text(&r["sprite"], "")) != Some(&rect(&r["box"])))
        .count();
    report.check(
        "the recorded layout moves catalog regions",
        moved != 0,
        format!("{moved} of {}", regions.len()),
    );
    let raw = device_bytes(w, h, 4, 4)?;
    let new = english(&raw, graphic, Some(&sprites))?;
    report.test(
        "the atlas ports",
        new.as_ref().is_some_and(|v| v.len() == raw.len()),
    );
    let Some(new) = new else { return Ok(()) };
    report.test(
        "only the old offsets and the drawn boxes change",
        blocks_outside(&raw, &new, &atlas_blocks(graphic, &sprites)) == 0,
    );
    let decoded = mg::decode_astc(&new, w, h, 4, 4)?;
    let damaged = patch_blocks(&raw, graphic, &payload(graphic)?, true)?;
    let expected = mg::decode_astc(&damaged, w, h, 4, 4)?;
    let worst = region_worst(graphic, &sprites, &expected, &decoded, w, h);
    report.check(
        "every region's English stands at its device box",
        worst <= mg::BLOCK_MATCH_MEAN,
        format!("worst mean difference {worst:.2}"),
    );
    let hash = field(graphic, "hash");
    let (labels, restorations) = mg::atlas_art(Path::new(CATALOG), hash, &sprites)?;
    let drawn = label_worst(&labels, &sprites, &decoded, w, h);
    // The recorded layout is a 1.x one: S2's re-packed sprites are not in it.
    let recorded: Vec<&str> = mg::atlas_labels(hash)
        .iter()
        .copied()
        .filter(|name| sprites.contains_key(*name))
        .collect();
    report.check(
        "this repo's labels are drawn at their device boxes",
        names_match(&labels, &recorded) && drawn <= mg::BLOCK_MATCH_MEAN,
        format!("{}, worst {drawn:.2}", art_names(&labels)),
    );
    report.check(
        "restoration crops apply to the recorded layout",
        !restorations.is_empty(),
        format!("{} crops", restorations.len()),
    );
    report.test(
        "the port is deterministic",
        english(&raw, graphic, Some(&sprites))?.as_ref() == Some(&new),
    );
    report.test(
        "a re-run over its own output changes nothing",
        english(&new, graphic, Some(&sprites))?.as_ref() == Some(&new),
    );
    let boxes: Vec<_> = regions
        .iter()
        .map(|r| sprites[text(&r["sprite"], "")])
        .chain(labels.keys().map(|n| sprites[n]))
        .collect();
    let apart = if let Some(other) = english(&damaged, graphic, Some(&sprites))? {
        let other = mg::decode_astc(&other, w, h, 4, 4)?;
        boxes
            .iter()
            .map(|&bounds| sprite_diff(&other, w, h, bounds, &crop(&decoded, w, h, bounds)))
            .reduce(f64::max)
            .unwrap_or(99.0)
    } else {
        99.0
    };
    report.check(
        "input already carrying the old offset port draws what clean input draws",
        apart <= 1.0,
        format!(
            "worst mean difference over {} drawn boxes {apart:.2}",
            boxes.len()
        ),
    );
    report.test(
        "the catalog's own layout takes the offset port byte for byte",
        english(&raw, graphic, catalog_sprites(graphic).as_ref())?.as_ref() == Some(&damaged),
    );
    let name = text(&regions[0]["sprite"], "");
    let mut smaller = sprites.clone();
    smaller[name][3] -= 1;
    report.test(
        "a region whose device sprite changed size is refused",
        english(&raw, graphic, Some(&smaller))?.is_none(),
    );
    let mut missing = sprites;
    missing.shift_remove(name);
    report.test("a region absent from the device table is left out, never refusing the atlas (ADR 0006, amended)",
        english(&raw,graphic,Some(&missing))?.is_some_and(|left| left!=new));
    Ok(())
}

fn title_sprites(layout: &Value, height: usize) -> Result<Sprites> {
    let object = |key| layout[key].as_object().ok_or("missing title layout field");
    let box_to_top = |r: &Value| {
        let [x, y, w, h] = std::array::from_fn(|i| r[i].as_f64().unwrap_or_default() as i64);
        [x, height as i64 - y - h, x + w, height as i64 - y]
    };
    Ok(object("art")?
        .iter()
        .map(|(n, r)| (n.clone(), box_to_top(r)))
        .chain(
            object("titles")?
                .iter()
                .map(|(n, r)| (n.clone(), box_to_top(&r["now"]))),
        )
        .collect())
}

fn layout() -> Result<Option<Value>> {
    ct::load_layout(Path::new(CATALOG)).map_err(py_error)
}

fn py_error(error: hokace_core::axml::PyErr) -> Box<dyn std::error::Error> {
    format!("{}: {}", error.class, error.message).into()
}

fn label_atlas_draw(
    raw: &[u8],
    sprites: &Sprites,
    catalog: &str,
    codec: &str,
) -> Result<Option<Vec<u8>>> {
    Ok(mg::label_atlas(
        raw,
        TITLE,
        Path::new(catalog),
        sprites,
        codec,
    )?)
}

pub fn label_atlas(report: &mut Report) -> Result<()> {
    println!("\n[11] the Secret Technique titles, drawn at the shipped title layout");
    let (w, h) = mg::label_atlas_size(ct::TITLE_ATLAS).ok_or("missing title atlas dimensions")?;
    let loaded = layout()?;
    report.test("the title layout ships", loaded.is_some());
    let Some(loaded) = loaded else { return Ok(()) };
    let sprites = title_sprites(&loaded, h)?;
    let titles = loaded["titles"]
        .as_object()
        .ok_or("missing title sprites")?;
    let art = loaded["art"].as_object().ok_or("missing title artwork")?;
    let boxes: Vec<_> = titles.keys().map(|n| sprites[n]).collect();
    report.test(
        "every title is in the atlas, on the 4x4 block grid",
        boxes.iter().all(|&[x0, y0, x1, y1]| {
            0 <= x0
                && x0 < x1
                && x1 <= w as i64
                && 0 <= y0
                && y0 < y1
                && y1 <= h as i64
                && [x0, y0, x1, y1].iter().all(|c| c % 4 == 0)
        }),
    );
    let meet = |a: [i64; 4], b: [i64; 4], g| {
        a[0] < b[2] + g && b[0] < a[2] + g && a[1] < b[3] + g && b[1] < a[3] + g
    };
    let overlaps: usize = boxes
        .iter()
        .enumerate()
        .map(|(i, &a)| boxes[i + 1..].iter().filter(|&&b| meet(a, b, 0)).count())
        .sum();
    let hits: usize = boxes
        .iter()
        .map(|&a| art.keys().filter(|n| meet(a, sprites[*n], 1)).count())
        .sum();
    report.check(
        "no title overlaps another or comes within 1 px of the art",
        overlaps == 0 && hits == 0,
        format!("{overlaps} overlaps, {hits} art contacts"),
    );
    let want = mg::atlas_labels(TITLE);
    report.test(
        "the layout covers every title",
        titles.len() == want.len() && want.iter().all(|n| titles.contains_key(*n)),
    );
    let raw = device_bytes(w, h, 4, 4)?;
    let draw = |raw: &[u8], sprites: &Sprites| label_atlas_draw(raw, sprites, CATALOG, "astc");
    let new = draw(&raw, &sprites)?;
    report.test(
        "the atlas takes its labels",
        new.as_ref().is_some_and(|v| v.len() == raw.len()),
    );
    let Some(new) = new else { return Ok(()) };
    let (labels, _) = mg::atlas_art(Path::new(CATALOG), TITLE, &sprites)?;
    let allowed = box_blocks(labels.keys().map(|n| sprites[n]), w, h);
    report.check(
        "only the labels' blocks change",
        blocks_outside(&raw, &new, &allowed) == 0,
        format!("{} blocks allowed", allowed.len()),
    );
    let drawn = label_worst(&labels, &sprites, &mg::decode_astc(&new, w, h, 4, 4)?, w, h);
    report.check(
        "every label is drawn at its device box",
        names_match(&labels, want) && drawn <= mg::BLOCK_MATCH_MEAN,
        format!("{} labels, worst {drawn:.2}", labels.len()),
    );
    report.test(
        "Indonesian draws the same English titles",
        label_atlas_draw(&raw, &sprites, ID_CATALOG, "astc")?.as_ref() == Some(&new),
    );
    report.test(
        "the draw is deterministic",
        draw(&raw, &sprites)?.as_ref() == Some(&new),
    );
    report.test(
        "a re-run over its own output changes nothing",
        draw(&new, &sprites)?.as_ref() == Some(&new),
    );
    let name = want[0];
    let mut smaller = sprites.clone();
    smaller[name][3] -= 1;
    report.test(
        "a label whose device sprite changed size refuses the atlas",
        draw(&raw, &smaller)?.is_none(),
    );
    let mut missing = sprites.clone();
    missing.shift_remove(name);
    report.test(
        "a label absent from the device table refuses the atlas",
        draw(&raw, &missing)?.is_none(),
    );
    report.test(
        "a texture of another size is refused",
        draw(&device_bytes(w, h, 6, 6)?, &sprites)?.is_none(),
    );
    let unmoved = sprite_rects(&fixture(TABLE)?, w as i64, Some(h as i64))
        .into_iter()
        .collect();
    report.test(
        "the pristine layout refuses the atlas (no label fits an unmoved sprite)",
        draw(&raw, &unmoved)?.is_none(),
    );
    Ok(())
}

pub fn label_texture(report: &mut Report) -> Result<()> {
    println!("\n[14] a standalone label drawn from this repo's art, per language (LABEL_TEXTURES)");
    let mut textures = mg::LABEL_TEXTURES;
    textures.sort_unstable_by_key(|&(hash, _)| hash);
    for (hash, (w, h, _)) in textures {
        let name = format!("{hash:016X}");
        let catalog = Path::new(CATALOG);
        let english = mg::label_texture_art(catalog, &name)?;
        let id = mg::label_texture_art(Path::new(ID_CATALOG), &name)?;
        report.check(
            format!("{name}: English and Indonesian art ship at {w}x{h}"),
            english.is_some() && id.is_some(),
            "",
        );
        let (Some(english), Some(id)) = (english, id) else {
            continue;
        };
        let own_art = catalog
            .parent()
            .unwrap_or(catalog)
            .join(mg::SPRITE_ART)
            .join(&name)
            .join("labels")
            .join("id")
            .is_dir();
        if own_art {
            report.check(
                format!("{name}: Indonesian draws its own art, not the English"),
                english != id,
                "",
            );
        } else {
            report.check(
                format!("{name}: Indonesian, with no art of its own, draws the English"),
                english == id,
                "",
            );
        }
        let device = device_bytes(w, h, 6, 6)?;
        let draw = |raw: &[u8], codec| mg::label_texture(raw, &name, catalog, codec);
        let drawn = draw(&device, "astc")?;
        report.check(
            format!("{name}: the phone's 6x6 texture is replaced whole at its own size"),
            drawn
                .as_ref()
                .is_some_and(|d| d.len() == device.len() && *d != device),
            "",
        );
        if let Some(drawn) = drawn {
            let diff = mean_diff(
                &vertical_flip(&mg::decode_astc(&drawn, w, h, 6, 6)?, w),
                &english,
            );
            report.check(
                format!("{name}: it decodes to the art"),
                diff < 4.0,
                format!("mean {diff:.2}"),
            );
            report.check(
                format!("{name}: a re-run over its own output changes nothing"),
                draw(&drawn, "astc")?.as_ref() == Some(&drawn),
                "",
            );
        }
        let pc = vec![0; w * h * 4];
        report.check(
            format!("{name}: the PC's RGBA32 texture gets the art in bottom-up rows"),
            draw(&pc, "rgba32")?.is_some_and(|rows| vertical_flip(&rows, w) == english),
            "",
        );
        report.check(
            format!("{name}: a texture of another size returns None"),
            draw(&device[..device.len() - 16], "astc")?.is_none()
                && draw(&pc[..pc.len() - 4], "rgba32")?.is_none(),
            "",
        );
        if (w, h) != (380, 120) {
            continue;
        }
        let bc7 = hokace_codecs::bc7::encode_block(&[0; 64])?.repeat(w * h / 16);
        let blocks = draw(&bc7, "bc7")?;
        report.check(
            format!("{name}: the PC's BC7 texture is redrawn at its own size"),
            blocks
                .as_ref()
                .is_some_and(|b| b.len() == bc7.len() && *b != bc7),
            "",
        );
        if let Some(blocks) = blocks {
            let visible = visible_diff(
                &vertical_flip(&mg::decode_pc(&blocks, w, h, "bc7")?, w),
                &english,
            );
            report.check(
                format!("{name}: its BC7 blocks decode to the art"),
                visible < 2.0,
                format!("visible mean {visible:.2}"),
            );
            report.check(
                format!("{name}: a BC7 re-run over its own output changes nothing"),
                draw(&blocks, "bc7")?.as_ref() == Some(&blocks),
                "",
            );
        }
        report.check(
            format!("{name}: a BC7 texture of another size returns None"),
            draw(&bc7[..bc7.len() - 16], "bc7")?.is_none(),
            "",
        );
    }
    Ok(())
}

/// Mean difference of alpha-premultiplied RGBA, so colour under zero alpha does not count.
fn visible_diff(a: &[u8], b: &[u8]) -> f64 {
    let total: u64 = a
        .chunks_exact(4)
        .zip(b.chunks_exact(4))
        .map(|(p, q)| {
            let (pa, qa) = (u32::from(p[3]), u32::from(q[3]));
            u64::from(p[3].abs_diff(q[3]))
                + (0..3)
                    .map(|c| {
                        u64::from((u32::from(p[c]) * pa / 255).abs_diff(u32::from(q[c]) * qa / 255))
                    })
                    .sum::<u64>()
        })
        .sum();
    total as f64 / a.len() as f64
}

fn fixture(hash: u64) -> Result<Vec<u8>> {
    Ok(fs::read(
        Path::new(FIXTURES).join(format!("{hash:016X}.bin")),
    )?)
}

fn float_at(raw: &[u8], at: usize) -> Result<f64> {
    Ok(f32::from_le_bytes(
        raw.get(at..at + 4)
            .ok_or("truncated fixture float")?
            .try_into()?,
    )
    .into())
}

fn objects(raw: &[u8], class_id: i32) -> Result<impl Iterator<Item = (i64, usize, &[u8])>> {
    let file = SerializedFile::parse(raw).map_err(py_error)?;
    Ok(file
        .objects
        .into_iter()
        .filter(move |obj| file.class_ids[obj.type_index as usize] == class_id)
        .map(move |obj| {
            let start = (file.data_offset + obj.start) as usize;
            (obj.path_id, start, &raw[start..start + obj.size as usize])
        }))
}

pub fn relayout(report: &mut Report) -> Result<()> {
    println!("\n[12] the Secret Technique title relayout, on pristine fixtures");
    let Some(shipped) = layout()? else {
        report.test("the title layout ships", false);
        return Ok(());
    };
    let (w, h) = mg::label_atlas_size(ct::TITLE_ATLAS).ok_or("missing title atlas dimensions")?;
    let qiao = format!("{QIAO:016X}");
    let box_info = &shipped["boxes"][&qiao];
    let mut layout = shipped.clone();
    layout["boxes"] = serde_json::json!({qiao.clone(): box_info});
    let mut pristine = std::collections::BTreeMap::new();
    for hash in [TABLE, INDEX, QIAO] {
        pristine.insert(hash, fixture(hash)?);
    }
    let apply = |input: &std::collections::BTreeMap<u64, Vec<u8>>, layout: &Value| {
        ct::relayout(&mut |hash| input.get(&hash).cloned(), layout).map_err(py_error)
    };
    let jobs: std::collections::BTreeMap<_, _> = apply(&pristine, &layout)?
        .unwrap_or_default()
        .into_iter()
        .collect();
    let keys_moved = jobs.keys().eq(pristine.keys());
    report.check(
        "all three assets move",
        keys_moved,
        format!("{} of {}", jobs.len(), pristine.len()),
    );
    if !keys_moved {
        return Ok(());
    }
    report.test(
        "no asset changes length",
        jobs.iter().all(|(hash, b)| b.len() == pristine[hash].len()),
    );
    let table = &jobs[&TABLE];
    let sprites: Sprites = sprite_rects(table, w as i64, Some(h as i64))
        .into_iter()
        .collect();
    let target = title_sprites(&shipped, h)?;
    report.test(
        "the moved table reads back at the layout's boxes",
        sprites == target,
    );
    let mut allowed = HashSet::new();
    for (_, start, obj) in objects(table, ct::SPRITE_CLASS)? {
        let (name, fields, _) = ct::sprite_fields(obj).map_err(py_error)?;
        if shipped["titles"].get(name).is_some() {
            for (offset, len) in [
                (fields.rect, 16),
                (fields.vertices, 48),
                (fields.texture_rect, 16),
                (fields.uv_transform, 16),
            ] {
                allowed.extend(start + offset as usize..start + offset as usize + len);
            }
        }
    }
    let changed: Vec<_> = pristine[&TABLE]
        .iter()
        .zip(table)
        .enumerate()
        .filter_map(|(i, (a, b))| (a != b).then_some(i))
        .collect();
    report.check(
        "only the titles' rect, vertices, textureRect and uvTransform change",
        changed.iter().all(|i| allowed.contains(i)),
        format!("{} bytes changed", changed.len()),
    );
    let mut found = 0;
    let index = &jobs[&INDEX];
    let titles = shipped["titles"].as_object().ok_or("missing titles")?;
    for (name, title) in titles {
        let key = [
            (name.len() as u32).to_le_bytes().as_slice(),
            name.as_bytes(),
        ]
        .concat();
        let start = index
            .windows(key.len())
            .position(|p| p == key)
            .ok_or("title absent from TimiAtlas")?;
        let at = (start + key.len() + 3) & !3;
        let now = &title["now"];
        let mut values = [0.0; 4];
        for (i, value) in values.iter_mut().enumerate() {
            *value = float_at(index, at + i * 4)?;
        }
        if values
            .iter()
            .enumerate()
            .all(|(i, &v)| Some(v) == now[i].as_f64())
            && float_at(index, at + 32)? == values[2] / 2.0
            && float_at(index, at + 36)? == values[3] / 2.0
        {
            found += 1;
        }
    }
    report.check(
        "the TimiAtlas carries each title's new rect and pivot",
        found == titles.len(),
        format!("{found} of {}", titles.len()),
    );
    let pid = box_info["path_id"]
        .as_i64()
        .ok_or("missing Qiao Xi path ID")?;
    let mut sizes = Vec::new();
    for (_, _, obj) in
        objects(&jobs[&QIAO], ct::RECT_TRANSFORM_CLASS)?.filter(|&(id, _, _)| id == pid)
    {
        let children = u32::from_le_bytes(
            obj.get(52..56)
                .ok_or("truncated RectTransform")?
                .try_into()?,
        );
        let at = 92 + 12 * children as usize;
        sizes.push([float_at(obj, at)?, float_at(obj, at + 4)?]);
    }
    let target = &titles[text(&box_info["sprite"], "")]["now"];
    report.check(
        "Qiao Xi's Title box takes its sprite's new size",
        sizes.as_slice()
            == [[
                target[2].as_f64().unwrap_or_default(),
                target[3].as_f64().unwrap_or_default(),
            ]],
        format!("{} -> {sizes:?}", python_float_list(&box_info["was"])),
    );
    report.test(
        "a re-run over its own output changes nothing",
        apply(&jobs, &layout)?.is_some_and(|j| j.is_empty()),
    );
    let art = shipped["art"]
        .as_object()
        .and_then(|o| o.keys().next())
        .ok_or("no atlas art")?;
    let mut nudged = shipped.clone();
    nudged["art"][art] = Value::Array(
        shipped["art"][art]
            .as_array()
            .ok_or("invalid rect")?
            .iter()
            .map(|val| Value::from(val.as_f64().unwrap_or_default() + 4.0))
            .collect(),
    );
    report.test(
        "an art sprite away from its recorded rect refuses",
        apply(&pristine, &nudged)?.is_none(),
    );
    let name = titles.keys().next().ok_or("no titles")?;
    let mut wrong = layout.clone();
    wrong["titles"][name]["was"] = serde_json::json!([0.0, 0.0, 4.0, 4.0]);
    report.test(
        "a title at neither its pristine nor its new rect refuses",
        apply(&pristine, &wrong)?.is_none(),
    );
    let mut wrong = layout.clone();
    wrong["boxes"][&qiao]["was"] = serde_json::json!([1.0, 1.0]);
    report.test(
        "a Title box at neither size refuses",
        apply(&pristine, &wrong)?.is_none(),
    );
    let index = pristine.remove(&INDEX).ok_or("missing index fixture")?;
    report.test(
        "a missing asset refuses",
        apply(&pristine, &layout)?.is_none(),
    );
    pristine.insert(INDEX, index);
    pristine.insert(TABLE, vec![0; 64]);
    report.test(
        "bytes that do not parse refuse",
        apply(&pristine, &layout)?.is_none(),
    );
    Ok(())
}

fn python_float_list(value: &Value) -> String {
    format!(
        "{:?}",
        value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_f64)
            .collect::<Vec<_>>()
    )
}

pub fn hand_card_titles(report: &mut Report) -> Result<()> {
    println!("\n[15] the captured Secret Technique hand cards");
    let edits = hand::load_edits(Path::new(CATALOG)).map_err(py_error)?;
    report.test(
        "both languages carry the same Secret Technique title edits",
        edits == hand::load_edits(Path::new(ID_CATALOG)).map_err(py_error)?,
    );
    report.test(
        "Make It My Way covers its S1 face and both S2 faces",
        [0xFEE257279B978F15, 0x85F60A70E60BBAA2, 0xFA93033A20ED4828]
            .iter()
            .all(|face| edits.iter().any(|(asset, _)| asset == face)),
    );
    let pc_titles = hand::load_pc_title_edits(Path::new(CATALOG)).map_err(py_error)?;
    let pc_factions = hand::load_pc_faction_edits(Path::new(CATALOG)).map_err(py_error)?;
    report.test(
        "the PC edition carries the title of every S2 hand card",
        pc_titles.len() == 64
            && pc_titles.iter().all(|(face, pc)| {
                edits
                    .iter()
                    .any(|(asset, phone)| asset == face && phone.box_ == pc.box_)
                    && pc.patch_ranges().is_some()
            }),
    );
    report.test(
        "no PC card carries both a hand title and a faction banner",
        pc_titles
            .iter()
            .all(|(face, _)| pc_factions.iter().all(|(asset, _)| asset != face)),
    );
    let mut raw = vec![0; hand::RAW_SIZE as usize];
    let mut expected = raw.clone();
    let stride = hand::ROW_BYTES as usize;
    expected[stride + 16..stride + 32].fill(0x11);
    expected[2 * stride + 16..2 * stride + 32].fill(0x22);
    let edit = hand::TitleEdit {
        source: sha256(&raw),
        target: sha256(&expected),
        box_: [1, 1, 2, 3],
        blocks: [[0x11; 16], [0x22; 16]].concat(),
    };
    let patched = edit.apply(&raw);
    report.test(
        "only the measured title blocks change",
        patched.as_ref() == Some(&expected),
    );
    report.test(
        "the title patch is idempotent",
        patched
            .as_ref()
            .is_some_and(|v| edit.apply(v).as_ref() == Some(v)),
    );
    raw[0] = 0xff;
    report.test(
        "the title patch refuses an unmeasured revision",
        edit.apply(&raw).is_none(),
    );
    Ok(())
}

// The one-word CPython seed and getrandbits sampler used by the reference's 64-block replay.
fn sample_blocks(population: &[usize]) -> Vec<usize> {
    const WORDS: usize = 624;
    let mut state = [0_u32; WORDS];
    state[0] = 19_650_218;
    for i in 1..WORDS {
        let prev = state[i - 1];
        state[i] = (prev ^ (prev >> 30))
            .wrapping_mul(1_812_433_253)
            .wrapping_add(i as u32);
    }
    let mut i = 1;
    for step in 0..2 * WORDS - 1 {
        let prev = state[i - 1];
        state[i] = if step < WORDS {
            (state[i] ^ (prev ^ (prev >> 30)).wrapping_mul(1_664_525)).wrapping_add(20_261_120)
        } else {
            (state[i] ^ (prev ^ (prev >> 30)).wrapping_mul(1_566_083_941)).wrapping_sub(i as u32)
        };
        i += 1;
        if i == WORDS {
            state[0] = state[WORDS - 1];
            i = 1;
        }
    }
    state[0] = 0x8000_0000;
    let mut pos = WORDS;
    let mut below = |bound: u32| loop {
        if pos == WORDS {
            for i in 0..WORDS {
                let word = (state[i] & 0x8000_0000) | (state[(i + 1) % WORDS] & 0x7fff_ffff);
                state[i] = state[(i + 397) % WORDS]
                    ^ (word >> 1)
                    ^ if word & 1 == 1 { 0x9908_b0df } else { 0 };
            }
            pos = 0;
        }
        let mut word = state[pos];
        pos += 1;
        word ^= word >> 11;
        word ^= (word << 7) & 0x9d2c_5680;
        word ^= (word << 15) & 0xefc6_0000;
        word ^= word >> 18;
        let selected = word >> bound.leading_zeros();
        if selected < bound {
            break selected as usize;
        }
    };
    let size = population.len();
    let mut selected = Vec::new();
    // random.sample uses a shrinking pool up to 21 + 4**ceil(log4(64 * 3)).
    if size <= 277 {
        let mut pool = population.to_vec();
        for _ in 0..64 {
            let next = below(pool.len() as u32);
            selected.push(pool.swap_remove(next));
        }
    } else {
        let mut visited = HashSet::new();
        while selected.len() < 64 {
            let next = below(size as u32);
            if visited.insert(next) {
                selected.push(population[next]);
            }
        }
    }
    selected
}

fn bc7_texture(w: usize, h: usize) -> Result<Vec<u8>> {
    let solid: [u8; 64] = std::array::from_fn(|i| [7, 38, 69, 255][i % 4]);
    Ok(hokace_codecs::bc7::encode_block(&solid)?.repeat((w / 4) * (h / 4)))
}

#[derive(Default)]
struct EncodeCounter {
    calls: usize,
    elapsed: std::time::Duration,
}

impl EncodeCounter {
    fn encode(&mut self, pixels: &[u8; 64]) -> std::result::Result<[u8; 16], String> {
        let started = std::time::Instant::now();
        let encoded = hokace_codecs::bc7::encode_block(pixels);
        self.calls += 1;
        self.elapsed += started.elapsed();
        encoded
    }

    fn detail(&self) -> String {
        format!(
            "{} blocks encoded in {:.1}s",
            self.calls,
            self.elapsed.as_secs_f64()
        )
    }
}

pub fn bc7(report: &mut Report, catalog: &CatalogData) -> Result<()> {
    println!("\n[13] the PC edition's BC7 atlases (port_atlas / label_atlas with codec='bc7')");
    let graphic = &catalog.graphics[&CAREER];
    let (w, h, _) = mg::dimensions(graphic);
    let raw = bc7_texture(w, h)?;
    let payload = payload(graphic)?;
    let offset_port = patch_blocks(&raw, graphic, &payload, false)?;
    let original = mg::decode_pc(&offset_port, w, h, "bc7")?;
    let patched: Vec<_> = ranges(graphic)
        .into_iter()
        .flat_map(|[offset, n]| offset / 16..offset / 16 + n / 16)
        .collect();
    if patched.len() < 64 {
        return Err("Career atlas has fewer than 64 patched blocks".into());
    }
    let (mut total, mut worst) = (0.0, 0.0_f64);
    for block in sample_blocks(&patched) {
        let (row, column) = ((block / (w / 4)) * 4, (block % (w / 4)) * 4);
        let pixels: [u8; 64] =
            std::array::from_fn(|i| original[((row + i / 16) * w + column) * 4 + i % 16]);
        let encoded = hokace_codecs::bc7::encode_block(&pixels)?;
        let decoded = mg::decode_pc(&encoded, 4, 4, "bc7")?;
        let diff = premultiplied_mean(&pixels, &decoded);
        total += diff;
        worst = worst.max(diff);
    }
    report.check(
        "a block of the Career atlas's English round-trips",
        worst <= mg::BLOCK_MATCH_MEAN,
        format!("64 blocks, mean {:.2}, worst {worst:.2}", total / 64.0),
    );
    let edge: [u8; 64] = std::array::from_fn(|i| if i < 32 { 255 } else { 0 });
    let decoded = mg::decode_pc(&hokace_codecs::bc7::encode_block(&edge)?, 4, 4, "bc7")?;
    report.test(
        "a block half label, half transparent keeps both",
        mean_diff(&decoded, &edge) <= 1.0,
    );
    let sprites = recorded_sprites()?;
    let port = |raw: &[u8], sprites: &Sprites, codec| {
        mg::port_atlas(raw, graphic, Path::new(CATALOG), sprites, codec)
    };
    let mut first = EncodeCounter::default();
    let new = mg::port_atlas_with_encoder(
        &raw,
        graphic,
        Path::new(CATALOG),
        &sprites,
        "bc7",
        &mut |pixels| first.encode(pixels),
    )?;
    report.check(
        "the Career atlas ports in BC7",
        new.as_ref().is_some_and(|p| p.len() == raw.len()),
        first.detail(),
    );
    let Some(new) = new else { return Ok(()) };
    report.test(
        "only the old offsets and the drawn boxes change",
        blocks_outside(&raw, &new, &atlas_blocks(graphic, &sprites)) == 0,
    );
    let decoded = mg::decode_pc(&new, w, h, "bc7")?;
    let worst = region_worst(graphic, &sprites, &original, &decoded, w, h);
    report.check(
        "every region's English stands at its device box",
        worst <= mg::BLOCK_MATCH_MEAN,
        format!("worst mean difference {worst:.2}"),
    );
    let (art, _) = mg::atlas_art(Path::new(CATALOG), field(graphic, "hash"), &sprites)?;
    let drawn = label_worst(&art, &sprites, &decoded, w, h);
    report.check(
        "this repo's labels are drawn at their device boxes",
        drawn <= mg::BLOCK_MATCH_MEAN,
        format!("{}, worst {drawn:.2}", art_names(&art)),
    );
    report.test(
        "the port is deterministic",
        port(&raw, &sprites, "bc7")?.as_ref() == Some(&new),
    );
    let mut rerun = EncodeCounter::default();
    let again = mg::port_atlas_with_encoder(
        &new,
        graphic,
        Path::new(CATALOG),
        &sprites,
        "bc7",
        &mut |pixels| rerun.encode(pixels),
    )?;
    report.check(
        "a re-run over its own output re-encodes nothing",
        again.as_ref() == Some(&new) && rerun.calls == 0,
        format!("{} blocks encoded", rerun.calls),
    );
    report.test(
        "the catalog's own layout takes the catalog's blocks byte for byte",
        port(
            &raw,
            &catalog_sprites(graphic).ok_or("missing catalog atlas")?,
            "bc7",
        )?
        .as_ref()
            == Some(&offset_port),
    );
    let name = text(&regions(graphic)[0]["sprite"], "");
    let mut smaller = sprites.clone();
    smaller[name][3] -= 1;
    report.test(
        "a region whose sprite changed size is refused",
        port(&raw, &smaller, "bc7")?.is_none(),
    );
    report.test(
        "an unknown codec is refused",
        port(&raw, &sprites, "etc2")?.is_none(),
    );
    let ranges = block_runs(&raw, &new);
    let runs: Vec<_> = ranges
        .iter()
        .flat_map(|&[o, n]| new[o..o + n].iter().copied())
        .collect();
    let patch = serde_json::json!({"patch_ranges": ranges});
    report.check(
        "the per-install payload rebuilds the port from the original",
        patch_blocks(
            &raw,
            patch.as_object().ok_or("missing patch ranges")?,
            &runs,
            false,
        )? == new,
        format!("{} runs, {} blocks", ranges.len(), runs.len() / 16),
    );
    let (w, h) = mg::label_atlas_size(ct::TITLE_ATLAS).ok_or("missing title atlas dimensions")?;
    let Some(layout) = layout()? else {
        report.test("the title layout ships", false);
        return Ok(());
    };
    let sprites = title_sprites(&layout, h)?;
    let raw = bc7_texture(w, h)?;
    let mut first = EncodeCounter::default();
    let new = mg::label_atlas_with_encoder(
        &raw,
        TITLE,
        Path::new(CATALOG),
        &sprites,
        "bc7",
        &mut |pixels| first.encode(pixels),
    )?;
    report.check(
        "the Secret Technique titles draw in BC7",
        new.as_ref().is_some_and(|p| p.len() == raw.len()),
        first.detail(),
    );
    let Some(new) = new else { return Ok(()) };
    let (art, _) = mg::atlas_art(Path::new(CATALOG), TITLE, &sprites)?;
    let allowed = box_blocks(art.keys().map(|n| sprites[n]), w, h);
    report.test(
        "only the labels' blocks change",
        blocks_outside(&raw, &new, &allowed) == 0,
    );
    let drawn = label_worst(&art, &sprites, &mg::decode_pc(&new, w, h, "bc7")?, w, h);
    report.check(
        "every title is drawn at its box",
        drawn <= mg::BLOCK_MATCH_MEAN,
        format!("worst {drawn:.2}"),
    );
    let mut rerun = EncodeCounter::default();
    let again = mg::label_atlas_with_encoder(
        &new,
        TITLE,
        Path::new(CATALOG),
        &sprites,
        "bc7",
        &mut |pixels| rerun.encode(pixels),
    )?;
    report.check(
        "a re-run over its own output re-encodes nothing",
        again.as_ref() == Some(&new) && rerun.calls == 0,
        format!("{} blocks encoded", rerun.calls),
    );
    let astc_raw = device_bytes(w, h, 4, 4)?;
    report.test(
        "the ASTC path is untouched by the codec argument",
        mg::label_atlas(&astc_raw, TITLE, Path::new(CATALOG), &sprites, "astc")?
            == label_atlas_draw(&device_bytes(w, h, 4, 4)?, &sprites, CATALOG, "astc")?,
    );
    Ok(())
}
