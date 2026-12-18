//! The Android coordinators' view of the phone, carried over JNI to `RustWorkerBridge`.
//!
//! Files and streams cross as descriptors. Kotlin duplicates each one, so Rust keeps and closes its own.

use std::{
    fs::File,
    io::Write,
    os::fd::AsRawFd,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, TryLockError},
};

use hokace_core::{
    android_host::{
        AndroidPlatform, AndroidSystem, AndroidWorker, AssetSource, InstalledPackageMeta,
        InstalledPatcher, NativeEngine, PackageMetadataProvider, WorkerAction, WorkerError,
        WorkerHost, WorkerRequest, parse_installed_meta, parse_installed_patcher, run_worker,
        s2_update::tencent_release, worker_stream::receive,
    },
    android_stores::{ShellProvider, StoreError},
};
use serde_json::Value;

use crate::android_jni::{
    Arg, clear_signals, close_worker, invoke, open_worker, report_progress, take_signal,
};

/// Held by the action that runs. The engine keeps its decisions for the next one.
static ENGINE: LazyLock<Mutex<NativeEngine>> = LazyLock::new(Mutex::default);

/// Closes the connection and drops late signals, also when the action panics.
struct EndRun;

impl Drop for EndRun {
    fn drop(&mut self) {
        let _ = close_worker();
        clear_signals();
    }
}

/// Run `request`, which is [`WorkerAction::to_json`] with its `flow`, and return the saved record as
/// JSON. `provider` is the player's choice, for an action that belongs to no saved Start.
///
/// A Stop that arrives before this call still counts: signals are dropped only when a run ends.
pub fn run(request: &str, provider: &str) -> Result<String, String> {
    let engine = match ENGINE.try_lock() {
        Ok(engine) => engine,
        // An action panicked. The next one may run, with nothing it left in memory.
        Err(TryLockError::Poisoned(poisoned)) => {
            let mut engine = poisoned.into_inner();
            *engine = NativeEngine::default();
            ENGINE.clear_poison();
            engine
        }
        Err(TryLockError::WouldBlock) => {
            return Err("Another worker action is running".to_owned());
        }
    };
    let invalid = || "Invalid worker request".to_owned();
    let value: Value = serde_json::from_str(request).map_err(|_| invalid())?;
    let request = WorkerRequest {
        action: WorkerAction::from_json(&value).ok_or_else(invalid)?,
        flow: value["flow"].as_str().ok_or_else(invalid)?.to_owned(),
    };
    let provider = ShellProvider::ALL
        .into_iter()
        .find(|choice| choice.key() == provider)
        .ok_or_else(invalid)?;
    let _end = EndRun;
    let device = AndroidDevice;
    let files_dir = device.files_dir().map_err(|error| error.to_string())?;
    let platform = AndroidPlatform::new(files_dir.clone(), &device);
    let host = WorkerHost {
        files_dir: &files_dir,
        worker: &device,
        metadata: &device,
        platform: &platform,
        engine: &*engine,
        s2_release: &tencent_release(),
        provider,
        connect: &|provider| open_worker(provider.key()).map(drop),
        signal: &take_signal,
        report: &|line| {
            let _ = report_progress(line);
        },
    };
    run_worker(&host, &request)
        .map(|record| record.to_string())
        .map_err(|error| error.to_string())
}

/// The connected privileged worker and the installed app around it. `android_jni::open_worker` connects
/// it; every call made without a connection fails as [`WorkerError::Disconnected`].
#[derive(Debug, Clone, Copy, Default)]
pub struct AndroidDevice;

impl AndroidDevice {
    /// The app's private folder, which holds every saved record.
    pub fn files_dir(self) -> Result<PathBuf, WorkerError> {
        invoke::<String>("filesDir", &[]).map(PathBuf::from)
    }
}

fn long(value: u64) -> Result<Arg<'static>, WorkerError> {
    i64::try_from(value)
        .map(Arg::Long)
        .map_err(|_| WorkerError::Refusal("Unsupported file size".to_owned()))
}

fn unreadable(what: &str) -> WorkerError {
    WorkerError::Refusal(format!("Cannot read {what}"))
}

fn store(error: WorkerError) -> StoreError {
    StoreError::Io(error.to_string())
}

