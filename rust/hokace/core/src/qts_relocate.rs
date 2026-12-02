//! `tools/qts_relocate.py`: read a QtsVFS shard's chunk payloads, and grow it (append slots, repoint
//! or extend its B-tree).
//!
//! The shard layout, the page table's red-black words and the two measured leaf splits are described
//! in the Python module's docstring; this is a line-for-line port held to
//! `rust/harness/relocate_tap.py`. Every exception the Python raises keeps its class and `str()`:
//! `TreeFull`, `UnreachableSlot`, `RuntimeError`, `struct.error` (class `error`) with Python 3.12's
//! wording, and `ZeroDivisionError` from `chunk_size_for`. A [`Shard`] is mutated in the order the
//! Python mutates it, so an operation that fails half way leaves the same bytes behind.
//!
//! The port's own: an `OSError` while reading or writing a shard after it opened carries Rust's text.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::qts::ChunkSlot;
use crate::scan::{self, Package, PyError, PyErrorDetail, Slot};

pub const PAGE: u64 = 0x1000;
pub const KEYS_PER_PAGE: u64 = 510;
pub const LEAF_TYPE: u32 = 3;
pub const FILE_GROWTH: u64 = 0x4000;
pub const WRITE_BLOCK: u64 = 64 * 1024;
pub const CHUNK_ALIGN: u64 = 0x1000;
pub const LZ4_CODECS: [u16; 2] = [1, 9];
pub const ZSTD_MAGIC: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];
const NIL: u32 = 0xFFFF_FFFF;

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn tree_full(message: String) -> PyError {
    PyError::new("TreeFull", message)
}

fn runtime(message: String) -> PyError {
    PyError::new("RuntimeError", message)
}

fn io_error(error: &io::Error) -> PyError {
    PyError::new("OSError", error.to_string())
}

/// `UnreachableSlot(path, key, slot_offset)` as `str()` words it.
pub fn unreachable(path: &Path, key: u32, slot_offset: u64) -> PyError {
    PyError::new(
        "UnreachableSlot",
        format!(
            "{}: slot {slot_offset:#x} (key {key:08X}) not in the B-tree",
            file_name(path)
        ),
    )
    .with_detail(PyErrorDetail::UnreachableSlot {
        path: path.to_owned(),
        key,
        slot_offset,
    })
}

/// `struct.unpack_from(f"<{count}I", data, offset)`.
fn unpack(data: &[u8], offset: u64, count: u64) -> Result<Vec<u32>, PyError> {
    let size = count * 4;
    let need = offset + size;
    if need > data.len() as u64 {
        return Err(PyError::new(
            "error",
            format!(
                "unpack_from requires a buffer of at least {need} bytes for unpacking {size} bytes \
                 at offset {offset} (actual buffer size is {})",
                data.len()
            ),
        ));
    }
    let start = offset as usize;
    Ok(data[start..start + size as usize]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|w| u32::from_le_bytes(*w))
        .collect())
}

fn unpack_u32(data: &[u8], offset: u64) -> Result<u32, PyError> {
    Ok(unpack(data, offset, 1)?[0])
}

/// `struct.pack_into(f"<{len}I", data, offset, *words)`.
fn pack(data: &mut [u8], offset: u64, words: &[u32]) -> Result<(), PyError> {
    let size = words.len() as u64 * 4;
    let need = offset + size;
    if need > data.len() as u64 {
        return Err(PyError::new(
            "error",
            format!(
                "pack_into requires a buffer of at least {need} bytes for packing {size} bytes \
                 at offset {offset} (actual buffer size is {})",
                data.len()
            ),
        ));
    }
    for (i, word) in words.iter().enumerate() {
        let at = offset as usize + i * 4;
        data[at..at + 4].copy_from_slice(&word.to_le_bytes());
    }
    Ok(())
}

/// `data[start:end] = value` on a `bytearray`, with the slice's clamping.
pub(crate) fn assign(data: &mut Vec<u8>, start: u64, end: u64, value: &[u8]) {
    let len = data.len() as u64;
    let start = start.min(len) as usize;
    let end = (end.min(len) as usize).max(start);
    data.splice(start..end, value.iter().copied());
}

