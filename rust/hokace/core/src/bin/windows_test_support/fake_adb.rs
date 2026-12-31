//! In-process offline Rust port of `tools/research/_windows_fake_device.py`.
//!
//! Never invokes a real `adb` binary, OS shell, installer, or device. Used by
//! `check_windows_file_transaction`, `check_windows_controls`, and
//! `check_windows_checkpoints` in standalone `--self-check` mode.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    ffi::OsString,
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use hokace_core::{
    adb_device::{self, Output, patch_error},
    apk_tools,
    device_transport::Adb,
    patch_session::{PACKAGE, is_uuid},
    pyos,
    run_artifacts::file_identity,
    scan::PyError,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const SERIAL: &str = "fixture-phone";
pub const REMOTE_APK: &str = "/data/app/fixture/base.apk";

pub const OPERATIONS: &[&str] = &[
    "journal_write",
    "upload",
    "temp_copy",
    "temp_hash",
    "rename",
    "acknowledgment",
    "read_back",
    "install_commit",
    "finalization",
    "live_copy",
    "sync",
    "delete",
    "directory",
];

static IDENTITY_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn fixture_err(message: impl Into<String>) -> PyError {
    PyError::new("FixtureError", message)
}

fn os_err(error: &std::io::Error, path: &Path) -> PyError {
    PyError::new("OSError", format!("{error}: {}", path.display()))
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// One-shot named failpoint cuts and operation counters matching `_windows_fake_device.Faults`.
#[derive(Default)]
pub struct Faults {
    cuts: HashMap<String, usize>,
    pub calls: HashMap<String, usize>,
    pub events: Vec<String>,
    pub bytes: HashMap<String, u64>,
    on_hit: Option<Box<dyn FnMut(&str)>>,
}

impl Faults {
    pub fn is_valid_failpoint(name: &str) -> bool {
        let Some(op) = name
            .strip_prefix("before_")
            .or_else(|| name.strip_prefix("after_"))
        else {
            return false;
        };
        OPERATIONS.contains(&op)
    }

    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_cuts<I, K>(cuts: I) -> Result<Self, PyError>
    where
        I: IntoIterator<Item = (K, usize)>,
        K: Into<String>,
    {
        let mut map = HashMap::new();
        for (name, count) in cuts {
            let name = name.into();
            if !Self::is_valid_failpoint(&name) {
                return Err(PyError::new(
                    "ValueError",
                    format!("Unknown fixture failpoint: {name}"),
                ));
            }
            map.insert(name, count);
        }
        Ok(Self {
            cuts: map,
            ..Self::default()
        })
    }

    pub fn set_on_hit(&mut self, hook: impl FnMut(&str) + 'static) {
        self.on_hit = Some(Box::new(hook));
    }

    pub fn hit(&mut self, name: &str) -> Result<(), PyError> {
        if !Self::is_valid_failpoint(name) {
            return Err(PyError::new("ValueError", name));
        }
        let count = self.calls.entry(name.to_owned()).or_insert(0);
        *count += 1;
        let current = *count;
        self.events.push(name.to_owned());
        if self.cuts.get(name) == Some(&current) {
            return Err(patch_error(
                "error_adb_failed",
                &[("command", name), ("output", "injected interruption")],
            ));
        }
        if let Some(hook) = self.on_hit.as_mut() {
            hook(name);
        }
        Ok(())
    }

    pub fn call_count(&self, name: &str) -> usize {
        self.calls.get(name).copied().unwrap_or(0)
    }

    pub fn byte_count(&self, name: &str) -> u64 {
        self.bytes.get(name).copied().unwrap_or(0)
    }
}

/// Isolated in-process phone root, upload staging area, and watchdog directory.
pub struct FakeAdb {
    pub phone: PathBuf,
    pub upload: PathBuf,
    pub watchdog: PathBuf,
    pub serial: String,
    pub android_user: u32,
    pub installed: Option<Vec<u8>>,
    pub install_reply: String,
    /// The reply of a phone that refuses every install.
    pub install_refusal: Option<String>,
    pub install_override: Option<Vec<u8>>,
    pub install_attempts: usize,
    pub uninstall_attempts: usize,
    pub fail_after: Option<usize>,
    pub garble: Option<String>,
    pub truncate: bool,
    pub partial_live_copy: Option<usize>,
    pub partial_temp_copy: Option<usize>,
    pub corrupt_rename: bool,
    pub require_debuggable_run_as: bool,
    pub faults: Faults,
    pub pushed: Vec<String>,
    pub tars: Vec<Value>,
    pub commands: Vec<String>,
    pub events: Vec<String>,
    pub bound_operations: Vec<(String, String)>,
}

impl FakeAdb {
    pub fn new(phone: &Path) -> Result<Self, PyError> {
        let phone = pyos::resolve(phone);
        let parent = phone
            .parent()
            .ok_or_else(|| fixture_err("FakeAdb phone path has no parent"))?;
        let name = phone
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| fixture_err("FakeAdb phone path has no valid UTF-8 name"))?;
        let upload = parent.join(format!("{name}-uploads"));
        let watchdog = parent.join(format!("{name}-watchdog"));
        fs::create_dir_all(&upload).map_err(|e| os_err(&e, &upload))?;
        Ok(Self {
            phone,
            upload,
            watchdog,
            serial: SERIAL.to_owned(),
            android_user: 0,
            installed: Some(b"access-apk".to_vec()),
            install_reply: "Success".to_owned(),
            install_refusal: None,
            install_override: None,
            install_attempts: 0,
            uninstall_attempts: 0,
            fail_after: None,
            garble: None,
            truncate: false,
            partial_live_copy: None,
            partial_temp_copy: None,
            corrupt_rename: false,
            require_debuggable_run_as: false,
            faults: Faults::new(),
            pushed: Vec::new(),
            tars: Vec::new(),
            commands: Vec::new(),
            events: Vec::new(),
            bound_operations: Vec::new(),
        })
    }

    pub fn set_installed_from_path(&mut self, path: Option<&Path>) -> Result<(), PyError> {
        self.installed = match path {
            Some(p) => Some(fs::read(p).map_err(|e| os_err(&e, p))?),
            None => None,
        };
        Ok(())
    }

    pub fn installed_identity(&self) -> Result<Option<Value>, PyError> {
        let Some(bytes) = self.installed.as_ref() else {
            return Ok(None);
        };
        let seq = IDENTITY_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = self
            .upload
            .join(format!(".apk-identity-{}-{seq}.apk", std::process::id()));
        fs::write(&tmp, bytes).map_err(|e| os_err(&e, &tmp))?;
        let result = apk_tools::apk_identity(&tmp);
        let _ = fs::remove_file(&tmp);
        Ok(Some(result?))
    }

    pub fn counts_json(&self) -> Value {
        json!({
            "renames": self.faults.call_count("before_rename"),
            "live_bytes": self.faults.byte_count("live_copy"),
            "installs": self.install_attempts,
        })
    }

    pub fn stats_json(&self) -> Result<Value, PyError> {
        let debuggable = self
            .installed_identity()?
            .and_then(|id| id.get("debuggable").cloned())
            .unwrap_or(Value::Null);
        Ok(json!({
            "transfers": self.tars.len(),
            "writes": self.faults.byte_count("temp_copy"),
            "live_bytes": self.faults.byte_count("live_copy"),
            "installs": self.install_attempts,
            "uninstalls": self.uninstall_attempts,
            "debuggable": debuggable,
        }))
    }

    pub fn last_write_name(&self) -> Option<String> {
        for command in self.commands.iter().rev() {
            let Some(rest) = command.strip_prefix("# hok-file-transaction ") else {
                continue;
            };
            let first_line = rest.split('\n').next().unwrap_or(rest);
            let Ok(marker) = serde_json::from_str::<Value>(first_line) else {
                continue;
            };
            if marker["operation"] == "write" {
                if let Some(name) = marker["name"].as_str() {
                    return Some(name.to_owned());
                }
            }
        }
        None
    }

    fn resolve_remote(&self, remote: &str) -> Result<PathBuf, PyError> {
        let trimmed = remote.trim_matches(|c| c == '\'' || c == '"');
        let (root, rel) = if let Some(rest) = trimmed.strip_prefix("/data/local/tmp/hokace/") {
            (&self.upload, rest)
        } else if trimmed == "/data/local/tmp/hokace" {
            return Ok(self.upload.clone());
        } else if let Some(rest) = trimmed.strip_prefix("files/QtsVFSCache/packages/") {
            (&self.phone, rest)
        } else if trimmed == "files/QtsVFSCache/packages" {
            return Ok(self.phone.clone());
        } else if trimmed == "files/QtsVFSCache/Watchdog" {
            return Ok(self.watchdog.clone());
        } else if let Some(rest) = trimmed.strip_prefix("files/QtsVFSCache/Watchdog/") {
            (&self.watchdog, rest)
        } else {
            return Err(fixture_err(format!("Unsupported fake path: {trimmed}")));
        };

        let rel_path = Path::new(rel);
        for component in rel_path.components() {
            if matches!(component, Component::ParentDir | Component::RootDir | Component::Prefix(_)) {
                return Err(fixture_err(format!("Fixture path escape: {trimmed}")));
            }
        }
        let joined = root.join(rel_path);
        let resolved_root = pyos::resolve(root);
        let resolved_joined = pyos::resolve(&joined);
        if !resolved_joined.starts_with(&resolved_root) {
            return Err(fixture_err(format!("Fixture path escape: {trimmed}")));
        }
        Ok(joined)
    }

    fn copy_file(&mut self, source: &Path, target: &Path, temporary: bool) -> Result<(), PyError> {
        let kind = if temporary { "temp_copy" } else { "live_copy" };
        self.faults.hit(&format!("before_{kind}"))?;
        let mut data = fs::read(source).map_err(|e| os_err(&e, source))?;
        if !temporary {
            if let Some(limit) = self.partial_live_copy {
                data.truncate(limit);
            }
        } else if let Some(limit) = self.partial_temp_copy {
            data.truncate(limit);
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| os_err(&e, parent))?;
        }
        fs::write(target, &data).map_err(|e| os_err(&e, target))?;
        *self.faults.bytes.entry(kind.to_owned()).or_insert(0) += data.len() as u64;
        if !temporary && self.partial_live_copy.is_some() {
            return Err(patch_error(
                "error_adb_failed",
                &[("command", "cp"), ("output", "interrupted live copy")],
            ));
        }
        if temporary && self.partial_temp_copy.is_some() {
            return Err(patch_error(
                "error_adb_failed",
                &[("command", "cp"), ("output", "interrupted temp copy")],
            ));
        }
        self.faults.hit(&format!("after_{kind}"))?;
        Ok(())
    }

    fn rename_file(&mut self, source: &Path, target: &Path) -> Result<(), PyError> {
        self.faults.hit("before_rename")?;
        pyos::replace(source, target)?;
        self.faults.hit("after_rename")?;
        self.faults.hit("before_acknowledgment")?;
        self.faults.hit("after_acknowledgment")?;
        if self.corrupt_rename {
            fs::write(target, b"corrupt live bytes").map_err(|e| os_err(&e, target))?;
        }
        Ok(())
    }

    fn digest_file(&mut self, path: &Path, temporary: bool) -> Result<String, PyError> {
        let op = if temporary { "temp_hash" } else { "read_back" };
        self.faults.hit(&format!("before_{op}"))?;
        let data = fs::read(path).map_err(|e| os_err(&e, path))?;
        *self.faults.bytes.entry("hashed".to_owned()).or_insert(0) += data.len() as u64;
        let hex = sha256_hex(&data);
        self.faults.hit(&format!("after_{op}"))?;
        Ok(hex)
    }

    fn require_access(&self, session: &str) -> Result<(), PyError> {
        if !is_uuid(&json!(session)) {
            return Err(PyError::new(
                "SessionError",
                "error_run_state: Invalid transaction session",
            ));
        }
        if self.require_debuggable_run_as {
            let identity = self.installed_identity()?;
            let debuggable = identity
                .as_ref()
                .and_then(|v| v.get("debuggable"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !debuggable {
                return Err(patch_error(
                    "error_adb_failed",
                    &[("command", "run-as"), ("output", "package not debuggable")],
                ));
            }
        }
        Ok(())
    }

    fn temp_remote(session: &str, name: &str) -> Result<String, PyError> {
        let (parent, base) = name
            .rsplit_once('/')
            .ok_or_else(|| fixture_err(format!("Invalid relative file name: {name}")))?;
        Ok(format!("files/QtsVFSCache/{parent}/.hok-{session}-{base}.tmp"))
    }

    fn dispatch_transaction(&mut self, marker: &Value) -> Result<String, PyError> {
        let op = marker["operation"]
            .as_str()
            .ok_or_else(|| fixture_err("Transaction marker missing operation"))?;
        let session = marker["session"]
            .as_str()
            .ok_or_else(|| fixture_err("Transaction marker missing session"))?;
        self.events.push(op.to_owned());
        self.require_access(session)?;

        match op {
            "inventory" => {
                let mut directories = BTreeSet::new();
                let mut files: BTreeMap<String, (String, u64)> = BTreeMap::new();
                let temp_prefix = format!(".hok-{session}-");
                let roots = [
                    (self.phone.clone(), "packages"),
                    (self.watchdog.clone(), "Watchdog"),
                ];
                for (root, prefix) in roots {
                    if !root.exists() {
                        continue;
                    }
                    directories.insert(prefix.to_owned());
                    let entries = collect_sorted_entries(&root)?;
                    for entry in entries {
                        let meta = fs::symlink_metadata(&entry).map_err(|e| os_err(&e, &entry))?;
                        if meta.file_type().is_symlink() {
                            return Err(patch_error(
                                "error_run_state",
                                &[("detail", "Fixture link")],
                            ));
                        }
                        let rel = entry
                            .strip_prefix(&root)
                            .map_err(|_| fixture_err("strip_prefix failed"))?
                            .to_string_lossy()
                            .replace('\\', "/");
                        let name = format!("{prefix}/{rel}");
                        if meta.is_dir() {
                            directories.insert(name);
                        } else if meta.is_file() {
                            let base = entry.file_name().and_then(|n| n.to_str()).unwrap_or("");
                            if base.starts_with(&temp_prefix) && base.ends_with(".tmp") {
                                continue;
                            }
                            let sha = self.digest_file(&entry, false)?;
                            files.insert(name, (sha, meta.len()));
                        }
                    }
                }
                let mut lines = Vec::with_capacity(directories.len() + files.len());
                for d in directories {
                    lines.push(format!("D {d}"));
                }
                for (name, (sha, size)) in files {
                    lines.push(format!("F {sha} {size} {name}"));
                }
                Ok(lines.join("\n"))
            }
            "directory" => {
                let name = marker["name"]
                    .as_str()
                    .ok_or_else(|| fixture_err("directory marker missing name"))?;
                let target = if name == "packages" {
                    self.phone.clone()
                } else {
                    self.resolve_remote(&format!("files/QtsVFSCache/{name}"))?
                };
                self.faults.hit("before_directory")?;
                fs::create_dir_all(&target).map_err(|e| os_err(&e, &target))?;
                self.faults.hit("after_directory")?;
                Ok(String::new())
            }
            "clear_temp" => {
                let name = marker["name"]
                    .as_str()
                    .ok_or_else(|| fixture_err("clear_temp marker missing name"))?;
                let temp = self.resolve_remote(&Self::temp_remote(session, name)?)?;
                match fs::remove_file(&temp) {
                    Ok(()) => {}
                    Err(err) if err.kind() == ErrorKind::NotFound => {}
                    Err(err) => return Err(os_err(&err, &temp)),
                }
                Ok(String::new())
            }
            "remove" => {
                let name = marker["name"]
                    .as_str()
                    .ok_or_else(|| fixture_err("remove marker missing name"))?;
                let before = &marker["before"];
                let target = self.resolve_remote(&format!("files/QtsVFSCache/{name}"))?;
                let actual = if target.exists() {
                    file_identity(&target)?
                } else {
                    Value::Null
                };
                if &actual != before {
                    return Err(patch_error("error_files_changed", &[("detail", name)]));
                }
                self.faults.hit("before_delete")?;
                fs::remove_file(&target).map_err(|e| os_err(&e, &target))?;
                self.faults.hit("after_delete")?;
                self.faults.hit("before_sync")?;
                self.faults.hit("after_sync")?;
                Ok(String::new())
            }
            "write" => {
                let name = marker["name"]
                    .as_str()
                    .ok_or_else(|| fixture_err("write marker missing name"))?;
                let before = &marker["before"];
                let after = &marker["after"];
                let upload = marker["upload"]
                    .as_str()
                    .ok_or_else(|| fixture_err("write marker missing upload"))?;
                let target = self.resolve_remote(&format!("files/QtsVFSCache/{name}"))?;
                let temporary = self.resolve_remote(&Self::temp_remote(session, name)?)?;
                let actual = if target.exists() {
                    file_identity(&target)?
                } else {
                    Value::Null
                };
                if &actual != before {
                    return Err(patch_error("error_files_changed", &[("detail", name)]));
                }
                let upload_path = self.resolve_remote(upload)?;
                self.copy_file(&upload_path, &temporary, true)?;
                let temp_sha = self.digest_file(&temporary, true)?;
                let temp_size = fs::metadata(&temporary)
                    .map_err(|e| os_err(&e, &temporary))?
                    .len();
                if json!({"sha256": temp_sha, "size": temp_size}) != *after {
                    return Err(patch_error(
                        "error_files_changed",
                        &[("detail", "temporary bytes differ")],
                    ));
                }
                self.faults.hit("before_sync")?;
                self.faults.hit("after_sync")?;
                self.rename_file(&temporary, &target)?;
                self.faults.hit("before_sync")?;
                self.faults.hit("after_sync")?;
                let live_sha = self.digest_file(&target, false)?;
                let live_size = fs::metadata(&target)
                    .map_err(|e| os_err(&e, &target))?
                    .len();
                if json!({"sha256": live_sha, "size": live_size}) != *after {
                    return Err(patch_error(
                        "error_files_changed",
                        &[("detail", "live bytes differ")],
                    ));
                }
                Ok(String::new())
            }
            _ => Err(fixture_err(format!("Unsupported transaction marker: {op}"))),
        }
    }

    pub fn shell(&mut self, command: &str) -> Result<String, PyError> {
        self.bound_operations
            .push((self.serial.clone(), "shell".to_owned()));
        self.commands.push(command.to_owned());

        if let Some(rest) = command.strip_prefix("# hok-file-transaction ") {
            let first_line = rest.split('\n').next().unwrap_or(rest);
            let marker: Value = serde_json::from_str(first_line)
                .map_err(|e| fixture_err(format!("Invalid transaction marker: {e}")))?;
            return self.dispatch_transaction(&marker);
        }
        if command.starts_with("# hok-file-upload ")
            || (command.starts_with("[ ! -L /data ] && ")
                && command.contains("mkdir -p /data/local/tmp/hokace/"))
            || (command.starts_with("[ ! -L /data/local/tmp/hokace/")
                && command.contains("chmod 644 "))
        {
            return Ok(String::new());
        }
        if command == "am get-current-user" {
            return Ok(self.android_user.to_string());
        }
        if command == format!("am force-stop {PACKAGE}") {
            return Ok(String::new());
        }
        if command == format!("pm list packages --user 0 {PACKAGE}") {
            return Ok(if self.installed.is_some() {
                format!("package:{PACKAGE}")
            } else {
                String::new()
            });
        }
        if command == format!("pm path {PACKAGE}") {
            return Ok(if self.installed.is_some() {
                format!("package:{REMOTE_APK}")
            } else {
                String::new()
            });
        }
        if command == format!("sha256sum '{REMOTE_APK}'") {
            let Some(bytes) = self.installed.as_ref() else {
                return Err(patch_error("error_apk_identity", &[("detail", "APK absent")]));
            };
            return Ok(format!("{}  {REMOTE_APK}", sha256_hex(bytes)));
        }
        if command.ends_with("packages/1/1.info") {
            let info = self.phone.join("1/1.info");
            if info.is_file() {
                return fs::read_to_string(&info).map_err(|e| os_err(&e, &info));
            }
            return Ok(String::new());
        }

        let inner = if command.starts_with("run-as ") {
            let tokens = shlex_split(command)?;
            tokens
                .last()
                .cloned()
                .ok_or_else(|| fixture_err(format!("Empty run-as command: {command}")))?
        } else {
            command.to_owned()
        };

        for part in inner.split(" && ") {
            let tokens = shlex_split(part)?;
            if tokens.is_empty() {
                continue;
            }
            match tokens.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
                ["mkdir", "-p", dir] => {
                    let target = self.resolve_remote(dir)?;
                    fs::create_dir_all(&target).map_err(|e| os_err(&e, &target))?;
                }
                ["rm", "-rf", target_str] => {
                    if *target_str == "files/QtsVFSCache/Watchdog/*" {
                        continue;
                    }
                    let target = self.resolve_remote(target_str)?;
                    if target == self.upload {
                        let _ = fs::remove_dir_all(&target);
                        fs::create_dir_all(&target).map_err(|e| os_err(&e, &target))?;
                    } else if target.is_dir() {
                        fs::remove_dir_all(&target).map_err(|e| os_err(&e, &target))?;
                    } else if target.exists() {
                        fs::remove_file(&target).map_err(|e| os_err(&e, &target))?;
                    }
                }
                ["rm", "-f", target_str] => {
                    let target = self.resolve_remote(target_str)?;
                    match fs::remove_file(&target) {
                        Ok(()) => {}
                        Err(err) if err.kind() == ErrorKind::NotFound => {}
                        Err(err) => return Err(os_err(&err, &target)),
                    }
                }
                ["chmod", ..] if tokens.len() >= 3 => {
                    let _ = self.resolve_remote(tokens.last().unwrap())?;
                }
                ["cp", ..] if tokens.len() >= 3 => {
                    let source = &tokens[tokens.len() - 2];
                    let destination = &tokens[tokens.len() - 1];
                    let target = self.resolve_remote(destination.trim_end_matches('/'))?;
                    if let Some(dir) = source.strip_suffix("/*") {
                        let src_dir = self.resolve_remote(dir)?;
                        let mut children: Vec<PathBuf> = fs::read_dir(&src_dir)
                            .map_err(|e| os_err(&e, &src_dir))?
                            .filter_map(Result::ok)
                            .map(|e| e.path())
                            .collect();
                        children.sort();
                        for path in children {
                            let file_name = path.file_name().unwrap();
                            self.copy_file(&path, &target.join(file_name), false)?;
                        }
                    } else {
                        let src = self.resolve_remote(source)?;
                        let temporary = target
                            .file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.ends_with(".tmp"));
                        self.copy_file(&src, &target, temporary)?;
                    }
                }
                ["mv", ..] if tokens.len() >= 3 => {
                    let src = self.resolve_remote(&tokens[tokens.len() - 2])?;
                    let dst = self.resolve_remote(&tokens[tokens.len() - 1])?;
                    self.rename_file(&src, &dst)?;
                }
                ["sha256sum", target_str] => {
                    let path = self.resolve_remote(target_str)?;
                    let temporary = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.ends_with(".tmp"));
                    let hex = self.digest_file(&path, temporary)?;
                    return Ok(format!("{hex}  {target_str}\n"));
                }
                ["sync", ..] => {
                    self.faults.hit("before_sync")?;
                    self.faults.hit("after_sync")?;
                }
                ["pm", "path", pkg] if *pkg == PACKAGE => {
                    return Ok(if self.installed.is_some() {
                        format!("package:{REMOTE_APK}")
                    } else {
                        String::new()
                    });
                }
                _ => {
                    return Err(fixture_err(format!("Unsupported fake shell: {part}")));
                }
            }
        }
        Ok(String::new())
    }

    pub fn push(&mut self, source: &Path, destination: &str) -> Result<(), PyError> {
        self.bound_operations
            .push((self.serial.clone(), "push".to_owned()));
        if let Some(limit) = self.fail_after {
            if self.pushed.len() >= limit {
                return Err(patch_error(
                    "error_adb_failed",
                    &[("command", "push"), ("output", "cable pulled")],
                ));
            }
        }
        self.faults.hit("before_upload")?;
        let target = self.resolve_remote(destination)?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| os_err(&e, parent))?;
        }
        let data = fs::read(source).map_err(|e| os_err(&e, source))?;
        fs::write(&target, &data).map_err(|e| os_err(&e, &target))?;
        if let Some(rel) = destination.split_once("/hokace/").map(|(_, r)| r) {
            self.pushed.push(rel.to_owned());
        }
        *self.faults.bytes.entry("upload".to_owned()).or_insert(0) += data.len() as u64;
        self.faults.hit("after_upload")?;
        Ok(())
    }

    pub fn install(&mut self, apk: &Path) -> Result<String, PyError> {
        self.install_attempts += 1;
        self.faults.hit("before_install_commit")?;
        if let Some(refusal) = &self.install_refusal {
            return Ok(refusal.clone());
        }
        let bytes = match &self.install_override {
            Some(over) => over.clone(),
            None => fs::read(apk).map_err(|e| os_err(&e, apk))?,
        };
        *self.faults.bytes.entry("install".to_owned()).or_insert(0) += bytes.len() as u64;
        self.installed = Some(bytes);
        self.faults.hit("after_install_commit")?;
        if let Some(stem) = apk.file_stem().and_then(|s| s.to_str()) {
            self.events.push(format!("install:{stem}"));
        }
        Ok(self.install_reply.clone())
    }

    pub fn exec_out(&mut self, command: &str) -> Result<Vec<u8>, PyError> {
        self.bound_operations
            .push((self.serial.clone(), "exec-out".to_owned()));
        if command.contains("sha256sum") {
            if let Some(garble) = &self.garble {
                return Ok(garble.as_bytes().to_vec());
            }
            let mut out = String::new();
            for entry in collect_sorted_entries(&self.phone)? {
                if entry.is_file() {
                    let rel = entry
                        .strip_prefix(&self.phone)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    let hex = self.digest_file(&entry, false)?;
                    out.push_str(&format!("{hex}  ./{rel}\n"));
                }
            }
            return Ok(out.into_bytes());
        }
        if command.ends_with(" -C files/QtsVFSCache Watchdog") {
            let mut builder = tar::Builder::new(Vec::new());
            builder
                .append_dir_all("Watchdog", &self.watchdog)
                .map_err(|e| os_err(&e, &self.watchdog))?;
            let bytes = builder.into_inner().map_err(|e| fixture_err(e.to_string()))?;
            self.tars.push(json!("watchdog"));
            return Ok(bytes);
        }
        let whole = command.ends_with(" packages Watchdog");
        let names: Vec<String> = if whole {
            collect_sorted_entries(&self.phone)?
                .into_iter()
                .filter(|p| p.is_file())
                .map(|p| {
                    p.strip_prefix(&self.phone)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/")
                })
                .collect()
        } else if let Some((_, rest)) = command.split_once(" -C files/QtsVFSCache/packages ") {
            rest.split_whitespace().map(str::to_owned).collect()
        } else {
            return Err(fixture_err(format!("Unsupported fake exec-out: {command}")));
        };
        self.tars
            .push(if whole { json!("whole") } else { json!(names) });
        let mut builder = tar::Builder::new(Vec::new());
        for name in &names {
            let src = self.phone.join(name);
            let arc = if whole {
                format!("packages/{name}")
            } else {
                name.clone()
            };
            builder
                .append_path_with_name(&src, &arc)
                .map_err(|e| os_err(&e, &src))?;
        }
        let mut bytes = builder.into_inner().map_err(|e| fixture_err(e.to_string()))?;
        if self.truncate && !whole && bytes.len() > 512 {
            bytes.truncate(512);
        }
        Ok(bytes)
    }

    pub fn run_adb_bytes(&mut self, args: &[String]) -> Result<Vec<u8>, PyError> {
        let mut slice = args;
        if slice.len() >= 2 && slice[0] == "-s" {
            if slice[1] != self.serial {
                return Err(patch_error("error_run_target", &[("detail", &slice[1])]));
            }
            slice = &slice[2..];
        }
        let Some(cmd) = slice.first().map(String::as_str) else {
            return Err(fixture_err("Empty fake adb command"));
        };
        match (cmd, &slice[1..]) {
            ("devices", []) => Ok(format!("List of devices attached\n{}\tdevice\n", self.serial)
                .into_bytes()),
            ("start-server", []) => Ok(Vec::new()),
            ("shell", [script]) => Ok(self.shell(script)?.into_bytes()),
            ("exec-out", [script]) => self.exec_out(script),
            ("push", [src, dst]) => {
                self.push(Path::new(src), dst)?;
                Ok(Vec::new())
            }
            ("pull", [remote, dst]) if remote == REMOTE_APK => {
                self.bound_operations
                    .push((self.serial.clone(), "pull".to_owned()));
                let Some(bytes) = self.installed.as_ref() else {
                    return Err(patch_error(
                        "error_apk_identity",
                        &[("detail", "APK absent")],
                    ));
                };
                let target = Path::new(dst);
                fs::write(target, bytes).map_err(|e| os_err(&e, target))?;
                Ok(Vec::new())
            }
            ("install", [flag, apk]) if flag == "-r" => {
                self.bound_operations
                    .push((self.serial.clone(), "install".to_owned()));
                Ok(self.install(Path::new(apk))?.into_bytes())
            }
            ("uninstall", [pkg]) if pkg == PACKAGE => {
                self.bound_operations
                    .push((self.serial.clone(), "uninstall".to_owned()));
                self.uninstall_attempts += 1;
                self.installed = None;
                Ok(Vec::new())
            }
            _ => Err(fixture_err(format!("Unsupported fake adb: {args:?}"))),
        }
    }

    pub fn run_adb_output(&mut self, args: &[OsString]) -> Output {
        let str_args: Vec<String> = args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        match self.run_adb_bytes(&str_args) {
            Ok(stdout) => Output {
                success: true,
                stdout,
                stderr: Vec::new(),
            },
            Err(error) => Output {
                success: false,
                stdout: Vec::new(),
                stderr: error.message.into_bytes(),
            },
        }
    }
}

