//! Read Watchdog/History.db and check the historical updater records when available.

use std::error::Error;
use std::fmt;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use flate2::bufread::MultiGzDecoder;
use serde_json::{Value, json};

const SNAPSHOT: &str = "dist/HOK ACE Patcher Data/pristine/20261016-101124/device-backup.tar";
const STUCK: &str = r"D:\scratch\hok-update-fail\wd\Watchdog\History.db";
const MEMBER: &[u8] = b"Watchdog/History.db";
const SLOT_BYTES: usize = 20;
const HEAD_BYTES: usize = 44;
const MERGE: u32 = 2;
const MERGE_COUNT: usize = 214;
const USAGE: &str = "Usage: check_watchdog_history [--snapshot <tar>] [--stuck <db>]\n       check_watchdog_history decode <db> [--since <YYYY-MM-DDTHH:MM:SS[.ffffff]>]";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct LocalTime([u32; 7]);

impl LocalTime {
    fn new(fields: [u32; 7]) -> Option<Self> {
        let [year, month, day, hour, minute, second, micros] = fields;
        let leap =
            year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
        let days = [
            31,
            28 + u32::from(leap),
            31,
            30,
            31,
            30,
            31,
            31,
            30,
            31,
            30,
            31,
        ];
        let last_day = *days.get(month.checked_sub(1)? as usize)?;
        ((1..=9999).contains(&year)
            && (1..=last_day).contains(&day)
            && hour < 24
            && minute < 60
            && second < 60
            && micros < 1_000_000)
            .then_some(Self(fields))
    }

    fn parse(text: &str) -> Option<Self> {
        let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
        let (date, time) = whole.split_once('T')?;
        let mut parts = date.split('-').chain(time.split(':'));
        let mut fields = [0; 7];
        for (index, field) in fields[..6].iter_mut().enumerate() {
            let part = parts.next()?;
            let width = if index == 0 { 4 } else { 2 };
            if part.len() != width || !part.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            *field = part.parse().ok()?;
        }
        if parts.next().is_some() || date.len() != 10 || time.len() != 8 || fraction.len() > 6 {
            return None;
        }
        if whole != text {
            if !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            fields[6] = fraction.parse::<u32>().ok()? * 10u32.pow(6 - fraction.len() as u32);
        }
        Self::new(fields)
    }
}

impl fmt::Display for LocalTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [year, month, day, hour, minute, second, micros] = self.0;
        write!(
            f,
            "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}"
        )?;
        if micros != 0 {
            write!(f, ".{micros:06}")?;
        }
        Ok(())
    }
}

struct Record {
    when: LocalTime,
    kind: u32,
    text: String,
}

impl Record {
    fn package(&self) -> &str {
        self.text
            .split_once('|')
            .map_or(&self.text, |(package, _)| package)
    }

    fn is_merge(&self) -> bool {
        self.kind == MERGE && decimal(self.package())
    }
}