/// `_red_black(count)`: the root and each row's `(parent | black << 31, left, right)`.
pub fn red_black(count: usize) -> (u32, Vec<[u32; 3]>) {
    const L: usize = 0;
    const R: usize = 1;
    let nil = usize::MAX;
    let mut parent = vec![nil; count];
    // child[L] is `left`, child[R] is `right`.
    let mut child = [vec![nil; count], vec![nil; count]];
    let mut black = vec![false; count];
    let mut root = nil;

    // Python's rotate(x, down, up): rotate(x, right, left) is a left rotation.
    let rotate = |x: usize,
                  down: usize,
                  parent: &mut Vec<usize>,
                  child: &mut [Vec<usize>; 2],
                  root: &mut usize| {
        let up = 1 - down;
        let y = child[down][x];
        child[down][x] = child[up][y];
        if child[up][y] != nil {
            let c = child[up][y];
            parent[c] = x;
        }
        parent[y] = parent[x];
        if parent[x] == nil {
            *root = y;
        } else if x == child[L][parent[x]] {
            let p = parent[x];
            child[L][p] = y;
        } else {
            let p = parent[x];
            child[R][p] = y;
        }
        child[up][y] = x;
        parent[x] = y;
    };

    for mut z in 0..count {
        let (mut y, mut x) = (nil, root);
        while x != nil {
            y = x;
            x = child[R][x];
        }
        parent[z] = y;
        if y == nil {
            root = z;
        } else {
            child[R][y] = z;
        }
        while parent[z] != nil && !black[parent[z]] {
            let mut p = parent[z];
            let mut g = parent[p];
            let (near, far) = if p == child[L][g] { (L, R) } else { (R, L) };
            let uncle = child[far][g];
            if uncle != nil && !black[uncle] {
                black[p] = true;
                black[uncle] = true;
                black[g] = false;
                z = g;
                continue;
            }
            if z == child[far][p] {
                z = p;
                rotate(z, far, &mut parent, &mut child, &mut root);
                p = parent[z];
                g = parent[p];
            }
            black[p] = true;
            black[g] = false;
            rotate(g, near, &mut parent, &mut child, &mut root);
        }
        black[root] = true;
    }
    let word = |v: usize| if v == nil { NIL } else { v as u32 };
    let links = (0..count)
        .map(|i| {
            let up = word(parent[i]) | if black[i] { 0x8000_0000 } else { 0 };
            [up, word(child[L][i]), word(child[R][i])]
        })
        .collect();
    (word(root), links)
}

/// `qts_relocate.Shard`: a whole shard in memory, written back by [`Shard::save`].
#[derive(Debug, Clone)]
pub struct Shard {
    pub path: PathBuf,
    pub data: Vec<u8>,
    pub data_end: u64,
    /// Physical offsets of the active leaf pages, in page-table order.
    pub leaves: Vec<u64>,
    pub relocated: usize,
}

/// What a slot record takes from the chunk it is for: the `ChunkSlot` fields `_slot_bytes` reads.
pub type SlotSource = ChunkSlot;

impl Shard {
    /// `Shard(path)`.
    pub fn open(path: &Path) -> Result<Self, PyError> {
        let mut data = Vec::new();
        File::open(path)
            .map_err(|error| PyError::os(&error, path))?
            .read_to_end(&mut data)
            .map_err(|error| io_error(&error))?;
        Self::from_bytes(path.to_owned(), data)
    }

    /// `Shard` over bytes already read from `path`.
    pub fn from_bytes(path: PathBuf, data: Vec<u8>) -> Result<Self, PyError> {
        let mut shard = Self {
            path,
            data,
            data_end: 0,
            leaves: Vec::new(),
            relocated: 0,
        };
        shard.data_end = shard.u32(0x08)?.into();
        shard.leaves = shard.active_leaf_pages()?;
        Ok(shard)
    }

    fn name(&self) -> String {
        file_name(&self.path)
    }

    fn u32(&self, offset: u64) -> Result<u32, PyError> {
        unpack_u32(&self.data, offset)
    }

    fn active_leaf_pages(&self) -> Result<Vec<u64>, PyError> {
        let table = u64::from(self.u32(0x30)?);
        let count = self.u32(table + 4)?;
        let mut pages = Vec::new();
        for i in 0..u64::from(count) {
            let row = unpack(&self.data, table + 24 + i * 24, 2)?;
            let (logical, active) = (row[0], u64::from(row[1]));
            let tail_type = self.u32(active + PAGE - 4)? >> 16;
            if tail_type == LEAF_TYPE && self.u32(active + PAGE - 16)? == logical {
                pages.push(active);
            }
        }
        if pages.is_empty() {
            return Err(runtime(format!(
                "{}: no active B-tree leaf pages found",
                self.name()
            )));
        }
        Ok(pages)
    }