impl Adb for FakeAdb {
    fn serial(&self) -> &str {
        &self.serial
    }

    fn android_user(&self) -> u32 {
        self.android_user
    }

    fn shell(&mut self, command: &str) -> Result<String, PyError> {
        FakeAdb::shell(self, command)
    }

    fn push(&mut self, source: &Path, destination: &str) -> Result<(), PyError> {
        FakeAdb::push(self, source, destination)
    }
}

impl adb_device::Runner for FakeAdb {
    fn run(
        &mut self,
        _: &Path,
        args: &[OsString],
        _: Duration,
    ) -> Result<Output, PyError> {
        let str_args: Vec<String> = args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let stdout = self.run_adb_bytes(&str_args)?;
        Ok(Output {
            success: true,
            stdout,
            stderr: Vec::new(),
        })
    }
}

fn collect_sorted_entries(root: &Path) -> Result<Vec<PathBuf>, PyError> {
    let mut result = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let mut children: Vec<PathBuf> = fs::read_dir(&dir)
            .map_err(|e| os_err(&e, &dir))?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .collect();
        children.sort();
        for child in children {
            let meta = fs::symlink_metadata(&child).map_err(|e| os_err(&e, &child))?;
            result.push(child.clone());
            if meta.is_dir() && !meta.file_type().is_symlink() {
                stack.push(child);
            }
        }
    }
    result.sort();
    Ok(result)
}

fn shlex_split(input: &str) -> Result<Vec<String>, PyError> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        match quote {
            Some('\'') => {
                if ch == '\'' {
                    quote = None;
                } else {
                    current.push(ch);
                }
            }
            Some('"') => {
                if ch == '"' {
                    quote = None;
                } else if ch == '\\' {
                    if let Some(&next) = chars.peek() {
                        if matches!(next, '"' | '\\' | '$' | '`') {
                            current.push(chars.next().unwrap());
                        } else {
                            current.push(ch);
                        }
                    } else {
                        current.push(ch);
                    }
                } else {
                    current.push(ch);
                }
            }
            Some(_) => unreachable!(),
            None => match ch {
                '\'' | '"' => {
                    quote = Some(ch);
                    in_token = true;
                }
                '\\' => {
                    in_token = true;
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                }
                c if c.is_ascii_whitespace() => {
                    if in_token {
                        tokens.push(std::mem::take(&mut current));
                        in_token = false;
                    }
                }
                _ => {
                    current.push(ch);
                    in_token = true;
                }
            },
        }
    }
    if quote.is_some() {
        return Err(fixture_err(format!("Unclosed quote in fake shell: {input}")));
    }
    if in_token {
        tokens.push(current);
    }
    Ok(tokens)
}
