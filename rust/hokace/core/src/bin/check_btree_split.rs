//! Offline B-tree split and shard invariant checks, ported from check_btree_split.py.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hokace_core::qts_relocate::{KEYS_PER_PAGE, LEAF_TYPE, PAGE, Shard, red_black};

type Check<T> = Result<T, Box<dyn Error>>;
const PAGE_BYTES: usize = PAGE as usize;
const CAPACITY: usize = KEYS_PER_PAGE as usize;
const NIL: u32 = u32::MAX;
const TABLE: usize = 0x1a000;
const TABLE_SIZE: u32 = 0x318;
const DATA: u32 = 0x1b000;

fn word(data: &[u8], offset: usize) -> Check<u32> {
    let bytes = data
        .get(offset..offset + 4)
        .ok_or_else(|| format!("missing word at {offset:#x}"))?;
    Ok(u32::from_le_bytes(bytes.try_into()?))
}

fn words(data: &[u8], offset: usize, count: usize) -> Check<Vec<u32>> {
    (0..count).map(|i| word(data, offset + 4 * i)).collect()
}

fn write_words(data: &mut [u8], offset: usize, values: &[u32]) {
    for (bytes, value) in data[offset..].chunks_exact_mut(4).zip(values) {
        bytes.copy_from_slice(&value.to_le_bytes());
    }
}

struct Tree<'a> {
    data: &'a [u8],
    table: usize,
    head: Vec<u32>,
    rows: Vec<Vec<u32>>,
    active: BTreeMap<u32, usize>,
}

struct Page {
    tail: Vec<u32>,
    keys: Vec<u32>,
    values: Vec<u32>,
}

impl Page {
    fn kind(&self) -> u32 {
        self.tail[3] >> 16
    }
}

impl<'a> Tree<'a> {
    fn read(data: &'a [u8]) -> Check<Self> {
        let table = word(data, 0x30)? as usize;
        let head = words(data, table, 6)?;
        let count = head[1] as usize;
        if count > data.len().saturating_sub(table + 24) / 24 {
            return Err("page table exceeds the shard".into());
        }
        let rows = (0..count)
            .map(|i| words(data, table + 24 * (i + 1), 6))
            .collect::<Check<Vec<_>>>()?;
        let active = rows.iter().map(|row| (row[0], row[1] as usize)).collect();
        Ok(Self {
            data,
            table,
            head,
            rows,
            active,
        })
    }

    fn page(&self, logical: u32) -> Check<Page> {
        let offset = *self
            .active
            .get(&logical)
            .ok_or_else(|| format!("missing page {logical:#x}"))?;
        let tail = words(self.data, offset + PAGE_BYTES - 16, 4)?;
        let count = (tail[3] & 0xffff) as usize;
        let keys = words(self.data, offset, count)?;
        let values = words(self.data, offset + CAPACITY * 4, count)?;
        Ok(Page { tail, keys, values })
    }

    fn checked_page(&self, logical: u32, problems: &mut Vec<String>) -> Check<Page> {
        let page = self.page(logical)?;
        if page.tail[0] != logical || page.tail[1] != NIL {
            problems.push(format!("5 tail of {logical:#x}"));
        }
        Ok(page)
    }

