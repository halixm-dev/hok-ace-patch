//! Platform-independent decisions for the PC patcher.

pub mod engine;
pub mod job;
#[cfg(windows)]
pub mod windows_host;
pub mod workflow;

pub use job::{
    PC_MIN_FREE_GAME_CROSS_DRIVE_BYTES, PC_MIN_FREE_SAME_DRIVE_BYTES,
    PC_MIN_FREE_WORK_CROSS_DRIVE_BYTES,
};

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use crate::scan::{PyError, PyErrorDetail};
use sha2::{Digest, Sha256};

/// Key shared by the engine receipt directory and the per-install catalog.
pub fn game_id(resolved_path: &str) -> String {
    let digest = Sha256::digest(crate::pyos::casefold(resolved_path).as_bytes());
    digest[..12]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Read path strings from the launcher's small configuration files.
/// A JSON document outside serde's accepted syntax goes to the reference reader.
pub fn launcher_config_values(folder: &Path) -> Option<Vec<String>> {
    launcher_config_values_impl(folder, true)
}

fn launcher_config_values_impl(
    folder: &Path,
    reference_on_invalid_json: bool,
) -> Option<Vec<String>> {
    static PATHS: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"[A-Za-z]:[\\/][^"<>\r\n]+"#).expect("valid launcher path pattern")
    });
    const LIMIT: u64 = 2 * 1024 * 1024;
    let Ok(entries) = fs::read_dir(folder) else {
        return Some(Vec::new());
    };
    let Ok(mut files) = entries
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<std::io::Result<Vec<_>>>()
    else {
        return Some(Vec::new());
    };
    let top_level = files.len();
    for index in 0..top_level {
        let path = &files[index];
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if !name.chars().next().is_some_and(crate::pystr::is_digit)
            && !matches!(crate::pyos::casefold(&name).as_str(), "config" | "configs")
        {
            continue;
        }
        match crate::pyos::is_dir(path) {
            Ok(true) => {
                let Ok(children) = fs::read_dir(path).and_then(|entries| {
                    entries
                        .map(|entry| entry.map(|entry| entry.path()))
                        .collect::<std::io::Result<Vec<_>>>()
                }) else {
                    return Some(Vec::new());
                };
                files.extend(children);
            }
            Ok(false) => {}
            Err(_) => return Some(Vec::new()),
        }
    }
    let mut values = Vec::new();
    for path in files {
        let suffix = crate::pyos::casefold(&path.extension().unwrap_or_default().to_string_lossy());
        if !matches!(suffix.as_str(), "json" | "ini" | "conf" | "xml") {
            continue;
        }
        let name = crate::pyos::casefold(&path.file_name().unwrap_or_default().to_string_lossy());
        if ["filelist", "account", "login", "token"]
            .iter()
            .any(|word| name.contains(word))
        {
            continue;
        }
        if !fs::metadata(&path).is_ok_and(|meta| meta.is_file() && meta.len() <= LIMIT) {
            continue;
        }
        let mut bytes = Vec::new();
        if fs::File::open(&path)
            .and_then(|file| file.take(LIMIT + 1).read_to_end(&mut bytes))
            .is_err()
            || bytes.len() as u64 > LIMIT
        {
            continue;
        }
        let Ok(text) = std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))
        else {
            continue;
        };
        if suffix == "json" {
            let document: serde_json::Value = match serde_json::from_str(text) {
                Ok(document) => document,
                Err(_) if reference_on_invalid_json => return None,
                Err(_) => continue,
            };
            let mut pending = vec![&document];
            while let Some(value) = pending.pop() {
                match value {
                    serde_json::Value::Object(map) => pending.extend(map.values()),
                    serde_json::Value::Array(items) => pending.extend(items),
                    serde_json::Value::String(text) => values.push(text.clone()),
                    _ => {}
                }
            }
        } else {
            values.extend(PATHS.find_iter(text).map(|found| found.as_str().to_owned()));
        }
    }
    Some(values)
}

