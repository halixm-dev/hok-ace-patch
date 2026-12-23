//! Windows session pulls of the device's override layer.

use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{self, BufWriter, Read, Seek, Write},
    path::{Path, PathBuf},
    time::Instant,
};

use indexmap::IndexMap;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    adb_device::{AdbDevice, Runner, patch_error},
    device_transaction::{FileTransport, durable_copy, publish},
    device_transport::{Adb, ShellTransport},
    patch_session::{OwnedRun, PACKAGE},
    pristine_delta, pyos, run_artifacts,
    scan::{PyError, PyErrorDetail},
    windows_checkpoints,
};

pub const LAYER: &str = "game/WXQ_Data/Package/builtin";
pub const PULL_RECORD: &str = "pull.json";

/// Recovery must pin and verify the actual phone bytes before checkpoint publication.
pub trait PullHost {
    fn status(&mut self, detail: &str);
    fn progress(&mut self, received: u64, rate: f64);
    fn log(&mut self, line: &str);
    fn available_space(&mut self, session: &Path) -> Result<u64, PyError>;
    fn done(&mut self, version: &str);
}

pub fn previous_session(
    sessions: &Path,
    current: &Path,
    target: &Value,
) -> Result<Option<PathBuf>, PyError> {
    let mut newest = None;
    for entry in fs::read_dir(sessions).map_err(|error| os(error, sessions))? {
        let path = entry.map_err(|error| os(error, sessions))?.path();
        if path == current || !path.join(LAYER).is_dir() {
            continue;
        }
        let record = path.join(PULL_RECORD);
        let Some(time) = fs::metadata(&record)
            .ok()
            .filter(|meta| meta.is_file())
            .and_then(|meta| meta.modified().ok())
        else {
            continue;
        };
        if newest
            .as_ref()
            .is_some_and(|(previous, _)| *previous >= time)
        {
            continue;
        }
        let saved: Option<Value> = fs::read(&record)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        if saved.as_ref().and_then(|value| value.get("target")) == Some(target) {
            newest = Some((time, path));
        }
    }
    Ok(newest.map(|(_, path)| path))
}

pub fn pull_game_data(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
    checkpoint: Option<(&Value, Option<&Value>)>,
    host: &mut dyn PullHost,
) -> Result<(PathBuf, String), PyError> {
    host.status("~2 GB");
    let info = adb.shell(
        &format!("run-as {PACKAGE} cat files/QtsVFSCache/packages/1/1.info"),
        false,
    )?;
    if !info.contains("\"version\"") {
        return Err(patch_error("error_game_data_missing", &[]));
    }
    let version = info.trim();
    host.log(&format!("Game data version: {version}"));
    let target =
        json!({"serial":adb.serial(), "android_user":adb.selected_user(), "package":PACKAGE});
    if target != owner.target {
        return Err(patch_error(
            "error_run_state",
            &[("detail", "Snapshot target differs")],
        ));
    }
    let id = owner.store.uuid4();
    let mut children = owner
        .record
        .as_ref()
        .and_then(|record| record["children"].as_object())
        .cloned()
        .ok_or_else(|| {
            patch_error(
                "error_run_state",
                &[("detail", "Snapshot lacks run ownership")],
            )
        })?;
    children.insert("data_session".into(), json!(id));
    owner.update(&serde_json::Map::from_iter([(
        "children".into(),
        Value::Object(children),
    )]))?;
    let sessions = owner.root.join("sessions");
    let session = sessions.join(id);
    fs::create_dir_all(&sessions).map_err(|error| os(error, &sessions))?;
    fs::create_dir(&session).map_err(|error| os(error, &session))?;
    let mut record = None;
    if let Some(previous) = previous_session(&sessions, &session, &target)? {
        host.status("comparing with the last run");
        match pull_changed(adb, &session, &previous, host) {
            Ok(pulled) => record = pulled,
            Err(error)
                if matches!(
                    error.class,
                    "PatchError" | "ReadError" | "FilterError" | "OSError"
                ) || matches!(error.detail.as_deref(), Some(PyErrorDetail::Os { .. })) =>
            {
                host.log(&format!(
                    "  the partial pull failed ({}): pulling everything",
                    error.message
                ));
            }
            Err(error) => return Err(error),
        }
    }
    let mut record = match record {
        Some(record) => record,
        None => {
            let layer = session.join(LAYER);
            match fs::remove_dir_all(&layer) {
                Ok(()) => (),
                Err(error) if error.kind() == io::ErrorKind::NotFound => (),
                Err(error) => return Err(os(error, &layer)),
            }
            host.status("~2 GB");
            pull_everything(adb, &session, &mut |size, rate| host.progress(size, rate))?
        }
    };
    record["data_version"] = json!(version);
    record["target"] = target;
    pristine_delta::write_atomic(
        &session.join(PULL_RECORD),
        pyos::dumps(&record, pyos::Layout::Indent1).as_bytes(),
    )?;
    preserve_recovery(adb, owner, &session, host)?;
    if let Some((apks, producer)) = checkpoint {
        windows_checkpoints::publish_snapshot(owner, &session, apks, producer)?;
    }
    host.done(version);
    Ok((session, version.into()))
}
const BLOCK: usize = 256 * 1024;
const BATCH_CHARS: usize = 3000;
type Hashes = IndexMap<String, String>;

