//! Inventory ELF load alignment in the APK and in Chaquopy's nested archives.

use std::io::{self, Cursor, Read, Seek, Write};
use std::path::Path;

use hokace_core::pyos;
use hokace_core::pyzip::{Member, ZipFile};
use hokace_core::scan::PyError;
use serde_json::{Map, Value, json};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const PAGE_SIZE: u64 = 16_384;
const MAX_LIBRARY_BYTES: u64 = 64 * 1024 * 1024;

fn field<const SIZE: usize>(data: &[u8], offset: usize) -> [u8; SIZE] {
    data[offset..offset + SIZE].try_into().unwrap()
}

fn inspect_elf(data: &[u8]) -> Result<Value> {
    if data.len() < 64 || !data.starts_with(b"\x7fELF\x02\x01") {
        return Err("Expected little-endian ELF64".into());
    }
    let machine = u16::from_le_bytes(field(data, 18));
    let offset = u64::from_le_bytes(field(data, 32));
    let size = usize::from(u16::from_le_bytes(field(data, 54)));
    let count = usize::from(u16::from_le_bytes(field(data, 56)));
    let end = offset.checked_add((size * count) as u64);
    if size < 56 || count == 0 || end.is_none_or(|end| end > data.len() as u64) {
        return Err("Invalid ELF program-header bounds".into());
    }
    let mut segments = Vec::new();
    let mut all_aligned = true;
    for entry in data[offset as usize..].chunks_exact(size).take(count) {
        if u32::from_le_bytes(field(entry, 0)) != 1 {
            continue;
        }
        let flags = u32::from_le_bytes(field(entry, 4));
        let file_offset = u64::from_le_bytes(field(entry, 8));
        let address = u64::from_le_bytes(field(entry, 16));
        let file_size = u64::from_le_bytes(field(entry, 32));
        let memory_size = u64::from_le_bytes(field(entry, 40));
        let alignment = u64::from_le_bytes(field(entry, 48));
        if file_offset
            .checked_add(file_size)
            .is_none_or(|end| end > data.len() as u64)
            || memory_size < file_size
        {
            return Err("Invalid ELF load segment".into());
        }
        let aligned = alignment >= PAGE_SIZE && file_offset % PAGE_SIZE == address % PAGE_SIZE;
        all_aligned &= aligned;
        segments.push(json!({
            "offset": file_offset, "address": address, "alignment": alignment,
            "flags": flags, "aligned_16k": aligned,
        }));
    }
    if segments.is_empty() {
        return Err("ELF has no load segments".into());
    }
    Ok(json!({"machine": machine, "segments": segments, "aligned_16k": all_aligned}))
}

struct LimitedBuffer(Vec<u8>);

impl Write for LimitedBuffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if (self.0.len() + bytes.len()) as u64 > MAX_LIBRARY_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Oversized archive member",
            ));
        }
        self.0.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn read_member<R: Read + Seek>(
    zip: &mut ZipFile<R>,
    member: &Member,
    oversized: &str,
) -> Result<Vec<u8>> {
    if member.file_size > MAX_LIBRARY_BYTES {
        return Err(oversized.into());
    }
    let mut buffer = LimitedBuffer(Vec::new());
    zip.copy_member(member, &mut buffer)?;
    Ok(buffer.0)
}

fn nested(
    path: &Path,
    item: &Member,
    payload: Vec<u8>,
    libraries: &mut Map<String, Value>,
) -> Result<()> {
    let mut archive = match ZipFile::from_reader(Cursor::new(payload), path) {
        Ok(archive) => archive,
        Err(PyError {
            class: "BadZipFile",
            message,
            ..
        }) if message == "File is not a zip file" => {
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    };
    for member in archive.members.clone() {
        if member.filename.ends_with(".so") {
            let data = read_member(&mut archive, &member, "Oversized nested library")?;
            libraries.insert(
                format!("{}!/{}", item.filename, member.filename),
                inspect_elf(&data)?,
            );
        }
    }
    Ok(())
}

fn inventory(path: &Path) -> Result<Map<String, Value>> {
    let mut apk = ZipFile::open(path)?;
    let mut libraries = Map::new();
    for item in apk.members.clone() {
        if item.filename.ends_with(".so") {
            let data = read_member(&mut apk, &item, "Oversized library")?;
            libraries.insert(item.filename, inspect_elf(&data)?);
        } else if item.filename.starts_with("assets/chaquopy/")
            && (item.filename.ends_with(".imy") || item.filename.ends_with(".zip"))
        {
            let data = read_member(&mut apk, &item, "Oversized nested Python archive")?;
            nested(path, &item, data, &mut libraries)?;
        }
    }
    if libraries.is_empty() {
        return Err("APK contains no native libraries".into());
    }
    Ok(libraries)
}

pub(super) fn report(apk: &Path) -> Result<(Value, Vec<String>)> {
    let libraries = inventory(apk)?;
    let failed: Vec<_> = libraries
        .iter()
        .filter(|(_, value)| value["aligned_16k"] == false)
        .map(|(name, _)| name.clone())
        .collect();
    let report = json!({
        "apk": pyos::resolve(apk),
        "libraries": libraries,
        "all_load_segments_aligned_16k": failed.is_empty(),
        "limitations": "Static ELF alignment only; ZIP alignment, loader behavior and physical 16 KB device acceptance are separate checks.",
    });
    Ok((report, failed))
}
