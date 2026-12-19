//! Single-file portable Windows bootstrap for the Flutter release.
//!
//! Flutter's Windows runner needs its DLLs, `data/`, resources, and
//! `hokace-cli.exe` beside the executable. This wrapper embeds the verified
//! portable zip, extracts it into `%LOCALAPPDATA%\HOK ACE Language Patcher\app`
//! when the bundle changes, and launches `hokace_patcher.exe`. The stable app
//! directory keeps the default `HOK ACE Patcher Data` folder across updates.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const BUNDLE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/bundle.zip"));
const VERSION: &str = env!("HOKACE_BUNDLE_VERSION");
const ROOT_DIR: &str = "HOK ACE Language Patcher";
const RUNNER: &str = "hokace_patcher.exe";
const BUNDLE_MARKER: &str = "bundle.fingerprint";
const APPLY_UPDATE_FLAG: &str = "--hokace-apply-update";
const BOOTSTRAP_EXE_ENV: &str = "HOKACE_BOOTSTRAP_EXE";
const UPDATE_WAIT_TIMEOUT: Duration = Duration::from_secs(120);
const UPDATE_POLL_INTERVAL: Duration = Duration::from_millis(250);

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            report_error(&error.to_string());
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<ExitCode, Box<dyn std::error::Error>> {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    if let Some((replacement, target)) = parse_apply_update_args(&args)? {
        apply_update_with_retry(
            &replacement,
            &target,
            UPDATE_WAIT_TIMEOUT,
            UPDATE_POLL_INTERVAL,
        )?;
        Command::new(&target).spawn()?;
        return Ok(ExitCode::SUCCESS);
    }

    if BUNDLE.is_empty() {
        return Err("this bootstrap was built without a Windows release bundle".into());
    }

    let app_root = app_root()?;
    let app_dir = app_root.join("app");
    let runner = app_dir.join(RUNNER);
    let fingerprint = format!("{VERSION}-{:016x}-{}", fnv1a(BUNDLE), BUNDLE.len());
    let marker = app_root.join(BUNDLE_MARKER);
    let current = fs::read_to_string(&marker)
        .ok()
        .map(|value| value.trim().to_owned());
    if current.as_deref() != Some(fingerprint.as_str()) || !runner.is_file() {
        extract_bundle(&app_dir)?;
        fs::create_dir_all(&app_root)?;
        fs::write(&marker, format!("{fingerprint}\n"))?;
    }

    // Arguments were already collected above before the update-helper mode check.
    if args.iter().any(|arg| arg == "--hokace-extract-only") {
        println!("{}", runner.display());
        return Ok(ExitCode::SUCCESS);
    }

    cleanup_update_helpers(&app_root);

    let status = Command::new(&runner)
        .args(args)
        .current_dir(&app_dir)
        .envs(env::current_exe().ok().map(|exe| (BOOTSTRAP_EXE_ENV, exe)))
        .status()?;
    Ok(ExitCode::from(status.code().unwrap_or(1) as u8))
}

fn cleanup_update_helpers(app_root: &Path) {
    let updates_dir = app_root.join("updates");
    let Ok(entries) = fs::read_dir(&updates_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.starts_with("update-helper-") {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn app_root() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let base = env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("USERPROFILE").map(|home| {
                PathBuf::from(home)
                    .join("AppData")
                    .join("Local")
            })
        })
        .ok_or("LOCALAPPDATA and USERPROFILE are not set")?;
    Ok(base.join(ROOT_DIR))
}

fn extract_bundle(app_dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(app_dir)?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let temp_zip = env::temp_dir().join(format!(
        "hokace-bundle-{}-{nonce}.zip",
        std::process::id()
    ));
    fs::write(&temp_zip, BUNDLE)?;

    let tar = env::var_os("SystemRoot")
        .map(|root| PathBuf::from(root).join("System32").join("tar.exe"))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from("tar.exe"));
    let result = Command::new(&tar)
        .arg("-xf")
        .arg(&temp_zip)
        .arg("-C")
        .arg(app_dir)
        .arg("--strip-components")
        .arg("1")
        .status();
    let _ = fs::remove_file(&temp_zip);
    let status = result.map_err(|error| format!("run {}: {error}", tar.display()))?;
    if !status.success() {
        return Err(format!("extracting the Windows release bundle failed ({status})").into());
    }
    if !app_dir.join(RUNNER).is_file() {
        return Err(format!("the extracted Windows release is missing {RUNNER}").into());
    }
    Ok(())
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn report_error(message: &str) {
    eprintln!("{message}");
    #[cfg(windows)]
    {
        let script = "Add-Type -AssemblyName PresentationFramework; [System.Windows.MessageBox]::Show($env:HOKACE_BOOTSTRAP_ERROR, 'HOK ACE Language Patcher') | Out-Null";
        let _ = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                script,
            ])
            .env("HOKACE_BOOTSTRAP_ERROR", message)
            .status();
    }
}