fn reserved(part: &str) -> bool {
    let base = part
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        base.strip_prefix(prefix).is_some_and(|suffix| {
            matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}

pub fn parse_device_hashes(output: &str) -> Option<Hashes> {
    let mut hashes = Hashes::new();
    for line in output.lines().filter(|line| !line.trim().is_empty()) {
        let (digest, name) = line.split_once("  ")?;
        let name = name.strip_prefix("./").unwrap_or(name);
        if digest.len() != 64
            || !digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || name.starts_with('-')
            || name.split('/').any(|part| {
                part.is_empty()
                    || part.ends_with('.')
                    || reserved(part)
                    || !part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
            })
            || hashes.insert(name.into(), digest.into()).is_some()
        {
            return None;
        }
    }
    (!hashes.is_empty()).then_some(hashes)
}

fn os(error: io::Error, path: &Path) -> PyError {
    pyos::os_error(&error, pyos::Call::Win, &[path])
}

fn output_file(layer: &Path, name: &str) -> Result<File, PyError> {
    let target = confined_path(layer, name, false)?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|error| os(error, &target))
}

fn confined_path(layer: &Path, name: &str, is_directory: bool) -> Result<PathBuf, PyError> {
    let invalid = || PyError::new("FilterError", format!("Invalid package path: {name}"));
    if name.contains(['\\', ':', '\0'])
        || name.split('/').any(|part| {
            part.is_empty() || part == ".." || part.ends_with(['.', ' ']) || reserved(part)
        })
    {
        return Err(invalid());
    }
    let target = layer.join(name);
    let parent = if is_directory {
        &target
    } else {
        target.parent().ok_or_else(invalid)?
    };
    fs::create_dir_all(layer).map_err(|error| os(error, layer))?;
    let mut directory = layer.to_owned();
    let relative = parent.strip_prefix(layer).map_err(|_| invalid())?;
    for component in relative.components() {
        directory.push(component);
        match fs::create_dir(&directory) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                let metadata =
                    fs::symlink_metadata(&directory).map_err(|error| os(error, &directory))?;
                if !metadata.is_dir() || metadata.file_type().is_symlink() {
                    return Err(invalid());
                }
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if metadata.file_attributes() & 0x400 != 0 {
                        return Err(invalid());
                    }
                }
            }
            Err(error) => return Err(os(error, &directory)),
        }
    }
    Ok(target)
}

fn recovery_state(detail: &str) -> PyError {
    patch_error("error_run_state", &[("detail", detail)])
}

fn live_inventory(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &OwnedRun,
    child: &str,
) -> Result<Value, PyError> {
    let mut transport = ShellTransport::new(adb);
    transport.bind_target(&owner.target)?;
    transport.inventory(child)
}

fn preserve_recovery(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &OwnedRun,
    session: &Path,
    host: &mut dyn PullHost,
) -> Result<(), PyError> {
    let child = owner
        .record
        .as_ref()
        .and_then(|record| record["children"]["data_session"].as_str())
        .filter(|child| session == owner.root.join("sessions").join(child))
        .ok_or_else(|| recovery_state("Snapshot lacks run ownership"))?;
    let marker = session.join("recovery-manifest.json");
    let recovery = session.join("recovery");
    if marker.exists() {
        let saved = run_artifacts::read_record(&marker)?;
        if saved["target"] != owner.target {
            return Err(recovery_state("Snapshot target differs"));
        }
        return run_artifacts::verify_manifest(&recovery, &saved["files"], &[]);
    }
    if recovery.exists() {
        return Err(recovery_state("Incomplete recovery snapshot must restart"));
    }
    let mut before = live_inventory(adb, owner, child)?;
    let files = before["files"].as_object().expect("validated inventory");
    let expected = Value::Object(
        files
            .iter()
            .filter_map(|(name, item)| {
                name.strip_prefix("packages/")
                    .map(|name| (name.to_owned(), item.clone()))
            })
            .collect(),
    );
    let layer = session.join(LAYER);
    if run_artifacts::tree_manifest(&layer, &[])? != expected {
        return Err(patch_error("error_files_changed", &[]));
    }
    let needed = files.values().fold(8 * 1024_u64.pow(3), |total, item| {
        total.saturating_add(item["size"].as_u64().expect("validated file size"))
    });
    let free = host.available_space(session)?;
    if free < needed {
        return Err(patch_error(
            "error_work_dir_full",
            &[
                ("path", &owner.root.to_string_lossy()),
                ("free", &format!("{:.1}", free as f64 / 1024_f64.powi(3))),
            ],
        ));
    }
    fs::create_dir(&recovery).map_err(|error| os(error, &recovery))?;
    confined_path(&recovery, "packages", true)?;
    for name in expected.as_object().expect("package manifest").keys() {
        let target = confined_path(&recovery, &format!("packages/{name}"), false)?;
        durable_copy(&layer.join(name), &target)?;
    }
    if before["directories"]
        .as_array()
        .expect("validated directories")
        .iter()
        .any(|directory| directory == "Watchdog")
    {
        let watchdog = session.join("watchdog-backup.tar");
        adb.exec_out_to_file(
            &format!("run-as {PACKAGE} tar -cf - -C files/QtsVFSCache Watchdog"),
            &watchdog,
            &mut |_| (),
        )?;
        let input = File::open(&watchdog).map_err(|error| os(error, &watchdog))?;
        extract_watchdog(input, &recovery, &before["files"])?;
    }
    run_artifacts::verify_manifest(&recovery, &before["files"], &[])?;
    if live_inventory(adb, owner, child)? != before {
        return Err(patch_error("error_files_changed", &[]));
    }
    before["target"] = owner.target.clone();
    publish(&marker, &before)
}

