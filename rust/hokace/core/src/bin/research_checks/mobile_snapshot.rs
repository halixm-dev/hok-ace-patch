//! Exercise the snapshot reader with a disposable archive and an OS pipe.

use std::collections::HashSet;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::thread;

use hokace_core::{mobile_snapshot, pyos, scan::PyError};
use serde_json::{Value, json};
use tar::{Builder, EntryType, Header};

use super::CheckResult;

const INFO: &[u8] = br#"{"version":"test"}"#;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> io::Result<Self> {
        let path =
            std::env::temp_dir().join(format!("hokace-snapshot-check-{}", pyos::random_hex()));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn require(ok: bool, message: impl Into<String>) -> CheckResult<()> {
    if !ok {
        return Err(message.into().into());
    }
    Ok(())
}

fn refused<T>(result: Result<T, PyError>, classes: &[&str], operation: &str) -> CheckResult<()> {
    match result {
        Err(error) if classes.contains(&error.class) => Ok(()),
        Err(error) => Err(format!("{operation} returned {error}").into()),
        Ok(_) => Err(format!("{operation} succeeded").into()),
    }
}

fn paths() -> CheckResult<()> {
    for group in ["Merge", "CleanCopy"] {
        for suffix in ["", "/0", "/1060000000", "/4294967295"] {
            mobile_snapshot::validate_path(&format!("packages/builtin/{group}{suffix}"), true)?;
        }
        for suffix in ["", "/1", "/1/1.db"] {
            let path = format!("packages/builtin/{group}{suffix}");
            refused(
                mobile_snapshot::validate_path(&path, false),
                &["ValueError"],
                &format!("Updater file validation for {path}"),
            )?;
        }
    }
    for suffix in [
        "/../1",
        "/-1",
        "/4294967296",
        "/abc",
        "/1/nested",
        "/00000000000",
    ] {
        let path = format!("packages/builtin/Merge{suffix}");
        refused(
            mobile_snapshot::validate_path(&path, true),
            &["ValueError"],
            &format!("Updater directory validation for {path}"),
        )?;
    }
    refused(
        mobile_snapshot::validate_path("packages/builtin/Unknown", true),
        &["ValueError"],
        "Unknown updater directory validation",
    )
}

fn append(
    tar: &mut Builder<Vec<u8>>,
    path: &str,
    kind: EntryType,
    payload: &[u8],
    link: Option<&str>,
) -> io::Result<()> {
    let mut header = Header::new_gnu();
    header.set_entry_type(kind);
    header.set_mode(0o755);
    header.set_size(payload.len() as u64);
    if let Some(target) = link {
        header.set_link_name(target)?;
    }
    tar.append_data(&mut header, path, payload)
}

fn archive(directories: &[&str], files: &[(&str, &[u8])]) -> io::Result<Vec<u8>> {
    let mut tar = Builder::new(Vec::new());
    for path in directories {
        append(&mut tar, path, EntryType::Directory, b"", None)?;
    }
    append(
        &mut tar,
        "packages/1/1.info",
        EntryType::Regular,
        INFO,
        None,
    )?;
    for (path, payload) in files {
        append(&mut tar, path, EntryType::Regular, payload, None)?;
    }
    let mut bytes = tar.into_inner()?;
    // Match tarfile's end padding so the stream check measures bytes past the last header.
    bytes.resize(bytes.len().next_multiple_of(10_240), 0);
    Ok(bytes)
}