fn parse_apply_update_args(
    args: &[OsString],
) -> Result<Option<(PathBuf, PathBuf)>, Box<dyn std::error::Error>> {
    let Some(first) = args.first() else {
        return Ok(None);
    };
    if first != APPLY_UPDATE_FLAG {
        return Ok(None);
    }
    if args.len() != 3 || args[1].is_empty() || args[2].is_empty() {
        return Err("invalid --hokace-apply-update arguments".into());
    }
    Ok(Some((PathBuf::from(&args[1]), PathBuf::from(&args[2]))))
}

fn apply_update_with_retry(
    replacement: &Path,
    target: &Path,
    timeout: Duration,
    poll_interval: Duration,
) -> Result<(), Box<dyn std::error::Error>> {
    if !replacement.is_file() {
        return Err(format!("update file is missing: {}", replacement.display()).into());
    }
    let deadline = Instant::now() + timeout;
    loop {
        match fs::rename(replacement, target) {
            Ok(()) => return Ok(()),
            Err(error) => {
                if Instant::now() >= deadline {
                    return Err(format!(
                        "could not replace {} with {}: {error}",
                        target.display(),
                        replacement.display()
                    )
                    .into());
                }
                thread::sleep(poll_interval);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fnv1a;

    #[test]
    fn fnv1a_matches_known_value() {
        assert_eq!(fnv1a(b"hello"), 0xa430d84680aabd0b);
    }

    #[test]
    fn parse_apply_update_args_handles_valid_and_invalid_inputs() {
        assert!(super::parse_apply_update_args(&[]).unwrap().is_none());
        let other = vec![std::ffi::OsString::from("--hokace-extract-only")];
        assert!(super::parse_apply_update_args(&other).unwrap().is_none());

        let valid = vec![
            std::ffi::OsString::from("--hokace-apply-update"),
            std::ffi::OsString::from("C:\\temp\\new.exe"),
            std::ffi::OsString::from("C:\\app\\hok-ace-patch.exe"),
        ];
        let parsed = super::parse_apply_update_args(&valid)
            .unwrap()
            .expect("parsed pair");
        assert_eq!(parsed.0, std::path::PathBuf::from("C:\\temp\\new.exe"));
        assert_eq!(
            parsed.1,
            std::path::PathBuf::from("C:\\app\\hok-ace-patch.exe")
        );

        let missing = vec![std::ffi::OsString::from("--hokace-apply-update")];
        assert!(super::parse_apply_update_args(&missing).is_err());
    }

    #[test]
    fn apply_update_with_retry_replaces_target_and_rejects_missing_source() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "hokace-bootstrap-test-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("target.exe");
        let replacement = dir.join("replacement.tmp");
        std::fs::write(&target, b"old-version").unwrap();
        std::fs::write(&replacement, b"new-version").unwrap();

        super::apply_update_with_retry(
            &replacement,
            &target,
            std::time::Duration::from_secs(1),
            std::time::Duration::from_millis(10),
        )
        .unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new-version");
        assert!(!replacement.exists());

        let missing = dir.join("does-not-exist.tmp");
        assert!(super::apply_update_with_retry(
            &missing,
            &target,
            std::time::Duration::from_millis(50),
            std::time::Duration::from_millis(10),
        )
        .is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cleanup_update_helpers_removes_only_helper_executables() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let app_root = std::env::temp_dir().join(format!(
            "hokace-bootstrap-cleanup-{}-{nonce}",
            std::process::id()
        ));
        let updates = app_root.join("updates");
        std::fs::create_dir_all(&updates).unwrap();
        let helper = updates.join("update-helper-1-2.exe");
        let download = updates.join("download-1-2.exe.part");
        std::fs::write(&helper, b"old-helper").unwrap();
        std::fs::write(&download, b"partial-download").unwrap();

        super::cleanup_update_helpers(&app_root);

        assert!(!helper.exists());
        assert!(download.exists());

        let _ = std::fs::remove_dir_all(&app_root);
    }

    #[cfg(windows)]
    #[test]
    fn executable_embeds_app_icon_resources() {
        const RT_ICON: u32 = 3;
        const RT_GROUP_ICON: u32 = 14;
        const IDI_APP_ICON: u32 = 101;

        let exe = std::env::current_exe().expect("current test executable path");
        let bytes = std::fs::read(&exe).expect("read current test executable");
        let (type_ids, group_icon_ids) =
            pe_icon_resource_ids(&bytes).expect("parse PE resource directory");
        assert!(
            type_ids.contains(&RT_ICON),
            "expected RT_ICON (3) in PE resources, found types: {type_ids:?}"
        );
        assert!(
            type_ids.contains(&RT_GROUP_ICON),
            "expected RT_GROUP_ICON (14) in PE resources, found types: {type_ids:?}"
        );
        assert!(
            group_icon_ids.contains(&IDI_APP_ICON),
            "expected IDI_APP_ICON (101) in RT_GROUP_ICON resources, found IDs: {group_icon_ids:?}"
        );
    }

    #[cfg(windows)]
    fn pe_icon_resource_ids(bytes: &[u8]) -> Option<(Vec<u32>, Vec<u32>)> {
        let read_u16 = |offset: usize| -> Option<u16> {
            let slice = bytes.get(offset..offset + 2)?;
            Some(u16::from_le_bytes([slice[0], slice[1]]))
        };
        let read_u32 = |offset: usize| -> Option<u32> {
            let slice = bytes.get(offset..offset + 4)?;
            Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
        };

        if bytes.get(0..2) != Some(b"MZ") {
            return None;
        }
        let pe_offset = read_u32(0x3C)? as usize;
        if bytes.get(pe_offset..pe_offset + 4) != Some(b"PE\0\0") {
            return None;
        }

        let coff = pe_offset + 4;
        let num_sections = usize::from(read_u16(coff + 2)?);
        let opt_size = usize::from(read_u16(coff + 16)?);
        let opt = coff + 20;
        let data_dirs = match read_u16(opt)? {
            0x10b => opt + 96,
            0x20b => opt + 112,
            _ => return None,
        };
        if data_dirs + 24 > opt + opt_size {
            return None;
        }

        let rsrc_rva = read_u32(data_dirs + 16)?;
        let rsrc_size = read_u32(data_dirs + 20)?;
        if rsrc_rva == 0 || rsrc_size == 0 {
            return Some((Vec::new(), Vec::new()));
        }

        let sec_table = opt + opt_size;
        let mut rsrc_base = None;
        for index in 0..num_sections {
            let sec = sec_table + index * 40;
            let virt_size = read_u32(sec + 8)?;
            let virt_addr = read_u32(sec + 12)?;
            let raw_size = read_u32(sec + 16)?;
            let raw_ptr = read_u32(sec + 20)?;
            let span = virt_size.max(raw_size);
            if rsrc_rva >= virt_addr && rsrc_rva < virt_addr.saturating_add(span) {
                rsrc_base = Some((raw_ptr + (rsrc_rva - virt_addr)) as usize);
                break;
            }
        }
        let rsrc_base = rsrc_base?;

        let read_id_entries = |dir_offset: usize| -> Option<Vec<(u32, u32)>> {
            let num_named = usize::from(read_u16(dir_offset + 12)?);
            let num_id = usize::from(read_u16(dir_offset + 14)?);
            let mut entries = Vec::with_capacity(num_id);
            for idx in num_named..(num_named + num_id) {
                let entry = dir_offset + 16 + idx * 8;
                entries.push((read_u32(entry)?, read_u32(entry + 4)?));
            }
            Some(entries)
        };

        let root_entries = read_id_entries(rsrc_base)?;
        let mut type_ids = Vec::with_capacity(root_entries.len());
        let mut group_icon_ids = Vec::new();
        for (type_id, data_or_subdir) in root_entries {
            type_ids.push(type_id);
            if type_id == 14 && (data_or_subdir & 0x8000_0000) != 0 {
                let subdir = rsrc_base + (data_or_subdir & 0x7FFF_FFFF) as usize;
                for (icon_id, _) in read_id_entries(subdir)? {
                    group_icon_ids.push(icon_id);
                }
            }
        }
        Some((type_ids, group_icon_ids))
    }
}