    fn repoint(&mut self, key: u32, old_offset: u64, new_offset: u64) -> Result<(), PyError> {
        let mut hits = 0;
        for page in self.leaves.clone() {
            let count = u64::from(self.u32(page + PAGE - 4)? & 0xFFFF);
            let keys = unpack(&self.data, page, count)?;
            for (i, value) in keys.into_iter().enumerate() {
                let value_at = page + (KEYS_PER_PAGE + i as u64) * 4;
                if value == key && u64::from(self.u32(value_at)?) == old_offset {
                    pack(&mut self.data, value_at, &[word(new_offset)?])?;
                    hits += 1;
                }
            }
        }
        if hits == 0 {
            return Err(unreachable(&self.path, key, old_offset));
        }
        Ok(())
    }

    fn slot_bytes(
        offset: u64,
        slot: &SlotSource,
        payload: &[u8],
        raw_size: u32,
        reserved: Option<u32>,
    ) -> Result<Vec<u8>, PyError> {
        let trailer = (32 + payload.len() as u64 + 3) & !3;
        let mut buffer = vec![0u8; (trailer + 16) as usize];
        buffer[0..4].copy_from_slice(&word(offset)?.to_le_bytes());
        buffer[4..8].copy_from_slice(&(-1i32).to_le_bytes());
        buffer[8..12].copy_from_slice(&word(trailer + 16)?.to_le_bytes());
        buffer[12..20].copy_from_slice(&slot.hash1.to_le_bytes());
        buffer[20..24].copy_from_slice(&slot.header_flags.to_le_bytes());
        buffer[24..28].copy_from_slice(&word(payload.len() as u64 + 4)?.to_le_bytes());
        buffer[28..32].copy_from_slice(&raw_size.to_le_bytes());
        buffer[32..32 + payload.len()].copy_from_slice(payload);
        let t = trailer as usize;
        buffer[t..t + 8].copy_from_slice(&slot.file_hash.to_le_bytes());
        buffer[t + 8..t + 12].copy_from_slice(&reserved.unwrap_or(slot.reserved).to_le_bytes());
        buffer[t + 12..t + 16].copy_from_slice(&slot.chunk_id.to_le_bytes());
        Ok(buffer)
    }

    /// `relocate(slot, payload, raw_size, reserved)`: append a new slot for `slot`'s chunk and
    /// repoint its B-tree value there.
    pub fn relocate(
        &mut self,
        slot: &SlotSource,
        payload: &[u8],
        raw_size: u32,
        reserved: Option<u32>,
    ) -> Result<u64, PyError> {
        let offset = (self.data_end + 3) & !3;
        let buffer = Self::slot_bytes(offset, slot, payload, raw_size, reserved)?;
        let end = offset + buffer.len() as u64;
        if (self.data.len() as u64) < end {
            self.data.resize(end as usize, 0);
        }
        assign(&mut self.data, offset, end, &buffer);
        self.repoint((slot.hash1 & 0xFFFF_FFFF) as u32, slot.slot_offset, offset)?;
        self.data_end = end;
        self.relocated += 1;
        Ok(offset)
    }

    /// `append_slot(slot, payload, raw_size, reserved)`: a slot for a chunk the shard lacks.
    pub fn append_slot(
        &mut self,
        slot: &SlotSource,
        payload: &[u8],
        raw_size: u32,
        reserved: Option<u32>,
    ) -> Result<u64, PyError> {
        let record = Self::slot_bytes(0, slot, payload, raw_size, reserved)?;
        self.append_record(&record, (slot.hash1 & 0xFFFF_FFFF) as u32)
    }

    fn active_page(&self, logical: u32) -> Result<u64, PyError> {
        let table = u64::from(self.u32(0x30)?);
        for i in 0..u64::from(self.u32(table + 4)?) {
            let row = unpack(&self.data, table + 24 + i * 24, 2)?;
            if row[0] == logical {
                return Ok(row[1].into());
            }
        }
        Err(runtime(format!(
            "{}: page {logical:#x} not in the page table",
            self.name()
        )))
    }

    fn table(&self) -> Result<(u64, u32), PyError> {
        let table = u64::from(self.u32(0x30)?);
        Ok((table, self.u32(table + 4)?))
    }