fn extract_watchdog(input: impl Read, recovery: &Path, expected: &Value) -> Result<(), PyError> {
    let unsafe_backup = || recovery_state("Unsafe Watchdog backup");
    let mut archive = tar::Archive::new(input);
    for entry in archive.entries().map_err(|_| unsafe_backup())? {
        let mut entry = entry.map_err(|_| unsafe_backup())?;
        let path = entry.path_bytes().into_owned();
        let path = std::str::from_utf8(&path).map_err(|_| unsafe_backup())?;
        let kind = entry.header().entry_type();
        let directory =
            kind.is_dir() || (entry.header().as_bytes()[156] == 0 && path.ends_with('/'));
        let name = if directory {
            path.trim_end_matches('/')
        } else {
            path
        };
        if name != "Watchdog" && !name.starts_with("Watchdog/") {
            return Err(unsafe_backup());
        }
        if directory {
            confined_path(recovery, name, true)?;
        } else {
            if !(kind.is_file() || kind.is_contiguous() || kind.is_gnu_sparse())
                || expected[name]["size"].as_u64() != Some(entry.size())
            {
                return Err(unsafe_backup());
            }
            let mut output = output_file(recovery, name)?;
            let target = recovery.join(name);
            let count = io::copy(&mut entry, &mut output).map_err(|error| os(error, &target))?;
            if count != entry.size() {
                return Err(unsafe_backup());
            }
            output.sync_all().map_err(|error| os(error, &target))?;
        }
    }
    Ok(())
}

fn copy_hashed(source: &mut dyn Read, output: &mut File, buffer: &mut [u8]) -> io::Result<String> {
    let mut digest = Sha256::new();
    loop {
        let count = source.read(buffer)?;
        if count == 0 {
            return Ok(digest
                .finalize()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect());
        }
        digest.update(&buffer[..count]);
        output.write_all(&buffer[..count])?;
    }
}

struct PullStream<'a, 'b, 'c> {
    input: &'a mut dyn Read,
    backup: Option<&'b mut dyn Write>,
    progress: &'c mut dyn FnMut(u64, f64),
    offset: u64,
    size: u64,
    last_size: u64,
    last_update: Instant,
    rate: f64,
}

impl Read for PullStream<'_, '_, '_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.input.read(buffer)?;
        if let Some(backup) = &mut self.backup {
            backup.write_all(&buffer[..count])?;
        }
        self.size += count as u64;
        let elapsed = self.last_update.elapsed().as_secs_f64();
        if elapsed >= 0.1 {
            let sample = (self.size - self.last_size) as f64 / elapsed;
            self.rate = if self.rate == 0.0 {
                sample
            } else {
                0.8 * self.rate + 0.2 * sample
            };
            (self.progress)(self.offset + self.size, self.rate);
            self.last_update = Instant::now();
            self.last_size = self.size;
        }
        Ok(count)
    }
}

