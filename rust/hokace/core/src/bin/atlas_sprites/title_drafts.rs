//! Rasterize Secret Technique drafts at the recorded size using unhinted font outlines.

use std::{f32::consts::PI, fs};

use ab_glyph::{Font, FontVec, OutlinedGlyph, PxScaleFont, Rect, ScaleFont, point};

use super::super::{Result, image::Image};

const SCALE: usize = 4;
const FONT: &str = "resources/fonts/BarlowCondensed-ExtraBold.ttf";
const EDGE: [[u8; 4]; 4] = [
    [100, 96, 86, 60],
    [40, 38, 34, 100],
    [225, 214, 188, 120],
    [82, 78, 72, 140],
];
const BEVEL_EDGE: [[u8; 4]; 4] = [
    [110, 101, 74, 70],
    [50, 45, 30, 120],
    [200, 185, 140, 110],
    [80, 71, 45, 150],
];
const BEVELLED: &[&str] = &[
    "Image_1758425074",
    "Image_1771257742",
    "Image_292161172",
    "Image_51264393",
    "Image_640166584",
    "Image_13884294",
];

pub(super) struct Renderer(PxScaleFont<FontVec>);

struct Line {
    bounds: Rect,
    glyphs: Vec<OutlinedGlyph>,
}

impl Renderer {
    pub(super) fn new(points: i64) -> Result<Self> {
        let font = FontVec::try_from_vec(fs::read(FONT)?)?;
        let em = font.units_per_em().ok_or("title font has no em size")?;
        let scale = points as f32 * SCALE as f32 * font.height_unscaled() / em;
        Ok(Self(font.into_scaled(scale)))
    }

    fn line(&self, text: &str) -> Result<Line> {
        let mut pen = 0.0;
        let mut previous = None;
        let mut glyphs = Vec::new();
        for ch in text.chars() {
            let id = self.0.glyph_id(ch);
            if let Some(last) = previous {
                pen += self.0.kern(last, id);
            }
            let glyph = id.with_scale_and_position(self.0.scale(), point(pen, 0.0));
            if let Some(outlined) = self.0.outline_glyph(glyph) {
                glyphs.push(outlined);
            }
            pen += self.0.h_advance(id);
            previous = Some(id);
        }
        let mut bounds = glyphs.first().ok_or("empty title line")?.px_bounds();
        for glyph in &glyphs[1..] {
            let rect = glyph.px_bounds();
            bounds.min.x = bounds.min.x.min(rect.min.x);
            bounds.min.y = bounds.min.y.min(rect.min.y);
            bounds.max.x = bounds.max.x.max(rect.max.x);
            bounds.max.y = bounds.max.y.max(rect.max.y);
        }
        Ok(Line { glyphs, bounds })
    }

    pub(super) fn render(
        &self,
        name: &str,
        text: &str,
        width: usize,
        height: usize,
    ) -> Result<Image> {
        let lines = if text.starts_with("MAGICAL DEERIE:") || text.starts_with("GRACEFUL STEPS:") {
            let (head, tail) = text.split_once(": ").ok_or("expected a two-line title")?;
            vec![self.line(&format!("{head}:"))?, self.line(tail)?]
        } else {
            vec![self.line(text)?]
        };
        let (w, h) = (width * SCALE, height * SCALE);
        let (mut baseline, pitch) = if lines.len() == 1 {
            let bounds = lines[0].bounds;
            (
                ((h as f32 - bounds.height()) / 2.0).floor() - bounds.min.y,
                0.0,
            )
        } else {
            let cap = self.line("H")?.bounds;
            // Stroked capitals have a one-pixel gap between lines.
            let pitch = cap.height() + (5 * SCALE) as f32;
            (
                ((h as f32 - (pitch + cap.height())) / 2.0).floor() - cap.min.y,
                pitch,
            )
        };
        let mut fill = vec![0; w * h];
        for line in lines {
            // Keep the title at full size and leave room for the three-pixel edge.
            if line.bounds.width() + (6 * SCALE) as f32 > w as f32 {
                return Err(format!("{text:?} does not fit {width}x{height}").into());
            }
            let left = ((w as f32 - line.bounds.width()) / 2.0).floor() - line.bounds.min.x;
            for glyph in line.glyphs {
                let bounds = glyph.px_bounds();
                let (x0, y0) = (
                    (left + bounds.min.x) as usize,
                    (baseline + bounds.min.y) as usize,
                );
                if x0 + bounds.width() as usize > w || y0 + bounds.height() as usize > h {
                    return Err(format!("{text:?} extends outside {width}x{height}").into());
                }
                glyph.draw(|x, y, opacity| {
                    let pixel = &mut fill[(y0 + y as usize) * w + x0 + x as usize];
                    *pixel = (*pixel).max((opacity * 255.0).round() as u8);
                });
            }
            baseline += pitch;
        }

        let bevelled = BEVELLED.contains(&name);
        let tones = if bevelled { BEVEL_EDGE } else { EDGE };
        let ring = dilate(&fill, w, 3 * SCALE);
        let shade = dilate(&fill, w, 2 * SCALE);
        let outline = dilate(&fill, w, SCALE);
        let shift = w * SCALE;
        let bevel_shift = 2 * shift;
        let mut canvas = vec![[0.0; 4]; w * h];
        for (i, pixel) in canvas.iter_mut().enumerate() {
            let upper = shade.get(i + shift).copied().unwrap_or(0);
            let lower = i.checked_sub(shift).map_or(0, |index| shade[index]);
            for (tone, alpha) in tones.into_iter().zip([ring[i], upper, lower, outline[i]]) {
                over(pixel, tone, alpha);
            }
            over(pixel, [0, 0, 0, 255], fill[i]);
            if bevelled
                && i.checked_sub(bevel_shift)
                    .is_none_or(|above| fill[above] <= 127)
            {
                over(pixel, [183, 158, 88, 255], fill[i]);
            }
        }
        Ok(Image {
            width,
            height,
            rgba: downsample(&canvas, width, height),
        })
    }
}

