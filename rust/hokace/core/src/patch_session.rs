//! `app/patch_session.py`: the Windows patcher's durable authorization and ownership.
//!
//! Held to `rust/harness/session_tap.py`. Refusals keep Python's `SessionError` text
//! (`"{key}: {detail}"`, class `SessionError`), including the double wrap `_write` gives a
//! `SessionError` raised beneath it, and the `OSError` family where Python lets one through.
//! The UUIDs, the clock and the process id come from an [`Env`], so a replay can give Python's
//! own. Two parts differ from the Python, measured apart:
//! - the lock handles are opened with no sharing, as Python's are, but std opens them
//!   non-inheritable, so an ADB child does not hold them; `subprocess_options` waits for the
//!   Rust transport (ADR-024);
//! - `fromisoformat` is read for the forms the journals hold (extended or basic dates, any
//!   separator, `HH[:MM[:SS[.f]]]`, `Z` or a `±HH[:MM[:SS[.f]]]` offset), not week dates.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use regex::Regex;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::pyos::{self, Call};
use crate::run_artifacts::{self, canonical_bytes, identity_key, read_record};
use crate::scan::PyError;

pub const SCHEMA: i64 = 1;
pub const PACKAGE: &str = "com.tencent.tmgp.osgame";
pub const MAX_ROOTS: usize = 128;
pub const MAX_RECORD: u64 = 256 * 1024;
pub const LIFECYCLES: [&str; 12] = [
    "authorized",
    "preparing",
    "waiting",
    "snapshot",
    "building",
    "staged",
    "applying",
    "payload_verified",
    "normal_verified",
    "finalized",
    "cancelled",
    "attention",
];
pub const RESOLVED: [&str; 2] = ["finalized", "cancelled"];
/// Logical operations an explicit Retry may re-arm.
pub const REARMABLE_PREFIXES: [&str; 7] = [
    "prepare_",
    "snapshot_",
    "build_",
    "file_",
    "files_",
    "apk_",
    "control_reconcile_",
];
const RECORD_FIELDS: [&str; 17] = [
    "schema",
    "run_id",
    "action",
    "language",
    "provider",
    "target",
    "work_root",
    "authorized_at",
    "authorization_source",
    "lifecycle",
    "continuation",
    "stop_requested",
    "close_preserves_continuation",
    "children",
    "retry",
    "consents",
    "revision",
];
const RETRY_FIELDS: [&str; 6] = [
    "attempts",
    "failures",
    "last_failure",
    "exhausted",
    "waiting",
    "completed",
];
const IDENTITY_FIELDS: [&str; 6] = [
    "size",
    "sha256",
    "package",
    "version",
    "signers",
    "debuggable",
];

/// Where the UUIDs, the clock and the process id come from.
pub trait Env: Send + Sync {
    /// `str(uuid.uuid4())`.
    fn uuid4(&self) -> String;
    /// `datetime.now(timezone.utc).isoformat()`.
    fn now(&self) -> String;
    /// `os.getpid()`.
    fn pid(&self) -> u32;
}

/// The system's own: random UUIDs (from std's per-process hash keys, seeded by the OS), UTC now.
pub struct SystemEnv;

impl Env for SystemEnv {
    fn uuid4(&self) -> String {
        use std::collections::hash_map::RandomState;
        use std::hash::BuildHasher;
        let word = |salt: u64| RandomState::new().hash_one((salt, std::time::SystemTime::now()));
        let mut bytes = [0u8; 16];
        bytes[..8].copy_from_slice(&word(1).to_le_bytes());
        bytes[8..].copy_from_slice(&word(2).to_le_bytes());
        bytes[6] = (bytes[6] & 0x0F) | 0x40;
        bytes[8] = (bytes[8] & 0x3F) | 0x80;
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        format!(
            "{}-{}-{}-{}-{}",
            &hex[..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..]
        )
    }

    fn now(&self) -> String {
        let since = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        utc_isoformat(since.as_secs() as i64, since.subsec_micros())
    }

    fn pid(&self) -> u32 {
        std::process::id()
    }
}

/// `datetime.fromtimestamp(seconds + micros / 1e6, timezone.utc).isoformat()`.
pub fn utc_isoformat(seconds: i64, micros: u32) -> String {
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let clock = format!(
        "{:02}:{:02}:{:02}",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    );
    let fraction = if micros == 0 {
        String::new()
    } else {
        format!(".{micros:06}")
    };
    format!("{year:04}-{month:02}-{day:02}T{clock}{fraction}+00:00")
}

pub(crate) fn session(key: &str, detail: impl std::fmt::Display) -> PyError {
    PyError::new("SessionError", format!("{key}: {detail}"))
}

/// The key a `SessionError` carries, `None` for any other error.
pub fn session_key(error: &PyError) -> Option<&str> {
    (error.class == "SessionError").then(|| error.message.split(": ").next().unwrap_or(""))
}

/// Python's `except (OSError, ValueError)`: `SessionError` and `ArtifactError` are `ValueError`s.
fn os_or_value(error: &PyError) -> bool {
    matches!(
        error.class,
        "SessionError"
            | "ArtifactError"
            | "ValueError"
            | "UnicodeDecodeError"
            | "UnicodeEncodeError"
            | "JSONDecodeError"
    ) || is_os(error)
}

fn is_os(error: &PyError) -> bool {
    matches!(
        error.class,
        "OSError"
            | "FileNotFoundError"
            | "FileExistsError"
            | "PermissionError"
            | "IsADirectoryError"
            | "NotADirectoryError"
            | "BlockingIOError"
            | "InterruptedError"
            | "TimeoutError"
            | "BrokenPipeError"
            | "ConnectionError"
            | "ChildProcessError"
            | "ProcessLookupError"
    )
}

fn shown(path: &Path) -> String {
    path.display().to_string()
}

fn uuid_re() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        Regex::new("^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$").unwrap()
    })
}

/// `_uuid(value)`: `str(uuid.UUID(value)) == value`, the canonical lower-case form.
pub fn is_uuid(value: &Value) -> bool {
    value.as_str().is_some_and(|text| uuid_re().is_match(text))
}

fn is_int(value: &Value) -> bool {
    value.is_i64() || value.is_u64()
}

fn int(value: &Value) -> Option<i128> {
    value
        .as_i64()
        .map(i128::from)
        .or_else(|| value.as_u64().map(i128::from))
}

fn keys(value: &Map<String, Value>) -> BTreeSet<&str> {
    value.keys().map(String::as_str).collect()
}

fn has_fields(value: &Value, fields: &[&str]) -> bool {
    value
        .as_object()
        .is_some_and(|object| keys(object) == fields.iter().copied().collect())
}

fn chars(text: &str) -> usize {
    text.chars().count()
}

// --- datetime.fromisoformat -------------------------------------------------------------------

fn digits(text: &[u8], count: usize) -> Option<u32> {
    if text.len() < count || !text[..count].iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(
        text[..count]
            .iter()
            .fold(0, |n, d| n * 10 + u32::from(d - b'0')),
    )
}

/// `HH[:MM[:SS[.f+]]]` (or without colons): (hour, minute, second) when well-formed.
fn iso_clock(text: &[u8]) -> Option<(u32, u32, u32)> {
    let hour = digits(text, 2)?;
    let mut at = 2;
    let mut parts = vec![hour];
    let colons = text.get(2) == Some(&b':');
    while parts.len() < 3 && at < text.len() && text[at] != b'.' && text[at] != b',' {
        if colons {
            if text[at] != b':' {
                return None;
            }
            at += 1;
        }
        parts.push(digits(&text[at..], 2)?);
        at += 2;
    }
    if at < text.len() {
        if parts.len() != 3 || !matches!(text[at], b'.' | b',') {
            return None;
        }
        let fraction = &text[at + 1..];
        if fraction.is_empty() || !fraction.iter().all(u8::is_ascii_digit) {
            return None;
        }
    }
    let (minute, second) = (
        parts.get(1).copied().unwrap_or(0),
        parts.get(2).copied().unwrap_or(0),
    );
    (hour < 24 && minute < 60 && second < 60).then_some((hour, minute, second))
}

