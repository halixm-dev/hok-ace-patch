//! Platform-agnostic Android privileged worker trait and desktop fake worker (Ticket 08).
//!
//! `hokace-core` remains free of JNI/Android dependencies; on Android, `hokace-bridge`
//! implements `AndroidWorker` over Ticket 02's `RustWorkerBridge` JNI methods, while desktop
//! tests drive the full state machine against `FakeAndroidWorker`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::android_stores::policy::{GAME_PACKAGE, sha256_file, validate_game_relative_path};

/// Errors returned by `AndroidWorker` or `PackageMetadataProvider`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerError {
    /// Binder died or worker disconnected mid-call.
    Disconnected(String),
    /// Remote IPC call failed (`android.os.RemoteException`).
    Remote(String),
    /// Stream ended early (`EOFException`).
    Eof(String),
    /// Transfer or wait timed out (`TimeoutException`).
    Timeout(String),
    /// Domain refusal or verification failure from the worker or game state.
    Refusal(String),
    /// Local I/O error.
    Io(String),
}

impl WorkerError {
    /// True when the error represents a shell provider / worker loss rather than a verdict
    /// on the installed app or game files (`InstalledGameVerifier.providerLost`).
    pub fn is_provider_loss(&self, binder_alive: bool) -> bool {
        !binder_alive
            || matches!(
                self,
                Self::Disconnected(_) | Self::Remote(_) | Self::Eof(_) | Self::Timeout(_)
            )
    }

    pub fn message(&self) -> &str {
        match self {
            Self::Disconnected(m)
            | Self::Remote(m)
            | Self::Eof(m)
            | Self::Timeout(m)
            | Self::Refusal(m)
            | Self::Io(m) => m,
        }
    }
}

impl fmt::Display for WorkerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for WorkerError {}

impl WorkerError {
    /// Read `RustWorkerBridge.describeFailure`: `<kind>\n<message>`.
    pub fn from_report(report: &str) -> Self {
        let (kind, message) = report.split_once('\n').unwrap_or(("", report));
        let message = message.to_owned();
        match kind {
            "disconnected" => Self::Disconnected(message),
            "remote" => Self::Remote(message),
            "eof" => Self::Eof(message),
            "timeout" => Self::Timeout(message),
            _ => Self::Refusal(message),
        }
    }
}

impl From<io::Error> for WorkerError {
    fn from(err: io::Error) -> Self {
        if err.kind() == io::ErrorKind::UnexpectedEof {
            Self::Eof(err.to_string())
        } else if err.kind() == io::ErrorKind::TimedOut {
            Self::Timeout(err.to_string())
        } else {
            Self::Io(err.to_string())
        }
    }
}

/// Package metadata reported by Android's `PackageManager` for the installed game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledPackageMeta {
    pub package_name: String,
    pub version_code: i64,
    pub version_name: String,
    pub certificate_sha256: String,
    pub debuggable: bool,
}

/// Platform seam for reading Android `PackageManager` info for the installed game.
pub trait PackageMetadataProvider: Send + Sync {
    fn installed_game_meta(&self) -> Result<InstalledPackageMeta, WorkerError>;
}

/// Privileged device worker contract mirroring `IPrivilegedDeviceService.aidl`.
pub trait AndroidWorker: Send + Sync {
    fn is_alive(&self) -> bool;
    fn diagnostics(&self) -> Result<String, WorkerError>;
    fn game_apk_info(&self) -> Result<String, WorkerError>;
    fn copy_game_apk(&self, destination: &mut dyn Write) -> Result<String, WorkerError>;
    fn force_stop_game(&self) -> Result<(), WorkerError>;
    fn replace_game_apk(&self, source: &Path, length: u64) -> Result<String, WorkerError>;
    fn snapshot_game(
        &self,
        destination: &mut dyn Write,
        maximum_bytes: u64,
    ) -> Result<String, WorkerError>;
    fn hash_game_snapshot(
        &self,
        destination: &mut dyn Write,
        maximum_bytes: u64,
    ) -> Result<String, WorkerError>;
    fn snapshot_game_metadata(
        &self,
        destination: &mut dyn Write,
        maximum_bytes: u64,
    ) -> Result<String, WorkerError>;
    fn snapshot_game_files(
        &self,
        selection: &Path,
        destination: &mut dyn Write,
        maximum_bytes: u64,
    ) -> Result<String, WorkerError>;
    fn validate_game_snapshot(&self, manifest_path: &Path) -> Result<String, WorkerError>;
    fn write_game_file(
        &self,
        session: &str,
        relative: &str,
        source: &Path,
        length: u64,
        sha256: &str,
    ) -> Result<String, WorkerError>;
    fn clear_game_watchdog(&self) -> Result<(), WorkerError>;
    fn clear_session_temp(&self, session: &str, relative: &str) -> Result<(), WorkerError>;
    fn restore_watchdog_directory(&self, relative: &str) -> Result<(), WorkerError>;
    fn first_setup_game_absent(&self) -> Result<bool, WorkerError>;
    fn remove_game_for_first_setup(&self, expected_source_sha256: &str)
    -> Result<(), WorkerError>;
    fn install_first_setup_game(
        &self,
        source: &Path,
        length: u64,
    ) -> Result<String, WorkerError>;
    fn validate_first_setup_source(&self, expected_source_sha256: &str)
    -> Result<(), WorkerError>;
    fn estimate_game_snapshot(&self) -> Result<String, WorkerError>;
    fn check_game_profiles(&self) -> Result<(), WorkerError>;
    fn release_replaced_game_apks(&self) -> Result<String, WorkerError>;
    fn delete_game_file(
        &self,
        session: &str,
        relative: &str,
        sha256: &str,
    ) -> Result<(), WorkerError>;
    fn reconcile_game_files(
        &self,
        session: &str,
        operation: &str,
        relative: &str,
        policy_path: &Path,
        source: Option<(&Path, u64, &str)>,
    ) -> Result<String, WorkerError>;
    fn copy_s2_update(&self, destination: Option<&mut dyn Write>) -> Result<bool, WorkerError>;
}