impl AndroidWorker for AndroidDevice {
    fn is_alive(&self) -> bool {
        invoke("isWorkerConnected", &[]).unwrap_or(false)
    }

    fn diagnostics(&self) -> Result<String, WorkerError> {
        invoke("diagnostics", &[])
    }

    fn game_apk_info(&self) -> Result<String, WorkerError> {
        invoke("gameApkInfo", &[])
    }

    fn copy_game_apk(&self, destination: &mut dyn Write) -> Result<String, WorkerError> {
        receive(destination, |pipe| {
            invoke("copyGameApkToFd", &[Arg::Int(pipe.as_raw_fd())])
        })
    }

    fn force_stop_game(&self) -> Result<(), WorkerError> {
        invoke("forceStopGame", &[])
    }

    fn replace_game_apk(&self, source: &Path, length: u64) -> Result<String, WorkerError> {
        let source = File::open(source)?;
        invoke(
            "replaceGameApkFromFd",
            &[Arg::Int(source.as_raw_fd()), long(length)?],
        )
    }

    fn snapshot_game(
        &self,
        destination: &mut dyn Write,
        maximum_bytes: u64,
    ) -> Result<String, WorkerError> {
        let maximum = long(maximum_bytes)?;
        receive(destination, |pipe| {
            invoke("snapshotGameToFd", &[Arg::Int(pipe.as_raw_fd()), maximum])
        })
    }

    fn validate_game_snapshot(&self, manifest_path: &Path) -> Result<String, WorkerError> {
        let manifest = File::open(manifest_path)?;
        invoke(
            "validateGameSnapshotFromFd",
            &[Arg::Int(manifest.as_raw_fd())],
        )
    }

    fn write_game_file(
        &self,
        session: &str,
        relative: &str,
        source: &Path,
        length: u64,
        sha256: &str,
    ) -> Result<String, WorkerError> {
        let source = File::open(source)?;
        invoke(
            "writeGameFileFromFd",
            &[
                Arg::Text(session),
                Arg::Text(relative),
                Arg::Int(source.as_raw_fd()),
                long(length)?,
                Arg::Text(sha256),
            ],
        )
    }

    fn clear_game_watchdog(&self) -> Result<(), WorkerError> {
        invoke("clearGameWatchdog", &[])
    }

    fn clear_session_temp(&self, session: &str, relative: &str) -> Result<(), WorkerError> {
        invoke(
            "clearSessionTemp",
            &[Arg::Text(session), Arg::Text(relative)],
        )
    }

    fn restore_watchdog_directory(&self, relative: &str) -> Result<(), WorkerError> {
        invoke("restoreWatchdogDirectory", &[Arg::Text(relative)])
    }

    fn first_setup_game_absent(&self) -> Result<bool, WorkerError> {
        invoke("firstSetupGameAbsent", &[])
    }

    fn remove_game_for_first_setup(&self, expected_source_sha256: &str) -> Result<(), WorkerError> {
        invoke(
            "removeGameForFirstSetup",
            &[Arg::Text(expected_source_sha256)],
        )
    }

    fn install_first_setup_game(&self, source: &Path, length: u64) -> Result<String, WorkerError> {
        let source = File::open(source)?;
        invoke(
            "installFirstSetupGameFromFd",
            &[Arg::Int(source.as_raw_fd()), long(length)?],
        )
    }

    fn validate_first_setup_source(&self, expected_source_sha256: &str) -> Result<(), WorkerError> {
        invoke(
            "validateFirstSetupSource",
            &[Arg::Text(expected_source_sha256)],
        )
    }

    fn hash_game_snapshot(
        &self,
        destination: &mut dyn Write,
        maximum_bytes: u64,
    ) -> Result<String, WorkerError> {
        receive(destination, |pipe| {
            invoke(
                "hashGameSnapshotToFd",
                &[Arg::Int(pipe.as_raw_fd()), long(maximum_bytes)?],
            )
        })
    }

    fn snapshot_game_metadata(
        &self,
        destination: &mut dyn Write,
        maximum_bytes: u64,
    ) -> Result<String, WorkerError> {
        receive(destination, |pipe| {
            invoke(
                "snapshotGameMetadataToFd",
                &[Arg::Int(pipe.as_raw_fd()), long(maximum_bytes)?],
            )
        })
    }

