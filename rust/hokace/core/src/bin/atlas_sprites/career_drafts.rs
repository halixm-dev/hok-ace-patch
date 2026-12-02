//! Assemble the Career drafts from the catalog's own English glyphs.

use std::{collections::HashMap, fs, path::Path};

use hokace_core::mobile_graphics::decode_pc;

use super::super::{CAREER, Graphic, Result, graphics, image::Image};

const BAND: usize = 21;
type Columns = Vec<[u8; BAND]>;

fn english_regions() -> Result<(Image, Image)> {
    let records = graphics()?;
    let record = records.get(CAREER).ok_or("missing Career atlas")?;
    let graphic = Graphic::from_catalog(record)?;
    let width = usize::try_from(graphic.width)?;
    let height = usize::try_from(graphic.height)?;
    let payload = fs::read(
        Path::new("resources/catalog")
            .join(record["payload"].as_str().ok_or("missing Career payload")?),
    )?;
    let mut rgba = vec![0; width * height * 4];
    let mut cursor = 0;
    for [offset, length] in graphic.ranges {
        let first = usize::try_from(offset)? / 16;
        let length = usize::try_from(length)?;
        let bytes = payload
            .get(cursor..cursor + length)
            .ok_or("truncated Career payload")?;
        cursor += length;
        let strip_width = length / 16 * 4;
        let strip = decode_pc(bytes, strip_width, 4, "bc7")?;
        let row0 = first / (width / 4) * 4;
        let column = first % (width / 4) * 4;
        for (row, pixels) in strip.chunks_exact(strip_width * 4).enumerate() {
            let start = ((row0 + row) * width + column) * 4;
            rgba.get_mut(start..start + pixels.len())
                .ok_or("Career strip is outside the atlas")?
                .copy_from_slice(pixels);
        }
    }
    let atlas = Image::from_bottom_up(width, height, &rgba);
    let crop = |label| {
        let region = graphic
            .regions
            .iter()
            .find(|region| region.label == label)
            .ok_or_else(|| format!("missing Career region {label}"))?;
        atlas.crop(region.rect)
    };
    Ok((crop("achievement_points")?, crop("my_chessplayers")?))
}

fn alpha(source: &Image, top: usize, columns: std::ops::Range<usize>) -> Columns {
    columns
        .map(|x| {
            std::array::from_fn(|row| {
                source
                    .rgba
                    .get(((top + row) * source.width + x) * 4 + 3)
                    .copied()
                    .unwrap_or(0)
            })
        })
        .collect()
}

fn union(target: &mut [[u8; BAND]], source: &[[u8; BAND]]) {
    for (target, source) in target.iter_mut().zip(source) {
        for (dst, &src) in target.iter_mut().zip(source) {
            *dst = (*dst).max(src);
        }
    }
}

fn glyphs(source: &Image) -> HashMap<char, Columns> {
    let mut faces: HashMap<_, _> = [
        ('P', 28..39),
        ('O', 39..50),
        ('I', 50..56),
        ('N', 56..67),
        ('T', 67..76),
        ('S', 77..87),
    ]
    .into_iter()
    .map(|(ch, cols)| (ch, alpha(source, 22, cols)))
    .collect();
    let a = alpha(source, 3, 2..14);
    let mut i = alpha(source, 3, 34..40);
    let e = alpha(source, 3, 40..49);
    let mut k = vec![[0; BAND]; 11];
    union(&mut k, &i);
    i.resize(e.len(), [0; BAND]);
    let mut f = e.clone();
    let mut l = i.clone();
    // Replace the E's lower arm with the I's foot to make F, and reverse that exchange for L.
    for x in 0..e.len() {
        f[x][14..].copy_from_slice(&i[x][14..]);
        l[x][14..].copy_from_slice(&e[x][14..]);
    }
    let mut leg = [[0; BAND]; 6];
    for (column, source) in leg.iter_mut().zip(&a[6..]) {
        column[9..19].copy_from_slice(&source[9..19]);
    }
    leg[0][12..14].fill(0);
    let arm = leg.map(|column| {
        let mut arm = [0; BAND];
        for row in 2..11 {
            arm[row] = column[20 - row];
        }
        arm
    });
    union(&mut k[4..], &arm);
    union(&mut k[4..], &leg);
    let mut r = faces[&'P'].clone();
    r.resize(r.len() + 3, [0; BAND]);
    union(&mut r[6..], &leg);
    faces.extend([('A', a), ('F', f), ('L', l), ('K', k), ('R', r)]);
    faces
}

fn word(text: &str, faces: &HashMap<char, Columns>) -> Result<Columns> {
    let mut word = vec![[0; BAND]; 2];
    let mut pen = 1;
    for ch in text.chars() {
        let glyph = &faces[&ch];
        let strong = |col: &[u8; BAND]| col.iter().any(|&alpha| alpha > 120);
        let first = glyph.iter().position(strong).ok_or("empty Career glyph")?;
        let last = glyph.iter().rposition(strong).ok_or("empty Career glyph")?;
        let left = if pen > 1 { first } else { 0 };
        let start = left.saturating_sub(1);
        let dest = pen + start - left;
        word.resize(word.len().max(pen + glyph.len() - left), [0; BAND]);
        union(&mut word[dest..], &glyph[start..]);
        pen += last - left + 2;
    }
    let visible = |col: &[u8; BAND]| col.iter().any(|&alpha| alpha > 8);
    let start = word.iter().position(visible).ok_or("empty Career word")?;
    let end = word.iter().rposition(visible).ok_or("empty Career word")?;
    Ok(word[start..=end].to_vec())
}

fn label(width: usize, lines: &[(&str, usize)], faces: &HashMap<char, Columns>) -> Result<Image> {
    let height = 45;
    let mut rgba = [255, 255, 255, 0].repeat(width * height);
    for &(text, top) in lines {
        let word = word(text, faces)?;
        let left = width
            .checked_sub(word.len())
            .ok_or("Career word is too wide")?
            / 2;
        for (x, col) in word.iter().enumerate() {
            for (y, &alpha) in col.iter().enumerate().take(height - top) {
                let dest = ((top + y) * width + left + x) * 4 + 3;
                rgba[dest] = rgba[dest].max(alpha);
            }
        }
    }
    Ok(Image {
        width,
        height,
        rgba,
    })
}

pub(super) fn render() -> Result<[(&'static str, &'static str, Image); 2]> {
    let (achievement, my) = english_regions()?;
    let faces = glyphs(&achievement);
    let mut skins = label(117, &[("SKINS", 21)], &faces)?;
    let my = my.crop([0, 0, 117, 22])?;
    for (dst, src) in skins
        .rgba
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(my.rgba.as_chunks::<4>().0)
    {
        let src_alpha = u32::from(src[3]);
        if src_alpha == 0 {
            continue;
        }
        let other = u32::from(dst[3]) * (255 - src_alpha);
        let alpha = src_alpha * 255 + other;
        for channel in 0..3 {
            let value = u32::from(src[channel]) * src_alpha * 255 + u32::from(dst[channel]) * other;
            dst[channel] = ((value + alpha / 2) / alpha) as u8;
        }
        dst[3] = ((alpha + 127) / 255) as u8;
    }
    Ok([
        ("Image_410780920", "MY SKINS", skins),
        (
            "Image_920603129",
            "TOTAL PROFIT",
            label(87, &[("TOTAL", 1), ("PROFIT", 21)], &faces)?,
        ),
    ])
}