    fn write_page(
        &mut self,
        offset: u64,
        keys: &[u32],
        values: &[u32],
        self_id: u32,
        next_id: u32,
        kind: u32,
    ) -> Result<(), PyError> {
        let mut page = vec![0u8; PAGE as usize];
        pack(&mut page, 0, keys)?;
        pack(&mut page, KEYS_PER_PAGE * 4, values)?;
        pack(
            &mut page,
            PAGE - 16,
            &[self_id, NIL, next_id, (kind << 16) | keys.len() as u32],
        )?;
        assign(&mut self.data, offset, offset + PAGE, &page);
        Ok(())
    }

    fn write_table(&mut self, mut rows: Vec<[u32; 3]>) -> Result<(), PyError> {
        let (table, _) = self.table()?;
        if 24 + rows.len() as u64 * 24 > u64::from(self.u32(0x34)?) {
            return Err(tree_full(format!(
                "{}: the page table has no room for {} rows",
                self.name(),
                rows.len()
            )));
        }
        rows.sort_unstable();
        let (root, links) = red_black(rows.len());
        for (i, (row, link)) in rows.iter().zip(&links).enumerate() {
            let words = [row[0], row[1], row[2], link[0], link[1], link[2]];
            pack(&mut self.data, table + 24 + i as u64 * 24, &words)?;
        }
        let n = rows.len() as u32;
        pack(&mut self.data, table + 4, &[n, n, root])
    }

    fn rows(&self) -> Result<Vec<[u32; 3]>, PyError> {
        let (table, count) = self.table()?;
        (0..u64::from(count))
            .map(|i| {
                let row = unpack(&self.data, table + 24 + i * 24, 3)?;
                Ok([row[0], row[1], row[2]])
            })
            .collect()
    }

    fn allocate_pages(&mut self, count: u64) -> Result<u32, PyError> {
        let first = self.u32(0x18)?;
        let limit = u64::from(self.u32(0x30)?.min(self.u32(0x38)?));
        let following = u64::from(first) + 2 * PAGE * count;
        if first == NIL || following + 2 * PAGE > limit {
            return Err(tree_full(format!(
                "{}: no room for {count} more B-tree page(s) before the page table \
                 (next free {first:#x}, table at {limit:#x})",
                self.name()
            )));
        }
        for row in self.rows()? {
            if row
                .iter()
                .any(|&page| u64::from(first) <= u64::from(page) && u64::from(page) < following)
            {
                return Err(tree_full(format!(
                    "{}: page {:#x} already sits in the free region",
                    self.name(),
                    row[0]
                )));
            }
        }
        pack(&mut self.data, 0x18, &[word(following)?])?;
        Ok(first)
    }

    /// `split_root_leaf()`: a root that is its only leaf becomes two leaves and an internal root.
    pub fn split_root_leaf(&mut self) -> Result<(), PyError> {
        let root_logical = self.u32(0x10)?;
        let root = self.active_page(root_logical)?;
        let tail = unpack(&self.data, root + PAGE - 16, 4)?;
        let (_, rows) = self.table()?;
        if tail[3] >> 16 != LEAF_TYPE || rows != 1 {
            return Err(tree_full(format!(
                "{}: only a single-leaf tree can be split (root type {}, {rows} table rows)",
                self.name(),
                tail[3] >> 16
            )));
        }
        let count = u64::from(tail[3] & 0xFFFF);
        let keys = unpack(&self.data, root, count)?;
        let values = unpack(&self.data, root + KEYS_PER_PAGE * 4, count)?;
        let half = (count / 2) as usize;
        let leaf_logical = self.allocate_pages(2)?;
        let root_page = word(u64::from(leaf_logical) + 2 * PAGE)?;

        let rl = u64::from(root_logical);
        for offset in [rl, rl + PAGE] {
            self.write_page(
                offset,
                &keys[..half],
                &values[..half],
                root_logical,
                leaf_logical,
                LEAF_TYPE,
            )?;
        }
        let ll = u64::from(leaf_logical);
        for offset in [ll, ll + PAGE] {
            self.write_page(
                offset,
                &keys[half..],
                &values[half..],
                leaf_logical,
                NIL,
                LEAF_TYPE,
            )?;
        }
        let rp = u64::from(root_page);
        let bound = *keys
            .get(half)
            .ok_or_else(|| PyError::new("IndexError", "tuple index out of range"))?;
        for offset in [rp, rp + PAGE] {
            self.write_page(
                offset,
                &[0, bound],
                &[root_logical, leaf_logical],
                root_page,
                NIL,
                2,
            )?;
        }
        self.write_table(vec![
            [root_logical, word(rl + PAGE)?, root_logical],
            [leaf_logical, word(ll + PAGE)?, leaf_logical],
            [root_page, root_page, word(rp + PAGE)?],
        ])?;
        let following = self.u32(0x14)?;
        pack(&mut self.data, 0x10, &[root_page, following])?;
        self.leaves = self.active_leaf_pages()?;
        Ok(())
    }