fn dilate(fill: &[u8], width: usize, radius: usize) -> Vec<u8> {
    let mut result = vec![0; fill.len()];
    let height = fill.len() / width;
    for dy in -(radius as isize)..=radius as isize {
        let dx = ((radius * radius - dy.unsigned_abs().pow(2)) as f32).sqrt() as usize;
        for y in 0..height {
            let Some(row) = y.checked_add_signed(dy).filter(|&row| row < height) else {
                continue;
            };
            let target = &mut result[row * width..(row + 1) * width];
            for (x, &alpha) in fill[y * width..(y + 1) * width].iter().enumerate() {
                if alpha != 0 {
                    let span = x.saturating_sub(dx)..(x + dx + 1).min(width);
                    for dst in &mut target[span] {
                        *dst = (*dst).max(alpha);
                    }
                }
            }
        }
    }
    result
}

// Composite in premultiplied RGBA so resampling keeps the translucent edge's colour.
fn over(pixel: &mut [f32; 4], [r, g, b, a]: [u8; 4], mask: u8) {
    let alpha = f32::from(mask) * f32::from(a) / (255.0 * 255.0);
    for (channel, src) in pixel.iter_mut().zip([r, g, b, 255]) {
        *channel = f32::from(src) * alpha + *channel * (1.0 - alpha);
    }
}

fn lanczos(size: usize) -> Vec<Vec<(usize, f32)>> {
    let sinc = |x: f32| {
        if x == 0.0 {
            1.0
        } else {
            (PI * x).sin() / (PI * x)
        }
    };
    (0..size)
        .map(|out| {
            let center = (out as f32 + 0.5) * SCALE as f32 - 0.5;
            let reach = 3 * SCALE;
            let start = (out * SCALE).saturating_sub(reach);
            let stop = ((out + 1) * SCALE + reach).min(size * SCALE);
            let mut weights: Vec<_> = (start..stop)
                .filter_map(|src| {
                    let distance = (src as f32 - center) / SCALE as f32;
                    (distance.abs() < 3.0).then(|| (src, sinc(distance) * sinc(distance / 3.0)))
                })
                .collect();
            let total: f32 = weights.iter().map(|&(_, weight)| weight).sum();
            for (_, weight) in &mut weights {
                *weight /= total;
            }
            weights
        })
        .collect()
}

fn downsample(canvas: &[[f32; 4]], width: usize, height: usize) -> Vec<u8> {
    let x_weights = lanczos(width);
    let y_weights = lanczos(height);
    let mix = |weights: &[(usize, f32)], sample: &dyn Fn(usize) -> [f32; 4]| {
        let mut color = [0.0; 4];
        for &(index, weight) in weights {
            for (dst, src) in color.iter_mut().zip(sample(index)) {
                *dst += weight * src;
            }
        }
        color.map(|channel| channel.clamp(0.0, 255.0))
    };
    let rows: Vec<_> = canvas
        .chunks_exact(width * SCALE)
        .flat_map(|row| x_weights.iter().map(|weights| mix(weights, &|x| row[x])))
        .collect();
    y_weights
        .iter()
        .flat_map(|weights| {
            (0..width).flat_map(|x| {
                let [r, g, b, alpha] = mix(weights, &|y| rows[y * width + x]);
                if alpha.round() == 0.0 {
                    [0; 4]
                } else {
                    let straight = |channel: f32| (channel * 255.0 / alpha).round() as u8;
                    [straight(r), straight(g), straight(b), alpha.round() as u8]
                }
            })
        })
        .collect()
}