/// Internal state of `FakeAndroidWorker` for desktop end-to-end tests.
#[derive(Debug)]
pub struct FakeWorkerState {
    pub alive: bool,
    /// Root directory holding simulated `packages/` and `Watchdog/` live game files.
    pub game_data_root: PathBuf,
    /// Installed APK file on disk (when `game_installed` is true).
    pub installed_apk: Option<PathBuf>,
    pub installed_meta: Option<InstalledPackageMeta>,
    /// What `PackageManager` would read from each APK, keyed by its digest. An install of a
    /// registered APK updates `installed_meta`, as a real install does.
    pub known_apks: BTreeMap<String, InstalledPackageMeta>,
    /// The S2 APK the game downloaded, if any.
    pub s2_update: Option<PathBuf>,
    /// Recorded method invocations for assertions.
    pub calls: Vec<String>,
    /// Recorded shard selections passed to `snapshot_game_files`, in call order.
    pub snapshot_file_selections: Vec<Vec<String>>,
    /// Optional forced error on the next call whose record contains this text.
    pub fail_next: Option<(String, WorkerError)>,
    /// Every install fails as when the player misses or refuses the phone's install request.
    pub installs_blocked: bool,
    /// Simulated bytes freed by `release_replaced_game_apks`.
    pub replaced_apk_freed_bytes: i64,
}

/// Desktop fake worker backed by a real temporary directory for live game files and APKs.
#[derive(Debug, Clone)]
pub struct FakeAndroidWorker {
    pub state: Arc<Mutex<FakeWorkerState>>,
}

impl FakeAndroidWorker {
    pub fn new(game_data_root: PathBuf) -> Self {
        Self {
            state: Arc::new(Mutex::new(FakeWorkerState {
                alive: true,
                game_data_root,
                installed_apk: None,
                installed_meta: None,
                known_apks: BTreeMap::new(),
                s2_update: None,
                snapshot_file_selections: Vec::new(),
                calls: Vec::new(),
                fail_next: None,
                installs_blocked: false,
                replaced_apk_freed_bytes: 0,
            })),
        }
    }

    pub fn set_installed_apk(&self, apk_path: PathBuf, meta: InstalledPackageMeta) {
        let mut s = self.state.lock().expect("lock");
        s.installed_apk = Some(apk_path);
        s.installed_meta = Some(meta);
    }

    /// Tell the fake phone what it reads from the APK with this digest once installed.
    pub fn register_apk(&self, sha256: impl Into<String>, meta: InstalledPackageMeta) {
        self.state
            .lock()
            .expect("lock")
            .known_apks
            .insert(sha256.into(), meta);
    }

    /// Install `source` as the game app: the phone keeps its own copy, next to the game data.
    fn install_apk(&self, source: &Path, length: u64) -> Result<String, WorkerError> {
        if fs::metadata(source)?.len() != length {
            return Err(WorkerError::Refusal("APK length mismatch".to_owned()));
        }
        let digest = sha256_file(source).map_err(|e| WorkerError::Io(e.to_string()))?;
        let mut s = self.state.lock().expect("lock");
        if s.installs_blocked {
            return Err(WorkerError::Refusal(
                "Device command failed (1): \nFailure [INSTALL_FAILED_USER_RESTRICTED: Install canceled by user]"
                    .to_owned(),
            ));
        }
        let installed = s.game_data_root.with_extension(format!("{digest}.apk"));
        if !installed.is_file() {
            io::copy(&mut File::open(source)?, &mut File::create(&installed)?)?;
        }
        if let Some(meta) = s.known_apks.get(&digest).cloned() {
            s.installed_meta = Some(meta);
        }
        s.installed_apk = Some(installed);
        Ok(json!({"status": "ok", "bytes": length}).to_string())
    }

    pub fn set_alive(&self, alive: bool) {
        self.state.lock().expect("lock").alive = alive;
    }

    pub fn set_installs_blocked(&self, blocked: bool) {
        self.state.lock().expect("lock").installs_blocked = blocked;
    }

    pub fn snapshot_file_selections(&self) -> Vec<Vec<String>> {
        self.state
            .lock()
            .expect("lock")
            .snapshot_file_selections
            .clone()
    }

    pub fn inject_error(&self, call: impl Into<String>, error: WorkerError) {
        self.state.lock().expect("lock").fail_next = Some((call.into(), error));
    }

    pub fn calls(&self) -> Vec<String> {
        self.state.lock().expect("lock").calls.clone()
    }

    fn record_and_check(&self, label: String) -> Result<(), WorkerError> {
        let mut s = self.state.lock().expect("lock");
        if !s.alive {
            return Err(WorkerError::Disconnected(
                "Worker service disconnected".to_owned(),
            ));
        }
        s.calls.push(label.clone());
        if let Some((call, _)) = &s.fail_next
            && label.contains(call)
        {
            let (_, err) = s.fail_next.take().expect("fail_next");
            return Err(err);
        }
        Ok(())
    }

    fn collect_live_files(root: &Path) -> Result<BTreeMap<String, (u64, String)>, WorkerError> {
        let mut out = BTreeMap::new();
        for sub in ["packages", "Watchdog"] {
            let dir = root.join(sub);
            if !dir.is_dir() {
                continue;
            }
            walk_files(root, &dir, &mut out)?;
        }
        Ok(out)
    }

    fn check_policy_entry(
        root: &Path,
        relative: &str,
        entry: &Map<String, Value>,
    ) -> Result<(), WorkerError> {
        let path = root.join(relative);
        if path.exists() {
            if !path.is_file() {
                return Err(WorkerError::Refusal(format!(
                    "Unexpected non-file: {relative}"
                )));
            }
            let len = fs::metadata(&path)?.len();
            let digest = sha256_file(&path).map_err(|e| WorkerError::Io(e.to_string()))?;
            let states = entry
                .get("states")
                .and_then(Value::as_array)
                .ok_or_else(|| WorkerError::Refusal("Invalid policy states".to_owned()))?;
            let ok = states.iter().any(|st| {
                st.get("sha256").and_then(Value::as_str) == Some(digest.as_str())
                    && st.get("bytes").and_then(Value::as_u64) == Some(len)
            });
            if !ok {
                return Err(WorkerError::Refusal(format!(
                    "Unexpected live bytes: {relative}"
                )));
            }
        } else if !entry
            .get("absent")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Err(WorkerError::Refusal(format!(
                "Unexpected missing file: {relative}"
            )));
        }
        Ok(())
    }
}