fn days_in(year: u32, month: u32) -> u32 {
    match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidIsoDate;

/// datetime.fromisoformat(text).tzinfo is not None, Err where it raises ValueError.
pub fn iso_has_timezone(text: &str) -> Result<bool, InvalidIsoDate> {
    let bytes = text.as_bytes();
    if !text.is_ascii() && text.chars().count() != bytes.len() {
        // A non-ASCII separator is one character of several bytes.
        let mut out = String::new();
        for (index, ch) in text.chars().enumerate() {
            out.push(if !ch.is_ascii() && (index == 10 || index == 8) {
                'T'
            } else {
                ch
            });
        }
        if !out.is_ascii() {
            return Err(InvalidIsoDate);
        }
        return iso_has_timezone(&out);
    }
    let extended = bytes.get(4) == Some(&b'-');
    let (year, month, day, date_len) = if extended {
        if bytes.len() < 10 || bytes[7] != b'-' {
            return Err(InvalidIsoDate);
        }
        (
            digits(bytes, 4).ok_or(InvalidIsoDate)?,
            digits(&bytes[5..], 2).ok_or(InvalidIsoDate)?,
            digits(&bytes[8..], 2).ok_or(InvalidIsoDate)?,
            10,
        )
    } else {
        (
            digits(bytes, 4).ok_or(InvalidIsoDate)?,
            digits(bytes.get(4..).ok_or(InvalidIsoDate)?, 2).ok_or(InvalidIsoDate)?,
            digits(bytes.get(6..).ok_or(InvalidIsoDate)?, 2).ok_or(InvalidIsoDate)?,
            8,
        )
    };
    if year == 0 || !(1..=12).contains(&month) || day == 0 || day > days_in(year, month) {
        return Err(InvalidIsoDate);
    }
    if bytes.len() == date_len {
        return Ok(false);
    }
    let time = &bytes[date_len + 1..];
    if time.is_empty() {
        return Err(InvalidIsoDate);
    }
    let split = time.iter().position(|c| matches!(c, b'+' | b'-' | b'Z'));
    let (clock, zone) = match split {
        Some(at) => (&time[..at], Some(&time[at..])),
        None => (time, None),
    };
    iso_clock(clock).ok_or(InvalidIsoDate)?;
    let Some(zone) = zone else {
        return Ok(false);
    };
    if zone == b"Z" {
        return Ok(true);
    }
    if zone[0] == b'Z' {
        return Err(InvalidIsoDate);
    }
    let (hour, minute, second) = iso_clock(&zone[1..]).ok_or(InvalidIsoDate)?;
    // An offset must be strictly within a day; `iso_clock` already holds hour < 24.
    let _ = (hour, minute, second);
    Ok(true)
}

// --- records ----------------------------------------------------------------------------------

/// `validate_apk_identity(value)`.
pub fn validate_apk_identity(value: &Value) -> Result<(), PyError> {
    static HEX: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let hex = HEX.get_or_init(|| Regex::new("^[0-9a-f]{64}$").unwrap());
    let fullhex = |v: &Value| {
        v.as_str()
            .is_some_and(|s| hex.is_match(s) && !s.ends_with('\n'))
    };
    let bad = || session("error_run_state", "APK identity");
    if !has_fields(value, &IDENTITY_FIELDS) {
        return Err(bad());
    }
    let size = int(&value["size"]);
    if !is_int(&value["size"]) || !size.is_some_and(|s| 0 < s && s <= 4 * 1024i128.pow(3)) {
        return Err(bad());
    }
    if !fullhex(&value["sha256"]) || value["package"] != PACKAGE {
        return Err(bad());
    }
    if !is_int(&value["version"]) || int(&value["version"]).is_some_and(|v| v < 0) {
        return Err(bad());
    }
    let Some(signers) = value["signers"].as_array() else {
        return Err(bad());
    };
    if !value["debuggable"].is_boolean()
        || !(1..=16).contains(&signers.len())
        || !signers.iter().all(fullhex)
    {
        return Err(bad());
    }
    let mut sorted: Vec<&str> = signers.iter().filter_map(Value::as_str).collect();
    sorted.sort_unstable();
    sorted.dedup();
    if sorted.len() != signers.len() || sorted.iter().zip(signers).any(|(a, b)| b != a) {
        return Err(bad());
    }
    Ok(())
}

/// `validate(record, root)`.
pub fn validate(record: &Value, root: &Path) -> Result<(), PyError> {
    static SERIAL: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let serial = SERIAL.get_or_init(|| Regex::new(r"^[A-Za-z0-9_.:-]{1,256}$").unwrap());
    let at_root = || session("error_run_state", shown(root));
    if !has_fields(record, &RECORD_FIELDS)
        || !is_int(&record["schema"])
        || int(&record["schema"]) != Some(SCHEMA.into())
        || !is_uuid(&record["run_id"])
        || record["work_root"] != Value::String(shown(root))
        || !record["action"]
            .as_str()
            .is_some_and(|a| ["translate", "remove", "first_setup", "redownload"].contains(&a))
        || !record["language"]
            .as_str()
            .is_some_and(|l| ["en", "id"].contains(&l))
        || record["provider"] != "adb"
        || !record["lifecycle"]
            .as_str()
            .is_some_and(|l| LIFECYCLES.contains(&l))
        || record["authorization_source"] != "explicit_start"
        || !record["authorized_at"].is_string()
    {
        return Err(at_root());
    }
    match iso_has_timezone(record["authorized_at"].as_str().unwrap_or_default()) {
        Ok(true) => {}
        _ => return Err(at_root()),
    }
    let target = &record["target"];
    if !has_fields(target, &["serial", "android_user", "package"])
        || !target["serial"]
            .as_str()
            .is_some_and(|s| serial.is_match(s) && !s.ends_with('\n'))
        || !is_int(&target["android_user"])
        || int(&target["android_user"]).is_some_and(|u| u < 0)
        || target["package"] != PACKAGE
    {
        return Err(session("error_run_state", "target"));
    }
    for key in [
        "continuation",
        "stop_requested",
        "close_preserves_continuation",
    ] {
        if !record[key].is_boolean() {
            return Err(session("error_run_state", key));
        }
    }
    if record["stop_requested"] == true && record["continuation"] == true {
        return Err(session("error_run_state", "Stop contradicts continuation"));
    }
    if !is_int(&record["revision"]) || int(&record["revision"]).is_some_and(|r| r < 0) {
        return Err(session("error_run_state", "revision"));
    }
    let shape = || session("error_run_state", "children/consents/retry");
    let (Some(children), Some(consents), Some(retry)) = (
        record["children"].as_object(),
        record["consents"].as_object(),
        record["retry"].as_object(),
    ) else {
        return Err(shape());
    };
    if children.len() > 64
        || children.values().any(|v| !is_uuid(v))
        || consents.len() > 64
        || retry.len() > 256
    {
        return Err(shape());
    }
    for (key, item) in retry {
        let ok = (1..=256).contains(&chars(key))
            && has_fields(item, &RETRY_FIELDS)
            && is_int(&item["attempts"])
            && int(&item["attempts"]).is_some_and(|a| (0..=2).contains(&a))
            && is_int(&item["failures"])
            && int(&item["failures"])
                .zip(int(&item["attempts"]))
                .is_some_and(|(f, a)| 0 <= f && f <= a)
            && item["exhausted"].is_boolean()
            && item["completed"].is_boolean()
            && !(item["completed"] == true && int(&item["attempts"]) == Some(0))
            && item["exhausted"].as_bool() == Some(int(&item["attempts"]).unwrap_or(0) >= 2)
            && [&item["last_failure"], &item["waiting"]]
                .iter()
                .all(|v| v.is_null() || v.is_string());
        if !ok {
            return Err(session("error_run_state", "retry"));
        }
    }
    canonical_bytes(record)?;
    Ok(())
}

/// `winding_down(record)`.
pub fn winding_down(record: &Value) -> bool {
    record["stop_requested"] == true || record["continuation"] != true
}

/// `next_action(record)`.
pub fn next_action(record: &Value) -> &'static str {
    let lifecycle = record["lifecycle"].as_str().unwrap_or_default();
    if RESOLVED.contains(&lifecycle) {
        return "resolved";
    }
    if winding_down(record) {
        return "restore_then_cancel";
    }
    if lifecycle == "attention" {
        return "attention";
    }
    if record["retry"].as_object().is_some_and(|retry| {
        retry
            .values()
            .any(|i| i["exhausted"] == true && i["completed"] != true)
    }) {
        return "retry_required";
    }
    if lifecycle == "waiting" {
        return "wait";
    }
    if record["action"]
        .as_str()
        .is_some_and(|a| a == "first_setup" || a == "redownload")
    {
        return "reconcile_setup";
    }
    match lifecycle {
        "authorized" => "prepare",
        "preparing" => "reconcile_preparation",
        "snapshot" => "verify_snapshot",
        "building" => "restart_build",
        "staged" => "verify_stage",
        "applying" => "reconcile_files",
        "payload_verified" => "restore_normal",
        _ => "finalize",
    }
}

