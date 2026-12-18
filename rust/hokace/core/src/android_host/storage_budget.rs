//! Budget simultaneously live transient files, retaining room for normal-APK recovery.
//!
//! Port of `StorageBudget.kt`.

use std::fmt;
use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::{Value, json};

use crate::pyzip::ZipFile;

const MINIMUM_MARGIN: i64 = 256 * 1024 * 1024;
const GB: i64 = 1_000_000_000;
const MB: i64 = 1_000_000;
const TENTH_GB: u128 = 100_000_000;

/// The smallest free-space change `replaced_game_apks_report` counts as a released game APK.
pub const REPLACED_APK_MIN_BYTES: i64 = 100 * MB;
/// Android's default cap on the low-storage reserve an install must leave free (500 MiB).
pub const ANDROID_LOW_STORAGE_BYTES: i64 = 500 * 1024 * 1024;

/// A measured storage shortage for a run phase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageShortage {
    pub phase: String,
    pub required_bytes: i64,
    pub available_bytes: i64,
}

impl StorageShortage {
    pub fn message(&self) -> String {
        format!(
            "Insufficient storage for {}: {} bytes required, {} available; keep recovery material",
            self.phase, self.required_bytes, self.available_bytes
        )
    }

    pub fn json(&self) -> Value {
        json!({
            "phase": self.phase,
            "required_bytes": self.required_bytes,
            "available_bytes": self.available_bytes,
        })
    }

    /// A space shortage never proves file/APK consistency.
    pub fn result(&self, recovery_required: bool) -> Value {
        json!({
            "status": if recovery_required { "recovery_required" } else { "waiting" },
            "reason": "storage",
            "storage_wait": self.json(),
            "error": self.message(),
            "launch_allowed": false,
        })
    }
}

impl fmt::Display for StorageShortage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for StorageShortage {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageBudgetError {
    InvalidAllocation(String),
    ArithmeticOverflow,
    Zip(String),
    Shortage(StorageShortage),
}

impl fmt::Display for StorageBudgetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAllocation(msg) | Self::Zip(msg) => f.write_str(msg),
            Self::ArithmeticOverflow => f.write_str("Storage allocation overflow"),
            Self::Shortage(s) => fmt::Display::fmt(s, f),
        }
    }
}

impl std::error::Error for StorageBudgetError {}

fn format_tenths(tenths: u128) -> String {
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// What installing `apk` (`bytes` long) holds at once: `pm` stages the whole APK, then refuses
/// unless the installed size (the APK plus every compressed native library it extracts) still fits
/// above Android's low-storage reserve.
pub fn install_allocations(apk: &Path, bytes: i64) -> Result<[i64; 3], StorageBudgetError> {
    if bytes < 0 {
        return Err(StorageBudgetError::InvalidAllocation(
            "Invalid APK byte size".to_owned(),
        ));
    }
    let archive = ZipFile::open(apk).map_err(|e| StorageBudgetError::Zip(e.message))?;
    let mut libraries: i64 = 0;
    for member in &archive.members {
        if !member.is_dir() && member.filename.starts_with("lib/") && member.compress_type != 0 {
            let size = i64::try_from(member.file_size)
                .map_err(|_| StorageBudgetError::ArithmeticOverflow)?;
            libraries = libraries
                .checked_add(size)
                .ok_or(StorageBudgetError::ArithmeticOverflow)?;
        }
    }
    let installed = bytes
        .checked_add(libraries)
        .ok_or(StorageBudgetError::ArithmeticOverflow)?;
    Ok([bytes, installed, ANDROID_LOW_STORAGE_BYTES])
}

/// Compute total required bytes for a set of simultaneous allocations plus the safety margin
/// (`max(256 MiB, total / 20)`). Matches Kotlin's `Math.addExact` overflow semantics on `i64`.
pub fn required(allocations: &[i64]) -> Result<i64, StorageBudgetError> {
    if allocations.is_empty() || allocations.iter().any(|&a| a < 0) {
        return Err(StorageBudgetError::InvalidAllocation(
            "Invalid storage allocation".to_owned(),
        ));
    }
    let mut bytes: i64 = 0;
    for &next in allocations {
        bytes = bytes
            .checked_add(next)
            .ok_or(StorageBudgetError::ArithmeticOverflow)?;
    }
    let margin = MINIMUM_MARGIN.max(bytes / 20);
    bytes
        .checked_add(margin)
        .ok_or(StorageBudgetError::ArithmeticOverflow)
}

/// A size for people, rounded down: decimal GB from 1 GB, whole decimal MB below it, so a 38 MB
/// file never reads `"0.0 GB"`; a size under 1 MB that is not empty reads `"<1 MB"`.
pub fn free_space_label(bytes: i64) -> String {
    assert!(bytes >= 0, "free_space_label requires non-negative bytes");
    if bytes >= GB {
        let tenths = (bytes as u128) / TENTH_GB;
        format!("{} GB", format_tenths(tenths))
    } else if bytes > 0 && bytes < MB {
        "<1 MB".to_owned()
    } else {
        format!("{} MB", bytes / MB)
    }
}

fn storage_pattern() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(\d+) bytes required, (\d+) available").expect("valid regex"))
}

