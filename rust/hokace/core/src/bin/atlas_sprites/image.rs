//! Atlas rendering and crop PNG I/O. Coordinates and rows run top-down.

use std::fs::{self, File};
use std::io::{BufWriter, ErrorKind, Write};
use std::path::Path;

use flate2::{Compression, Crc, write::ZlibEncoder};
use hokace_codecs::png::decode_rgba;

use super::Result;

pub type Rect = [i64; 4];
type Pixel = [u8; 4];

pub struct Image {
    pub width: usize,
    pub height: usize,
    pub(super) rgba: Vec<u8>,
}

impl Image {
    pub fn from_bottom_up(width: usize, height: usize, rgba: &[u8]) -> Self {
        let rgba = rgba
            .chunks_exact(width * 4)
            .rev()
            .flatten()
            .copied()
            .collect();
        Self {
            width,
            height,
            rgba,
        }
    }

    pub fn on_background(&self, background: [u8; 3]) -> Self {
        let mut rgba = self.rgba.clone();
        for pixel in rgba.as_chunks_mut::<4>().0 {
            let alpha = u32::from(pixel[3]);
            for (channel, base) in pixel.iter_mut().zip(background) {
                let mixed = u32::from(*channel) * alpha + u32::from(base) * (255 - alpha);
                *channel = ((mixed + 127) / 255) as u8;
            }
            pixel[3] = 255;
        }
        Self {
            width: self.width,
            height: self.height,
            rgba,
        }
    }

    /// Composite `other` over `self` with straight-alpha source-over (same size, top-down RGBA).
    pub fn alpha_composite(&mut self, other: &Self) {
        for (dst, src) in self
            .rgba
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(other.rgba.as_chunks::<4>().0)
        {
            let src_alpha = u32::from(src[3]);
            if src_alpha == 0 {
                continue;
            }
            let other_alpha = u32::from(dst[3]) * (255 - src_alpha);
            let alpha = src_alpha * 255 + other_alpha;
            for channel in 0..3 {
                let value = u32::from(src[channel]) * src_alpha * 255
                    + u32::from(dst[channel]) * other_alpha;
                dst[channel] = ((value + alpha / 2) / alpha) as u8;
            }
            dst[3] = ((alpha + 127) / 255) as u8;
        }
    }

    pub fn outline(
        &mut self,
        [left, top, right, bottom]: Rect,
        color: Pixel,
        width: i64,
    ) -> Result<()> {
        // ImageDraw takes inclusive edges and draws the two horizontal edges first.
        let (right, bottom) = (right - 1, bottom - 1);
        if right < left || bottom < top {
            return Err("rectangle edges are reversed".into());
        }
        for inset in 0..width {
            for x in left.max(0)..=right.min(self.width as i64 - 1) {
                self.put(x, top + inset, color);
                self.put(x, bottom - inset, color);
            }
            let start = top + width;
            let end = bottom - width + 1;
            // Pillow's line primitive omits its final point, even when it runs upward.
            let span = if start <= end {
                start..end
            } else {
                end + 1..start + 1
            };
            for y in span {
                self.put(left + inset, y, color);
                self.put(right - inset, y, color);
            }
        }
        Ok(())
    }

    fn put(&mut self, x: i64, y: i64, color: Pixel) {
        if (0..self.width as i64).contains(&x) && (0..self.height as i64).contains(&y) {
            let offset = (y as usize * self.width + x as usize) * 4;
            self.rgba[offset..offset + 4].copy_from_slice(&color);
        }
    }

    pub fn crop(&self, [left, top, right, bottom]: Rect) -> Result<Self> {
        let (width, height) = (
            usize::try_from(right - left)?,
            usize::try_from(bottom - top)?,
        );
        let mut rgba = vec![0; width * height * 4];
        // Pillow preserves the requested size, filling any area outside the atlas with zeros.
        let x0 = left.max(0);
        let x1 = right.min(self.width as i64);
        if x0 < x1 {
            let count = (x1 - x0) as usize * 4;
            for y in top.max(0)..bottom.min(self.height as i64) {
                let from = (y as usize * self.width + x0 as usize) * 4;
                let to = ((y - top) as usize * width + (x0 - left) as usize) * 4;
                rgba[to..to + count].copy_from_slice(&self.rgba[from..from + count]);
            }
        }
        Ok(Self {
            width,
            height,
            rgba,
        })
    }

    pub fn matches(&self, path: &Path) -> Result<bool> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        let (width, height, rgba) =
            decode_rgba(&bytes).map_err(|error| format!("{}: {error}", path.display()))?;
        Ok((width as usize, height as usize) == (self.width, self.height) && rgba == self.rgba)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        self.write_png(File::create(path)?)
    }

    pub fn write_png(&self, file: File) -> Result<()> {
        let width = u32::try_from(self.width)?;
        let height = u32::try_from(self.height)?;
        if width == 0 || height == 0 {
            return Err("cannot save an empty PNG".into());
        }
        let mut header = [0; 13];
        header[..4].copy_from_slice(&width.to_be_bytes());
        header[4..8].copy_from_slice(&height.to_be_bytes());
        header[8..10].copy_from_slice(&[8, 6]); // RGBA8

        // The shared codec exposes PNG decoding. Write RGBA8 with the existing zlib dependency.
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
        for row in self.rgba.chunks_exact(self.width * 4) {
            encoder.write_all(&[0])?; // no row filter
            encoder.write_all(row)?;
        }
        let mut writer = BufWriter::new(file);
        writer.write_all(b"\x89PNG\r\n\x1a\n")?;
        write_chunk(&mut writer, b"IHDR", &header)?;
        write_chunk(&mut writer, b"IDAT", &encoder.finish()?)?;
        write_chunk(&mut writer, b"IEND", &[])?;
        writer.flush()?;
        Ok(())
    }
}

fn write_chunk(writer: &mut impl Write, kind: &[u8; 4], data: &[u8]) -> Result<()> {
    let mut crc = Crc::new();
    crc.update(kind);
    crc.update(data);
    writer.write_all(&u32::try_from(data.len())?.to_be_bytes())?;
    writer.write_all(kind)?;
    writer.write_all(data)?;
    writer.write_all(&crc.sum().to_be_bytes())?;
    Ok(())
}
