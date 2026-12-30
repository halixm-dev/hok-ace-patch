//! Dart-facing PC edition API (direct Rust execution, no Python child process).

#[cfg(windows)]
use std::path::{Path, PathBuf};

#[cfg(windows)]
use hokace_core::pc_edition::job;
use hokace_core::android_host::update_checker;
use hokace_core::pc_edition;
#[cfg(windows)]
use hokace_qtsvfs::DllLoader;

use super::types::{BridgeError, BridgeLanguage, JobEvent, StringPair};
use crate::frb_generated::StreamSink;

/// PC edition job action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcAction {
    Status,
    Install,
    Restore,
    CleanForeign,
}

#[cfg(windows)]
impl PcAction {
    fn as_str(self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::Install => "install",
            Self::Restore => "restore",
            Self::CleanForeign => "clean_foreign",
        }
    }
}

/// Inputs for running a PC edition job (`status`, `install`, or `restore`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcJobRequest {
    pub action: PcAction,
    pub game_dir: String,
    pub work_dir: String,
    pub resources_dir: String,
    pub supplement_dir: String,
    pub version: String,
    pub language: BridgeLanguage,
    pub quick: bool,
    pub follow_btree: bool,
}

/// Discovered PC game root paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcDiscoveryResult {
    pub candidates: Vec<String>,
}

/// Blocking PC game processes currently running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcProcessGuardResult {
    pub running: Vec<String>,
}

/// Parsed Windows release metadata returned by `parse_windows_update_release`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateReleaseParse {
    pub outcome: String,
    pub available: bool,
    pub latest_version: Option<String>,
    pub download_url: Option<String>,
    pub bytes: Option<i64>,
    pub sha256: Option<String>,
    pub changelog: String,
}

/// Parse a GitHub latest-release JSON payload for the Windows single-file executable.
#[flutter_rust_bridge::frb(sync)]
pub fn parse_windows_update_release(installed: String, body: String) -> UpdateReleaseParse {
    let result = update_checker::parse_windows(&installed, &body);
    let outcome = update_checker::outcome_code(&result).to_owned();
    match result.apk {
        Some(asset) => UpdateReleaseParse {
            outcome,
            available: true,
            latest_version: Some(asset.version),
            download_url: Some(asset.download_url),
            bytes: Some(asset.bytes),
            sha256: asset.sha256,
            changelog: result.changelog,
        },
        None => UpdateReleaseParse {
            outcome,
            available: false,
            latest_version: None,
            download_url: None,
            bytes: None,
            sha256: None,
            changelog: result.changelog,
        },
    }
}

/// Compute the deterministic 24-hex PC game identifier for a resolved installation path.
#[flutter_rust_bridge::frb(sync)]
pub fn pc_game_id(resolved_path: String) -> String {
    pc_edition::game_id(&resolved_path)
}

/// Resolve a picked PC game folder or `WXQ.exe` path, or return `pc_game_folder_invalid`.
pub fn pc_resolve_game_root(folder: String) -> Result<String, BridgeError> {
    let cleaned = folder.trim().trim_matches('"').trim().to_owned();
    let resolved = pc_edition::resolve_game_root(std::path::Path::new(&cleaned))
        .map_err(|e| BridgeError::from_py_error(&e))?;
    match resolved {
        Some(root) => Ok(root.to_string_lossy().into_owned()),
        None => Err(BridgeError {
            code: "pc_game_folder_invalid".to_owned(),
            keys: vec!["pc_game_folder_invalid".to_owned()],
            values: vec![StringPair {
                key: "path".to_owned(),
                value: folder,
            }],
            detail: format!("Invalid PC game folder: {cleaned}"),
        }),
    }
}

/// Return whether the given working and game folders have pending PC receipt recovery.
pub fn pc_pending_recovery(work_dir: String, game_dir: String) -> Result<bool, BridgeError> {
    let receipts = std::path::Path::new(&work_dir).join("pc").join("receipts");
    pc_edition::engine::pending_recovery(&receipts, std::path::Path::new(&game_dir))
        .map_err(|e| BridgeError::from_py_error(&e))
}