/// Recreate `Watchdog` as an empty, real directory after its old contents were audited/deleted.
/// Mirrors `RecoveryFilePolicy.clearWatchdogScript` and Kotlin's `clearGameWatchdog`: the target
/// must not be a link, and the resulting directory is verified empty rather than merely created.
fn recreate_empty_watchdog(root: &Path) -> Result<(), WorkerError> {
    let wd = root.join("Watchdog");
    if let Ok(meta) = fs::symlink_metadata(&wd) {
        if meta.file_type().is_symlink() {
            return Err(WorkerError::Refusal(
                "Watchdog must not be a link".to_owned(),
            ));
        }
        if !meta.is_dir() {
            return Err(WorkerError::Refusal(
                "Watchdog must be a directory".to_owned(),
            ));
        }
        fs::remove_dir_all(&wd)?;
    }
    fs::create_dir(&wd)?;
    let meta = fs::symlink_metadata(&wd)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(WorkerError::Refusal(
            "Watchdog was not recreated as a directory".to_owned(),
        ));
    }
    if fs::read_dir(&wd)?.next().is_some() {
        return Err(WorkerError::Refusal(
            "Watchdog is not empty after clearing".to_owned(),
        ));
    }
    Ok(())
}

fn walk_files(
    base: &Path,
    dir: &Path,
    out: &mut BTreeMap<String, (u64, String)>,
) -> Result<(), WorkerError> {
    let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            return Err(WorkerError::Refusal(format!(
                "Unexpected link: {}",
                path.display()
            )));
        }
        if meta.is_dir() {
            walk_files(base, &path, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(base)
                .map_err(|e| WorkerError::Io(e.to_string()))?
                .to_string_lossy()
                .replace('\\', "/");
            let digest = sha256_file(&path).map_err(|e| WorkerError::Io(e.to_string()))?;
            out.insert(rel, (meta.len(), digest));
        }
    }
    Ok(())
}

impl PackageMetadataProvider for FakeAndroidWorker {
    fn installed_game_meta(&self) -> Result<InstalledPackageMeta, WorkerError> {
        let s = self.state.lock().expect("lock");
        s.installed_meta
            .clone()
            .ok_or_else(|| WorkerError::Refusal("Game is not installed".to_owned()))
    }
}

impl AndroidWorker for FakeAndroidWorker {
    fn is_alive(&self) -> bool {
        self.state.lock().expect("lock").alive
    }

    fn diagnostics(&self) -> Result<String, WorkerError> {
        self.record_and_check("diagnostics".to_owned())?;
        Ok(json!({"uid": 2000, "protocol": 13, "fake": true}).to_string())
    }

    fn game_apk_info(&self) -> Result<String, WorkerError> {
        self.record_and_check("game_apk_info".to_owned())?;
        let s = self.state.lock().expect("lock");
        let Some(apk) = &s.installed_apk else {
            return Err(WorkerError::Refusal(
                "The game is not installed for the phone's main user".to_owned(),
            ));
        };
        let meta = fs::metadata(apk)?;
        let sha = sha256_file(apk).map_err(|e| WorkerError::Io(e.to_string()))?;
        Ok(json!({
            "package": GAME_PACKAGE,
            "bytes": meta.len(),
            "sha256": sha,
        })
        .to_string())
    }