    /// `split_leaf(leaf_logical)`: split a full leaf under the internal root.
    pub fn split_leaf(&mut self, leaf_logical: u32) -> Result<(), PyError> {
        let root_logical = self.u32(0x10)?;
        let root = self.active_page(root_logical)?;
        let root_tail = self.u32(root + PAGE - 4)?;
        let root_count = u64::from(root_tail & 0xFFFF);
        if root_tail >> 16 != 2 {
            return Err(tree_full(format!(
                "{}: the root is not an internal page",
                self.name()
            )));
        }
        if root_count >= KEYS_PER_PAGE {
            return Err(tree_full(format!(
                "{}: the internal root is full; a second level is not measured",
                self.name()
            )));
        }
        let mut bounds = unpack(&self.data, root, root_count)?;
        let mut children = unpack(&self.data, root + KEYS_PER_PAGE * 4, root_count)?;
        if !children.contains(&leaf_logical) {
            return Err(tree_full(format!(
                "{}: leaf {leaf_logical:#x} is not a child of the root",
                self.name()
            )));
        }
        for &child in &children {
            if self.u32(self.active_page(child)? + PAGE - 4)? >> 16 != LEAF_TYPE {
                return Err(tree_full(format!(
                    "{}: the root has a non-leaf child; deeper trees are not measured",
                    self.name()
                )));
            }
        }

        let leaf = self.active_page(leaf_logical)?;
        let tail = unpack(&self.data, leaf + PAGE - 16, 4)?;
        let next_id = tail[2];
        let count = u64::from(tail[3] & 0xFFFF);
        let keys = unpack(&self.data, leaf, count)?;
        let values = unpack(&self.data, leaf + KEYS_PER_PAGE * 4, count)?;
        let half = (count / 2) as usize;
        let new_logical = self.allocate_pages(1)?;

        let ll = u64::from(leaf_logical);
        for offset in [ll, ll + PAGE] {
            self.write_page(
                offset,
                &keys[..half],
                &values[..half],
                leaf_logical,
                new_logical,
                LEAF_TYPE,
            )?;
        }
        let nl = u64::from(new_logical);
        for offset in [nl, nl + PAGE] {
            self.write_page(
                offset,
                &keys[half..],
                &values[half..],
                new_logical,
                next_id,
                LEAF_TYPE,
            )?;
        }
        let at = children
            .iter()
            .position(|&c| c == leaf_logical)
            .unwrap_or(0)
            + 1;
        let bound = *keys
            .get(half)
            .ok_or_else(|| PyError::new("IndexError", "tuple index out of range"))?;
        bounds.insert(at, bound);
        children.insert(at, new_logical);
        let rl = u64::from(root_logical);
        for offset in [rl, rl + PAGE] {
            self.write_page(offset, &bounds, &children, root_logical, NIL, 2)?;
        }
        let mut rows = self.rows()?;
        rows.push([new_logical, word(nl + PAGE)?, new_logical]);
        self.write_table(rows)?;
        self.leaves = self.active_leaf_pages()?;
        Ok(())
    }