/// Discover PC game installations from remembered paths, launcher records, and the registry
/// (never performs a full drive scan).
pub fn pc_discover_games(
    remembered_dir: Option<String>,
    extra_roots: Vec<String>,
) -> Result<PcDiscoveryResult, BridgeError> {
    #[cfg(windows)]
    {
        let mut candidates: Vec<PathBuf> = remembered_dir
            .into_iter()
            .filter(|p| !p.trim().is_empty())
            .map(PathBuf::from)
            .collect();
        candidates.extend(
            extra_roots
                .into_iter()
                .filter(|p| !p.trim().is_empty())
                .map(PathBuf::from),
        );
        let host_roots =
            pc_edition::windows_host::discover_installed_games().map_err(|e| BridgeError::from_py_error(&e))?;
        candidates.extend(host_roots);
        let resolved = pc_edition::discover_game_roots(candidates)
            .map_err(|e| BridgeError::from_py_error(&e))?;
        Ok(PcDiscoveryResult {
            candidates: resolved
                .into_iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
        })
    }
    #[cfg(not(windows))]
    {
        let _ = (remembered_dir, extra_roots);
        Ok(PcDiscoveryResult {
            candidates: Vec::new(),
        })
    }
}

/// List blocking PC game executable names currently running.
pub fn pc_running_game_processes() -> Result<PcProcessGuardResult, BridgeError> {
    #[cfg(windows)]
    {
        let names = pc_edition::windows_host::running_processes().map_err(|error| BridgeError {
            code: "engine".to_owned(),
            keys: Vec::new(),
            values: Vec::new(),
            detail: error.to_string(),
        })?;
        Ok(PcProcessGuardResult {
            running: pc_edition::blocking_processes(names),
        })
    }
    #[cfg(not(windows))]
    {
        Ok(PcProcessGuardResult {
            running: Vec::new(),
        })
    }
}

/// Launch the official game launcher configured in `launcherConfig.json`, if present.
pub fn pc_launch_game_launcher(game_dir: String) -> Result<bool, BridgeError> {
    let Some(exe) = pc_edition::read_launcher_exe_path(std::path::Path::new(&game_dir)) else {
        return Ok(false);
    };
    std::process::Command::new(&exe)
        .spawn()
        .map_err(|error| BridgeError {
            code: "engine".to_owned(),
            keys: Vec::new(),
            values: Vec::new(),
            detail: format!("Failed to launch {}: {error}", exe.display()),
        })?;
    Ok(true)
}

/// Run a PC edition job directly in Rust (`hokace_core::pc_edition::job::run`) and stream log
/// and terminal events.
pub fn pc_run_job(request: PcJobRequest, sink: StreamSink<JobEvent>) {
    #[cfg(windows)]
    {
        let job_request = job::Request {
            action: request.action.as_str(),
            game: Path::new(&request.game_dir),
            work: Path::new(&request.work_dir),
            resources: Path::new(&request.resources_dir),
            supplement: Path::new(&request.supplement_dir),
            version: &request.version,
            language: request.language.as_code(),
            quick: request.quick,
            cycle_assets: &[],
            follow_btree: request.follow_btree,
        };

        match job::run(&job_request, DllLoader, &mut |line| {
            let _ = sink.add(JobEvent::Log {
                message: line.to_owned(),
            });
            Ok(())
        }) {
            Ok(report) => {
                let _ = sink.add(JobEvent::Completed {
                    report_json: report.to_string(),
                });
            }
            Err(error) => {
                let _ = sink.add(JobEvent::Failed {
                    error: BridgeError::from_pc_error(hokace_qtsvfs::name_holders(error)),
                });
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = request;
        let _ = sink.add(JobEvent::Failed {
            error: BridgeError {
                code: "engine".to_owned(),
                keys: Vec::new(),
                values: Vec::new(),
                detail: "PC edition is only supported on Windows".to_owned(),
            },
        });
    }
}