/// Parse the latest storage shortage line and turn it into conservative GB clearing advice.
pub fn explain_failure(message: &str, current_available: Option<i64>) -> Option<String> {
    let caps = storage_pattern().captures_iter(message).last()?;
    let needed: i64 = caps.get(1)?.as_str().parse().ok()?;
    let available: i64 = match current_available {
        Some(v) => v,
        None => caps.get(2)?.as_str().parse().ok()?,
    };
    if needed <= 0 || available < 0 {
        return None;
    }
    let need_tenths = (needed as u128).div_ceil(TENTH_GB);
    let need_gb = format_tenths(need_tenths);
    if available >= needed {
        return Some(format!(
            "Enough space now for this step.\nNeeded: {need_gb} GB free (rounded up).\nTap Try again. Keep saved recovery files."
        ));
    }
    let free_tenths = (available as u128) / TENTH_GB;
    let free_gb = format_tenths(free_tenths);
    let more_gb = format_tenths(need_tenths.saturating_sub(free_tenths));
    Some(format!(
        "Need {need_gb} GB free for this step.\nFree now: {free_gb} GB.\nClear at least {more_gb} GB more, then try again.\nKeep saved recovery files."
    ))
}

/// The progress line for a home app restart that freed `freed` bytes, or `None` when it released
/// no replaced game APK (under `REPLACED_APK_MIN_BYTES`).
pub fn replaced_game_apks_report(freed: i64) -> Option<String> {
    if freed < REPLACED_APK_MIN_BYTES {
        None
    } else {
        Some(format!(
            "Freed {} of replaced game files the home screen app held",
            free_space_label(freed)
        ))
    }
}