fn extract(
    input: &mut PullStream<'_, '_, '_>,
    layer: &Path,
    wanted: Option<&HashSet<&str>>,
) -> Result<Hashes, PyError> {
    let tar_error = |error: io::Error| PyError::new("ReadError", error.to_string());
    let mut archive = tar::Archive::new(&mut *input);
    let mut hashes = Hashes::new();
    let mut buffer = vec![0; BLOCK];
    for member in archive.entries().map_err(tar_error)? {
        let mut member = member.map_err(tar_error)?;
        let kind = member.header().entry_type();
        if !(kind.is_file() || kind.is_contiguous() || kind.is_gnu_sparse()) {
            continue;
        }
        let path = member.path_bytes().into_owned();
        let path = String::from_utf8(path)
            .map_err(|error| PyError::new("FilterError", error.to_string()))?;
        if path.ends_with('/') && member.header().as_bytes()[156] == 0 {
            continue;
        }
        let name = path.strip_prefix("./").unwrap_or(&path);
        let name = match wanted {
            Some(wanted) if wanted.contains(name) => name,
            None if name.starts_with("packages/") => &name["packages/".len()..],
            _ => continue,
        };
        let mut output = output_file(layer, name)?;
        let target = layer.join(name);
        output
            .set_len(member.size())
            .map_err(|error| os(error, &target))?;
        let digest = copy_hashed(&mut member, &mut output, &mut buffer).map_err(tar_error)?;
        if output
            .stream_position()
            .map_err(|error| os(error, &target))?
            != member.size()
        {
            return Err(PyError::new("ReadError", "unexpected end of data"));
        }
        hashes.insert(name.to_owned(), digest);
    }
    io::copy(input, &mut io::sink()).map_err(tar_error)?;
    Ok(hashes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        adb_device::Output,
        patch_session::{Env, RunStore, SystemEnv},
    };

    #[test]
    fn changed_pull_reuses_staged_files_and_drops_deleted_phone_files() {
        use std::{ffi::OsString, time::Duration};

        struct Phone {
            hashes: Vec<u8>,
            tar_calls: usize,
        }
        impl Runner for Phone {
            fn run(&mut self, _: &Path, args: &[OsString], _: Duration) -> Result<Output, PyError> {
                let command = args[3].to_str().unwrap();
                let stdout = if command == "am get-current-user" {
                    b"0".to_vec()
                } else if command.contains("find . -type f -exec sha256sum") {
                    self.hashes.clone()
                } else if command.contains("tar ") {
                    self.tar_calls += 1;
                    panic!("unexpected tar call when all files are reusable: {command}");
                } else {
                    panic!("Unexpected ADB command: {command}");
                };
                Ok(Output {
                    success: true,
                    stdout,
                    stderr: Vec::new(),
                })
            }
        }
        struct Host;
        impl PullHost for Host {
            fn status(&mut self, _: &str) {}
            fn progress(&mut self, _: u64, _: f64) {}
            fn log(&mut self, _: &str) {}
            fn available_space(&mut self, _: &Path) -> Result<u64, PyError> {
                Ok(u64::MAX)
            }
            fn done(&mut self, _: &str) {}
        }

        let digest = |bytes: &[u8]| {
            Sha256::digest(bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        };
        let root = std::env::temp_dir().join(format!("hokace-pull-reuse-{}", SystemEnv.uuid4()));
        let previous = root.join("prior");
        let session = root.join("current");
        let info = br#"{"version":"1.6.0.1","revision":"0"}"#;
        let staged_table = b"translated table bytes";
        let deleted_file = b"no longer on phone";
        let info_rel = format!("{LAYER}/1/1.info");
        let deleted_rel = format!("{LAYER}/20/20_0.db");
        for (rel, data) in [
            (info_rel.as_str(), info.as_slice()),
            (deleted_rel.as_str(), deleted_file.as_slice()),
            ("staged/1/1_0.db", staged_table.as_slice()),
        ] {
            let path = previous.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, data).unwrap();
        }
        let hashes = format!(
            "{}  ./1/1.info\n{}  ./1/1_0.db\n",
            digest(info),
            digest(staged_table)
        );
        let runner = Phone {
            hashes: hashes.into_bytes(),
            tar_calls: 0,
        };
        let mut adb = AdbDevice::new("fake-adb".into(), runner);
        adb.bind("fixture-phone", Some(0)).unwrap();
        let record = pull_changed(&mut adb, &session, &previous, &mut Host)
            .unwrap()
            .unwrap();
        assert_eq!(record["mode"], "changed");
        assert_eq!(record["pulled_files"], 0);
        assert_eq!(adb.runner.tar_calls, 0);
        assert!(!session.join("device-backup.tar").exists());
        let layer = session.join(LAYER);
        assert_eq!(fs::read(layer.join("1/1.info")).unwrap(), info);
        assert_eq!(fs::read(layer.join("1/1_0.db")).unwrap(), staged_table);
        assert!(
            !layer.join("20/20_0.db").exists(),
            "file removed from phone must not be carried over from prior session"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn changed_pull_falls_back_on_mismatched_or_truncated_archive() {
        use std::{ffi::OsString, time::Duration};

        struct Phone {
            hashes: Vec<u8>,
            archive: Vec<u8>,
        }
        impl Runner for Phone {
            fn run(&mut self, _: &Path, args: &[OsString], _: Duration) -> Result<Output, PyError> {
                let command = args[3].to_str().unwrap();
                let stdout = if command == "am get-current-user" {
                    b"0".to_vec()
                } else if command.contains("find . -type f -exec sha256sum") {
                    self.hashes.clone()
                } else if command.contains("tar -cf - -C files/QtsVFSCache/packages ") {
                    self.archive.clone()
                } else {
                    panic!("Unexpected ADB command: {command}");
                };
                Ok(Output {
                    success: true,
                    stdout,
                    stderr: Vec::new(),
                })
            }
        }
        struct Host(Vec<String>);
        impl PullHost for Host {
            fn status(&mut self, _: &str) {}
            fn progress(&mut self, _: u64, _: f64) {}
            fn log(&mut self, line: &str) {
                self.0.push(line.into());
            }
            fn available_space(&mut self, _: &Path) -> Result<u64, PyError> {
                Ok(u64::MAX)
            }
            fn done(&mut self, _: &str) {}
        }

        let digest = |bytes: &[u8]| {
            Sha256::digest(bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        };
        let root =
            std::env::temp_dir().join(format!("hokace-pull-fallback-{}", SystemEnv.uuid4()));
        let previous = root.join("prior");
        let info = br#"{"version":"1.6.0.1","revision":"0"}"#;
        fs::create_dir_all(previous.join(LAYER).join("1")).unwrap();
        fs::write(previous.join(LAYER).join("1/1.info"), info).unwrap();

        // Case 1: path traversal in sha256sum output triggers full-pull fallback.
        let escape_hashes = format!("{}  ./../escape\n", "0".repeat(64));
        let mut adb = AdbDevice::new(
            "fake-adb".into(),
            Phone {
                hashes: escape_hashes.into_bytes(),
                archive: Vec::new(),
            },
        );
        adb.bind("fixture-phone", Some(0)).unwrap();
        let mut host = Host(Vec::new());
        assert!(
            pull_changed(&mut adb, &root.join("s1"), &previous, &mut host)
                .unwrap()
                .is_none()
        );
        assert!(host.0.iter().any(|l| l.contains("hashes did not read")));

        // Case 2: archive returns different bytes than reported sha256sum -> fallback.
        let mut tar = tar::Builder::new(Vec::new());
        let wrong_bytes = b"corrupted";
        let mut header = tar::Header::new_gnu();
        header.set_size(wrong_bytes.len() as u64);
        header.set_mode(0o644);
        tar.append_data(&mut header, "1/1.db", &wrong_bytes[..])
            .unwrap();
        let mismatched_hashes = format!(
            "{}  ./1/1.info\n{}  ./1/1.db\n",
            digest(info),
            digest(b"expected phone bytes")
        );
        let mut adb = AdbDevice::new(
            "fake-adb".into(),
            Phone {
                hashes: mismatched_hashes.into_bytes(),
                archive: tar.into_inner().unwrap(),
            },
        );
        adb.bind("fixture-phone", Some(0)).unwrap();
        let mut host = Host(Vec::new());
        assert!(
            pull_changed(&mut adb, &root.join("s2"), &previous, &mut host)
                .unwrap()
                .is_none()
        );
        assert!(
            host.0
                .iter()
                .any(|l| l.contains("did not arrive as the phone holds it"))
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn owned_pull_falls_back_and_pins_originals() {
        check_owned_pull(false);
    }

    #[test]
    fn changed_pull_pins_watchdog_and_previous_translation() {
        check_owned_pull(true);
    }

    #[test]
    fn changed_pull_splits_long_file_lists_into_bounded_archives() {
        use std::{ffi::OsString, time::Duration};

        struct Phone {
            hashes: Vec<u8>,
            pulled: Vec<String>,
            batch_lengths: Vec<usize>,
        }
        impl Runner for Phone {
            fn run(&mut self, _: &Path, args: &[OsString], _: Duration) -> Result<Output, PyError> {
                let command = args[3].to_str().unwrap();
                let stdout = if command == "am get-current-user" {
                    b"0".to_vec()
                } else if command.contains("find . -type f -exec sha256sum") {
                    self.hashes.clone()
                } else {
                    let (_, paths) = command
                        .split_once("tar -cf - -C files/QtsVFSCache/packages ")
                        .unwrap_or_else(|| panic!("Unexpected command: {command}"));
                    self.batch_lengths.push(paths.len());
                    let mut archive = tar::Builder::new(Vec::new());
                    for name in paths.split_whitespace() {
                        let (number, _) = name.split_once('/').unwrap();
                        let mut header = tar::Header::new_gnu();
                        header.set_size(number.len() as u64);
                        header.set_mode(0o644);
                        archive
                            .append_data(&mut header, name, number.as_bytes())
                            .unwrap();
                        self.pulled.push(name.to_owned());
                    }
                    archive.into_inner().unwrap()
                };
                Ok(Output {
                    success: true,
                    stdout,
                    stderr: Vec::new(),
                })
            }
        }
        struct Host;
        impl PullHost for Host {
            fn status(&mut self, _: &str) {}
            fn progress(&mut self, _: u64, _: f64) {}
            fn log(&mut self, _: &str) {}
            fn available_space(&mut self, _: &Path) -> Result<u64, PyError> {
                Ok(u64::MAX)
            }
            fn done(&mut self, _: &str) {}
        }
        let root = std::env::temp_dir().join(format!("hokace-pull-batches-{}", SystemEnv.uuid4()));
        let previous = root.join("prior");
        let session = root.join("current");
        let info = previous.join(LAYER).join("1/1.info");
        fs::create_dir_all(info.parent().unwrap()).unwrap();
        let version = br#"{"version":"1.6.0.1","revision":"0"}"#;
        fs::write(&info, version).unwrap();
        let digest = |bytes: &[u8]| {
            Sha256::digest(bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        };
        let files: Vec<_> = (1000..1400)
            .map(|n| (format!("{n}/{n}_0.db"), n.to_string()))
            .collect();
        let mut hashes = format!("{}  ./1/1.info\n", digest(version));
        for (name, bytes) in &files {
            hashes.push_str(&format!("{}  ./{name}\n", digest(bytes.as_bytes())));
        }
        let runner = Phone {
            hashes: hashes.into_bytes(),
            pulled: Vec::new(),
            batch_lengths: Vec::new(),
        };
        let mut adb = AdbDevice::new("fake-adb".into(), runner);
        adb.bind("fixture-phone", Some(0)).unwrap();
        let record = pull_changed(&mut adb, &session, &previous, &mut Host)
            .unwrap()
            .unwrap();
        assert_eq!(record["pulled_files"], 400);
        assert!(adb.runner.batch_lengths.len() > 1);
        assert!(
            adb.runner
                .batch_lengths
                .iter()
                .all(|&length| length <= BATCH_CHARS)
        );
        assert_eq!(
            adb.runner.pulled,
            files
                .iter()
                .map(|(name, _)| name)
                .cloned()
                .collect::<Vec<_>>()
        );
        let layer = session.join(LAYER);
        assert_eq!(fs::read(layer.join("1/1.info")).unwrap(), version);
        for (name, bytes) in files {
            assert_eq!(fs::read(layer.join(name)).unwrap(), bytes.as_bytes());
        }
        fs::remove_dir_all(root).unwrap();
    }

    fn check_owned_pull(changed: bool) {
        use std::{ffi::OsString, sync::Arc, time::Duration};

        const INFO: &[u8] = b"{\"version\":\"fixture\"}";
        const PRE_ACTION: &[u8] = b"already translated before action";
        const HISTORY: &[u8] = b"pre-action watchdog";
        struct Phone {
            commands: Vec<String>,
            archive: Vec<u8>,
            watchdog: Vec<u8>,
            inventory: String,
            hashes: String,
        }
        impl Runner for Phone {
            fn run(&mut self, _: &Path, args: &[OsString], _: Duration) -> Result<Output, PyError> {
                assert_eq!(args[0], "-s");
                assert_eq!(args[1], "fixture-phone");
                let command = args[3].to_str().unwrap();
                self.commands.push(command.into());
                let stdout = if command == "am get-current-user" {
                    b"0".to_vec()
                } else if command.contains("cat files/QtsVFSCache/packages/1/1.info") {
                    INFO.to_vec()
                } else if command.contains("find . -type f -exec sha256sum") {
                    self.hashes.as_bytes().to_vec()
                } else if command.contains("tar -cf - -C files/QtsVFSCache packages Watchdog") {
                    assert_eq!(self.hashes, "bad inventory", "unexpected full pull");
                    self.archive.clone()
                } else if command.ends_with("tar -cf - -C files/QtsVFSCache/packages 1/1.db") {
                    self.archive.clone()
                } else if command.ends_with("tar -cf - -C files/QtsVFSCache Watchdog") {
                    self.watchdog.clone()
                } else if command.starts_with("# hok-file-transaction") {
                    self.inventory.as_bytes().to_vec()
                } else {
                    panic!("Unexpected ADB command: {command}")
                };
                Ok(Output {
                    success: true,
                    stdout,
                    stderr: Vec::new(),
                })
            }
        }
        struct Host(Vec<String>);
        impl PullHost for Host {
            fn status(&mut self, _: &str) {}
            fn progress(&mut self, _: u64, _: f64) {}
            fn log(&mut self, line: &str) {
                self.0.push(line.into());
            }
            fn available_space(&mut self, _: &Path) -> Result<u64, PyError> {
                Ok(u64::MAX)
            }
            fn done(&mut self, _: &str) {}
        }

        let root = std::env::temp_dir().join(format!("hokace-owned-pull-{}", SystemEnv.uuid4()));
        let old = root.join("sessions/old");
        fs::create_dir_all(old.join(LAYER).join("1")).unwrap();
        fs::write(old.join(LAYER).join("1/1.info"), INFO).unwrap();
        let target = json!({"serial":"fixture-phone", "android_user":0, "package":PACKAGE});
        fs::write(old.join(PULL_RECORD), json!({"target":target}).to_string()).unwrap();
        let store = Arc::new(RunStore::new(&root.join("state"), Arc::new(SystemEnv)).unwrap());
        let mut owner = OwnedRun::new(&store, &root, &target, None).unwrap();
        owner.authorize("translate", "en").unwrap();
        let tar = |files: &[(&str, &[u8])]| {
            let mut archive = tar::Builder::new(Vec::new());
            for &(name, data) in files {
                let mut header = tar::Header::new_gnu();
                header.set_size(data.len() as u64);
                header.set_mode(0o644);
                archive.append_data(&mut header, name, data).unwrap();
            }
            archive.into_inner().unwrap()
        };
        let digest = |bytes: &[u8]| -> String {
            Sha256::digest(bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect()
        };
        let info = digest(INFO);
        let mut inventory = format!(
            "D packages\nD packages/1\nF {info} {} packages/1/1.info",
            INFO.len()
        );
        let (archive, watchdog, hashes) = if changed {
            let package = digest(PRE_ACTION);
            let history = digest(HISTORY);
            inventory.push_str(&format!(
                "\nF {package} {} packages/1/1.db\nD Watchdog\nD Watchdog/nested\nF {history} {} Watchdog/nested/History.db",
                PRE_ACTION.len(), HISTORY.len()
            ));
            (
                tar(&[("1/1.db", PRE_ACTION)]),
                tar(&[("Watchdog/nested/History.db", HISTORY)]),
                format!("{info}  ./1/1.info\n{package}  ./1/1.db"),
            )
        } else {
            (
                tar(&[("packages/1/1.info", INFO)]),
                Vec::new(),
                "bad inventory".into(),
            )
        };
        let runner = Phone {
            commands: Vec::new(),
            archive,
            watchdog,
            inventory,
            hashes,
        };
        let mut adb = AdbDevice::new("fake-adb".into(), runner);
        adb.bind("fixture-phone", Some(0)).unwrap();
        let mut host = Host(Vec::new());
        let (session, _) = pull_game_data(&mut adb, &mut owner, None, &mut host).unwrap();
        let record = run_artifacts::read_record(&session.join(PULL_RECORD)).unwrap();
        assert_eq!(record["mode"], if changed { "changed" } else { "full" });
        assert_eq!(record["target"], target);
        if changed {
            assert_eq!(record["pulled_files"], 1);
            assert!(!session.join("device-backup.tar").exists());
            let recovery = session.join("recovery");
            let saved =
                run_artifacts::read_record(&session.join("recovery-manifest.json")).unwrap();
            assert_eq!(
                run_artifacts::tree_manifest(&recovery, &[]).unwrap(),
                saved["files"]
            );
            assert_eq!(
                fs::read(recovery.join("Watchdog/nested/History.db")).unwrap(),
                HISTORY
            );
            fs::write(
                session.join(LAYER).join("1/1.db"),
                b"reconstructed pristine",
            )
            .unwrap();
            assert_eq!(
                fs::read(recovery.join("packages/1/1.db")).unwrap(),
                PRE_ACTION
            );
        } else {
            assert!(
                host.0
                    .iter()
                    .any(|line| line.contains("hashes did not read"))
            );
        }
        assert_eq!(
            fs::read(session.join("recovery/packages/1/1.info")).unwrap(),
            INFO
        );
        assert!(session.join("recovery-manifest.json").is_file());
        assert_eq!(
            adb.runner
                .commands
                .iter()
                .filter(|cmd| cmd.starts_with("# hok-file-transaction"))
                .count(),
            2
        );
        drop(owner);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn watchdog_only_accepts_inventory_members() {
        let archive = |name: &str| {
            let mut tar = tar::Builder::new(Vec::new());
            let mut header = tar::Header::new_gnu();
            header.set_size(3);
            header.set_mode(0o644);
            tar.append_data(&mut header, name, &b"abc"[..]).unwrap();
            tar.into_inner().unwrap()
        };
        let root = std::env::temp_dir().join(format!("hokace-watchdog-{}", SystemEnv.uuid4()));
        let expected = json!({"Watchdog/state":{"size":3}});
        assert!(
            extract_watchdog(archive("packages/1/1.info").as_slice(), &root, &expected).is_err()
        );
        assert!(extract_watchdog(archive("Watchdog/extra").as_slice(), &root, &expected).is_err());
        let result = extract_watchdog(archive("Watchdog/state").as_slice(), &root, &expected);
        let bytes = fs::read(root.join("Watchdog/state"));
        fs::remove_dir_all(&root).unwrap();
        result.unwrap();
        assert_eq!(bytes.unwrap(), b"abc");
    }

    #[test]
    fn previous_session_ignores_current_and_other_profiles() {
        let root = std::env::temp_dir().join(format!("hokace-sessions-{}", SystemEnv.uuid4()));
        let target = json!({"serial":"phone", "android_user":0, "package":PACKAGE});
        for (name, user) in [("saved", 0), ("current", 0), ("other-profile", 10)] {
            let session = root.join(name);
            fs::create_dir_all(session.join(LAYER)).unwrap();
            let record =
                json!({"target":{"serial":"phone", "android_user":user, "package":PACKAGE}});
            fs::write(session.join(PULL_RECORD), record.to_string()).unwrap();
        }
        let result = previous_session(&root, &root.join("current"), &target);
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(result.unwrap(), Some(root.join("saved")));
    }

    #[test]
    fn inventory_requires_unique_shell_safe_paths() {
        let digest = "a".repeat(64);
        let line = format!("{digest}  ./1/1.info");
        assert_eq!(parse_device_hashes(&line).unwrap()["1/1.info"], digest);
        assert!(parse_device_hashes(&format!("{line}\n{line}")).is_none());
        for name in ["../a", "1/AUX.txt", "1/COM1.bin", "-flag", "a;b", "1/a."] {
            assert!(
                parse_device_hashes(&format!("{digest}  {name}")).is_none(),
                "{name}"
            );
        }
    }

    #[test]
    fn full_pull_keeps_the_wire_archive_only_after_adb_succeeds() {
        use std::{ffi::OsString, time::Duration};

        struct Phone {
            archive: Vec<u8>,
            success: bool,
        }
        impl Runner for Phone {
            fn run(&mut self, _: &Path, args: &[OsString], _: Duration) -> Result<Output, PyError> {
                if args[3] == "am get-current-user" {
                    return Ok(Output {
                        success: true,
                        stdout: b"0".to_vec(),
                        stderr: Vec::new(),
                    });
                }
                assert!(args[3].to_str().unwrap().ends_with("packages Watchdog"));
                Ok(Output {
                    success: self.success,
                    stdout: self.archive.clone(),
                    stderr: b"disconnected".to_vec(),
                })
            }
        }
        let mut tar = tar::Builder::new(Vec::new());
        for (name, bytes) in [
            ("packages/1/1.info", &b"abc"[..]),
            ("Watchdog/state", &b"ignored"[..]),
        ] {
            let mut header = tar::Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_mode(0o644);
            tar.append_data(&mut header, name, bytes).unwrap();
        }
        let mut wire = tar.into_inner().unwrap();
        wire.extend_from_slice(&[0; 1234]);
        let root = std::env::temp_dir().join(format!("hokace-pull-{}", SystemEnv.uuid4()));
        let failed = root.join("failed");
        let complete = root.join("complete");
        for session in [&failed, &complete] {
            fs::create_dir_all(session).unwrap();
        }
        let runner = Phone {
            archive: wire.clone(),
            success: false,
        };
        let mut adb = AdbDevice::new("fake-adb".into(), runner);
        adb.bind("fixture-phone", Some(0)).unwrap();
        let error = pull_everything(&mut adb, &failed, &mut |_, _| ()).unwrap_err();
        assert!(error.message.contains("disconnected"), "{error:?}");
        assert_eq!(
            fs::read(failed.join(LAYER).join("1/1.info")).unwrap(),
            b"abc"
        );
        assert!(!failed.join("device-backup.tar").exists());
        assert!(!failed.join("device-backup.tar.tmp").exists());

        adb.runner.success = true;
        let record = pull_everything(&mut adb, &complete, &mut |_, _| ()).unwrap();
        assert_eq!(record["files"], 1);
        assert_eq!(
            record["sha256"]["1/1.info"],
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            fs::read(complete.join(LAYER).join("1/1.info")).unwrap(),
            b"abc"
        );
        assert_eq!(fs::read(complete.join("device-backup.tar")).unwrap(), wire);
        fs::remove_dir_all(root).unwrap();
    }
}

fn receive(
    adb: &mut AdbDevice<'_, impl Runner>,
    command: &str,
    layer: &Path,
    wanted: Option<&HashSet<&str>>,
    backup: Option<&mut dyn Write>,
    offset: u64,
    progress: &mut dyn FnMut(u64, f64),
) -> Result<(Hashes, u64), PyError> {
    adb.exec_out_stream(command, |input| {
        let mut stream = PullStream {
            input,
            backup,
            progress,
            offset,
            size: 0,
            last_size: 0,
            last_update: Instant::now(),
            rate: 0.0,
        };
        let hashes = extract(&mut stream, layer, wanted)?;
        Ok((hashes, stream.size))
    })
}

pub fn pull_everything(
    adb: &mut AdbDevice<'_, impl Runner>,
    session: &Path,
    progress: &mut dyn FnMut(u64, f64),
) -> Result<Value, PyError> {
    let backup = session.join("device-backup.tar");
    let temporary = backup.with_extension("tar.tmp");
    let result = (|| {
        let mut output = BufWriter::with_capacity(
            4 * 1024 * 1024,
            File::create(&temporary).map_err(|error| os(error, &temporary))?,
        );
        let (hashes, size) = receive(
            adb,
            &format!("run-as {PACKAGE} tar -cf - -C files/QtsVFSCache packages Watchdog"),
            &session.join(LAYER),
            None,
            Some(&mut output),
            0,
            progress,
        )?;
        output.flush().map_err(|error| os(error, &temporary))?;
        drop(output);
        if !hashes.contains_key("1/1.info") {
            return Err(patch_error("error_game_data_missing", &[]));
        }
        fs::rename(&temporary, &backup).map_err(|error| os(error, &backup))?;
        Ok(
            json!({"mode":"full", "files":hashes.len(), "pulled_bytes":size, "sha256": hash_value(hashes)}),
        )
    })();
    let _ = fs::remove_file(temporary);
    result
}

fn hash_value(hashes: Hashes) -> Value {
    Value::Object(
        hashes
            .into_iter()
            .map(|(name, digest)| (name, Value::String(digest)))
            .collect(),
    )
}

fn copy_reusable(device: &Hashes, previous: &Path, layer: &Path) -> Result<Vec<String>, PyError> {
    let sources = [previous.join("staged"), previous.join(LAYER)];
    let mut entries: Vec<_> = device.iter().collect();
    entries.sort_unstable_by_key(|(name, _)| *name);
    let mut buffer = vec![0; BLOCK];
    let mut missing = Vec::new();
    for (name, expected) in entries {
        let mut matched = false;
        let target = layer.join(name);
        for directory in &sources {
            let source = directory.join(name);
            if !source.is_file() {
                continue;
            }
            let mut input = File::open(&source).map_err(|error| os(error, &source))?;
            let mut output = output_file(layer, name)?;
            let digest = copy_hashed(&mut input, &mut output, &mut buffer)
                .map_err(|error| os(error, &target))?;
            drop(output);
            if &digest == expected {
                matched = true;
                break;
            }
            fs::remove_file(&target).map_err(|error| os(error, &target))?;
        }
        if !matched {
            missing.push(name.clone());
        }
    }
    Ok(missing)
}

pub fn pull_changed(
    adb: &mut AdbDevice<'_, impl Runner>,
    session: &Path,
    previous: &Path,
    host: &mut dyn PullHost,
) -> Result<Option<Value>, PyError> {
    let output = adb.exec_out(&format!("run-as {PACKAGE} sh -c 'cd files/QtsVFSCache/packages && find . -type f -exec sha256sum {{}} +'"))?;
    let Some(device) =
        parse_device_hashes(&output).filter(|device| device.contains_key("1/1.info"))
    else {
        host.log("  the phone's file hashes did not read: pulling everything");
        return Ok(None);
    };
    let layer = session.join(LAYER);
    let missing = copy_reusable(&device, previous, &layer)?;
    let old = previous.file_name().unwrap_or_default().to_string_lossy();
    host.log(&format!(
        "  {} of {} files unchanged since {old}; pulling {}",
        device.len() - missing.len(),
        device.len(),
        missing.len()
    ));
    let mut remaining = missing.as_slice();
    let mut pulled_bytes = 0;
    while !remaining.is_empty() {
        let mut length = remaining[0].len();
        let mut count = 1;
        for name in &remaining[1..] {
            length += name.len() + 1;
            if length > BATCH_CHARS {
                break;
            }
            count += 1;
        }
        let (batch, rest) = remaining.split_at(count);
        let command = format!(
            "run-as {PACKAGE} tar -cf - -C files/QtsVFSCache/packages {}",
            batch.join(" ")
        );
        let wanted = batch.iter().map(String::as_str).collect();
        let (hashes, size) = receive(
            adb,
            &command,
            &layer,
            Some(&wanted),
            None,
            pulled_bytes,
            &mut |size, rate| host.progress(size, rate),
        )?;
        for name in batch {
            if hashes.get(name) != device.get(name) {
                host.log(&format!(
                    "  {name} did not arrive as the phone holds it: pulling everything"
                ));
                return Ok(None);
            }
        }
        pulled_bytes += size;
        remaining = rest;
    }
    host.log(&format!(
        "  pulled {:.1} MB instead of the whole layer",
        pulled_bytes as f64 / 1e6
    ));
    Ok(Some(
        json!({"mode":"changed", "files":device.len(), "pulled_files":missing.len(),
        "pulled_bytes":pulled_bytes, "copied_from":old, "sha256":hash_value(device)}),
    ))
}