/// Resolve a selected game folder or its executable after expanding the user's home path.
pub fn resolve_game_root(selected: &Path) -> Result<Option<PathBuf>, PyError> {
    let root = if selected
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("wxq.exe"))
    {
        selected
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
    } else {
        selected
    };
    if crate::pyos::is_file(&root.join("WXQ.exe"))?
        && crate::pyos::is_dir(&root.join("WXQ_Data/Package/builtin"))?
    {
        let absolute = std::path::absolute(root).map_err(|error| PyError::os(&error, root))?;
        Ok(Some(crate::pyos::resolve(&absolute)))
    } else {
        Ok(None)
    }
}

/// Find game roots under launcher configuration candidates, then installation records.
/// The host supplies the explicit candidates. No drive enumeration is performed.
pub fn discover_game_roots(
    candidates: impl IntoIterator<Item = PathBuf>,
) -> Result<Vec<PathBuf>, PyError> {
    let mut roots = Vec::new();
    let mut seen = HashSet::new();
    for candidate in candidates {
        for suffix in ["", "WXQ", "Game/WXQ", "Games/WXQ"] {
            let path = candidate.join(suffix);
            if let Some(root) = resolve_game_root(&path)?
                && seen.insert(crate::pyos::casefold(&root.to_string_lossy()))
            {
                roots.push(root);
            }
        }
    }
    Ok(roots)
}

