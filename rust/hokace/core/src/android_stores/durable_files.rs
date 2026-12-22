//! Durable atomic file operations, directory fsyncing, tree deletion, and UUID v4 generation.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::error::StoreError;

pub(crate) fn suffix_path(path: &Path, suffix: &str) -> PathBuf {
    let mut os: OsString = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

pub(crate) fn is_symlink_or_reparse(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    let reparse = {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let reparse = false;
    meta.file_type().is_symlink() || reparse
}

pub(crate) fn now_ms() -> Result<u64, StoreError> {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|err| StoreError::Io(format!("System clock error: {err}")))?;
    let ms = u64::try_from(duration.as_millis())
        .map_err(|_| StoreError::Io("System clock milliseconds overflow".into()))?;
    Ok(ms)
}

pub(crate) fn acquire_lock(
    base: &Path,
    lock_path: &Path,
    busy_message: &str,
) -> Result<File, StoreError> {
    if fs::symlink_metadata(lock_path).is_ok() {
        super::policy::safe_path(base, lock_path, false)?;
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock_path)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(StoreError::LockBusy(busy_message.into())),
        Err(TryLockError::Error(err)) => Err(err.into()),
    }
}

#[cfg(windows)]
pub(crate) fn link_count(path: &Path) -> Result<u64, StoreError> {
    use std::os::windows::fs::OpenOptionsExt;
    let file = OpenOptions::new()
        .access_mode(0)
        .custom_flags(0x0020_0000 | 0x0200_0000)
        .open(path)?;
    Ok(winapi_util::file::information(&file)?.number_of_links())
}

#[cfg(unix)]
pub(crate) fn link_count(path: &Path) -> Result<u64, StoreError> {
    use std::os::unix::fs::MetadataExt;
    Ok(fs::symlink_metadata(path)?.nlink())
}

fn reject_if_symlink(path: &Path) -> Result<(), StoreError> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if is_symlink_or_reparse(&meta) {
                return Err(StoreError::Validation(format!(
                    "Refusing to operate on symbolic link: {}",
                    path.display()
                )));
            }
            Ok(())
        }
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err.into()),
    }
}

/// Flushes directory entries to disk on Unix, and verifies `dir` is a directory on Windows.
pub fn sync_directory(dir: &Path) -> Result<(), StoreError> {
    let meta = fs::metadata(dir).map_err(|err| {
        if err.kind() == ErrorKind::NotFound {
            StoreError::Validation(format!("Missing directory: {}", dir.display()))
        } else {
            StoreError::from(err)
        }
    })?;
    if !meta.is_dir() {
        return Err(StoreError::Validation(format!(
            "Expected a directory: {}",
            dir.display()
        )));
    }
    #[cfg(unix)]
    {
        fs::File::open(dir)?.sync_all()?;
    }
    Ok(())
}

fn validate_atomic_parent(path: &Path) -> Result<PathBuf, StoreError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| {
            StoreError::Validation(format!("Missing parent directory for {}", path.display()))
        })?;
    let parent_meta = fs::symlink_metadata(parent).map_err(|err| {
        if err.kind() == ErrorKind::NotFound {
            StoreError::Validation(format!(
                "Expected a private durable directory: {}",
                parent.display()
            ))
        } else {
            StoreError::from(err)
        }
    })?;
    if is_symlink_or_reparse(&parent_meta) || !parent_meta.is_dir() {
        return Err(StoreError::Validation(format!(
            "Expected a private durable directory: {}",
            parent.display()
        )));
    }
    Ok(parent.to_path_buf())
}

