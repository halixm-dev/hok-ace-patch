//! Clear incomplete Android checkpoint products under coordinator ownership.

use std::{fs, io, path::Path};

use serde_json::json;

use super::{DELTA, HASHES, METRICS, STAGE, owned_attempt, refusal};
use crate::pyos::{self, Call};
use crate::run_artifacts::{self as artifacts, RECEIPT_NAME};
use crate::scan::PyError;

const BUILD_OWNER: &str = "build-owner.json";
const BUILD_DIRECTORIES: [&str; 4] = ["game", "out", "work", "pristine"];
const BUILD_FILES: [&str; 6] = [
    "normal.apk",
    "control.json",
    HASHES,
    DELTA,
    METRICS,
    "build.log",
];

fn is_link(info: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if info.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    info.is_symlink()
}

fn io_error(error: &io::Error, path: &Path) -> PyError {
    pyos::os_error(error, Call::Win, &[path])
}

fn metadata(path: &Path) -> Result<fs::Metadata, PyError> {
    fs::symlink_metadata(path).map_err(|error| io_error(&error, path))
}

fn contains_receipt(attempt: &Path) -> Result<bool, PyError> {
    let mut directories = vec![attempt.to_path_buf()];
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(&directory).map_err(|error| io_error(&error, &directory))? {
            let entry = entry.map_err(|error| io_error(&error, &directory))?;
            let name = entry.file_name();
            if name == RECEIPT_NAME
                || cfg!(windows) && name.to_string_lossy().eq_ignore_ascii_case(RECEIPT_NAME)
            {
                return Ok(true);
            }
            let path = entry.path();
            let info = metadata(&path)?;
            if info.is_dir() && !is_link(&info) {
                directories.push(path);
            }
        }
    }
    Ok(false)
}

fn remove_tree(path: &Path) -> Result<(), PyError> {
    fs::remove_dir_all(path).map_err(|error| io_error(&error, path))
}

/// Reset legacy build products only when the build owner matches the supplied directory.
pub fn clear_build(session: &Path) -> Result<(), PyError> {
    if pyos::lexists(&session.join(RECEIPT_NAME))? {
        return Err(refusal("A published build cannot be reset"));
    }
    let output = session.join("out");
    if pyos::lexists(&output)? {
        let info = metadata(&output)?;
        if !is_link(&info) && info.is_dir() && pyos::lexists(&output.join(RECEIPT_NAME))? {
            return Err(refusal("A published build cannot be reset"));
        }
    }
    let owner = session.join(BUILD_OWNER);
    if !pyos::lexists(&owner)? {
        return Err(refusal("No build ownership to reset"));
    }
    if artifacts::read_record(&owner)?
        != json!({"schema": 1, "session": pyos::path_value(session), "kind": "bridge-build"})
    {
        return Err(refusal("Build ownership differs"));
    }

    let directories = BUILD_DIRECTORIES.map(|name| session.join(name));
    for path in &directories {
        if pyos::lexists(path)? && is_link(&metadata(path)?) {
            return Err(refusal("Refusing a linked build directory"));
        }
    }
    for path in &directories {
        if pyos::exists(path)? {
            remove_tree(path)?;
        }
    }
    for name in BUILD_FILES {
        let path = session.join(name);
        if pyos::lexists(&path)? {
            pyos::unlink(&path)?;
        }
    }
    pyos::unlink(&owner)
}

fn clear_scratch(scratch: &Path, session: &Path) -> Result<(), PyError> {
    let info = metadata(scratch)?;
    if !info.is_dir() || is_link(&info) {
        return Err(refusal("Refusing a linked build directory"));
    }
    if pyos::lexists(&scratch.join(BUILD_OWNER))? {
        clear_build(scratch)?;
    }
    let mut snapshot = None;
    for entry in fs::read_dir(scratch).map_err(|error| io_error(&error, scratch))? {
        let entry = entry.map_err(|error| io_error(&error, scratch))?;
        if entry.file_name() != "snapshot" {
            return Err(refusal(
                "Build scratch without ownership holds unexpected files",
            ));
        }
        snapshot = Some(entry.path());
    }
    if let Some(link) = snapshot {
        let unexpected =
            || refusal("Build scratch without ownership holds an unexpected snapshot link");
        if !metadata(&link)?.is_symlink() {
            return Err(unexpected());
        }
        let destination = fs::read_link(&link).map_err(|error| io_error(&error, &link))?;
        let destination = destination.to_str().ok_or_else(unexpected)?;
        #[cfg(windows)]
        let destination = destination.strip_prefix(r"\\?\").unwrap_or(destination);
        if session.join("snapshot").to_str() != Some(destination) {
            return Err(unexpected());
        }
        // A Windows directory symlink is removed with RemoveDirectory, without opening its target.
        #[cfg(windows)]
        fs::remove_dir(&link).map_err(|error| io_error(&error, &link))?;
        #[cfg(not(windows))]
        pyos::unlink(&link)?;
    }
    fs::remove_dir(scratch).map_err(|error| io_error(&error, scratch))
}

/// Retain the attempt owner and any receipt, even a damaged receipt.
pub fn reset_attempt(
    session: &Path,
    run_id: &str,
    attempt_id: &str,
    stage: &str,
) -> Result<(), PyError> {
    if !matches!(stage, "snapshot" | STAGE) {
        return Err(artifacts::artifact("Unsupported reset stage"));
    }
    let attempt = owned_attempt(session, attempt_id, run_id, stage)?;
    if contains_receipt(&attempt)? {
        return Err(refusal("Published or damaged checkpoints must be retained"));
    }
    if stage == STAGE {
        let scratch = attempt.join("scratch");
        if pyos::lexists(&scratch)? {
            clear_scratch(&scratch, session)?;
        }
    }
    let target = attempt.join(if stage == STAGE { "result" } else { "snapshot" });
    if pyos::exists(&target)? {
        artifacts::tree_manifest(&target, &[])?;
        remove_tree(&target)?;
    }
    Ok(())
}