/// Publish a serialized PC state or job response in one rename.
pub fn write_json(path: &Path, text: &str) -> Result<(), PyError> {
    let parent = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(|error| PyError::os(&error, parent))?;
    let temporary = parent.join(format!(".pc-state-{}.tmp", crate::pyos::random_hex()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| PyError::os(&error, &temporary))?;
    let written = file.write_all(&crate::pyos::text_bytes(text));
    drop(file);
    let result = written
        .map_err(|error| PyError::os(&error, &temporary))
        .and_then(|()| crate::pyos::replace(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

/// Return whether the reference parser is needed, and the text of a supported state if present.
pub fn read_state(path: &Path) -> (bool, Option<String>) {
    let Ok(text) = fs::read_to_string(path) else {
        return (false, None);
    };
    let Ok(state) = serde_json::from_str::<serde_json::Value>(&text) else {
        return (true, None);
    };
    let supported = state
        .get("schema")
        .is_some_and(|schema| schema.as_bool() == Some(true) || schema.as_f64() == Some(1.0));
    (false, supported.then_some(text))
}

/// Read completed installs since the most recent completed restore.
/// Return `None` when a receipt requires the Python reference parser.
pub fn install_receipts(folder: &Path) -> Result<Option<Vec<String>>, PyError> {
    read_install_receipts(folder, |_, text, _| text, true)
}

/// Read completed install receipts with their receipt folders, oldest first.
pub(crate) fn read_install_receipt_folders(
    folder: &Path,
) -> Result<Vec<(PathBuf, serde_json::Value)>, PyError> {
    Ok(
        read_install_receipts(folder, |dir, _, value| (dir.to_path_buf(), value), false)?
            .unwrap_or_default(),
    )
}

fn read_install_receipts<T>(
    folder: &Path,
    entry: impl Fn(&Path, String, serde_json::Value) -> T,
    reference_fallback: bool,
) -> Result<Option<Vec<T>>, PyError> {
    if !crate::pyos::is_dir(folder)? {
        return Ok(Some(Vec::new()));
    }
    let mut paths = crate::pyos::glob_children(folder, "receipt.json");
    if cfg!(windows) {
        paths.sort_by_cached_key(|path| path.to_string_lossy().to_lowercase());
    } else {
        paths.sort();
    }
    let mut installed = Vec::new();
    for path in paths {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let receipt: serde_json::Value = match serde_json::from_str(&text) {
            Ok(receipt) if serde_json::Value::is_object(&receipt) => receipt,
            _ if reference_fallback => return Ok(None),
            Err(_) => continue,
            Ok(receipt) => {
                return Err(PyError::new(
                    "AttributeError",
                    format!(
                        "'{}' object has no attribute 'get'",
                        crate::pyos::type_name(&receipt)
                    ),
                ));
            }
        };
        if receipt.get("state").and_then(serde_json::Value::as_str) != Some("complete") {
            continue;
        }
        match receipt.get("action").and_then(serde_json::Value::as_str) {
            Some("restore") => installed.clear(),
            Some("install") => installed.push(entry(
                path.parent().unwrap_or(folder),
                text,
                receipt,
            )),
            _ => {}
        }
    }
    Ok(Some(installed))
}

/// Hash a recorded game file. An absent file has no digest.
pub fn file_digest(path: &Path) -> Result<Option<String>, PyError> {
    match crate::pyos::sha256_file(path) {
        Ok(digest) => Ok(Some(digest)),
        Err(error) if error.class == "FileNotFoundError" => Ok(None),
        Err(error) => Err(error),
    }
}

/// Read `launcherExePath` from `<game>/launcherConfig.json` when it is non-empty and exists on disk.
pub fn read_launcher_exe_path(game: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(game.join("launcherConfig.json")).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let raw = value.get("launcherExePath")?.as_str()?.trim();
    if raw.is_empty() {
        return None;
    }
    let path = PathBuf::from(raw);
    path.is_file().then_some(path)
}

fn builtin_package_id(relative: &str) -> Option<&str> {
    let normalized = relative.trim_start_matches(['/', '\\']);
    let mut parts = normalized.split(['/', '\\']);
    let p0 = parts.next()?;
    let p1 = parts.next()?;
    let p2 = parts.next()?;
    let pkg = parts.next()?;
    let _file = parts.next()?;
    if crate::pyos::casefold(p0) == "wxq_data"
        && crate::pyos::casefold(p1) == "package"
        && crate::pyos::casefold(p2) == "builtin"
        && crate::pyos::is_ascii_decimal(pkg)
    {
        Some(pkg)
    } else {
        None
    }
}

/// Return sorted unique decimal package IDs listed in `LocalFileList.json` under
/// `WXQ_Data/Package/builtin/<pkg>/...` whose file is missing on disk.
pub fn missing_listed_packages(game: &Path) -> Result<Vec<String>, PyError> {
    let list_path = game.join(crate::launcher::LOCAL_FILE_LIST);
    if !crate::pyos::is_file(&list_path)? {
        return Ok(Vec::new());
    }
    let entries = crate::launcher::load_entries(&list_path)?;
    let mut missing = HashSet::new();
    for entry in &entries {
        let file = crate::launcher::entry_file(entry);
        let Some(pkg) = builtin_package_id(file) else {
            continue;
        };
        let normalized = file.replace('\\', "/");
        let relative = normalized.trim_start_matches('/');
        let path = crate::transaction::safe_path(
            game,
            &serde_json::Value::String(relative.to_owned()),
        )?;
        if !crate::pyos::is_file(&path)? {
            missing.insert(pkg.to_owned());
        }
    }
    let mut out: Vec<String> = missing.into_iter().collect();
    out.sort_by_key(|name| crate::pristine_delta::decimal_key(name));
    Ok(out)
}

/// Return sorted unique decimal package IDs listed in `LocalFileList.json` under
/// `WXQ_Data/Package/builtin/<pkg>/...` whose on-disk size differs from the listed size.
pub fn mismatched_size_packages(game: &Path) -> Result<Vec<String>, PyError> {
    let list_path = game.join(crate::launcher::LOCAL_FILE_LIST);
    if !crate::pyos::is_file(&list_path)? {
        return Ok(Vec::new());
    }
    let entries = crate::launcher::load_entries(&list_path)?;
    let mut mismatched = HashSet::new();
    for entry in &entries {
        let file = crate::launcher::entry_file(entry);
        let Some(pkg) = builtin_package_id(file) else {
            continue;
        };
        let normalized = file.replace('\\', "/");
        let relative = normalized.trim_start_matches('/');
        let path = crate::transaction::safe_path(
            game,
            &serde_json::Value::String(relative.to_owned()),
        )?;
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if meta.is_file()
            && !crate::launcher::same_size(&crate::launcher::entry_size(entry), meta.len())
        {
            mismatched.insert(pkg.to_owned());
        }
    }
    let mut out: Vec<String> = mismatched.into_iter().collect();
    out.sort_by_key(|name| crate::pristine_delta::decimal_key(name));
    Ok(out)
}

/// Sum on-disk file sizes of `WXQ_Data/Package/builtin/<pkg>` for each package ID in `packages`.
pub fn package_dirs_bytes(game: &Path, packages: &[String]) -> u64 {
    let builtin = game.join("WXQ_Data").join("Package").join("builtin");
    let mut total = 0u64;
    for pkg in packages {
        if !crate::pyos::is_ascii_decimal(pkg) {
            continue;
        }
        let (_, bytes) = crate::build_device_patch::tree_size(&builtin.join(pkg));
        total = total.saturating_add(bytes);
    }
    total
}

/// Detect title changes left by an older patch. Filesystem errors mean no evidence.
pub fn title_changed(path: &Path) -> Result<bool, PyError> {
    let Ok(bytes) = fs::read(path) else {
        return Ok(false);
    };
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes);
    let text = crate::axml::decode_utf8(bytes).map_err(|error| PyError {
        class: error.class,
        message: error.message,
        detail: Some(Box::new(PyErrorDetail::Utf8(bytes.to_vec()))),
    })?;
    Ok(crate::pystr::strip(&text) != "王者万象棋")
}

/// Return the distinct executable names that prevent a PC job from starting.
pub fn blocking_processes(names: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut blocking: Vec<_> = names
        .into_iter()
        .filter(|name| {
            // All letters in the matched patterns case-fold to themselves or their ASCII
            // uppercase. Preserve the untouched executable name for display and sorting.
            let folded = name.to_ascii_lowercase();
            (folded.starts_with("wxq") && folded.ends_with(".exe")) || folded == "王者万象棋.exe"
        })
        .collect();
    blocking.sort_unstable();
    blocking.dedup();
    blocking
}

/// Classify the installed state. Inspect the title only when hashes cannot identify our patch.
pub fn classify<E>(
    has_state: bool,
    has_files: bool,
    any_same: bool,
    any_changed: bool,
    title_changed: impl FnOnce() -> Result<bool, E>,
) -> Result<&'static str, E> {
    if has_files {
        if !any_changed {
            return Ok(if has_state {
                "installed"
            } else {
                "partly_installed"
            });
        }
        if any_same {
            return Ok("partly_installed");
        }
    }
    if title_changed()? {
        return Ok("foreign");
    }
    Ok(if has_files {
        "replaced_by_update"
    } else {
        "not_installed"
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consults_title_only_without_matching_files() {
        let unused =
            || -> Result<bool, ()> { panic!("matching hashes already identify our patch") };
        assert_eq!(classify(true, true, true, false, unused), Ok("installed"));
        assert_eq!(
            classify(false, true, true, false, unused),
            Ok("partly_installed")
        );
        assert_eq!(
            classify(true, true, true, true, unused),
            Ok("partly_installed")
        );
        assert_eq!(
            classify(true, true, false, true, || Ok::<_, ()>(false)),
            Ok("replaced_by_update")
        );
        assert_eq!(
            classify(false, false, false, false, || Ok::<_, ()>(false)),
            Ok("not_installed")
        );
        assert_eq!(
            classify(true, true, false, true, || Ok::<_, ()>(true)),
            Ok("foreign")
        );
        assert_eq!(
            classify(false, false, false, false, || Err("unreadable")),
            Err("unreadable")
        );
    }

    #[test]
    fn matches_game_and_launcher_only_and_preserves_display_names() {
        let names = [
            "wxq.exe",
            "WXQ-Client.EXE",
            "wxq.exe",
            "王者万象棋.ExE",
            "old-wxq.exe",
            "wxq.exe.bak",
            "王者万象棋 launcher.exe",
        ];
        assert_eq!(
            blocking_processes(names.map(str::to_owned)),
            ["WXQ-Client.EXE", "wxq.exe", "王者万象棋.ExE"]
        );
    }
}