/// `TRANSITIONS[before]`, with its reconciliation edges.
pub fn transitions(before: &str) -> Vec<&'static str> {
    let unresolved: Vec<&'static str> = LIFECYCLES
        .iter()
        .copied()
        .filter(|l| !RESOLVED.contains(l))
        .collect();
    match before {
        "authorized" => vec!["preparing", "normal_verified"],
        "preparing" => vec!["snapshot", "normal_verified"],
        "snapshot" => vec!["building", "preparing", "staged", "normal_verified"],
        "building" => vec!["staged", "preparing", "snapshot", "normal_verified"],
        "staged" => vec!["applying", "preparing", "snapshot", "normal_verified"],
        "applying" => vec!["payload_verified", "preparing", "staged", "normal_verified"],
        "payload_verified" => vec!["normal_verified", "preparing", "staged"],
        "normal_verified" => vec!["finalized", "cancelled", "preparing", "staged"],
        "waiting" | "attention" => unresolved,
        _ => Vec::new(),
    }
}

/// `Resume`: where a reopened saved action resumes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resume {
    FreshPreparation,
    RestartPreparation,
    ConvertSource,
    FinishSetup,
    FinishInstall,
    RollbackThenContinue,
    ResumeStages,
}

impl Resume {
    pub fn value(self) -> &'static str {
        match self {
            Resume::FreshPreparation => "fresh_preparation",
            Resume::RestartPreparation => "restart_preparation",
            Resume::ConvertSource => "convert_source",
            Resume::FinishSetup => "finish_setup",
            Resume::FinishInstall => "finish_install",
            Resume::RollbackThenContinue => "rollback_then_continue",
            Resume::ResumeStages => "resume_stages",
        }
    }

    /// `FALL_THROUGH`: steps that do their work and then let the next gate decide.
    pub fn falls_through(self) -> bool {
        matches!(self, Resume::ConvertSource | Resume::FinishSetup)
    }
}

/// `SavedRun`: what `resume_point` reads about a saved action.
#[derive(Debug, Clone, Default)]
pub struct SavedRun {
    pub apk_session: bool,
    pub normal_recorded: bool,
    pub source_unconverted: bool,
    pub setup_phase: Option<String>,
    pub access_unrecorded: bool,
    pub tx_phase: Option<String>,
    pub stop_requested: bool,
}

/// `FINAL_INSTALL_PHASES`.
pub const FINAL_INSTALL_PHASES: [&str; 3] = ["payload_verified", "finalizing", "finalized"];

/// `resume_point(saved)`.
pub fn resume_point(saved: &SavedRun) -> Resume {
    if !saved.apk_session {
        return Resume::FreshPreparation;
    }
    if !saved.normal_recorded {
        return Resume::RestartPreparation;
    }
    if saved.source_unconverted {
        return Resume::ConvertSource;
    }
    if saved.setup_phase.as_deref().is_some_and(|p| p != "ready") {
        return Resume::FinishSetup;
    }
    if saved.access_unrecorded {
        return Resume::RestartPreparation;
    }
    let Some(phase) = saved.tx_phase.as_deref() else {
        return Resume::ResumeStages;
    };
    if FINAL_INSTALL_PHASES.contains(&phase)
        && !(saved.stop_requested && phase == "payload_verified")
    {
        return Resume::FinishInstall;
    }
    Resume::RollbackThenContinue
}

// --- files ------------------------------------------------------------------------------------

#[cfg(windows)]
fn reparse(info: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    info.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
fn reparse(_: &fs::Metadata) -> bool {
    false
}

fn lstat(path: &Path) -> Result<fs::Metadata, PyError> {
    fs::symlink_metadata(path).map_err(|e| pyos::os_error(&e, Call::Win, &[path]))
}

/// `exact_root(path)`: absolute canonical spelling, no linked or reparse ancestors.
pub fn exact_root(path: &Path) -> Result<PathBuf, PyError> {
    let refuse = |part: &Path| session("error_run_state", shown(part));
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
        return Err(refuse(path));
    }
    let mut chain: Vec<&Path> = path.ancestors().collect();
    chain.reverse();
    for part in chain {
        if pyos::exists(part)? || pyos::is_symlink(part)? {
            let info = lstat(part)?;
            if info.file_type().is_symlink() || reparse(&info) {
                return Err(refuse(part));
            }
        }
    }
    if pyos::exists(path)? && !pyos::is_dir(path)? {
        return Err(refuse(path));
    }
    if !pyos::same_path(&pyos::resolve(path), path) {
        return Err(refuse(path));
    }
    Ok(path.to_path_buf())
}

/// `_read(path)`.
fn read(path: &Path) -> Result<Value, PyError> {
    let inner = || -> Result<Value, PyError> {
        if pyos::size(path)? > MAX_RECORD {
            return Err(PyError::value("record too large"));
        }
        read_record(path)
    };
    inner().map_err(|error| {
        if os_or_value(&error) && error.class != "SessionError" || error.class == "SessionError" {
            session(
                "error_run_state",
                format!("{}: {}", shown(path), error.message),
            )
        } else {
            error
        }
    })
}

