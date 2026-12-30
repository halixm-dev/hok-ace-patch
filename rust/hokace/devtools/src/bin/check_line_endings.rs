//! Report files whose line endings are mixed.
//!
//! A file counts as mixed when it contains at least one CRLF sequence and at least one bare LF (a
//! newline not preceded by CR). A pre-commit hook can pass the staged path list; with no arguments
//! every tracked file is scanned. Exits 0 when clean, 1 when any path is mixed.
//!
//! This repo is checked out with `core.autocrlf=true` on Windows, so most working-copy files are CRLF
//! while some are LF. Mixing happens when an editor writes LF lines into a CRLF file.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const SKIP_SUFFIXES: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "ico", "icns", "bmp", "zip", "gz", "apk", "exe", "dll",
    "so", "dylib", "a", "o", "rlib", "db", "bin", "luac", "pyc", "class", "jar", "woff", "woff2",
    "ttf", "otf", "pdf", "mp3", "mp4", "wav", "ogg", "aidl",
];

fn tracked_files() -> Result<Vec<PathBuf>, String> {
    let output = Command::new("git")
        .args(["ls-files", "-z"])
        .output()
        .map_err(|error| format!("could not run git: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "git ls-files failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let names = String::from_utf8(output.stdout).map_err(|error| error.to_string())?;
    Ok(names
        .split('\0')
        .filter(|name| !name.is_empty())
        .map(PathBuf::from)
        .collect())
}

fn skipped(path: &Path) -> bool {
    path.extension()
        .and_then(|suffix| suffix.to_str())
        .is_some_and(|suffix| SKIP_SUFFIXES.contains(&suffix.to_lowercase().as_str()))
}

fn is_mixed(data: &[u8]) -> bool {
    if data[..data.len().min(8192)].contains(&0) {
        return false;
    }
    let (mut crlf, mut lf) = (false, false);
    for (at, _) in data.iter().enumerate().filter(|(_, byte)| **byte == b'\n') {
        if at > 0 && data[at - 1] == b'\r' {
            crlf = true;
        } else {
            lf = true;
        }
    }
    crlf && lf
}

fn main() -> ExitCode {
    let mut paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if paths.is_empty() {
        paths = match tracked_files() {
            Ok(paths) => paths,
            Err(error) => {
                eprintln!("{error}");
                return ExitCode::FAILURE;
            }
        };
    }
    let mut clean = true;
    for path in paths.iter().filter(|path| !skipped(path)) {
        if fs::read(path).is_ok_and(|data| is_mixed(&data)) {
            eprintln!("mixed line endings: {}", path.display());
            clean = false;
        }
    }
    if clean {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_with_both_endings_are_mixed() {
        assert!(is_mixed(b"a\r\nb\n"));
        assert!(is_mixed(b"\na\r\n"));
        assert!(!is_mixed(b"a\r\nb\r\n"));
        assert!(!is_mixed(b"a\nb\n"));
        assert!(!is_mixed(b"a\rb\n"));
        assert!(!is_mixed(b""));
    }

    #[test]
    fn binary_files_are_ignored() {
        assert!(!is_mixed(b"\0a\r\nb\n"));
        assert!(skipped(Path::new("art/Logo.PNG")));
        assert!(!skipped(Path::new("src/main.rs")));
    }
}