    fn copy_game_apk(&self, destination: &mut dyn Write) -> Result<String, WorkerError> {
        self.record_and_check("copy_game_apk".to_owned())?;
        let apk = {
            let s = self.state.lock().expect("lock");
            s.installed_apk
                .clone()
                .ok_or_else(|| WorkerError::Refusal("Game is not installed".to_owned()))?
        };
        let mut file = File::open(&apk)?;
        let mut hasher = Sha256::new();
        let mut total = 0u64;
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            destination.write_all(&buf[..n])?;
            hasher.update(&buf[..n]);
            total += n as u64;
        }
        destination.flush()?;
        let sha_copy: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        Ok(json!({
            "bytes": total,
            "sha256": sha_copy,
        })
        .to_string())
    }

    fn force_stop_game(&self) -> Result<(), WorkerError> {
        self.record_and_check("force_stop_game".to_owned())
    }

    fn replace_game_apk(&self, source: &Path, length: u64) -> Result<String, WorkerError> {
        self.record_and_check(format!("replace_game_apk:{}", source.display()))?;
        self.install_apk(source, length)
    }

    fn snapshot_game(
        &self,
        destination: &mut dyn Write,
        maximum_bytes: u64,
    ) -> Result<String, WorkerError> {
        self.record_and_check("snapshot_game".to_owned())?;
        let root = self.state.lock().expect("lock").game_data_root.clone();
        let mut tar_bytes = Vec::new();
        {
            let mut builder = tar::Builder::new(&mut tar_bytes);
            for sub in ["packages", "Watchdog"] {
                let dir = root.join(sub);
                if dir.is_dir() {
                    builder.append_dir_all(sub, &dir)?;
                }
            }
            builder.finish()?;
        }
        let total = tar_bytes.len() as u64;
        if total > maximum_bytes {
            return Err(WorkerError::Refusal(format!(
                "Snapshot exceeded budget: {total} > {maximum_bytes}"
            )));
        }
        destination.write_all(&tar_bytes)?;
        destination.flush()?;
        let mut hasher = Sha256::new();
        hasher.update(&tar_bytes);
        let sha_snap: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        Ok(json!({
            "bytes": total,
            "sha256": sha_snap,
        })
        .to_string())
    }

    fn hash_game_snapshot(
        &self,
        destination: &mut dyn Write,
        maximum_bytes: u64,
    ) -> Result<String, WorkerError> {
        self.record_and_check("hash_game_snapshot".to_owned())?;
        let root = self.state.lock().expect("lock").game_data_root.clone();
        let mut dirs = BTreeSet::new();
        let mut files = BTreeMap::new();
        fn walk(
            base: &Path,
            dir: &Path,
            dirs: &mut BTreeSet<String>,
            files: &mut BTreeMap<String, (u64, String)>,
        ) -> Result<(), WorkerError> {
            let rel_dir = dir
                .strip_prefix(base)
                .map_err(|e| WorkerError::Io(e.to_string()))?
                .to_string_lossy()
                .replace('\\', "/");
            if !rel_dir.is_empty() {
                dirs.insert(rel_dir);
            }
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                let meta = fs::symlink_metadata(entry.path())?;
                if meta.file_type().is_symlink() {
                    return Err(WorkerError::Refusal(
                        "Snapshot contains symlink".to_owned(),
                    ));
                }
                if meta.is_dir() {
                    walk(base, &entry.path(), dirs, files)?;
                } else if meta.is_file() {
                    let rel = entry
                        .path()
                        .strip_prefix(base)
                        .map_err(|e| WorkerError::Io(e.to_string()))?
                        .to_string_lossy()
                        .replace('\\', "/");
                    let sha = sha256_file(&entry.path())
                        .map_err(|e| WorkerError::Io(e.to_string()))?;
                    files.insert(rel, (meta.len(), sha));
                } else {
                    return Err(WorkerError::Refusal(
                        "Snapshot contains non-regular entry".to_owned(),
                    ));
                }
            }
            Ok(())
        }
        for sub in ["packages", "Watchdog"] {
            let dir = root.join(sub);
            if dir.is_dir() {
                walk(&root, &dir, &mut dirs, &mut files)?;
            }
        }
        let mut payload = String::new();
        for d in dirs {
            payload.push_str(&format!("D\t{d}\n"));
        }
        for (rel, (len, sha)) in files {
            payload.push_str(&format!("F\t{len}\t{sha}\t{rel}\n"));
        }
        let raw = payload.into_bytes();
        let total = raw.len() as u64;
        if total > maximum_bytes {
            return Err(WorkerError::Refusal(format!(
                "Snapshot hash stream exceeded budget: {total} > {maximum_bytes}"
            )));
        }
        destination.write_all(&raw)?;
        destination.flush()?;
        let mut hasher = Sha256::new();
        hasher.update(&raw);
        let sha_stream: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Ok(json!({
            "bytes": total,
            "sha256": sha_stream,
        })
        .to_string())
    }

    fn snapshot_game_metadata(
        &self,
        destination: &mut dyn Write,
        maximum_bytes: u64,
    ) -> Result<String, WorkerError> {
        self.record_and_check("snapshot_game_metadata".to_owned())?;
        let root = self.state.lock().expect("lock").game_data_root.clone();
        let mut tar_bytes = Vec::new();
        {
            let mut builder = tar::Builder::new(&mut tar_bytes);
            fn append_meta(
                base: &Path,
                dir: &Path,
                builder: &mut tar::Builder<&mut Vec<u8>>,
            ) -> Result<(), WorkerError> {
                let rel_dir = dir
                    .strip_prefix(base)
                    .map_err(|e| WorkerError::Io(e.to_string()))?
                    .to_string_lossy()
                    .replace('\\', "/");
                if !rel_dir.is_empty() {
                    builder.append_dir(&rel_dir, dir)?;
                }
                let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<Result<_, _>>()?;
                entries.sort_by_key(|e| e.file_name());
                for entry in entries {
                    let path = entry.path();
                    let meta = fs::symlink_metadata(&path)?;
                    if meta.file_type().is_symlink() {
                        return Err(WorkerError::Refusal(
                            "Snapshot contains symlink".to_owned(),
                        ));
                    }
                    if meta.is_dir() {
                        append_meta(base, &path, builder)?;
                    } else if meta.is_file() {
                        let rel = path
                            .strip_prefix(base)
                            .map_err(|e| WorkerError::Io(e.to_string()))?
                            .to_string_lossy()
                            .replace('\\', "/");
                        if crate::mobile_snapshot::is_metadata_file(&rel) {
                            builder.append_path_with_name(&path, &rel)?;
                        }
                    } else {
                        return Err(WorkerError::Refusal(
                            "Snapshot contains non-regular entry".to_owned(),
                        ));
                    }
                }
                Ok(())
            }
            for sub in ["packages", "Watchdog"] {
                let dir = root.join(sub);
                if dir.is_dir() {
                    append_meta(&root, &dir, &mut builder)?;
                }
            }
            builder.finish()?;
        }
        let total = tar_bytes.len() as u64;
        if total > maximum_bytes {
            return Err(WorkerError::Refusal(format!(
                "Snapshot metadata exceeded budget: {total} > {maximum_bytes}"
            )));
        }
        destination.write_all(&tar_bytes)?;
        destination.flush()?;
        let mut hasher = Sha256::new();
        hasher.update(&tar_bytes);
        let sha_snap: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Ok(json!({
            "bytes": total,
            "sha256": sha_snap,
        })
        .to_string())
    }

    fn snapshot_game_files(
        &self,
        selection: &Path,
        destination: &mut dyn Write,
        maximum_bytes: u64,
    ) -> Result<String, WorkerError> {
        self.record_and_check("snapshot_game_files".to_owned())?;
        let root = self.state.lock().expect("lock").game_data_root.clone();
        let raw = fs::read(selection)?;
        if raw.len() > 4 * 1024 * 1024 {
            return Err(WorkerError::Refusal("Selection list too large".to_owned()));
        }
        let text = std::str::from_utf8(&raw)
            .map_err(|_| WorkerError::Refusal("Selection list is not UTF-8".to_owned()))?;
        let mut seen = BTreeSet::new();
        let mut paths = Vec::new();
        for line in text.lines() {
            if line.is_empty() {
                continue;
            }
            if !crate::mobile_snapshot::is_shard_file(line) {
                return Err(WorkerError::Refusal(format!(
                    "Invalid shard selection path: {line}"
                )));
            }
            if !seen.insert(line.to_owned()) {
                return Err(WorkerError::Refusal(format!(
                    "Duplicate shard selection path: {line}"
                )));
            }
            paths.push(line.to_owned());
        }
        if paths.is_empty() {
            return Err(WorkerError::Refusal("Selection list is empty".to_owned()));
        }
        self.state
            .lock()
            .expect("lock")
            .snapshot_file_selections
            .push(paths.clone());
        let mut tar_bytes = Vec::new();
        {
            let mut builder = tar::Builder::new(&mut tar_bytes);
            for rel in &paths {
                let target = root.join(rel);
                let meta = fs::symlink_metadata(&target).map_err(|_| {
                    WorkerError::Refusal(format!("Selected shard missing: {rel}"))
                })?;
                if meta.file_type().is_symlink() || !meta.is_file() {
                    return Err(WorkerError::Refusal(format!(
                        "Selected shard is not a regular file: {rel}"
                    )));
                }
                builder.append_path_with_name(&target, rel)?;
            }
            builder.finish()?;
        }
        let total = tar_bytes.len() as u64;
        if total > maximum_bytes {
            return Err(WorkerError::Refusal(format!(
                "Selected snapshot files exceeded budget: {total} > {maximum_bytes}"
            )));
        }
        destination.write_all(&tar_bytes)?;
        destination.flush()?;
        let mut hasher = Sha256::new();
        hasher.update(&tar_bytes);
        let sha_snap: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Ok(json!({
            "bytes": total,
            "sha256": sha_snap,
        })
        .to_string())
    }

    fn validate_game_snapshot(&self, manifest_path: &Path) -> Result<String, WorkerError> {
        self.record_and_check(format!("validate_game_snapshot:{}", manifest_path.display()))?;
        let root = self.state.lock().expect("lock").game_data_root.clone();
        let bytes = fs::read(manifest_path)?;
        let manifest: Value = serde_json::from_slice(&bytes)
            .map_err(|e| WorkerError::Refusal(format!("Invalid manifest: {e}")))?;
        if manifest.get("schema").is_some() {
            crate::mobile_snapshot::stored_paths(&manifest)
                .map_err(|e| WorkerError::Refusal(e.message))?;
        }
        let expected_files = manifest
            .get("files")
            .and_then(Value::as_object)
            .ok_or_else(|| WorkerError::Refusal("Manifest missing files".to_owned()))?;
        let actual_files = Self::collect_live_files(&root)?;
        let expected_keys: BTreeSet<&str> = expected_files.keys().map(String::as_str).collect();
        let actual_keys: BTreeSet<&str> = actual_files.keys().map(String::as_str).collect();
        if expected_keys != actual_keys {
            return Err(WorkerError::Refusal("Game file set changed".to_owned()));
        }
        for (rel, exp) in expected_files {
            let (actual_len, actual_sha) = actual_files
                .get(rel)
                .ok_or_else(|| WorkerError::Refusal("Game file set changed".to_owned()))?;
            let exp_len = exp.get("bytes").and_then(Value::as_u64).unwrap_or(u64::MAX);
            let exp_sha = exp.get("sha256").and_then(Value::as_str).unwrap_or("");
            if *actual_len != exp_len || actual_sha != exp_sha {
                return Err(WorkerError::Refusal(format!("Game file changed: {rel}")));
            }
        }
        Ok(json!({"validated": expected_files.len()}).to_string())
    }

    fn write_game_file(
        &self,
        session: &str,
        relative: &str,
        source: &Path,
        length: u64,
        sha256: &str,
    ) -> Result<String, WorkerError> {
        self.record_and_check(format!("write_game_file:{session}:{relative}"))?;
        validate_game_relative_path(relative, true)
            .map_err(|e| WorkerError::Refusal(e.to_string()))?;
        let actual_len = fs::metadata(source)?.len();
        let actual_sha = sha256_file(source).map_err(|e| WorkerError::Io(e.to_string()))?;
        if actual_len != length || actual_sha != sha256 {
            return Err(WorkerError::Refusal(format!(
                "Source mismatch for {relative}"
            )));
        }
        let root = self.state.lock().expect("lock").game_data_root.clone();
        let target = root.join(relative);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, &target)?;
        Ok(json!({"path": relative, "bytes": length, "sha256": sha256}).to_string())
    }

    fn clear_game_watchdog(&self) -> Result<(), WorkerError> {
        self.record_and_check("clear_game_watchdog".to_owned())?;
        let root = self.state.lock().expect("lock").game_data_root.clone();
        recreate_empty_watchdog(&root)
    }

    fn clear_session_temp(&self, session: &str, relative: &str) -> Result<(), WorkerError> {
        self.record_and_check(format!("clear_session_temp:{session}:{relative}"))
    }

    fn restore_watchdog_directory(&self, relative: &str) -> Result<(), WorkerError> {
        self.record_and_check(format!("restore_watchdog_directory:{relative}"))?;
        let dir = self
            .state
            .lock()
            .expect("lock")
            .game_data_root
            .join(relative);
        fs::create_dir_all(&dir)?;
        Ok(())
    }

    fn first_setup_game_absent(&self) -> Result<bool, WorkerError> {
        self.record_and_check("first_setup_game_absent".to_owned())?;
        Ok(self.state.lock().expect("lock").installed_apk.is_none())
    }

    fn remove_game_for_first_setup(
        &self,
        expected_source_sha256: &str,
    ) -> Result<(), WorkerError> {
        self.record_and_check(format!(
            "remove_game_for_first_setup:{expected_source_sha256}"
        ))?;
        let mut s = self.state.lock().expect("lock");
        let Some(apk) = &s.installed_apk else {
            return Err(WorkerError::Refusal("Game is already absent".to_owned()));
        };
        let actual = sha256_file(apk).map_err(|e| WorkerError::Io(e.to_string()))?;
        if actual != expected_source_sha256 {
            return Err(WorkerError::Refusal(
                "Installed source APK digest mismatch".to_owned(),
            ));
        }
        s.installed_apk = None;
        s.installed_meta = None;
        Ok(())
    }

    fn install_first_setup_game(
        &self,
        source: &Path,
        length: u64,
    ) -> Result<String, WorkerError> {
        self.record_and_check(format!("install_first_setup_game:{}", source.display()))?;
        self.install_apk(source, length)
    }

    fn validate_first_setup_source(
        &self,
        expected_source_sha256: &str,
    ) -> Result<(), WorkerError> {
        self.record_and_check(format!(
            "validate_first_setup_source:{expected_source_sha256}"
        ))?;
        let s = self.state.lock().expect("lock");
        let Some(apk) = &s.installed_apk else {
            return Err(WorkerError::Refusal("Game is not installed".to_owned()));
        };
        let actual = sha256_file(apk).map_err(|e| WorkerError::Io(e.to_string()))?;
        if actual != expected_source_sha256 {
            return Err(WorkerError::Refusal("Source APK changed".to_owned()));
        }
        Ok(())
    }

    fn estimate_game_snapshot(&self) -> Result<String, WorkerError> {
        self.record_and_check("estimate_game_snapshot".to_owned())?;
        let root = self.state.lock().expect("lock").game_data_root.clone();
        let files = Self::collect_live_files(&root)?;
        let total: u64 = files.values().map(|(len, _)| *len).sum();
        // The same bound `PrivilegedDeviceService.estimateGameSnapshot` measures.
        let archive = total + files.len() as u64 * 1024 + 16 * 1024 * 1024;
        let mut metadata_bytes: u64 = 0;
        let mut metadata_files: usize = 0;
        for (rel, (len, _)) in &files {
            if crate::mobile_snapshot::is_metadata_file(rel) {
                metadata_bytes += *len;
                metadata_files += 1;
            }
        }
        let metadata_archive = metadata_bytes + metadata_files as u64 * 1024 + 16 * 1024 * 1024;
        Ok(json!({
            "bytes": total,
            "files": files.len(),
            "archive_budget": archive,
            "metadata_bytes": metadata_bytes,
            "metadata_files": metadata_files,
            "metadata_archive_budget": metadata_archive,
        })
        .to_string())
    }

    fn check_game_profiles(&self) -> Result<(), WorkerError> {
        self.record_and_check("check_game_profiles".to_owned())
    }

    fn release_replaced_game_apks(&self) -> Result<String, WorkerError> {
        self.record_and_check("release_replaced_game_apks".to_owned())?;
        let freed = self.state.lock().expect("lock").replaced_apk_freed_bytes;
        Ok(json!({"freed_bytes": freed}).to_string())
    }

    fn delete_game_file(
        &self,
        session: &str,
        relative: &str,
        sha256: &str,
    ) -> Result<(), WorkerError> {
        self.record_and_check(format!("delete_game_file:{session}:{relative}"))?;
        validate_game_relative_path(relative, true)
            .map_err(|e| WorkerError::Refusal(e.to_string()))?;
        let root = self.state.lock().expect("lock").game_data_root.clone();
        let target = root.join(relative);
        if !target.is_file() {
            return Err(WorkerError::Refusal(format!(
                "Missing file to delete: {relative}"
            )));
        }
        let actual = sha256_file(&target).map_err(|e| WorkerError::Io(e.to_string()))?;
        if actual != sha256 {
            return Err(WorkerError::Refusal(format!(
                "File changed before delete: {relative}"
            )));
        }
        fs::remove_file(&target)?;
        Ok(())
    }

    fn reconcile_game_files(
        &self,
        session: &str,
        operation: &str,
        relative: &str,
        policy_path: &Path,
        source: Option<(&Path, u64, &str)>,
    ) -> Result<String, WorkerError> {
        self.record_and_check(format!("reconcile:{session}:{operation}:{relative}"))?;
        let root = self.state.lock().expect("lock").game_data_root.clone();
        let policy_bytes = fs::read(policy_path)?;
        let policy: Value = serde_json::from_slice(&policy_bytes)
            .map_err(|e| WorkerError::Refusal(format!("Invalid recovery policy: {e}")))?;
        let files = policy
            .get("files")
            .and_then(Value::as_object)
            .ok_or_else(|| WorkerError::Refusal("Policy missing files".to_owned()))?;
        match operation {
            "audit" | "clear_watchdog" => {
                for (name, entry) in files {
                    let obj = entry
                        .as_object()
                        .ok_or_else(|| WorkerError::Refusal("Invalid policy entry".to_owned()))?;
                    Self::check_policy_entry(&root, name, obj)?;
                }
                let actual = Self::collect_live_files(&root)?;
                for key in actual.keys() {
                    if !files.contains_key(key) {
                        return Err(WorkerError::Refusal(format!(
                            "Unexpected live file: {key}"
                        )));
                    }
                }
                if operation == "clear_watchdog" {
                    recreate_empty_watchdog(&root)?;
                }
            }
            "write" => {
                let obj = files
                    .get(relative)
                    .and_then(Value::as_object)
                    .ok_or_else(|| {
                        WorkerError::Refusal("Target is outside recovery plan".to_owned())
                    })?;
                Self::check_policy_entry(&root, relative, obj)?;
                let (src, length, sha) = source
                    .ok_or_else(|| WorkerError::Refusal("Missing rollback source".to_owned()))?;
                let actual_len = fs::metadata(src)?.len();
                let actual_sha = sha256_file(src).map_err(|e| WorkerError::Io(e.to_string()))?;
                if actual_len != length || actual_sha != sha {
                    return Err(WorkerError::Refusal("Rollback source changed".to_owned()));
                }
                let target = root.join(relative);
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::copy(src, &target)?;
            }
            "delete" => {
                let obj = files
                    .get(relative)
                    .and_then(Value::as_object)
                    .ok_or_else(|| {
                        WorkerError::Refusal("Target is outside recovery plan".to_owned())
                    })?;
                Self::check_policy_entry(&root, relative, obj)?;
                let target = root.join(relative);
                if target.exists() {
                    fs::remove_file(&target)?;
                }
            }
            other => {
                return Err(WorkerError::Refusal(format!(
                    "Unsupported reconcile operation: {other}"
                )));
            }
        }
        Ok(json!({"operation": operation, "relative": relative}).to_string())
    }

    fn copy_s2_update(&self, destination: Option<&mut dyn Write>) -> Result<bool, WorkerError> {
        self.record_and_check("copy_s2_update".to_owned())?;
        let Some(download) = self.state.lock().expect("lock").s2_update.clone() else {
            return Ok(false);
        };
        if let Some(destination) = destination {
            io::copy(&mut File::open(download)?, destination)?;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::android_stores::boundary_fixtures::temp_dir;
    use crate::android_stores::durable_files::delete_tree;
    use crate::android_stores::policy::sha256_hex;

    const SESSION: &str = "680cc2db-e27e-4de1-9bda-41ff744147f0";
    const PACKAGE_FILE: &str = "packages/1/1.db";
    const WATCHDOG_FILE: &str = "Watchdog/BrokenList.db";

    /// A fake phone holding one package file and one Watchdog file.
    struct Phone {
        root: PathBuf,
        game: PathBuf,
        worker: FakeAndroidWorker,
    }

    impl Phone {
        fn new(prefix: &str) -> Self {
            let root = temp_dir(prefix);
            let game = root.join("game");
            for (name, bytes) in [(PACKAGE_FILE, b"old"), (WATCHDOG_FILE, b"dog")] {
                let path = game.join(name);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, bytes).unwrap();
            }
            let worker = FakeAndroidWorker::new(game.clone());
            Self { root, game, worker }
        }

        fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.root.join(name);
            fs::write(&path, bytes).unwrap();
            path
        }

        fn live(&self, name: &str) -> Option<Vec<u8>> {
            fs::read(self.game.join(name)).ok()
        }
    }

    impl Drop for Phone {
        fn drop(&mut self) {
            let _ = delete_tree(&self.root);
        }
    }

    fn entry(bytes: &[u8]) -> Value {
        json!({"sha256": sha256_hex(bytes), "bytes": bytes.len()})
    }

    fn refused<T: fmt::Debug>(result: Result<T, WorkerError>, expected: &str) {
        match result {
            Err(WorkerError::Refusal(message)) if message.contains(expected) => {}
            other => panic!("expected a refusal naming {expected:?}, got {other:?}"),
        }
    }

    #[test]
    fn only_transport_errors_or_a_dead_binder_are_a_provider_loss() {
        for error in [
            WorkerError::Disconnected("x".into()),
            WorkerError::Remote("x".into()),
            WorkerError::Eof("x".into()),
            WorkerError::Timeout("x".into()),
        ] {
            assert!(error.is_provider_loss(true), "{error:?}");
        }
        for error in [
            WorkerError::Refusal("x".into()),
            WorkerError::Io("x".into()),
        ] {
            assert!(!error.is_provider_loss(true), "{error:?}");
            assert!(error.is_provider_loss(false), "{error:?}");
        }

        let from = |kind| WorkerError::from(io::Error::new(kind, "x"));
        assert_eq!(
            from(io::ErrorKind::UnexpectedEof),
            WorkerError::Eof("x".into())
        );
        assert_eq!(
            from(io::ErrorKind::TimedOut),
            WorkerError::Timeout("x".into())
        );
        assert_eq!(
            from(io::ErrorKind::NotFound),
            WorkerError::Io("x".into())
        );
    }

    #[test]
    fn a_dead_worker_changes_nothing_and_an_injected_error_fires_once() {
        let phone = Phone::new("worker-dead");
        phone.worker.set_alive(false);
        assert!(!phone.worker.is_alive());
        assert!(matches!(
            phone.worker.clear_game_watchdog(),
            Err(WorkerError::Disconnected(_))
        ));
        assert!(phone.worker.calls().is_empty());
        assert!(phone.live(WATCHDOG_FILE).is_some());

        phone.worker.set_alive(true);
        let lost = WorkerError::Remote("binder".into());
        phone
            .worker
            .inject_error("clear_game_watchdog", lost.clone());
        phone.worker.force_stop_game().unwrap();
        assert_eq!(phone.worker.clear_game_watchdog(), Err(lost));
        assert!(phone.live(WATCHDOG_FILE).is_some());
        phone.worker.clear_game_watchdog().unwrap();
        assert!(phone.live(WATCHDOG_FILE).is_none());
        assert!(phone.game.join("Watchdog").is_dir());
        assert_eq!(fs::read_dir(phone.game.join("Watchdog")).unwrap().count(), 0);
        assert_eq!(
            phone.worker.calls(),
            [
                "force_stop_game",
                "clear_game_watchdog",
                "clear_game_watchdog"
            ]
        );
    }

    #[test]
    fn writes_and_deletes_check_the_path_and_the_digest_first() {
        let phone = Phone::new("worker-files");
        let source = phone.file("new.db", b"new!");
        let sha = sha256_hex(b"new!");
        let worker = &phone.worker;

        refused(
            worker.write_game_file(SESSION, "packages/../1.db", &source, 4, &sha),
            "Invalid game data path",
        );
        refused(
            worker.write_game_file(SESSION, PACKAGE_FILE, &source, 5, &sha),
            "Source mismatch",
        );
        refused(
            worker.write_game_file(SESSION, PACKAGE_FILE, &source, 4, &sha256_hex(b"old")),
            "Source mismatch",
        );
        assert_eq!(phone.live(PACKAGE_FILE).unwrap(), b"old");
        worker
            .write_game_file(SESSION, PACKAGE_FILE, &source, 4, &sha)
            .unwrap();
        assert_eq!(phone.live(PACKAGE_FILE).unwrap(), b"new!");

        refused(
            worker.delete_game_file(SESSION, PACKAGE_FILE, &sha256_hex(b"old")),
            "File changed before delete",
        );
        worker.delete_game_file(SESSION, PACKAGE_FILE, &sha).unwrap();
        assert!(phone.live(PACKAGE_FILE).is_none());
        refused(
            worker.delete_game_file(SESSION, PACKAGE_FILE, &sha),
            "Missing file to delete",
        );
    }

    #[test]
    fn snapshot_validation_notices_changed_added_and_missing_files() {
        let phone = Phone::new("worker-validate");
        let listed = json!({"files": {PACKAGE_FILE: entry(b"old"), WATCHDOG_FILE: entry(b"dog")}});
        let manifest = phone.file("manifest.json", listed.to_string().as_bytes());
        let validate = || phone.worker.validate_game_snapshot(&manifest);
        validate().unwrap();

        fs::write(phone.game.join(PACKAGE_FILE), b"OLD").unwrap();
        refused(validate(), "Game file changed");
        fs::write(phone.game.join(PACKAGE_FILE), b"old").unwrap();

        let added = phone.game.join("packages/1/1_0.db");
        fs::write(&added, b"x").unwrap();
        refused(validate(), "file set changed");
        fs::remove_file(&added).unwrap();
        validate().unwrap();

        fs::remove_file(phone.game.join(WATCHDOG_FILE)).unwrap();
        refused(validate(), "file set changed");
    }

    #[test]
    fn a_snapshot_streams_the_game_files_within_its_budget() {
        let phone = Phone::new("worker-snapshot");
        let mut sent = Vec::new();
        refused(
            phone.worker.snapshot_game(&mut sent, 10),
            "exceeded budget",
        );
        assert!(sent.is_empty());

        let report: Value =
            serde_json::from_str(&phone.worker.snapshot_game(&mut sent, 1 << 20).unwrap()).unwrap();
        assert_eq!(report, entry(&sent));
        let unpacked = phone.root.join("unpacked");
        tar::Archive::new(sent.as_slice()).unpack(&unpacked).unwrap();
        assert_eq!(fs::read(unpacked.join(PACKAGE_FILE)).unwrap(), b"old");
        assert_eq!(fs::read(unpacked.join(WATCHDOG_FILE)).unwrap(), b"dog");
    }

    #[test]
    fn reconcile_stays_inside_the_recovery_policy() {
        let phone = Phone::new("worker-reconcile");
        let policy = json!({"files": {
            PACKAGE_FILE: {"states": [entry(b"old"), entry(b"new!")], "absent": true},
            WATCHDOG_FILE: {"states": [entry(b"dog")], "absent": true},
        }});
        let policy = phone.file("policy.json", policy.to_string().as_bytes());
        let source = phone.file("new.db", b"new!");
        let sha = sha256_hex(b"new!");
        let run = |operation: &str, relative: &str, source: Option<(&Path, u64, &str)>| {
            phone
                .worker
                .reconcile_game_files(SESSION, operation, relative, &policy, source)
        };

        run("audit", "", None).unwrap();
        refused(run("write", PACKAGE_FILE, None), "Missing rollback source");
        refused(
            run("write", PACKAGE_FILE, Some((&source, 3, &sha))),
            "Rollback source changed",
        );
        refused(
            run("write", "packages/2/2.db", Some((&source, 4, &sha))),
            "outside recovery plan",
        );
        refused(run("delete", "packages/2/2.db", None), "outside recovery plan");
        refused(run("format", PACKAGE_FILE, None), "Unsupported reconcile");
        assert_eq!(phone.live(PACKAGE_FILE).unwrap(), b"old");

        run("write", PACKAGE_FILE, Some((&source, 4, &sha))).unwrap();
        assert_eq!(phone.live(PACKAGE_FILE).unwrap(), b"new!");

        fs::write(phone.game.join(PACKAGE_FILE), b"someone else's").unwrap();
        for operation in ["audit", "delete", "clear_watchdog"] {
            refused(run(operation, PACKAGE_FILE, None), "Unexpected live bytes");
        }
        assert!(phone.live(PACKAGE_FILE).is_some());
        assert!(phone.live(WATCHDOG_FILE).is_some());
        fs::write(phone.game.join(PACKAGE_FILE), b"old").unwrap();

        run("delete", PACKAGE_FILE, None).unwrap();
        run("clear_watchdog", "", None).unwrap();
        assert!(phone.live(PACKAGE_FILE).is_none());
        assert!(phone.live(WATCHDOG_FILE).is_none());
        assert!(phone.game.join("Watchdog").is_dir());
        assert_eq!(fs::read_dir(phone.game.join("Watchdog")).unwrap().count(), 0);
        run("audit", "", None).unwrap();

        fs::write(phone.game.join("packages/1/1_0.db"), b"x").unwrap();
        refused(run("audit", "", None), "Unexpected live file");
    }

    #[test]
    fn first_setup_removes_only_the_expected_game_then_installs() {
        let phone = Phone::new("worker-setup");
        let store_apk = phone.file("store.apk", b"store");
        let patched = phone.file("patched.apk", b"patched");
        let worker = &phone.worker;
        assert!(worker.first_setup_game_absent().unwrap());
        refused(worker.game_apk_info(), "not installed");

        worker.set_installed_apk(
            store_apk,
            InstalledPackageMeta {
                package_name: GAME_PACKAGE.to_owned(),
                version_code: 1,
                version_name: "1".to_owned(),
                certificate_sha256: "a".repeat(64),
                debuggable: false,
            },
        );
        let mut copy = Vec::new();
        let report: Value = serde_json::from_str(&worker.copy_game_apk(&mut copy).unwrap()).unwrap();
        assert_eq!((copy.as_slice(), report), (&b"store"[..], entry(b"store")));

        let expected = sha256_hex(b"store");
        let other = sha256_hex(b"other");
        refused(
            worker.validate_first_setup_source(&other),
            "Source APK changed",
        );
        refused(worker.remove_game_for_first_setup(&other), "digest mismatch");
        assert!(!worker.first_setup_game_absent().unwrap());

        worker.validate_first_setup_source(&expected).unwrap();
        worker.remove_game_for_first_setup(&expected).unwrap();
        assert!(worker.first_setup_game_absent().unwrap());
        assert!(worker.installed_game_meta().is_err());

        refused(
            worker.install_first_setup_game(&patched, 1),
            "length mismatch",
        );
        worker.install_first_setup_game(&patched, 7).unwrap();
        let info: Value = serde_json::from_str(&worker.game_apk_info().unwrap()).unwrap();
        assert_eq!(info["sha256"], json!(sha256_hex(b"patched")));
    }
}