    fn problems(&self) -> Check<Vec<String>> {
        let mut problems = Vec::new();
        if !self.rows.windows(2).all(|rows| rows[0][0] < rows[1][0]) {
            problems.push("1 rows out of order".into());
        }
        let (root_row, links) = red_black(self.rows.len());
        if self.head[2] as usize != self.rows.len()
            || self.head[3] != root_row
            || self
                .rows
                .iter()
                .zip(links)
                .any(|(row, links)| row[3..] != links)
        {
            problems.push("1 red-black words".into());
        }
        let root = word(self.data, 0x10)?;
        let page = self.checked_page(root, &mut problems)?;
        let mut reached = BTreeSet::from([root]);
        match page.kind() {
            LEAF_TYPE => {
                if self.rows.len() != 1 {
                    problems.push("2 leaf root over several rows".into());
                }
                if !page.keys.is_sorted() {
                    problems.push("4 keys out of order".into());
                }
            }
            2 => {
                if page.keys.first() != Some(&0)
                    || !page.keys.windows(2).all(|keys| keys[0] < keys[1])
                {
                    problems.push("3 bounds".into());
                }
                let mut last = 0;
                for (i, &child) in page.values.iter().enumerate() {
                    reached.insert(child);
                    let leaf = self.checked_page(child, &mut problems)?;
                    if leaf.kind() != LEAF_TYPE {
                        problems.push("2 child not a leaf".into());
                        continue;
                    }
                    if leaf.tail[2] != page.values.get(i + 1).copied().unwrap_or(NIL) {
                        problems.push(format!("4 chain at {child:#x}"));
                    }
                    if i > 0 && leaf.keys.first().is_some_and(|&key| key != page.keys[i]) {
                        problems.push(format!("3 bound {i}"));
                    }
                    if !leaf.keys.is_sorted() || leaf.keys.first().is_some_and(|&key| key < last) {
                        problems.push(format!("4 order in {child:#x}"));
                    }
                    if let Some(&key) = leaf.keys.last() {
                        last = key;
                    }
                }
            }
            _ => problems.push("2 root type".into()),
        }
        if reached.iter().ne(self.active.keys()) {
            problems.push("6 rows the root does not reach".into());
        }
        let free = word(self.data, 0x18)?;
        let end = self.table.min(word(self.data, 0x38)? as usize);
        if free != NIL
            && self
                .rows
                .iter()
                .any(|row| free <= row[0] && (row[0] as usize) < end)
        {
            problems.push("7 +0x18".into());
        }
        Ok(problems)
    }

    fn search(&self, key: u32) -> Check<Vec<u64>> {
        let mut logical = word(self.data, 0x10)?;
        for _ in 0..self.rows.len() {
            let page = self.page(logical)?;
            if page.kind() == LEAF_TYPE {
                return Ok(page
                    .keys
                    .into_iter()
                    .zip(page.values)
                    .filter_map(|(found, value)| (found == key).then_some(u64::from(value)))
                    .collect());
            }
            let index = page
                .keys
                .partition_point(|&low| low <= key)
                .saturating_sub(1);
            logical = *page.values.get(index).ok_or("empty internal page")?;
        }
        Err("cycle in B-tree search".into())
    }
}

fn one_leaf(keys: &BTreeMap<u32, u64>) -> Vec<u8> {
    let mut data = vec![0; DATA as usize];
    write_words(&mut data, 0x08, &[DATA, DATA, 0x1000, 0x1000, 0x3000, NIL]);
    write_words(
        &mut data,
        0x30,
        &[TABLE as u32, TABLE_SIZE, TABLE as u32, TABLE_SIZE],
    );
    let keys: Vec<_> = keys.keys().copied().collect();
    let values = vec![DATA; keys.len()];
    for offset in [0x1000, 0x2000] {
        write_words(&mut data, offset, &keys);
        write_words(&mut data, offset + CAPACITY * 4, &values);
        write_words(
            &mut data,
            offset + PAGE_BYTES - 16,
            &[0x1000, NIL, NIL, LEAF_TYPE << 16 | keys.len() as u32],
        );
    }
    write_words(&mut data, TABLE, &[0x20, 1, 1, 0, 5, 0x20]);
    write_words(
        &mut data,
        TABLE + 24,
        &[0x1000, 0x1000, 0x2000, NIL, NIL, NIL],
    );
    data
}

fn record(key: u32) -> [u8; 16] {
    let mut record = [0; 16];
    write_words(&mut record, 0, &[0, NIL, 16, key]);
    record
}

fn initial_keys(count: usize) -> BTreeMap<u32, u64> {
    (1..=count as u32)
        .map(|i| (i.wrapping_mul(2_654_435_761), u64::from(DATA)))
        .collect()
}

fn sound(shard: &Shard, inserted: &BTreeMap<u32, u64>) -> Check<()> {
    let tree = Tree::read(&shard.data)?;
    let problems = tree.problems()?;
    if !problems.is_empty() {
        return Err(problems.join(", ").into());
    }
    for (&key, &value) in inserted {
        if tree.search(key)? != [value] {
            return Err(format!("key {key:08X} did not retain value {value:#x}").into());
        }
    }
    Ok(())
}