fn rename_with_retry(from: &Path, to: &Path) -> Result<(), StoreError> {
    let mut delay = std::time::Duration::from_millis(5);
    for attempt in 0..20 {
        match fs::rename(from, to) {
            Ok(()) => break,
            Err(error)
                if cfg!(windows)
                    && matches!(error.raw_os_error(), Some(5 | 32))
                    && attempt < 19 =>
            {
                std::thread::sleep(delay);
                delay = (delay * 2).min(std::time::Duration::from_millis(250));
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn remove_stale_bak(bak_path: &Path) -> Result<(), StoreError> {
    match fs::symlink_metadata(bak_path) {
        Ok(meta) => {
            if is_symlink_or_reparse(&meta) {
                return Err(StoreError::Validation(format!(
                    "Refusing to remove symbolic link: {}",
                    bak_path.display()
                )));
            }
            if let Err(err) = fs::remove_file(bak_path)
                && err.kind() != ErrorKind::NotFound
            {
                return Err(err.into());
            }
        }
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => return Err(err.into()),
    }
    Ok(())
}

/// Atomically writes `bytes` to `path` via `<path>.new`, syncing file and parent directory.
///
/// Rejects missing, non-directory, or symlinked parents, as well as symlinked `path`,
/// `<path>.bak`, or `<path>.new` entries.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    let parent = validate_atomic_parent(path)?;

    let bak_path = suffix_path(path, ".bak");
    let new_path = suffix_path(path, ".new");
    reject_if_symlink(path)?;
    reject_if_symlink(&bak_path)?;
    reject_if_symlink(&new_path)?;

    let write_result = (|| -> Result<(), StoreError> {
        {
            let mut file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&new_path)?;
            file.write_all(bytes)?;
            file.sync_all()?;
        }

        rename_with_retry(&new_path, path)?;
        remove_stale_bak(&bak_path)?;
        sync_directory(&parent)?;
        Ok(())
    })();

    if write_result.is_err() {
        let _ = fs::remove_file(&new_path);
    }
    write_result
}

/// Atomically writes `bytes` to `path` and verifies byte equality via `read_committed`.
pub fn write_atomic_verified(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    write_atomic(path, bytes)?;
    let read_back = read_committed(path)?;
    if read_back != bytes {
        return Err(StoreError::Integrity(format!(
            "Read-back verification failed for {}",
            path.display()
        )));
    }
    Ok(())
}

/// Reads the last committed bytes of `path` without modifying any files.
///
/// Checks `<path>.bak` first for Android API 30 `AtomicFile` compatibility, falling back
/// to `path` if `.bak` is absent or races away. Rejects symlinks on both `.bak` and `path`.
pub fn read_committed(path: &Path) -> Result<Vec<u8>, StoreError> {
    let bak_path = suffix_path(path, ".bak");
    match fs::symlink_metadata(&bak_path) {
        Ok(meta) => {
            if is_symlink_or_reparse(&meta) {
                return Err(StoreError::Validation(format!(
                    "Refusing to read symbolic link: {}",
                    bak_path.display()
                )));
            }
            match fs::read(&bak_path) {
                Ok(bytes) => return Ok(bytes),
                Err(err) if err.kind() == ErrorKind::NotFound => {}
                Err(err) => return Err(err.into()),
            }
        }
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => return Err(err.into()),
    }

    reject_if_symlink(path)?;
    Ok(fs::read(path)?)
}

/// Creates `dir` and any missing ancestor directories, syncing each created directory and its
/// parent top-down.
pub fn create_directories(dir: &Path) -> Result<(), StoreError> {
    let mut missing = Vec::new();
    let mut current: Option<&Path> = Some(dir);
    while let Some(cur) = current {
        if cur.as_os_str().is_empty() || cur.exists() {
            break;
        }
        missing.push(cur.to_path_buf());
        current = cur.parent();
    }
    fs::create_dir_all(dir)?;
    if !dir.is_dir() {
        return Err(StoreError::Validation(format!(
            "Cannot create private durable directory: {}",
            dir.display()
        )));
    }
    for created in missing.iter().rev() {
        if let Some(parent) = created.parent()
            && !parent.as_os_str().is_empty()
        {
            sync_directory(parent)?;
        }
        sync_directory(created)?;
    }
    Ok(())
}

/// Deletes `path` recursively without following symbolic links, returning the number of bytes
/// freed from regular files with link count 1.
pub fn delete_tree(path: &Path) -> Result<u64, StoreError> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(0),
        Err(err) => return Err(err.into()),
    };

    if is_symlink_or_reparse(&meta) {
        #[cfg(windows)]
        let is_dir_link = {
            use std::os::windows::fs::MetadataExt;
            meta.file_attributes() & 0x10 != 0
        };
        #[cfg(not(windows))]
        let is_dir_link = meta.is_dir();
        if is_dir_link {
            fs::remove_dir(path)?;
        } else {
            fs::remove_file(path)?;
        }
        return Ok(0);
    }

    if meta.is_dir() {
        let mut freed = 0u64;
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            freed = freed.saturating_add(delete_tree(&entry.path())?);
        }
        fs::remove_dir(path)?;
        return Ok(freed);
    }

    #[cfg(unix)]
    let links = {
        use std::os::unix::fs::MetadataExt;
        meta.nlink()
    };
    #[cfg(not(unix))]
    let links = link_count(path)?;
    let freed = if meta.is_file() && links == 1 {
        meta.len()
    } else {
        0
    };
    match fs::remove_file(path) {
        Ok(()) => Ok(freed),
        #[cfg(windows)]
        Err(err)
            if err.kind() == ErrorKind::PermissionDenied
                && links == 1
                && meta.permissions().readonly() =>
        {
            let mut perms = meta.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            fs::set_permissions(path, perms)?;
            fs::remove_file(path)?;
            Ok(freed)
        }
        Err(err) => Err(err.into()),
    }
}