    fn snapshot_game_files(
        &self,
        selection: &Path,
        destination: &mut dyn Write,
        maximum_bytes: u64,
    ) -> Result<String, WorkerError> {
        let selection_file = File::open(selection)?;
        receive(destination, |pipe| {
            invoke(
                "snapshotGameFilesFromFd",
                &[
                    Arg::Int(selection_file.as_raw_fd()),
                    Arg::Int(pipe.as_raw_fd()),
                    long(maximum_bytes)?,
                ],
            )
        })
    }

    fn estimate_game_snapshot(&self) -> Result<String, WorkerError> {
        invoke("estimateGameSnapshot", &[])
    }

    fn check_game_profiles(&self) -> Result<(), WorkerError> {
        invoke("checkGameProfiles", &[])
    }

    fn release_replaced_game_apks(&self) -> Result<String, WorkerError> {
        invoke("releaseReplacedGameApks", &[])
    }

    fn delete_game_file(
        &self,
        session: &str,
        relative: &str,
        sha256: &str,
    ) -> Result<(), WorkerError> {
        invoke(
            "deleteGameFile",
            &[Arg::Text(session), Arg::Text(relative), Arg::Text(sha256)],
        )
    }

    fn reconcile_game_files(
        &self,
        session: &str,
        operation: &str,
        relative: &str,
        policy_path: &Path,
        source: Option<(&Path, u64, &str)>,
    ) -> Result<String, WorkerError> {
        let policy = File::open(policy_path)?;
        let (source, length, sha256) = match source {
            Some((path, length, sha256)) => (Some(File::open(path)?), length, sha256),
            None => (None, 0, ""),
        };
        invoke(
            "reconcileGameFilesFromFd",
            &[
                Arg::Text(session),
                Arg::Text(operation),
                Arg::Text(relative),
                Arg::Int(policy.as_raw_fd()),
                Arg::Int(source.as_ref().map_or(-1, AsRawFd::as_raw_fd)),
                long(length)?,
                Arg::Text(sha256),
            ],
        )
    }

    fn copy_s2_update(&self, destination: Option<&mut dyn Write>) -> Result<bool, WorkerError> {
        match destination {
            Some(destination) => receive(destination, |pipe| {
                invoke("copyS2UpdateToFd", &[Arg::Int(pipe.as_raw_fd())])
            }),
            None => invoke("copyS2UpdateToFd", &[Arg::Int(-1)]),
        }
    }
}

impl PackageMetadataProvider for AndroidDevice {
    fn installed_game_meta(&self) -> Result<InstalledPackageMeta, WorkerError> {
        let json: String = invoke("installedGameMetadata", &[])?;
        parse_installed_meta(&json).ok_or_else(|| unreadable("the installed game app"))
    }
}

impl AssetSource for AndroidDevice {
    fn copy(&self, name: &str, out: &mut dyn Write) -> Result<(), StoreError> {
        receive(out, |pipe| {
            invoke(
                "copyAssetToFd",
                &[Arg::Text(name), Arg::Int(pipe.as_raw_fd())],
            )
        })
        .map_err(store)
    }
}

impl AndroidSystem for AndroidDevice {
    fn device_id(&self) -> Result<String, StoreError> {
        invoke("deviceId", &[]).map_err(store)
    }

    fn usable_bytes(&self) -> Result<i64, StoreError> {
        invoke("usableBytes", &[]).map_err(store)
    }

    fn local_time(&self) -> Result<String, StoreError> {
        invoke("localTime", &[]).map_err(store)
    }

    fn apk_metadata(&self, path: &Path) -> Result<String, StoreError> {
        let path = path
            .to_str()
            .ok_or_else(|| StoreError::Validation("Invalid game APK path".to_owned()))?;
        invoke("apkMetadata", &[Arg::Text(path)]).map_err(store)
    }

    fn installed_patcher(&self) -> Result<InstalledPatcher, StoreError> {
        let json: String = invoke("installedPatcher", &[]).map_err(store)?;
        parse_installed_patcher(&json).ok_or_else(|| store(unreadable("the installed patcher")))
    }
}
