//! The share of Python's `zipfile` the pipeline reads an APK through: the central directory (with
//! ZIP64), each member's local header, and stored or deflated data checked against its CRC-32.
//!
//! As lenient as `zipfile` about extra fields: an APK's zipalign padding (`0xD935`) is not parsed,
//! which the `zip` crate refuses ("Alignment extra field too short"). Names without the UTF-8 flag
//! are read as cp437 for ASCII and lossily otherwise, where Python decodes all of cp437.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::scan::PyError;

const EOCD: u32 = 0x0605_4B50;
const ZIP64_LOCATOR: u32 = 0x0706_4B50;
const ZIP64_EOCD: u32 = 0x0606_4B50;
const CENTRAL: u32 = 0x0201_4B50;
const LOCAL: u32 = 0x0403_4B50;

fn bad(message: impl Into<String>) -> PyError {
    PyError::new("BadZipFile", message)
}

fn u16_at(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([data[at], data[at + 1]])
}

fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().expect("four bytes"))
}

fn u64_at(data: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(data[at..at + 8].try_into().expect("eight bytes"))
}

/// One member: `ZipInfo`'s name, sizes, method, CRC and header offset.
#[derive(Debug, Clone)]
pub struct Member {
    pub filename: String,
    pub compress_type: u16,
    pub crc: u32,
    pub compress_size: u64,
    pub file_size: u64,
    pub header_offset: u64,
}

impl Member {
    /// `ZipInfo.is_dir()`.
    pub fn is_dir(&self) -> bool {
        self.filename.ends_with('/')
    }
}

/// An open archive: `zipfile.ZipFile(path)`.
pub struct ZipFile<R = File> {
    file: BufReader<R>,
    path: std::path::PathBuf,
    pub members: Vec<Member>,
}

fn io_error(error: &io::Error, path: &Path) -> PyError {
    PyError::os(error, path)
}

impl ZipFile {
    pub fn open(path: &Path) -> Result<Self, PyError> {
        let file = File::open(path).map_err(|e| io_error(&e, path))?;
        Self::from_reader(file, path)
    }
}