/// Generates a lowercase canonical RFC 4122 version 4 UUID.
pub fn new_uuid_v4() -> Result<String, StoreError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|err| StoreError::Io(format!("RNG failure: {err}")))?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15],
    ))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn write_atomic_rejects_missing_parent_directory() {
        let root = temp_dir("durable-files-missing");
        let target = root.join("missing").join("data.json");
        let err = write_atomic(&target, b"{}").expect_err("missing parent must fail");
        assert!(matches!(err, StoreError::Validation(_)));
        let _ = delete_tree(&root);
    }

    #[test]
    fn write_atomic_rejects_symlinked_target_and_backup_siblings() {
        let root = temp_dir("durable-files-symlink");
        let real = root.join("real.json");
        fs::write(&real, b"{}").expect("write real");

        for suffix in ["", ".bak", ".new"] {
            let label = if suffix.is_empty() { "base" } else { suffix };
            let dir = root.join(format!("case-{label}"));
            fs::create_dir_all(&dir).expect("mkdir");
            let target = dir.join("state.json");
            let link = suffix_path(&target, suffix);

            #[cfg(unix)]
            let link_result = std::os::unix::fs::symlink(&real, &link);
            #[cfg(windows)]
            let link_result = std::os::windows::fs::symlink_file(&real, &link);

            if let Err(err) = link_result {
                if cfg!(windows) && err.kind() == ErrorKind::PermissionDenied {
                    eprintln!(
                        "Skipping Windows symlink test case ({label}): Developer Mode / symlink privilege unavailable ({err})"
                    );
                    continue;
                }
                panic!("failed to create symlink: {err}");
            }

            let err = write_atomic(&target, b"{}").expect_err("symlinked sibling must fail");
            assert!(matches!(err, StoreError::Validation(_)));
        }

        let _ = delete_tree(&root);
    }

    #[test]
    fn write_atomic_verified_and_read_committed_round_trip() {
        let root = temp_dir("durable-files-verified");
        let target = root.join("state.json");
        write_atomic_verified(&target, b"{\"ok\":true}").expect("write verified");
        assert_eq!(read_committed(&target).expect("read"), b"{\"ok\":true}");

        let bak = suffix_path(&target, ".bak");
        fs::write(&bak, b"{\"legacy\":1}").expect("write bak");
        assert_eq!(
            read_committed(&target).expect("read bak"),
            b"{\"legacy\":1}"
        );

        write_atomic(&target, b"{\"fresh\":2}").expect("overwrite");
        assert!(!bak.exists());
        assert_eq!(
            read_committed(&target).expect("read fresh"),
            b"{\"fresh\":2}"
        );

        let _ = delete_tree(&root);
    }

    #[test]
    fn new_uuid_v4_is_canonical_v4() {
        let id = new_uuid_v4().expect("uuid");
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
        assert!(matches!(&id[19..20], "8" | "9" | "a" | "b"));
    }
}