    /// `insert_key(key, value)`: add the key to the leaf the search reaches, splitting a full one.
    pub fn insert_key(&mut self, key: u32, value: u64) -> Result<(), PyError> {
        let (page, tail, count, mut keys) = loop {
            let mut logical = self.u32(0x10)?;
            let mut page = self.active_page(logical)?;
            let mut depth = 0;
            let (tail, count, keys) = loop {
                let tail = self.u32(page + PAGE - 4)?;
                let count = u64::from(tail & 0xFFFF);
                let keys = unpack(&self.data, page, count)?;
                if tail >> 16 == LEAF_TYPE {
                    break (tail, count, keys);
                }
                let child = keys
                    .iter()
                    .enumerate()
                    .filter(|&(_, &low)| low <= key)
                    .map(|(i, _)| i as u64)
                    .max()
                    .unwrap_or(0);
                logical = self.u32(page + (KEYS_PER_PAGE + child) * 4)?;
                page = self.active_page(logical)?;
                depth += 1;
            };
            if count < KEYS_PER_PAGE {
                break (page, tail, count, keys);
            }
            match depth {
                0 => self.split_root_leaf()?,
                1 => self.split_leaf(logical)?,
                _ => {
                    return Err(tree_full(format!(
                        "{}: a full leaf {depth} levels down is not measured",
                        self.name()
                    )));
                }
            }
        };
        let mut values = unpack(&self.data, page + KEYS_PER_PAGE * 4, count)?;
        let at = keys
            .iter()
            .position(|&existing| existing > key)
            .unwrap_or(count as usize);
        keys.insert(at, key);
        values.insert(at, word(value)?);
        pack(&mut self.data, page, &keys)?;
        pack(&mut self.data, page + KEYS_PER_PAGE * 4, &values)?;
        pack(
            &mut self.data,
            page + PAGE - 4,
            &[(tail & 0xFFFF_0000) | word(count + 1)?],
        )?;
        self.leaves = self.active_leaf_pages()?;
        Ok(())
    }

    /// `append_record(record, key)`: append a self-describing record and index it under `key`.
    pub fn append_record(&mut self, record: &[u8], key: u32) -> Result<u64, PyError> {
        let offset = (self.data_end + 3) & !3;
        let mut buffer = record.to_vec();
        pack(&mut buffer, 0, &[word(offset)?])?;
        let end = offset + buffer.len() as u64;
        if (self.data.len() as u64) < end {
            self.data.resize(end as usize, 0);
        }
        assign(&mut self.data, offset, end, &buffer);
        self.data_end = end;
        self.insert_key(key, offset)?;
        Ok(offset)
    }

    /// The header and growth `save` applies before it writes; returns the file's new size.
    pub fn seal(&mut self) -> Result<u64, PyError> {
        let size =
            u64::from(self.u32(0x0C)?).max(self.data_end.div_ceil(FILE_GROWTH) * FILE_GROWTH);
        if (self.data.len() as u64) < size {
            self.data.resize(size as usize, 0);
        }
        pack(&mut self.data, 0x08, &[word(self.data_end)?, word(size)?])?;
        Ok(size)
    }

    /// `save()`: write every block that differs from the file, then fix its length.
    pub fn save(&mut self) -> Result<(), PyError> {
        let size = self.seal()?;
        let mut handle = match OpenOptions::new().read(true).write(true).open(&self.path) {
            Ok(handle) => handle,
            Err(error) if error.kind() == io::ErrorKind::NotFound => OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(true)
                .open(&self.path)
                .map_err(|error| PyError::os(&error, &self.path))?,
            Err(error) => return Err(PyError::os(&error, &self.path)),
        };
        let mut previous = Vec::with_capacity(WRITE_BLOCK as usize);
        let mut position = 0u64;
        for start in (0..size).step_by(WRITE_BLOCK as usize) {
            let end = (start + WRITE_BLOCK).min(size);
            if position != start {
                handle
                    .seek(SeekFrom::Start(start))
                    .map_err(|e| io_error(&e))?;
            }
            previous.clear();
            (&mut handle)
                .take(end - start)
                .read_to_end(&mut previous)
                .map_err(|e| io_error(&e))?;
            position = start + previous.len() as u64;
            let block = &self.data[start as usize..end as usize];
            if block != previous.as_slice() {
                handle
                    .seek(SeekFrom::Start(start))
                    .map_err(|e| io_error(&e))?;
                handle.write_all(block).map_err(|e| io_error(&e))?;
                position = end;
            }
        }
        if handle.seek(SeekFrom::End(0)).map_err(|e| io_error(&e))? != size {
            handle.set_len(size).map_err(|e| io_error(&e))?;
        }
        Ok(())
    }
}

/// `struct.pack("<I", value)`'s range check.
fn word(value: u64) -> Result<u32, PyError> {
    u32::try_from(value)
        .map_err(|_| PyError::new("error", "'I' format requires 0 <= number <= 4294967295"))
}