/// `_write(path, value)`.
fn write(env: &dyn Env, path: &Path, value: &Value) -> Result<(), PyError> {
    let inner = || -> Result<(), PyError> {
        exact_root(path.parent().unwrap_or(path))?;
        if pyos::exists(path)? {
            read(path)?;
        }
        let data = canonical_bytes(value)?;
        if data.len() as u64 > MAX_RECORD {
            return Err(PyError::value("record too large"));
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let temp = path.with_file_name(format!("{name}.{}.tmp", env.uuid4()));
        {
            let mut stream = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
                .map_err(|e| pyos::os_error(&e, Call::Crt, &[&temp]))?;
            stream
                .write_all(&data)
                .map_err(|e| pyos::os_error(&e, Call::Crt, &[]))?;
            stream
                .sync_all()
                .map_err(|e| pyos::os_error(&e, Call::Crt, &[]))?;
        }
        run_artifacts::replace_file(&temp, path)?;
        if read(path)? != *value {
            return Err(PyError::value("journal read-back mismatch"));
        }
        Ok(())
    };
    inner().map_err(|error| {
        if os_or_value(&error) {
            session(
                "error_run_state",
                format!("{}: {}", shown(path), error.message),
            )
        } else {
            error
        }
    })
}

/// `FileLock`: nonblocking OS ownership, an exclusive-share handle on Windows.
pub struct FileLock {
    pub path: PathBuf,
    stream: Option<File>,
}

impl FileLock {
    pub fn new(path: &Path, owner: &Value) -> Result<FileLock, PyError> {
        exact_root(path.parent().unwrap_or(path))?;
        if pyos::exists(path)? {
            let linked = pyos::is_symlink(path)?
                || run_artifacts::link_count(path)
                    .map_err(|e| pyos::os_error(&e, Call::Win, &[path]))?
                    != 1
                || reparse(&lstat(path)?);
            if linked {
                return Err(session("error_run_state", shown(path)));
            }
        }
        let busy = || session("error_run_busy", shown(path));
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0).attributes(0x80);
        }
        let mut stream = options.open(path).map_err(|_| busy())?;
        #[cfg(unix)]
        {
            // Python's `fcntl.flock(LOCK_EX | LOCK_NB)`; std's `try_lock` is the safe form.
            if stream.try_lock().is_err() {
                return Err(busy());
            }
        }
        let data = canonical_bytes(owner)?;
        stream
            .seek(SeekFrom::Start(0))
            .and_then(|_| stream.set_len(0))
            .and_then(|_| stream.write_all(&data))
            .and_then(|_| stream.sync_all())
            .map_err(|_| busy())?;
        Ok(FileLock {
            path: path.to_path_buf(),
            stream: Some(stream),
        })
    }

    pub fn close(&mut self) {
        self.stream = None;
    }
}

// --- the store --------------------------------------------------------------------------------

/// One `discover` candidate.
pub type Candidate = Map<String, Value>;

/// `RunStore`: the registry is mandatory dispatch evidence.
pub struct RunStore {
    pub state_dir: PathBuf,
    pub registry: PathBuf,
    pub env: Arc<dyn Env>,
}

impl RunStore {
    pub(crate) fn uuid4(&self) -> String {
        self.env.uuid4()
    }

    pub fn new(state_dir: &Path, env: Arc<dyn Env>) -> Result<RunStore, PyError> {
        let state_dir = exact_root(state_dir)?;
        let registry = state_dir.join("unfinished-runs.json");
        Ok(RunStore {
            state_dir,
            registry,
            env,
        })
    }

    fn read_registry(&self) -> Result<Value, PyError> {
        if !pyos::exists(&self.registry)? {
            return Ok(json!({"schema": SCHEMA, "roots": []}));
        }
        let data = read(&self.registry)?;
        let bad = || session("error_run_state", shown(&self.registry));
        if !has_fields(&data, &["schema", "roots"])
            || !is_int(&data["schema"])
            || int(&data["schema"]) != Some(SCHEMA.into())
            || !data["roots"]
                .as_array()
                .is_some_and(|r| r.len() <= MAX_ROOTS)
        {
            return Err(bad());
        }
        let mut seen = HashSet::new();
        for item in data["roots"].as_array().into_iter().flatten() {
            if !has_fields(item, &["root", "run_id"])
                || !item["root"].is_string()
                || !is_uuid(&item["run_id"])
            {
                return Err(bad());
            }
            let root = exact_root(Path::new(item["root"].as_str().unwrap_or_default()))?;
            if !seen.insert(pyos::normcase(&root)) {
                return Err(session("error_run_ambiguous", shown(&self.registry)));
            }
        }
        Ok(data)
    }

    fn registry_lock(&self) -> Result<FileLock, PyError> {
        fs::create_dir_all(&self.state_dir)
            .map_err(|_| session("error_run_state", shown(&self.state_dir)))?;
        FileLock::new(
            &self.state_dir.join("registry.lock"),
            &json!({"pid": self.env.pid()}),
        )
    }

    /// `load(root)`.
    pub fn load(&self, root: &Path) -> Result<Value, PyError> {
        let root = exact_root(root)?;
        if !pyos::is_dir(&root)? {
            return Err(session("error_run_missing", shown(&root)));
        }
        let record = read(&root.join("sessions").join("run-intent.json"))?;
        match validate(&record, &root) {
            Ok(()) => Ok(record),
            Err(error) if error.class == "ArtifactError" => {
                Err(session("error_run_state", shown(&root)))
            }
            Err(error) => Err(error),
        }
    }

    /// `discover(selected_root)`: pending setup, before game or space checks.
    pub fn discover(&self, selected_root: Option<&Path>) -> Result<Vec<Candidate>, PyError> {
        let _lock = self.registry_lock()?;
        let index = self.read_registry()?;
        let mut roots: BTreeSet<String> = BTreeSet::new();
        if let Some(selected) = selected_root {
            roots.insert(shown(&exact_root(selected)?));
        }
        let mut indexed: BTreeMap<String, Value> = BTreeMap::new();
        for item in index["roots"].as_array().into_iter().flatten() {
            let name = item["root"].as_str().unwrap_or_default().to_owned();
            roots.insert(name.clone());
            indexed.insert(name, item["run_id"].clone());
        }
        let mut candidates: Vec<Candidate> = Vec::new();
        let mut devices = HashSet::new();
        // Python sorts the names as strings: by code point, which `BTreeSet<String>` keeps
        // for the UTF-8 bytes.
        for name in &roots {
            let root = PathBuf::from(name);
            let intent = root.join("sessions").join("run-intent.json");
            if indexed.contains_key(name) || pyos::exists(&intent)? {
                let record = self.load(&root)?;
                if indexed.get(name).is_some_and(|id| *id != record["run_id"]) {
                    return Err(session("error_run_ambiguous", shown(&root)));
                }
                if !RESOLVED.contains(&record["lifecycle"].as_str().unwrap_or_default()) {
                    let device = record["target"]["serial"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned();
                    if !devices.insert(device.clone()) {
                        return Err(session("error_run_ambiguous", device));
                    }
                    let plan = next_action(&record);
                    let mut candidate = Map::new();
                    candidate.insert("kind".into(), "authorized".into());
                    candidate.insert("root".into(), name.clone().into());
                    candidate.insert("record".into(), record);
                    candidate.insert("plan".into(), plan.into());
                    candidates.push(candidate);
                }
            }
            if pyos::exists(&root)? {
                let mut pendings = pyos::glob_children(&root.join("sessions"), "delta.pending.bin");
                pyos::sort_paths(&mut pendings, false);
                for pending in pendings {
                    let parent = pending.parent().unwrap_or(&pending).to_path_buf();
                    exact_root(&parent)?;
                    if pyos::is_symlink(&pending)? || reparse(&lstat(&pending)?) {
                        return Err(session("error_run_state", shown(&pending)));
                    }
                    let folder = parent
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let own = candidates.iter_mut().find(|c| {
                        c["kind"] == "authorized"
                            && c["root"] == name.as_str()
                            && c["record"]["children"].as_object().is_some_and(|children| {
                                children.values().any(|v| v == folder.as_str())
                            })
                    });
                    if let Some(own) = own {
                        let list = own.entry("pending_sessions").or_insert_with(|| json!([]));
                        if let Some(list) = list.as_array_mut() {
                            list.push(shown(&parent).into());
                        }
                        continue;
                    }
                    let mut candidate = Map::new();
                    candidate.insert("kind".into(), "legacy_safety".into());
                    candidate.insert("root".into(), name.clone().into());
                    candidate.insert("session".into(), shown(&parent).into());
                    candidate.insert("plan".into(), "safety_attention".into());
                    candidates.push(candidate);
                }
            }
        }
        if candidates.len() > 1 {
            return Err(session(
                "error_run_ambiguous",
                "multiple unresolved actions",
            ));
        }
        Ok(candidates)
    }

    /// Remove indexed unfinished runs whose working folder no longer exists on disk.
    pub fn discard_missing_runs(&self) -> Result<Vec<String>, PyError> {
        let _lock = self.registry_lock()?;
        let index = self.read_registry()?;
        let mut kept = Vec::new();
        let mut removed = Vec::new();
        for item in index["roots"].as_array().into_iter().flatten() {
            let root = item["root"].as_str().unwrap_or_default();
            if pyos::is_dir(Path::new(root))? {
                kept.push(item.clone());
            } else {
                removed.push(root.to_owned());
            }
        }
        if !removed.is_empty() {
            write(
                &*self.env,
                &self.registry,
                &json!({"schema": SCHEMA, "roots": kept}),
            )?;
        }
        Ok(removed)
    }
}

// --- owned runs -------------------------------------------------------------------------------

/// `Operation`: one logical operation's retry identity and budget class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Operation {
    pub key: String,
    pub safety: bool,
    pub destructive: bool,
}