fn decimal(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn record(payload: &[u8]) -> Option<Record> {
    let (header, rest) = payload.split_first_chunk::<HEAD_BYTES>()?;
    let [
        marker,
        body,
        year,
        month,
        day,
        hour,
        minute,
        second,
        milli,
        kind,
        length,
    ] = header.as_chunks::<4>().0
    else {
        return None;
    };
    let length = u32::from_le_bytes(*length) as usize;
    let raw = rest.get(..length)?;
    if *marker != 8u32.to_le_bytes()
        || length == 0
        || length > u32::from_le_bytes(*body) as usize
        || !raw.is_ascii()
    {
        return None;
    }
    let [year, month, day, hour, minute, second, milli] =
        [year, month, day, hour, minute, second, milli].map(|field| u32::from_le_bytes(*field));
    let when = LocalTime::new([
        year,
        month,
        day,
        hour,
        minute,
        second,
        milli.checked_mul(1000)?,
    ])?;
    Some(Record {
        when,
        kind: u32::from_le_bytes(*kind),
        text: str::from_utf8(raw).ok()?.into(),
    })
}

fn parse(data: &[u8]) -> Vec<Record> {
    let mut records = Vec::new();
    for (index, slot) in data.windows(SLOT_BYTES).step_by(4).enumerate() {
        let offset = index * 4;
        let [self_offset, marker, size, _, _] = slot.as_chunks::<4>().0 else {
            continue;
        };
        if u32::from_le_bytes(*self_offset) as usize != offset || *marker != [255; 4] {
            continue;
        }
        let size = u32::from_le_bytes(*size) as usize;
        let rest = &data[offset + SLOT_BYTES..];
        if let Some(record) = rest.get(..size).and_then(record) {
            records.push(record);
        }
    }
    records
}

fn merges_after(records: &[Record], since: LocalTime) -> impl Iterator<Item = &Record> {
    records
        .iter()
        .filter(move |record| record.is_merge() && record.when > since)
}

fn history_from_entries<R: Read>(entries: tar::Entries<'_, R>) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut found = None;
    for entry in entries {
        let mut entry = entry?;
        if entry.path_bytes() == MEMBER {
            let value = if entry.header().entry_type().is_file() {
                let mut data = Vec::new();
                entry.read_to_end(&mut data)?;
                Some(data)
            } else {
                None
            };
            // Python tarfile resolves duplicate member names to the last entry.
            found = Some(value);
        }
    }
    match found {
        Some(Some(data)) => Ok(data),
        Some(None) => Err("Watchdog/History.db is not a regular archive member".into()),
        None => Err("Watchdog/History.db is missing from the archive".into()),
    }
}

fn history_from_tar(path: &Path) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut file = BufReader::new(File::open(path)?);
    if file.fill_buf()?.starts_with(&[0x1f, 0x8b]) {
        history_from_entries(tar::Archive::new(MultiGzDecoder::new(file)).entries()?)
    } else {
        history_from_entries(tar::Archive::new(file).entries_with_seek()?)
    }
}

type Source = Result<Option<Vec<Record>>, String>;

fn read_source(path: &Path, read: impl FnOnce(&Path) -> Result<Vec<u8>, Box<dyn Error>>) -> Source {
    match fs::metadata(path) {
        Ok(meta) if meta.is_file() => read(path)
            .map(|data| Some(parse(&data)))
            .map_err(|error| error.to_string()),
        Ok(_) => Ok(None),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(None)
        }
        Err(error) => Err(error.to_string()),
    }
}

fn require(ok: bool, message: &str) -> Result<(), String> {
    if ok { Ok(()) } else { Err(message.into()) }
}