fn synthetic(path: &Path) -> Check<()> {
    let mut inserted = initial_keys(CAPACITY);
    let mut shard = Shard::from_bytes(path.to_owned(), one_leaf(&inserted))?;
    sound(&shard, &inserted)?;
    let mut keys = (CAPACITY as u32 + 1..).map(|i| i.wrapping_mul(2_654_435_761));
    for rows in 3..=7 {
        for key in keys.by_ref().take(2 * CAPACITY) {
            let offset = shard.append_record(&record(key), key)?;
            inserted.insert(key, offset);
            if Tree::read(&shard.data)?.rows.len() >= rows {
                break;
            }
        }
        if Tree::read(&shard.data)?.rows.len() != rows {
            return Err(format!("expected {rows} page-table rows").into());
        }
        sound(&shard, &inserted)?;
    }
    for key in keys.take(400) {
        let offset = shard.append_record(&record(key), key)?;
        inserted.insert(key, offset);
    }
    sound(&shard, &inserted)?;
    shard.save()?;
    sound(&Shard::open(path)?, &inserted)?;
    println!("PASS root and leaf splits, key lookup and saved read-back");

    let initial = initial_keys(100);
    let mut shard = Shard::from_bytes(path.to_owned(), one_leaf(&initial))?;
    let mut refused = false;
    for key in (101..)
        .take(20 * CAPACITY)
        .map(|i: u32| i.wrapping_mul(2_654_435_761))
    {
        match shard.append_record(&record(key), key) {
            Ok(_) => {}
            Err(error) if error.class == "TreeFull" => {
                refused = true;
                break;
            }
            Err(error) => return Err(error.into()),
        }
    }
    let tree = Tree::read(&shard.data)?;
    if !refused
        || tree
            .rows
            .iter()
            .any(|row| row[0] as usize + 2 * PAGE_BYTES > TABLE)
        || !tree.problems()?.is_empty()
    {
        return Err("used-up page region did not refuse cleanly".into());
    }
    println!("PASS used-up page region refuses without damaging the tree");

    let mut data = one_leaf(&initial_keys(CAPACITY));
    write_words(&mut data, 0x18, &[0x1000]);
    let mut shard = Shard::from_bytes(path.to_owned(), data)?;
    if !matches!(shard.append_record(&record(1), 1), Err(error) if error.class == "TreeFull") {
        return Err("accepted a page-table row in the free region".into());
    }
    println!("PASS a page-table row in the free region is refused");
    Ok(())
}

fn scratch() -> io::Result<PathBuf> {
    let base = std::env::temp_dir();
    for index in 0..1000 {
        let path = base.join(format!("hokace-btree-check-{}-{index}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no free B-tree scratch directory",
    ))
}

fn run_synthetic() -> Check<()> {
    let folder = scratch()?;
    let file = folder.join("0_0.db");
    let result = synthetic(&file);
    let deleted = fs::remove_file(&file);
    let removed = fs::remove_dir(folder);
    result?;
    deleted?;
    removed?;
    Ok(())
}

fn entries(path: &Path) -> Check<Vec<PathBuf>> {
    match fs::read_dir(path) {
        Ok(entries) => Ok(entries
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<io::Result<_>>()?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

fn check_game(game: &Path) -> Check<usize> {
    let builtin = game.join("WXQ_Data").join("Package").join("builtin");
    let mut paths = Vec::new();
    for package in entries(&builtin)?.into_iter().filter(|path| path.is_dir()) {
        paths.extend(entries(&package)?.into_iter().filter(|path| {
            path.extension().is_some_and(|ext| {
                if cfg!(windows) {
                    ext.eq_ignore_ascii_case("db")
                } else {
                    ext == "db"
                }
            })
        }));
    }
    paths.sort_unstable();
    let mut passing = 0;
    let mut failing = 0;
    for path in paths {
        if fs::metadata(&path)?.len() < 2 * PAGE {
            continue;
        }
        let data = fs::read(&path)?;
        let problems = Tree::read(&data)?.problems()?;
        if problems.is_empty() {
            passing += 1;
        } else {
            failing += 1;
            println!(
                "  {}: {}",
                path.strip_prefix(&builtin)?.display(),
                problems.join(", ")
            );
        }
    }
    println!(
        "{}: {passing} shards hold every invariant, {failing} do not",
        builtin.display()
    );
    Ok(failing)
}

fn run() -> Check<bool> {
    let mut games = Vec::new();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--game") => games.push(PathBuf::from(args.next().ok_or("--game needs a path")?)),
            Some("-h" | "--help") => {
                println!("Usage: check_btree_split [--game <game-directory>]...");
                return Ok(true);
            }
            _ => return Err(format!("unrecognized argument: {}", arg.to_string_lossy()).into()),
        }
    }
    run_synthetic()?;
    let mut failing = 0;
    for game in games {
        failing += check_game(&game)?;
    }
    Ok(failing == 0)
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