fn new_retry() -> Value {
    json!({"attempts": 0, "failures": 0, "last_failure": null, "exhausted": false,
           "waiting": null, "completed": false})
}

fn update_intent(
    store: &RunStore,
    root: &Path,
    record: &mut Option<Value>,
    changes: &Map<String, Value>,
) -> Result<Value, PyError> {
    let Some(last_write) = record.as_ref() else {
        return Err(session(
            "error_run_state",
            "ownership/authorization required",
        ));
    };
    const MUTABLE: [&str; 7] = [
        "lifecycle",
        "continuation",
        "stop_requested",
        "close_preserves_continuation",
        "children",
        "retry",
        "consents",
    ];
    if changes.keys().any(|k| !MUTABLE.contains(&k.as_str())) {
        return Err(session("error_run_target", "immutable intent"));
    }
    let current = store.load(root)?;
    if current != *last_write {
        return Err(session("error_run_state", "journal changed outside owner"));
    }
    let mut proposed = current.clone();
    for (key, value) in changes {
        proposed[key.as_str()] = value.clone();
    }
    let before = current["lifecycle"].as_str().unwrap_or_default();
    let after = proposed["lifecycle"].as_str().unwrap_or_default();
    if after != before
        && (RESOLVED.contains(&before)
            || !(transitions(before).contains(&after)
                || after == "waiting"
                || after == "attention"))
    {
        return Err(session(
            "error_run_state",
            format!("invalid transition {before}/{after}"),
        ));
    }
    if current["stop_requested"] == true
        && (proposed["stop_requested"] != true || proposed["continuation"] == true)
    {
        return Err(session("error_run_state", "Stop cannot be revoked"));
    }
    let revision = int(&proposed["revision"]).unwrap_or(0) + 1;
    proposed["revision"] = json!(revision as i64);
    validate(&proposed, root)?;
    write(
        store.env.as_ref(),
        &root.join("sessions/run-intent.json"),
        &proposed,
    )?;
    *record = Some(proposed.clone());
    Ok(proposed)
}

fn apply_intent_control(
    store: &RunStore,
    root: &Path,
    record: &mut Option<Value>,
    stop: bool,
    close: bool,
) -> Result<bool, PyError> {
    let Some(current) = record.as_ref() else {
        return Ok(false);
    };
    if RESOLVED.contains(&current["lifecycle"].as_str().unwrap_or_default()) {
        return Ok(false);
    }
    let save_stop = stop && current["stop_requested"] != true;
    let save_close = close && current["close_preserves_continuation"] != true;
    if save_stop {
        let changes = Map::from_iter([
            ("continuation".into(), json!(false)),
            ("stop_requested".into(), json!(true)),
        ]);
        update_intent(store, root, record, &changes)?;
    }
    if save_close {
        let changes = Map::from_iter([("close_preserves_continuation".into(), json!(true))]);
        update_intent(store, root, record, &changes)?;
    }
    Ok(true)
}

/// A control saver can write only while its worker owns an authorized, unresolved intent.
#[derive(Clone)]
pub struct OwnedControl(Arc<ControlState>);

struct ControlState {
    store: Arc<RunStore>,
    root: PathBuf,
    record: Mutex<Option<Value>>,
    saver: Mutex<()>,
}

impl OwnedControl {
    pub fn apply(&self, stop: bool, close: bool) -> Result<bool, PyError> {
        let _save = self.lock_saver();
        apply_intent_control(&self.0.store, &self.0.root, &mut self.record(), stop, close)
    }

    /// Exclude the control saver across completion's two drains and terminal publication.
    pub(crate) fn lock_saver(&self) -> MutexGuard<'_, ()> {
        self.0
            .saver
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    fn record(&self) -> MutexGuard<'_, Option<Value>> {
        self.0
            .record
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }
}

/// `OwnedRun`: held across all worker mutations. Python's `RLock` is the `Mutex` around it.
pub struct OwnedRun {
    pub store: Arc<RunStore>,
    pub root: PathBuf,
    pub target: Value,
    pub run_id: String,
    pub dispatch_read_only: bool,
    pub record: Option<Value>,
    locks: Vec<FileLock>,
    control: Option<OwnedControl>,
}

/// `store.claim(root, target, run_id=...)`.
pub fn claim(
    store: &Arc<RunStore>,
    root: &Path,
    target: &Value,
    run_id: Option<&str>,
) -> Result<OwnedRun, PyError> {
    OwnedRun::new(store, root, target, run_id)
}