/// `chunk_size_for(length, chunk_size, chunk_count)`.
pub fn chunk_size_for(
    length: u64,
    chunk_size: u64,
    chunk_count: u64,
) -> Result<Option<u64>, PyError> {
    let zero = || PyError::new("ZeroDivisionError", "division by zero");
    if chunk_size == 0 {
        return Err(zero());
    }
    if length.div_ceil(chunk_size) == chunk_count {
        return Ok(Some(chunk_size));
    }
    if chunk_count == 0 {
        return Err(zero());
    }
    let even = length.div_ceil(chunk_count);
    for candidate in [even.div_ceil(CHUNK_ALIGN) * CHUNK_ALIGN, even] {
        if candidate != 0 && length.div_ceil(candidate) == chunk_count {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

/// `btree_offsets(shard)`: every key of the active leaves and its values.
pub fn btree_offsets(shard: &Shard) -> Result<HashMap<u32, HashSet<u32>>, PyError> {
    let mut offsets: HashMap<u32, HashSet<u32>> = HashMap::new();
    for &page in &shard.leaves {
        let count = u64::from(shard.u32(page + PAGE - 4)? & 0xFFFF);
        for (i, key) in unpack(&shard.data, page, count)?.into_iter().enumerate() {
            let value = shard.u32(page + (KEYS_PER_PAGE + i as u64) * 4)?;
            offsets.entry(key).or_default().insert(value);
        }
    }
    Ok(offsets)
}

/// `_read_btree_offsets(path)` without loading the payloads; each set in first-seen order.
pub fn read_btree_offsets(path: &Path) -> Result<HashMap<u32, Vec<u32>>, PyError> {
    let mut file = File::open(path).map_err(|error| PyError::os(&error, path))?;
    let mut read = |offset: u64, size: u64| -> Result<Vec<u8>, PyError> {
        file.seek(SeekFrom::Start(offset))
            .map_err(|e| io_error(&e))?;
        let mut data = Vec::with_capacity(size as usize);
        (&mut file)
            .take(size)
            .read_to_end(&mut data)
            .map_err(|e| io_error(&e))?;
        Ok(data)
    };
    let exact = |data: Vec<u8>, size: usize| {
        if data.len() == size {
            Ok(data)
        } else {
            Err(PyError::new(
                "error",
                format!("unpack requires a buffer of {size} bytes"),
            ))
        }
    };
    let table = u64::from(unpack_u32(&exact(read(0x30, 4)?, 4)?, 0)?);
    let rows = unpack_u32(&exact(read(table + 4, 4)?, 4)?, 0)?;
    let mut offsets: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut leaves = 0;
    for row in 0..u64::from(rows) {
        let pair = unpack(&exact(read(table + 24 + row * 24, 8)?, 8)?, 0, 2)?;
        let page = read(u64::from(pair[1]), PAGE)?;
        let tail = unpack(&page, PAGE - 16, 4)?;
        if tail[3] >> 16 != LEAF_TYPE || tail[0] != pair[0] {
            continue;
        }
        leaves += 1;
        let count = u64::from(tail[3] & 0xFFFF);
        let keys = unpack(&page, 0, count)?;
        let values = unpack(&page, KEYS_PER_PAGE * 4, count)?;
        for (key, value) in keys.into_iter().zip(values) {
            let set = offsets.entry(key).or_default();
            if !set.contains(&value) {
                set.push(value);
            }
        }
    }
    if leaves == 0 {
        return Err(runtime(format!(
            "{}: no active B-tree leaf pages found",
            file_name(path)
        )));
    }
    Ok(offsets)
}

/// The slot map's chunk ids for each asset in the order Python's dict holds them: the order the
/// package's shards first list each chunk.
fn chunk_order(package: &Package) -> Result<HashMap<u64, Vec<u32>>, PyError> {
    let mut order: HashMap<u64, Vec<u32>> = HashMap::new();
    let mut seen = HashSet::new();
    for shard_path in &package.shard_paths {
        for slot in scan::iter_chunk_slots(shard_path, false)? {
            if seen.insert((slot.file_hash, slot.chunk_id)) {
                order.entry(slot.file_hash).or_default().push(slot.chunk_id);
            }
        }
    }
    Ok(order)
}

/// `unreachable_slots(package, wanted)`: each slot of a wanted asset whose B-tree does not name it,
/// as `(shard path, key, slot offset)`.
pub fn unreachable_slots(
    package: &Package,
    wanted: &HashSet<u64>,
) -> Result<Vec<(PathBuf, u32, u64)>, PyError> {
    let mut assets: Vec<u64> = wanted
        .iter()
        .copied()
        .filter(|hash| package.entries.contains_key(hash))
        .collect();
    if assets.is_empty() {
        return Ok(Vec::new());
    }
    assets.sort_unstable();
    let mut fallbacks = Vec::new();
    let slots = scan::build_slot_map(package, &mut fallbacks)?;
    let order = chunk_order(package)?;
    let mut trees: HashMap<PathBuf, HashMap<u32, Vec<u32>>> = HashMap::new();
    let mut failures = Vec::new();
    for asset in assets {
        let Some(chunks) = slots.get(&asset) else {
            continue;
        };
        for chunk_id in order.get(&asset).into_iter().flatten() {
            let Some(Slot { shard_path, slot }) = chunks.get(chunk_id) else {
                continue;
            };
            if !trees.contains_key(shard_path) {
                trees.insert(shard_path.clone(), read_btree_offsets(shard_path)?);
            }
            let key = (slot.hash1 & 0xFFFF_FFFF) as u32;
            let live = u32::try_from(slot.slot_offset).is_ok_and(|offset| {
                trees[shard_path]
                    .get(&key)
                    .is_some_and(|set| set.contains(&offset))
            });
            if !live {
                failures.push((shard_path.clone(), key, slot.slot_offset));
            }
        }
    }
    Ok(failures)
}

/// `read_raw(package, slots, file_hash)`: the asset's bytes, or `None` for no chunks or a framing
/// that will not decode. A missing entry is `KeyError`; a shard that will not open is `OSError`.
pub fn read_raw(
    package: &Package,
    slots: &HashMap<u64, BTreeMap<u32, Slot>>,
    file_hash: u64,
) -> Result<Option<Vec<u8>>, PyError> {
    let Some(entry) = package.entries.get(&file_hash) else {
        return Err(PyError::new("KeyError", file_hash.to_string()));
    };
    let Some(chunks) = slots.get(&file_hash).filter(|chunks| !chunks.is_empty()) else {
        return Ok(None);
    };
    let mut raw = Vec::new();
    for Slot { shard_path, slot } in chunks.values() {
        let mut handle = File::open(shard_path).map_err(|error| PyError::os(&error, shard_path))?;
        handle
            .seek(SeekFrom::Start(slot.payload_offset))
            .map_err(|e| io_error(&e))?;
        let mut payload = Vec::with_capacity(slot.compressed_size as usize);
        (&mut handle)
            .take(slot.compressed_size.into())
            .read_to_end(&mut payload)
            .map_err(|e| io_error(&e))?;
        let size = slot.uncompressed_size as usize;
        let decoded = if slot.compressed_size == slot.uncompressed_size {
            Ok(payload)
        } else if payload.starts_with(&ZSTD_MAGIC) {
            hokace_codecs::zstd::decompress(&payload, size).map_err(|_| ())
        } else if LZ4_CODECS.contains(&entry.compression) {
            hokace_codecs::lz4::decompress(&payload, size).map_err(|_| ())
        } else if entry.compression == 4 {
            hokace_oodle::decode(&payload, size).map_err(|_| ())
        } else {
            return Ok(None);
        };
        match decoded {
            Ok(bytes) => raw.extend(bytes),
            Err(()) => return Ok(None),
        }
    }
    Ok(Some(raw))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn red_black_small() {
        assert_eq!(red_black(0), (NIL, vec![]));
        let (root, links) = red_black(1);
        assert_eq!(root, 0);
        assert_eq!(links, vec![[NIL | 0x8000_0000, NIL, NIL]]);
        // Three rows in order rotate into a black root over two red children.
        let (root, links) = red_black(3);
        assert_eq!(root, 1);
        assert_eq!(links[1], [NIL | 0x8000_0000, 0, 2]);
        assert_eq!(links[0], [1, NIL, NIL]);
        assert_eq!(links[2], [1, NIL, NIL]);
    }

    #[test]
    fn chunk_sizes() {
        assert_eq!(chunk_size_for(0, 0x1000, 0).unwrap(), Some(0x1000));
        assert_eq!(chunk_size_for(10_000, 0x1000, 3).unwrap(), Some(0x1000));
        assert_eq!(chunk_size_for(10_000, 0x1000, 2).unwrap(), Some(0x2000));
        assert!(chunk_size_for(1, 0, 1).is_err());
        assert!(chunk_size_for(1, 1, 0).is_err());
    }
}