/// Check available space using a caller-supplied free-space probe, reclaiming once on shortage
/// and remeasuring the same budget afterwards.
pub fn require_available_with<F, R>(
    mut available_bytes: F,
    phase: &str,
    allocations: &[i64],
    reclaim: Option<R>,
) -> Result<Value, StorageBudgetError>
where
    F: FnMut() -> i64,
    R: FnOnce(),
{
    let bytes = required(allocations)?;
    let mut available = available_bytes();
    if available < bytes
        && let Some(reclaim_fn) = reclaim
    {
        reclaim_fn();
        available = available_bytes();
    }
    if available < bytes {
        return Err(StorageBudgetError::Shortage(StorageShortage {
            phase: phase.to_owned(),
            required_bytes: bytes,
            available_bytes: available,
        }));
    }
    Ok(json!({
        "phase": phase,
        "required_bytes": bytes,
        "available_bytes": available,
    }))
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    use flate2::Compression;
    use flate2::write::DeflateEncoder;

    use super::*;

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFF_u32;
        for &byte in data {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    fn write_test_zip(path: &Path, entries: &[(&str, usize, bool)]) {
        let mut buf = Vec::new();
        let mut central = Vec::new();
        for &(name, size, stored) in entries {
            let raw = vec![0u8; size];
            let crc = crc32(&raw);
            let (method, compressed) = if stored {
                (0u16, raw.clone())
            } else {
                let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
                enc.write_all(&raw).expect("deflate");
                (8u16, enc.finish().expect("finish deflate"))
            };
            let offset = buf.len() as u32;
            let name_bytes = name.as_bytes();
            // Local file header
            buf.extend_from_slice(&0x0403_4B50_u32.to_le_bytes());
            buf.extend_from_slice(&20u16.to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes());
            buf.extend_from_slice(&method.to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes());
            buf.extend_from_slice(&crc.to_le_bytes());
            buf.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
            buf.extend_from_slice(&(raw.len() as u32).to_le_bytes());
            buf.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes());
            buf.extend_from_slice(name_bytes);
            buf.extend_from_slice(&compressed);

            // Central directory header
            central.extend_from_slice(&0x0201_4B50_u32.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&method.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
            central.extend_from_slice(&(raw.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name_bytes);
        }
        let cd_offset = buf.len() as u32;
        let cd_size = central.len() as u32;
        buf.extend_from_slice(&central);
        // EOCD
        buf.extend_from_slice(&0x0605_4B50_u32.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        buf.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        buf.extend_from_slice(&cd_size.to_le_bytes());
        buf.extend_from_slice(&cd_offset.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());

        let mut file = File::create(path).expect("create test zip");
        file.write_all(&buf).expect("write test zip");
    }

    #[test]
    fn counts_the_staged_copy_the_extracted_libraries_and_the_reserve() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("install-space-{}-{nanos}.apk", std::process::id()));
        write_test_zip(
            &path,
            &[
                ("classes.dex", 5_000, false),
                ("lib/arm64-v8a/libunity.so", 70_000, false),
                ("lib/arm64-v8a/libil2cpp.so", 30_000, false),
                ("lib/arm64-v8a/libstored.so", 9_000, true),
                ("assets/lib/fake.so", 4_000, false),
            ],
        );
        let bytes = fs::metadata(&path).expect("metadata").len() as i64;
        let allocs = install_allocations(&path, bytes).expect("install allocations");
        let _ = fs::remove_file(&path);
        assert_eq!(allocs, [bytes, bytes + 100_000, 500 * 1024 * 1024]);
    }

    #[test]
    fn under_one_gigabyte_reads_in_whole_megabytes() {
        assert_eq!(free_space_label(37_896_229), "37 MB");
        assert_eq!(free_space_label(999_999_999), "999 MB");
        assert_eq!(free_space_label(1_000_000), "1 MB");
        assert_eq!(free_space_label(1), "<1 MB");
        assert_eq!(free_space_label(0), "0 MB");
    }

    #[test]
    fn from_one_gigabyte_reads_in_decimal_gigabytes_rounded_down() {
        assert_eq!(free_space_label(1_000_000_000), "1.0 GB");
        assert_eq!(free_space_label(2_499_999_999), "2.4 GB");
    }

    #[test]
    fn a_home_app_restart_reports_only_a_released_game_apk() {
        assert_eq!(replaced_game_apks_report(0), None);
        assert_eq!(replaced_game_apks_report(37_000_000), None);
        assert_eq!(replaced_game_apks_report(REPLACED_APK_MIN_BYTES - 1), None);
        assert_eq!(
            replaced_game_apks_report(2_400_000_000).as_deref(),
            Some("Freed 2.4 GB of replaced game files the home screen app held")
        );
    }

    #[test]
    fn required_rounds_up_and_clearing_advice_matches_shown_numbers() {
        let error = "Insufficient storage for APK preparation: 8511854056 bytes required, 5987654321 available; keep recovery material";
        assert_eq!(
            explain_failure(error, None).as_deref(),
            Some(
                "Need 8.6 GB free for this step.\nFree now: 5.9 GB.\nClear at least 2.7 GB more, then try again.\nKeep saved recovery files."
            )
        );
    }

    #[test]
    fn tiny_shortage_is_never_displayed_as_zero() {
        let text = explain_failure("1000000001 bytes required, 1000000000 available", None)
            .expect("explained");
        assert!(text.contains("Need 1.1 GB"));
        assert!(text.contains("0.1 GB more"));
    }

    #[test]
    fn freed_space_uses_current_available_and_stops_asking_for_more() {
        let error = "2000000000 bytes required, 1000000000 available";
        assert!(
            explain_failure(error, Some(2_000_000_000))
                .expect("enough")
                .starts_with("Enough space now")
        );
        assert!(
            explain_failure(error, Some(0))
                .expect("need more")
                .contains("2.0 GB more")
        );
    }

    #[test]
    fn unknown_or_invalid_amounts_are_not_invented() {
        assert_eq!(explain_failure("INSTALL_FAILED_INSUFFICIENT_STORAGE", None), None);
        assert_eq!(
            explain_failure("9999999999999999999999 bytes required, 0 available", None),
            None
        );
        assert_eq!(explain_failure("0 bytes required, 0 available", None), None);
        assert_eq!(
            explain_failure("100 bytes required, 0 available", Some(-1)),
            None
        );
    }

    #[test]
    fn latest_recovery_shortage_wins_and_huge_budgets_do_not_overflow() {
        assert!(
            explain_failure(
                "9000000000 bytes required, 0 available; recovery stopped: 3000000000 bytes required, 1000000000 available",
                None
            )
            .expect("explained")
            .starts_with("Need 3.0 GB")
        );
        assert!(
            explain_failure(&format!("{} bytes required, 0 available", i64::MAX), None)
                .expect("huge")
                .contains("GB more")
        );
        assert_eq!(
            required(&[i64::MAX, 1]),
            Err(StorageBudgetError::ArithmeticOverflow)
        );
    }

    #[test]
    fn a_shortage_cannot_turn_unresolved_recovery_into_safe_waiting() {
        let shortage = StorageShortage {
            phase: "normal restore".to_owned(),
            required_bytes: 2_000_000_000,
            available_bytes: 1_000_000_000,
        };
        assert_eq!(shortage.result(true)["status"], "recovery_required");
        assert_eq!(shortage.result(false)["status"], "waiting");
        assert_eq!(shortage.result(true)["launch_allowed"], false);
    }

    #[test]
    fn require_available_reclaims_once_and_refuses_if_still_short() {
        let free = std::cell::Cell::new(100_000_000_i64);
        let mut reclaimed = 0;
        let err = require_available_with(
            || free.get(),
            "forced refusal",
            &[1_000_000_000],
            Some(|| {
                reclaimed += 1;
                free.set(200_000_000);
            }),
        )
        .unwrap_err();
        assert_eq!(reclaimed, 1);
        let msg = err.to_string();
        let explained = explain_failure(&msg, Some(1_000_000_000)).expect("explained");
        assert!(explained.contains("GB free for this step"));
        assert!(explained.contains("Free now: 1.0 GB"));
        assert!(explained.contains("Keep saved recovery files"));
    }
}
