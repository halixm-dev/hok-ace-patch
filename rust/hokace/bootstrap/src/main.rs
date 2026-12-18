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
use std::time::{SystemTime, UNIX_EPOCH};

const BUNDLE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/bundle.zip"));
const VERSION: &str = env!("HOKACE_BUNDLE_VERSION");
const ROOT_DIR: &str = "HOK ACE Language Patcher";
const RUNNER: &str = "hokace_patcher.exe";
const BUNDLE_MARKER: &str = "bundle.fingerprint";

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

    let args: Vec<OsString> = env::args_os().skip(1).collect();
    if args.iter().any(|arg| arg == "--hokace-extract-only") {
        println!("{}", runner.display());
        return Ok(ExitCode::SUCCESS);
    }

    let status = Command::new(&runner)
        .args(args)
        .current_dir(&app_dir)
        .status()?;
    Ok(ExitCode::from(status.code().unwrap_or(1) as u8))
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

#[cfg(test)]
mod tests {
    use super::fnv1a;

    #[test]
    fn fnv1a_matches_known_value() {
        assert_eq!(fnv1a(b"hello"), 0xa430d84680aabd0b);
    }
}