impl OwnedRun {
    pub fn new(
        store: &Arc<RunStore>,
        root: &Path,
        target: &Value,
        run_id: Option<&str>,
    ) -> Result<OwnedRun, PyError> {
        let root = exact_root(root)?;
        if !pyos::is_dir(&root)? {
            return Err(session("error_run_missing", shown(&root)));
        }
        let mut run = OwnedRun {
            store: store.clone(),
            root,
            target: target.clone(),
            run_id: run_id.map_or_else(|| store.env.uuid4(), str::to_owned),
            dispatch_read_only: false,
            record: None,
            locks: Vec::new(),
            control: None,
        };
        validate(&run.new_record("translate", "en"), &run.root)?;
        let result = (|| -> Result<(), PyError> {
            fs::create_dir_all(&store.state_dir)
                .map_err(|e| pyos::os_error(&e, Call::Win, &[&store.state_dir]))?;
            let owner = json!({"pid": store.env.pid(), "run_id": run.run_id, "target": target});
            run.locks
                .push(FileLock::new(&run.root.join(".patch-owner.lock"), &owner)?);
            let serial = target["serial"].as_str().unwrap_or_default();
            let device_key: String = Sha256::digest(serial.as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            run.locks.push(FileLock::new(
                &store.state_dir.join(format!("device-{device_key}.lock")),
                &owner,
            )?);
            if run_id.is_some() {
                let record = store.load(&run.root)?;
                if record["run_id"] != run.run_id.as_str() || record["target"] != *target {
                    return Err(session("error_run_target", pyos::py_str(target)));
                }
                run.record = Some(record);
                run.index()?;
            }
            Ok(())
        })();
        if let Err(error) = result {
            run.close();
            return Err(error);
        }
        Ok(run)
    }

    fn new_record(&self, action: &str, language: &str) -> Value {
        json!({"schema": SCHEMA, "run_id": self.run_id, "action": action, "language": language,
               "provider": "adb", "target": self.target, "work_root": shown(&self.root),
               "authorized_at": self.store.env.now(), "authorization_source": "explicit_start",
               "lifecycle": "authorized", "continuation": true, "stop_requested": false,
               "close_preserves_continuation": false, "children": {}, "retry": {}, "consents": {},
               "revision": 0})
    }

    fn intent(&self) -> PathBuf {
        self.root.join("sessions").join("run-intent.json")
    }

    fn index(&self) -> Result<(), PyError> {
        let _lock = self.store.registry_lock()?;
        let mut index = self.store.read_registry()?;
        let root = shown(&self.root);
        let roots = index["roots"].as_array().cloned().unwrap_or_default();
        let others: Vec<Value> = roots
            .iter()
            .filter(|i| i["root"] != root.as_str())
            .cloned()
            .collect();
        for item in &others {
            let other = self
                .store
                .load(Path::new(item["root"].as_str().unwrap_or_default()))?;
            if !RESOLVED.contains(&other["lifecycle"].as_str().unwrap_or_default())
                && other["target"]["serial"] == self.target["serial"]
            {
                return Err(session(
                    "error_run_ambiguous",
                    self.target["serial"].as_str().unwrap_or_default(),
                ));
            }
        }
        if let Some(same) = roots.iter().find(|i| i["root"] == root.as_str())
            && same["run_id"] != self.run_id.as_str()
        {
            let prior = self.store.load(&self.root)?;
            if !RESOLVED.contains(&prior["lifecycle"].as_str().unwrap_or_default()) {
                return Err(session("error_run_ambiguous", shown(&self.root)));
            }
        }
        let mut next = others;
        next.push(json!({"root": root, "run_id": self.run_id}));
        if next.len() > MAX_ROOTS {
            return Err(session("error_run_state", "registry full"));
        }
        index["roots"] = Value::Array(next);
        write(self.store.env.as_ref(), &self.store.registry, &index)
    }

    /// `authorize(action, language)`.
    pub fn authorize(&mut self, action: &str, language: &str) -> Result<Value, PyError> {
        if self.record.is_some() {
            return Err(session("error_run_state", "already authorized"));
        }
        let path = self.intent();
        if pyos::exists(&path)?
            && !RESOLVED.contains(
                &self.store.load(&self.root)?["lifecycle"]
                    .as_str()
                    .unwrap_or_default(),
            )
        {
            return Err(session("error_run_ambiguous", shown(&self.root)));
        }
        let record = self.new_record(action, language);
        validate(&record, &self.root)?;
        self.index()?;
        let parent = path.parent().unwrap_or(&path).to_path_buf();
        fs::create_dir_all(&parent).map_err(|_| session("error_run_state", shown(&parent)))?;
        run_artifacts::sync_directory(&self.root)
            .map_err(|_| session("error_run_state", shown(&parent)))?;
        write(self.store.env.as_ref(), &path, &record)?;
        self.record = Some(record.clone());
        Ok(record)
    }

    /// Share the current intent with the control saver, without sharing the worker's locks.
    pub fn share_control(&mut self) -> Result<OwnedControl, PyError> {
        if !self.holds_locks() || self.record.is_none() {
            return Err(session(
                "error_run_state",
                "ownership/authorization required",
            ));
        }
        Ok(self
            .control
            .get_or_insert_with(|| {
                OwnedControl(Arc::new(ControlState {
                    store: self.store.clone(),
                    root: self.root.clone(),
                    record: Mutex::new(self.record.clone()),
                    saver: Mutex::new(()),
                }))
            })
            .clone())
    }

    pub(crate) fn control(&self) -> Option<OwnedControl> {
        self.control.clone()
    }

    /// Control changes only the intent flags and revision. Keep the worker's snapshot in sync
    /// after each intent operation, and compare the disk record with the shared last write.
    fn with_intent<T>(
        &mut self,
        action: impl FnOnce(&RunStore, &Path, &mut Option<Value>) -> Result<T, PyError>,
    ) -> Result<T, PyError> {
        if !self.holds_locks() {
            return Err(session(
                "error_run_state",
                "ownership/authorization required",
            ));
        }
        if let Some(control) = &self.control {
            let mut record = control.record();
            let result = action(&self.store, &self.root, &mut record);
            self.record.clone_from(&record);
            result
        } else {
            action(&self.store, &self.root, &mut self.record)
        }
    }

    /// `update(**changes)`; `changes` keeps the caller's keyword order.
    pub fn update(&mut self, changes: &Map<String, Value>) -> Result<Value, PyError> {
        self.with_intent(|store, root, record| update_intent(store, root, record, changes))
    }

    fn update_with(&mut self, changes: Value) -> Result<Value, PyError> {
        let map = changes.as_object().cloned().unwrap_or_default();
        self.update(&map)
    }

    fn record(&self) -> &Value {
        static NONE: Value = Value::Null;
        self.record.as_ref().unwrap_or(&NONE)
    }

    /// `stop()`.
    pub fn stop(&mut self) -> Result<Value, PyError> {
        self.update_with(json!({"continuation": false, "stop_requested": true}))
    }

    /// `preserve_close()`.
    pub fn preserve_close(&mut self) -> Result<Value, PyError> {
        self.update_with(json!({"close_preserves_continuation": true}))
    }

    /// `apply_control(stop=..., close=...)`.
    pub fn apply_control(&mut self, stop: bool, close: bool) -> Result<bool, PyError> {
        if !self.holds_locks() {
            return Ok(false);
        }
        self.with_intent(|store, root, record| {
            apply_intent_control(store, root, record, stop, close)
        })
    }

    /// The `winding_down` property.
    pub fn winding_down(&self) -> bool {
        if let Some(control) = &self.control
            && let Some(record) = control.record().as_ref()
        {
            return winding_down(record);
        }
        winding_down(self.record())
    }

    fn retry(&self) -> Map<String, Value> {
        self.record()["retry"]
            .as_object()
            .cloned()
            .unwrap_or_default()
    }

    /// `begin_attempt(key, destructive=..., safety_recovery=...)`.
    pub fn begin_attempt(
        &mut self,
        key: &str,
        destructive: bool,
        safety_recovery: bool,
    ) -> Result<i64, PyError> {
        if self.dispatch_read_only && !safety_recovery && !key.starts_with("control_reconcile_") {
            return Err(session(
                "error_run_retry",
                "Reconciliation budget exhausted; Retry required",
            ));
        }
        let prohibited: &[&str] = if safety_recovery && !destructive {
            &["resolved"]
        } else {
            &["resolved", "restore_then_cancel", "attention"]
        };
        self.with_intent(|store, root, record| {
            let Some(current) = record.as_ref() else {
                return Err(session("error_run_state", "dispatch prohibited"));
            };
            if prohibited.contains(&next_action(current)) {
                return Err(session("error_run_state", "dispatch prohibited"));
            }
            let mut retry = current["retry"].as_object().cloned().unwrap_or_default();
            let item = retry.entry(key.to_owned()).or_insert_with(new_retry);
            let attempts = int(&item["attempts"]).unwrap_or(0) as i64;
            if item["completed"] == true || attempts >= if destructive { 1 } else { 2 } {
                return Err(session("error_run_retry", key));
            }
            let attempts = attempts + 1;
            item["attempts"] = json!(attempts);
            item["exhausted"] = json!(attempts >= 2);
            item["waiting"] = Value::Null;
            update_intent(
                store,
                root,
                record,
                &Map::from_iter([("retry".into(), json!(retry))]),
            )?;
            Ok(attempts)
        })
    }

    /// `with attempt(operation, retained_invalid=..., failure=...)`: `body` is the `with` block;
    /// its error is recorded as `failure` (default: its class) and returned.
    pub fn attempt<T>(
        &mut self,
        operation: &Operation,
        retained_invalid: bool,
        failure: Option<&str>,
        body: impl FnOnce(&mut OwnedRun, i64) -> Result<T, PyError>,
    ) -> Result<T, PyError> {
        if retained_invalid {
            self.invalidate_checkpoint(&operation.key, true)?;
        }
        let number = self.begin_attempt(&operation.key, operation.destructive, operation.safety)?;
        match body(self, number) {
            Ok(value) => {
                self.complete_attempt(&operation.key, true)?;
                Ok(value)
            }
            Err(error) => {
                let open = self.record.as_ref().is_some_and(|r| {
                    !RESOLVED.contains(&r["lifecycle"].as_str().unwrap_or_default())
                        && r["retry"][operation.key.as_str()]["completed"] != true
                });
                if open {
                    self.record_failure(&operation.key, failure.unwrap_or(error.class))?;
                }
                Err(error)
            }
        }
    }

    /// `complete_observed(key)`.
    pub fn complete_observed(&mut self, key: &str) -> Result<(), PyError> {
        let item = self.record()["retry"][key].clone();
        if item.is_object()
            && int(&item["attempts"]).is_some_and(|a| a != 0)
            && item["completed"] != true
        {
            self.complete_attempt(key, true)?;
        }
        Ok(())
    }

    /// `rearm_idempotent()`.
    pub fn rearm_idempotent(&mut self) -> Result<Vec<String>, PyError> {
        let keys: Vec<String> = self
            .retry()
            .iter()
            .filter(|(key, item)| {
                item["exhausted"] == true
                    && item["completed"] != true
                    && REARMABLE_PREFIXES.iter().any(|p| key.starts_with(p))
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in &keys {
            self.rearm(key, true, true, true)?;
        }
        Ok(keys)
    }

    /// `record_failure(key, failure)`.
    pub fn record_failure(&mut self, key: &str, failure: &str) -> Result<(), PyError> {
        let mut retry = self.retry();
        let Some(item) = retry.get_mut(key) else {
            return Err(PyError::key(key));
        };
        let failures =
            (int(&item["failures"]).unwrap_or(0) + 1).min(int(&item["attempts"]).unwrap_or(0));
        item["failures"] = json!(failures as i64);
        item["last_failure"] = json!(failure);
        self.update_with(json!({"retry": retry}))?;
        Ok(())
    }

    /// `complete_attempt(key, reconciled_success=...)`.
    pub fn complete_attempt(&mut self, key: &str, reconciled_success: bool) -> Result<(), PyError> {
        if !reconciled_success {
            return Err(session(
                "error_run_state",
                "success requires reconciliation",
            ));
        }
        let mut retry = self.retry();
        let Some(item) = retry.get_mut(key) else {
            return Err(PyError::key(key));
        };
        item["completed"] = json!(true);
        item["waiting"] = Value::Null;
        self.update_with(json!({"retry": retry}))?;
        Ok(())
    }

    /// `invalidate_checkpoint(key, retained_proof_invalid=...)`.
    pub fn invalidate_checkpoint(
        &mut self,
        key: &str,
        retained_proof_invalid: bool,
    ) -> Result<(), PyError> {
        if !retained_proof_invalid {
            return Err(session("error_run_retry", key));
        }
        self.with_intent(|store, root, record| {
            let current = record.as_ref().unwrap_or(&Value::Null);
            if current["stop_requested"] == true {
                return Err(session("error_run_retry", key));
            }
            let mut retry = current["retry"].as_object().cloned().unwrap_or_default();
            if let Some(item) = retry.get_mut(key)
                && item["completed"] == true
            {
                item["completed"] = json!(false);
                item["last_failure"] = json!("retained_checkpoint_invalid");
                update_intent(
                    store,
                    root,
                    record,
                    &Map::from_iter([("retry".into(), json!(retry))]),
                )?;
            }
            Ok(())
        })
    }

    /// `wait(key, reason)`.
    pub fn wait(&mut self, key: &str, reason: &str) -> Result<(), PyError> {
        let mut retry = self.retry();
        retry.entry(key.to_owned()).or_insert_with(new_retry)["waiting"] = json!(reason);
        self.update_with(json!({"retry": retry, "lifecycle": "waiting"}))?;
        Ok(())
    }

    /// `rearm(key, safe_idempotent=..., explicit_retry=..., safety_recovery=...)`.
    pub fn rearm(
        &mut self,
        key: &str,
        safe_idempotent: bool,
        explicit_retry: bool,
        safety_recovery: bool,
    ) -> Result<(), PyError> {
        if !safe_idempotent || !explicit_retry {
            return Err(session("error_run_retry", key));
        }
        self.with_intent(|store, root, record| {
            let current = record.as_ref().unwrap_or(&Value::Null);
            if current["stop_requested"] == true && !safety_recovery {
                return Err(session("error_run_retry", key));
            }
            let mut retry = current["retry"].as_object().cloned().unwrap_or_default();
            retry.shift_remove(key);
            update_intent(
                store,
                root,
                record,
                &Map::from_iter([("retry".into(), json!(retry))]),
            )?;
            Ok(())
        })
    }

    /// `close()`.
    pub fn close(&mut self) {
        // Revoke the saver under the intent lock before releasing either OS lock.
        if let Some(control) = self.control.take() {
            let mut record = control.record();
            self.record = record.take();
        }
        for lock in self.locks.iter_mut().rev() {
            lock.close();
        }
        self.locks.clear();
    }

    pub fn holds_locks(&self) -> bool {
        !self.locks.is_empty()
    }
}

impl Drop for OwnedRun {
    fn drop(&mut self) {
        self.close();
    }
}

/// A shared `OwnedRun`, as Python's `_serialized` methods share one through its `RLock`.
pub type SharedRun = Arc<Mutex<OwnedRun>>;

// --- the APK journal --------------------------------------------------------------------------

/// `ApkJournal`: run-owned immutable recovery APKs and commit-before-dispatch intents.
pub struct ApkJournal {
    pub directory: PathBuf,
    pub path: PathBuf,
    pub record: Value,
}

const ROLES: [&str; 3] = ["source", "normal", "access"];

impl ApkJournal {
    pub fn new(owner: &mut OwnedRun, create: bool) -> Result<ApkJournal, PyError> {
        let child = match owner.record()["children"]
            .get("apk_session")
            .and_then(Value::as_str)
        {
            Some(child) => child.to_owned(),
            None => {
                if !create {
                    return Err(session("error_run_state", "missing APK journal"));
                }
                let child = owner.store.env.uuid4();
                let mut children = owner.record()["children"]
                    .as_object()
                    .cloned()
                    .unwrap_or_default();
                children.insert("apk_session".into(), json!(child));
                owner.update_with(json!({"children": children}))?;
                child
            }
        };
        let directory = owner.root.join("sessions").join(&child);
        if create {
            fs::create_dir_all(&directory)
                .map_err(|e| pyos::os_error(&e, Call::Win, &[&directory]))?;
        }
        exact_root(&directory)?;
        let path = directory.join("apk-journal.json");
        let mut journal = ApkJournal {
            directory,
            path,
            record: Value::Null,
        };
        if !pyos::exists(&journal.path)? && create {
            let initial = json!({"schema": 1, "run_id": owner.run_id, "target": owner.target,
                                 "apks": {}, "installs": {}, "setup": null});
            journal.save(owner, &initial)?;
        }
        journal.record = journal.load(owner)?;
        Ok(journal)
    }

    /// `load()`.
    pub fn load(&self, owner: &OwnedRun) -> Result<Value, PyError> {
        let value = read(&self.path)?;
        let at_path = || session("error_run_state", shown(&self.path));
        if !has_fields(
            &value,
            &["schema", "run_id", "target", "apks", "installs", "setup"],
        ) || !is_int(&value["schema"])
            || int(&value["schema"]) != Some(1)
            || value["run_id"] != owner.run_id.as_str()
            || value["target"] != owner.target
        {
            return Err(at_path());
        }
        let (Some(apks), Some(installs)) =
            (value["apks"].as_object(), value["installs"].as_object())
        else {
            return Err(at_path());
        };
        if apks.keys().any(|k| !ROLES.contains(&k.as_str())) || installs.len() > 32 {
            return Err(at_path());
        }
        for identity in apks.values() {
            validate_apk_identity(identity)?;
        }
        if apks.contains_key("access")
            && (!apks.contains_key("normal") || apks["access"]["debuggable"] != true)
        {
            return Err(session(
                "error_run_state",
                "access APK without normal recovery",
            ));
        }
        if apks.get("normal").is_some_and(|n| n["debuggable"] == true) {
            return Err(session("error_run_state", "normal APK is debuggable"));
        }
        for item in installs.values() {
            let role = item["role"].as_str().unwrap_or_default();
            let ok = has_fields(item, &["role", "expected", "outcome"])
                && (role == "normal" || role == "access")
                && apks.get(role).is_some_and(|a| item["expected"] == *a)
                && item["outcome"]
                    .as_str()
                    .is_some_and(|o| ["intent", "verified", "attention"].contains(&o));
            // `item["expected"] != value["apks"].get(role)`: a missing role compares with None.
            let ok = ok
                || (has_fields(item, &["role", "expected", "outcome"])
                    && (role == "normal" || role == "access")
                    && !apks.contains_key(role)
                    && item["expected"].is_null()
                    && item["outcome"]
                        .as_str()
                        .is_some_and(|o| ["intent", "verified", "attention"].contains(&o)));
            if !ok {
                return Err(session("error_run_state", "APK install intent"));
            }
        }
        let setup = &value["setup"];
        if !setup.is_null() {
            let consent = setup.get("consent").and_then(Value::as_str);
            let approval = consent
                .and_then(|c| owner.record()["consents"].get(c))
                .cloned();
            let consent_error = || session("error_run_state", "first setup consent");
            let apk = |role: &str| apks.get(role).cloned().unwrap_or(Value::Null);
            let Some(approval) = approval.filter(|_| {
                has_fields(
                    setup,
                    &["consent", "source", "normal", "consequence", "phase"],
                )
            }) else {
                return Err(consent_error());
            };
            let ok = apks.contains_key("source")
                && apks.contains_key("normal")
                && is_uuid(&setup["consent"])
                && setup["source"] == apk("source")
                && setup["normal"] == apk("normal")
                && setup["consequence"] == "delete_local_game_data_scan_login"
                && setup["phase"].as_str().is_some_and(|p| {
                    [
                        "prepared",
                        "uninstall_intent",
                        "install_intent",
                        "waiting_update",
                        "ready",
                    ]
                    .contains(&p)
                })
                && has_fields(
                    &approval,
                    &[
                        "id",
                        "source",
                        "normal",
                        "consequence",
                        "approved_at",
                        "plan_digest",
                        "consumed",
                    ],
                )
                && approval["id"] == setup["consent"]
                && approval["source"] == setup["source"]
                && approval["normal"] == setup["normal"]
                && approval["consequence"] == setup["consequence"];
            if !ok {
                return Err(consent_error());
            }
            let digest = identity_key(
                &json!({"source": setup["source"], "normal": setup["normal"],
                                              "consequence": setup["consequence"]}),
            )?;
            if approval["plan_digest"] != digest.as_str()
                || !approval["consumed"].as_str().is_some_and(|c| {
                    ["approved", "uninstall_intent", "normal_verified"].contains(&c)
                })
            {
                return Err(consent_error());
            }
            match approval["approved_at"].as_str().map(iso_has_timezone) {
                Some(Ok(true)) => {}
                _ => return Err(session("error_run_state", "approval timestamp")),
            }
            if setup["phase"] != "prepared" {
                let key = format!(
                    "uninstall_{}",
                    setup["consent"].as_str().unwrap_or_default()
                );
                let attempt = &owner.record()["retry"][key.as_str()];
                if approval["consumed"] == "approved"
                    || !attempt.is_object()
                    || attempt["attempts"] != 1
                {
                    return Err(session(
                        "error_run_state",
                        "missing consumed uninstall scope",
                    ));
                }
            }
        }
        Ok(value)
    }

    /// `save(value)`.
    pub fn save(&mut self, owner: &OwnedRun, value: &Value) -> Result<(), PyError> {
        write(owner.store.env.as_ref(), &self.path, value)?;
        self.record = self.load(owner)?;
        Ok(())
    }

    /// `update(**changes)`.
    pub fn update(
        &mut self,
        owner: &OwnedRun,
        changes: &Map<String, Value>,
    ) -> Result<(), PyError> {
        let current = self.load(owner)?;
        if let Some(apks) = changes.get("apks").and_then(Value::as_object) {
            for (role, identity) in apks {
                validate_apk_identity(identity)?;
                if current["apks"].get(role).is_some_and(|c| c != identity) {
                    return Err(session("error_run_state", "immutable APK identity changed"));
                }
                run_artifacts::sync_file(&self.apk(role)?)?;
            }
        }
        let mut next = current;
        for (key, value) in changes {
            next[key.as_str()] = value.clone();
        }
        self.save(owner, &next)
    }

    /// `apk(role)`.
    pub fn apk(&self, role: &str) -> Result<PathBuf, PyError> {
        if !ROLES.contains(&role) {
            return Err(session("error_run_state", role));
        }
        let path = self.directory.join(format!("{role}.apk"));
        exact_root(path.parent().unwrap_or(&path))?;
        let info = match fs::symlink_metadata(&path) {
            Ok(info) => info,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(path),
            Err(error) => return Err(pyos::os_error(&error, Call::Win, &[&path])),
        };
        let links = run_artifacts::link_count(&path)
            .map_err(|e| pyos::os_error(&e, Call::Win, &[&path]))?;
        if info.file_type().is_symlink() || !info.is_file() || links != 1 || reparse(&info) {
            return Err(session("error_run_state", shown(&path)));
        }
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discard_missing_runs_keeps_existing_roots_and_unblocks_discover() {
        let base = std::env::temp_dir().join(format!("hokace-discard-{}", SystemEnv.uuid4()));
        fs::create_dir(&base).unwrap();
        let store = Arc::new(RunStore::new(&base.join("state"), Arc::new(SystemEnv)).unwrap());
        let work = base.join("work");
        let missing = base.join("missing-work");
        fs::create_dir(&work).unwrap();
        fs::create_dir(&missing).unwrap();

        let mut owner = OwnedRun::new(
            &store,
            &work,
            &json!({"serial": "PHONE-1", "android_user": 0, "package": PACKAGE}),
            None,
        )
        .unwrap();
        owner.authorize("translate", "en").unwrap();
        drop(owner);

        let mut other = OwnedRun::new(
            &store,
            &missing,
            &json!({"serial": "PHONE-2", "android_user": 0, "package": PACKAGE}),
            None,
        )
        .unwrap();
        other.authorize("translate", "en").unwrap();
        drop(other);

        let work_root = shown(&exact_root(&work).unwrap());
        let missing_root = shown(&exact_root(&missing).unwrap());
        fs::remove_dir_all(&missing).unwrap();

        let error = store.discover(Some(&work)).unwrap_err();
        assert_eq!(error.class, "SessionError");
        assert!(
            error.message.starts_with("error_run_missing:"),
            "unexpected error message: {}",
            error.message
        );

        let removed = store.discard_missing_runs().unwrap();
        assert_eq!(removed, vec![missing_root]);
        assert!(store.discard_missing_runs().unwrap().is_empty());

        let pending = store.discover(Some(&work)).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0]["root"], work_root);

        fs::remove_dir_all(&base).unwrap();
    }
}