impl<R: Read + Seek> ZipFile<R> {
    /// Open an archive already available through a seekable reader.
    pub fn from_reader(mut file: R, path: &Path) -> Result<Self, PyError> {
        let size = file
            .seek(SeekFrom::End(0))
            .map_err(|e| io_error(&e, path))?;
        let tail_len = size.min(65_557 + 22);
        file.seek(SeekFrom::Start(size - tail_len))
            .map_err(|e| io_error(&e, path))?;
        let mut tail = vec![0; tail_len as usize];
        file.read_exact(&mut tail).map_err(|e| io_error(&e, path))?;
        let at = (0..tail.len().saturating_sub(21))
            .rev()
            .find(|&i| u32_at(&tail, i) == EOCD)
            .ok_or_else(|| bad("File is not a zip file"))?;
        let eocd_offset = size - tail_len + at as u64;
        let mut count = u64::from(u16_at(&tail, at + 10));
        let mut cd_size = u64::from(u32_at(&tail, at + 12));
        let mut cd_offset = u64::from(u32_at(&tail, at + 16));
        if at >= 20 && u32_at(&tail, at - 20) == ZIP64_LOCATOR {
            let record = u64_at(&tail, at - 20 + 8);
            let mut head = [0u8; 56];
            file.seek(SeekFrom::Start(record))
                .map_err(|e| io_error(&e, path))?;
            file.read_exact(&mut head).map_err(|e| io_error(&e, path))?;
            if u32_at(&head, 0) != ZIP64_EOCD {
                return Err(bad("Corrupt zip64 end of central directory record"));
            }
            count = u64_at(&head, 32);
            cd_size = u64_at(&head, 40);
            cd_offset = u64_at(&head, 48);
        }
        // `concat`: bytes prepended to the archive shift every offset (zipfile's own correction).
        let cd_end = if at >= 20 && u32_at(&tail, at - 20) == ZIP64_LOCATOR {
            eocd_offset
                .checked_sub(76)
                .ok_or_else(|| bad("Bad offset for central directory"))?
        } else {
            eocd_offset
        };
        let cd_start = cd_end
            .checked_sub(cd_size)
            .ok_or_else(|| bad("Bad offset for central directory"))?;
        let concat = cd_start
            .checked_sub(cd_offset)
            .ok_or_else(|| bad("Bad offset for central directory"))?;
        file.seek(SeekFrom::Start(cd_offset + concat))
            .map_err(|e| io_error(&e, path))?;
        let length = usize::try_from(cd_size).map_err(|_| bad("Truncated central directory"))?;
        let mut directory = vec![0; length];
        file.read_exact(&mut directory)
            .map_err(|_| bad("Truncated central directory"))?;
        let mut members = Vec::with_capacity(count.min(cd_size / 46) as usize);
        let mut pos = 0usize;
        while pos + 46 <= directory.len() {
            if u32_at(&directory, pos) != CENTRAL {
                return Err(bad("Bad magic number for central directory"));
            }
            let flags = u16_at(&directory, pos + 8);
            let method = u16_at(&directory, pos + 10);
            let crc = u32_at(&directory, pos + 16);
            let mut compress_size = u64::from(u32_at(&directory, pos + 20));
            let mut file_size = u64::from(u32_at(&directory, pos + 24));
            let name_len = usize::from(u16_at(&directory, pos + 28));
            let extra_len = usize::from(u16_at(&directory, pos + 30));
            let comment_len = usize::from(u16_at(&directory, pos + 32));
            let mut header_offset = u64::from(u32_at(&directory, pos + 42));
            let name_start = pos + 46;
            let extra_start = name_start + name_len;
            let end = extra_start + extra_len + comment_len;
            if end > directory.len() {
                return Err(bad("Truncated central directory"));
            }
            let raw_name = &directory[name_start..extra_start];
            let _utf8 = flags & 0x800 != 0;
            let filename = String::from_utf8_lossy(raw_name).into_owned();
            // The ZIP64 extra field (0x0001) carries whichever sizes are 0xFFFFFFFF, in order.
            let extra = &directory[extra_start..extra_start + extra_len];
            let mut e = 0;
            while e + 4 <= extra.len() {
                let (id, len) = (u16_at(extra, e), usize::from(u16_at(extra, e + 2)));
                let body = &extra[e + 4..(e + 4 + len).min(extra.len())];
                if id == 1 {
                    let mut b = 0;
                    for value in [&mut file_size, &mut compress_size, &mut header_offset] {
                        if *value == 0xFFFF_FFFF && b + 8 <= body.len() {
                            *value = u64_at(body, b);
                            b += 8;
                        }
                    }
                }
                e += 4 + len;
            }
            members.push(Member {
                filename,
                compress_type: method,
                crc,
                compress_size,
                file_size,
                header_offset: header_offset
                    .checked_add(concat)
                    .ok_or_else(|| bad("Bad offset for file header"))?,
            });
            pos = end;
        }
        Ok(Self {
            file: BufReader::new(file),
            path: path.to_owned(),
            members,
        })
    }

    /// `shutil.copyfileobj(archive.open(member), out)`: the member's bytes into <out>, CRC checked.
    pub fn copy_member(&mut self, member: &Member, out: &mut dyn Write) -> Result<(), PyError> {
        let path = self.path.clone();
        self.file
            .seek(SeekFrom::Start(member.header_offset))
            .map_err(|e| io_error(&e, &path))?;
        let mut header = [0u8; 30];
        self.file
            .read_exact(&mut header)
            .map_err(|_| bad("Truncated file header"))?;
        if u32_at(&header, 0) != LOCAL {
            return Err(bad("Bad magic number for file header"));
        }
        let skip = u64::from(u16_at(&header, 26)) + u64::from(u16_at(&header, 28));
        self.file
            .seek(SeekFrom::Current(skip as i64))
            .map_err(|e| io_error(&e, &path))?;
        let data = (&mut self.file).take(member.compress_size);
        let mut reader: Box<dyn Read + '_> = match member.compress_type {
            0 => Box::new(data),
            8 => Box::new(flate2::read::DeflateDecoder::new(data)),
            other => {
                return Err(PyError::new(
                    "NotImplementedError",
                    format!("That compression method is not supported ({other})"),
                ));
            }
        };
        let mut crc = flate2::Crc::new();
        let mut buffer = vec![0; 1 << 20];
        loop {
            let n = reader.read(&mut buffer).map_err(|e| bad(e.to_string()))?;
            if n == 0 {
                break;
            }
            crc.update(&buffer[..n]);
            out.write_all(&buffer[..n])
                .map_err(|e| io_error(&e, &path))?;
        }
        if crc.sum() != member.crc {
            return Err(bad(format!(
                "Bad CRC-32 for file {}",
                py_repr_name(&member.filename)
            )));
        }
        Ok(())
    }
}

fn py_repr_name(name: &str) -> String {
    crate::extra_text::py_repr(name)
}