fn round_trip(root: &Path) -> CheckResult<()> {
    let input = root.join("updater.tar");
    let destination = root.join("updater");
    let directories = [
        "packages",
        "packages/1",
        "packages/builtin",
        "packages/builtin/Merge",
        "packages/builtin/Merge/2",
        "packages/builtin/CleanCopy",
        "packages/builtin/CleanCopy/1060000000",
        "Watchdog",
    ];
    let bytes = archive(&directories, &[])?;
    fs::write(&input, &bytes)?;
    let expected =
        mobile_snapshot::extract_snapshot_file(&input, &destination, bytes.len() as u64)?;
    require(
        mobile_snapshot::verify_snapshot(&destination)? == expected,
        "Snapshot manifest changed",
    )?;
    require(
        destination.join(directories[6]).is_dir(),
        "Updater directory was lost",
    )?;
    fs::write(destination.join("packages/1/1.info"), b"changed")?;
    refused(
        mobile_snapshot::verify_snapshot(&destination),
        &["ValueError"],
        "Modified snapshot verification",
    )?;
    for kind in [EntryType::Symlink, EntryType::Link] {
        let mut tar = Builder::new(Vec::new());
        append(
            &mut tar,
            "packages/1/1.info",
            EntryType::Regular,
            INFO,
            None,
        )?;
        append(
            &mut tar,
            "packages/1/1.db",
            kind,
            b"",
            Some("packages/1/1.info"),
        )?;
        let bytes = tar.into_inner()?;
        fs::write(&input, &bytes)?;
        let target = root.join("link");
        refused(
            mobile_snapshot::extract_snapshot_file(&input, &target, bytes.len() as u64),
            &["ValueError"],
            &format!("Extraction with TAR entry {kind:?}"),
        )?;
        require(!target.exists(), "Link refusal left a partial snapshot")?;
    }
    Ok(())
}

fn piped(bytes: &[u8], destination: &Path, limit: u64) -> CheckResult<Result<Value, PyError>> {
    let (reader, mut writer) = io::pipe()?;
    let result = thread::scope(|scope| {
        let writer = scope.spawn(move || writer.write_all(bytes));
        let result = mobile_snapshot::extract_snapshot_stream(reader, destination, limit);
        let written = writer.join().map_err(|_| "Snapshot pipe writer panicked")?;
        if result.is_ok() {
            written?;
        }
        Ok::<_, Box<dyn std::error::Error>>(result)
    })?;
    Ok(result)
}

fn streams(root: &Path) -> CheckResult<()> {
    let data: Vec<u8> = (0..=255).cycle().take(256 * 1200).collect();
    let bytes = archive(
        &[],
        &[
            ("packages/1/1.db", &data),
            ("packages/1/1_0.db", b""),
            ("Watchdog/PatchList.db", &[b'x'; 5000]),
        ],
    )?;
    let size = bytes.len();
    let input = root.join("stream.tar");
    fs::write(&input, &bytes)?;
    let expected =
        mobile_snapshot::extract_snapshot_file(&input, &root.join("from-file"), size as u64)?;
    let destination = root.join("from-pipe");
    let output = piped(&bytes, &destination, size as u64)??;
    require(
        output["manifest"] == expected,
        "Stream manifest differs from archive file",
    )?;
    require(
        output["bytes"] == size && output["sha256"] == pyos::sha256_file(&input)?,
        "Stream identity does not cover the complete archive",
    )?;
    require(
        mobile_snapshot::verify_snapshot(&destination)? == expected,
        "Stream readback differs",
    )?;
    let rejected = root.join("rejected");
    for (cut, limit) in [(size / 2, size), (700, size), (size, size - 1)] {
        refused(
            piped(&bytes[..cut], &rejected, limit as u64)?,
            &["ValueError", "ReadError"],
            &format!("Extraction of stream length {cut} with budget {limit}"),
        )?;
        require(!rejected.exists(), "Stream refusal left a partial snapshot")?;
    }
    Ok(())
}

fn files_at() -> CheckResult<()> {
    let manifest = json!({"files": {
        "packages/1/1.db": {"sha256": "a"},
        "packages/1/1_0.db": {"sha256": "b"},
        "packages/10/10.db": {"sha256": "a"},
        "packages/1/1.info": {"sha256": "a"},
        "packages/builtin/Globalindex/GlobalIndexPrime.data": {"sha256": "a"},
        "Watchdog/PatchList.db": {"sha256": "a"}
    }});
    require(
        mobile_snapshot::package_files_at(&manifest, &HashSet::from(["a".to_owned()]))
            == ["1/1.db", "10/10.db"]
            && mobile_snapshot::package_files_at(&manifest, &HashSet::new()).is_empty(),
        "Package file selection differs from the manifest",
    )
}

pub(super) fn run() -> CheckResult<u8> {
    let scratch = Scratch::new()?;
    paths()?;
    round_trip(&scratch.0)?;
    streams(&scratch.0)?;
    files_at()?;
    println!("Mobile snapshot checks passed");
    Ok(0)
}