fn check_source(
    source: &Source,
    path: &Path,
    check: impl FnOnce(&[Record]) -> Result<(), String>,
) -> Result<Option<String>, String> {
    match source {
        Ok(Some(records)) => check(records).map(|()| None),
        Ok(None) => Ok(Some(format!("{} not here", path.display()))),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

fn historic_checks(snapshot: &Path, stuck: &Path) -> ExitCode {
    let snapshot_history = read_source(snapshot, history_from_tar);
    let stuck_history = read_source(stuck, |path| Ok(fs::read(path)?));
    let cases = [
        (
            "History1022.test_after",
            check_source(&snapshot_history, snapshot, |records| {
                let late = LocalTime([2026, 10, 16, 10, 7, 0, 0]);
                let early = LocalTime([2026, 10, 16, 10, 0, 0, 0]);
                require(
                    merges_after(records, late).next().is_none(),
                    "expected no merges after 10:07",
                )?;
                require(
                    merges_after(records, early).count() == MERGE_COUNT,
                    "expected 214 merges after 10:00",
                )
            }),
        ),
        (
            "History1022.test_reads_every_record_kind",
            check_source(&stuck_history, stuck, |records| {
                require(
                    records
                        .iter()
                        .any(|record| record.text == "package=playerdata"),
                    "missing package=playerdata",
                )?;
                require(
                    records.iter().all(|record| record.when.0[0] == 2026),
                    "expected every record in 2026",
                )
            }),
        ),
        (
            "History1601.test_merge_events_of_the_download",
            check_source(&snapshot_history, snapshot, |records| {
                let merges: Vec<_> = records
                    .iter()
                    .filter(|record| record.is_merge())
                    .map(|record| record.when)
                    .collect();
                require(
                    merges.len() == MERGE_COUNT,
                    &format!("expected 214 merges, got {}", merges.len()),
                )?;
                let first = LocalTime([2026, 10, 16, 10, 5, 35, 0]);
                let first_end = LocalTime([2026, 10, 16, 10, 5, 36, 0]);
                let last =
                    LocalTime([2026, 10, 16, 10, 6, 2, 0])..=LocalTime([2026, 10, 16, 10, 6, 3, 0]);
                require(
                    merges
                        .iter()
                        .min()
                        .is_some_and(|when| (first..first_end).contains(when)),
                    "first merge should be at 10:05:35",
                )?;
                require(
                    merges.iter().max().is_some_and(|when| last.contains(when)),
                    "last merge should be between 10:06:02 and 10:06:03",
                )
            }),
        ),
        (
            "History1601.test_merge_names_its_package",
            check_source(&snapshot_history, snapshot, |records| {
                let mut packages = records
                    .iter()
                    .filter(|record| record.is_merge())
                    .map(Record::package);
                require(
                    packages.clone().any(|name| name == "1"),
                    "missing merge for package 1",
                )?;
                require(packages.all(decimal), "expected decimal package names")
            }),
        ),
        (
            "Malformed.test_empty_and_garbage",
            require(
                parse(&[]).is_empty() && parse(&[255; 4096]).is_empty(),
                "empty or garbage data decoded as records",
            )
            .map(|()| None),
        ),
    ];
    let mut passed = 0;
    let mut skipped = 0;
    let mut failed = 0;
    for (name, outcome) in cases {
        match outcome {
            Ok(None) => {
                passed += 1;
                println!("PASS {name}");
            }
            Ok(Some(reason)) => {
                skipped += 1;
                println!("SKIP {name}: {reason}");
            }
            Err(error) => {
                failed += 1;
                println!("FAIL {name}: {error}");
            }
        }
    }
    println!("{passed} passed, {skipped} skipped, {failed} failed");
    ExitCode::from(u8::from(failed != 0))
}

fn decode(path: &Path, since: Option<LocalTime>) -> Result<(), Box<dyn Error>> {
    let records = parse(&fs::read(path)?);
    let output = |record: &Record| {
        json!({
            "when": record.when.to_string(), "kind": record.kind, "text": record.text,
            "package": record.package(), "merge": record.is_merge(),
        })
    };
    let rows: Vec<Value> = if let Some(since) = since {
        merges_after(&records, since).map(output).collect()
    } else {
        records.iter().map(output).collect()
    };
    println!("{}", serde_json::to_string(&rows)?);
    Ok(())
}

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1).peekable();
    if args
        .peek()
        .is_some_and(|arg| arg == "-h" || arg == "--help")
    {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if args.peek().is_some_and(|arg| arg == "decode") {
        args.next();
        let Some(path) = args.next() else {
            return usage();
        };
        let since = match args.next() {
            None => None,
            Some(flag) if flag == "--since" => {
                let Some(since) = args
                    .next()
                    .as_deref()
                    .and_then(|value| value.to_str())
                    .and_then(LocalTime::parse)
                else {
                    return usage();
                };
                Some(since)
            }
            _ => return usage(),
        };
        if args.next().is_some() {
            return usage();
        }
        return match decode(Path::new(&path), since) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{}: {error}", Path::new(&path).display());
                ExitCode::FAILURE
            }
        };
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap_or_else(|| Path::new("."));
    let mut snapshot = root.join(SNAPSHOT);
    let mut stuck = PathBuf::from(STUCK);
    while let Some(flag) = args.next() {
        let target = match flag.to_str() {
            Some("--snapshot") => &mut snapshot,
            Some("--stuck") => &mut stuck,
            _ => return usage(),
        };
        let Some(path) = args.next() else {
            return usage();
        };
        *target = PathBuf::from(path);
    }
    historic_checks(&snapshot, &stuck)
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}
