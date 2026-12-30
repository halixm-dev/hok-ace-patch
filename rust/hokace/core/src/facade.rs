//! Typed domain enums at the `hokace-core` front-end seam.
//!
//! Callers across the Android native bridge, the PC job host, and the future
//! Flutter UI (`rust/DECISIONS.md`, ADR-015 and ADR-016) route on these typed
//! variants instead of matching English message prefixes or exception-class
//! name strings.

use std::fmt;
use std::ops::RangeInclusive;
use std::path::PathBuf;

use crate::scan::{PyError, PyErrorDetail};

/// Typed domain refusal exposed by the `hokace-core` front-end facade.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The PC game process is still running (`pc_close_game`).
    GameRunning {
        processes: Vec<String>,
        message: String,
    },
    /// No matching restore backup / receipt was found (`pc_no_receipt`).
    NoRestoreBackup { message: String },
    /// Windows refused a target file or directory: another program holds it, or access was denied.
    /// `shared` is true only for a sharing or lock violation, which always means another program.
    FileInUse {
        message: String,
        paths: Vec<PathBuf>,
        shared: bool,
    },
    /// The target volume ran out of free space (`pc_disk_full`).
    DiskFull { message: String },
    /// No game files hold an unrebuildable translation, so nothing needs Re-download.
    NothingToRedownload { message: String },
    /// The kept pristine delta is damaged or unreadable.
    DamagedDelta { message: String },
    /// A catalog required for the selected language is missing or unreadable.
    MissingCatalog { language: String, message: String },
    /// A codec self-check or runtime codec operation failed.
    CodecFailure { codec: String, message: String },
    /// A session or checkpoint state refusal.
    SessionState { key: String, message: String },
    /// An invalid input, type, or lookup refusal that is not an engine/OS failure.
    InvalidInput { message: String },
    /// An underlying filesystem, OS, or engine refusal.
    Engine { message: String },
}

impl Refusal {
    /// Stable machine-readable code for cross-language bridges (JNI, Flutter).
    pub fn code(&self) -> &'static str {
        match self {
            Self::GameRunning { .. } => "game_running",
            Self::NoRestoreBackup { .. } => "no_restore_backup",
            Self::FileInUse { .. } => "file_in_use",
            Self::DiskFull { .. } => "disk_full",
            Self::NothingToRedownload { .. } => "nothing_to_redownload",
            Self::DamagedDelta { .. } => "damaged_delta",
            Self::MissingCatalog { .. } => "missing_catalog",
            Self::CodecFailure { .. } => "codec_failure",
            Self::SessionState { .. } => "session_state",
            Self::InvalidInput { .. } => "invalid_input",
            Self::Engine { .. } => "engine",
        }
    }

    /// Human-readable message carried by this refusal.
    pub fn message(&self) -> &str {
        match self {
            Self::GameRunning { message, .. }
            | Self::NoRestoreBackup { message }
            | Self::FileInUse { message, .. }
            | Self::DiskFull { message }
            | Self::NothingToRedownload { message }
            | Self::DamagedDelta { message }
            | Self::MissingCatalog { message, .. }
            | Self::CodecFailure { message, .. }
            | Self::SessionState { message, .. }
            | Self::InvalidInput { message }
            | Self::Engine { message } => message,
        }
    }

    /// Classify a [`PyError`] into a typed [`Refusal`] using its structured
    /// [`PyErrorDetail`] without inspecting English message prefixes.
    pub fn from_py_error(error: &PyError) -> Self {
        if let Some(detail) = error.detail.as_deref() {
            match detail {
                PyErrorDetail::Refusal(refusal) => return refusal.clone(),
                PyErrorDetail::Os {
                    errno,
                    winerror,
                    paths,
                } => {
                    if *errno == 13 || *winerror == Some(32) {
                        return Self::FileInUse {
                            message: error.message.clone(),
                            paths: paths.clone(),
                            shared: matches!(winerror, Some(32 | 33)),
                        };
                    }
                    if *errno == 28 || *winerror == Some(112) {
                        return Self::DiskFull {
                            message: error.message.clone(),
                        };
                    }
                    return Self::Engine {
                        message: error.message.clone(),
                    };
                }
                PyErrorDetail::PatchKey { key, .. } => {
                    return Self::SessionState {
                        key: key.clone(),
                        message: error.message.clone(),
                    };
                }
                PyErrorDetail::Json(_) | PyErrorDetail::Utf8(_) | PyErrorDetail::Key(_) => {
                    return Self::InvalidInput {
                        message: error.message.clone(),
                    };
                }
                PyErrorDetail::UnreachableSlot { .. } => {
                    return Self::Engine {
                        message: error.message.clone(),
                    };
                }
            }
        }

        match error.class {
            "TypeError" | "ValueError" | "KeyError" | "JSONDecodeError" | "UnicodeDecodeError" => {
                Self::InvalidInput {
                    message: error.message.clone(),
                }
            }
            "DeltaError" => Self::DamagedDelta {
                message: error.message.clone(),
            },
            "PermissionError" => Self::FileInUse {
                message: error.message.clone(),
                paths: Vec::new(),
                shared: false,
            },
            "SessionError" => {
                let key = error
                    .message
                    .split_once(": ")
                    .map_or(error.message.as_str(), |(k, _)| k);
                let normalized = match key {
                    "error_run_busy"
                    | "error_run_missing"
                    | "error_run_ambiguous"
                    | "error_run_target"
                    | "error_run_retry" => key,
                    _ => "error_run_state",
                };
                Self::SessionState {
                    key: normalized.to_owned(),
                    message: error.message.clone(),
                }
            }
            _ => Self::Engine {
                message: error.message.clone(),
            },
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for Refusal {}

impl From<PyError> for Refusal {
    fn from(error: PyError) -> Self {
        Self::from_py_error(&error)
    }
}

/// High-level mobile patcher actions that govern progress step ranges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PatchAction {
    Prepare,
    Patch,
    Remove,
    Redownload,
    Recovery,
    FirstSetup,
    FreeUpSpace,
}

impl PatchAction {
    /// Stable key matching the coordinator's action strings.
    pub fn key(self) -> &'static str {
        match self {
            Self::Prepare => "prepare",
            Self::Patch => "patch",
            Self::Remove => "remove",
            Self::Redownload => "redownload",
            Self::Recovery => "recovery",
            Self::FirstSetup => "first_setup",
            Self::FreeUpSpace => "free_up_space",
        }
    }

    /// Parse an action key into a typed [`PatchAction`].
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "prepare" => Some(Self::Prepare),
            "patch" => Some(Self::Patch),
            "remove" => Some(Self::Remove),
            "redownload" => Some(Self::Redownload),
            "recovery" => Some(Self::Recovery),
            "first_setup" => Some(Self::FirstSetup),
            "free_up_space" => Some(Self::FreeUpSpace),
            _ => None,
        }
    }
}

/// The six ordered progress steps reported during prepare, patch, remove, and re-download runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProgressStep {
    CheckGame = 0,
    PrepareFiles = 1,
    UnlockAccess = 2,
    Build = 3,
    Write = 4,
    RestoreGameApp = 5,
}

impl ProgressStep {
    /// All six steps in canonical order.
    pub const ALL: [Self; 6] = [
        Self::CheckGame,
        Self::PrepareFiles,
        Self::UnlockAccess,
        Self::Build,
        Self::Write,
        Self::RestoreGameApp,
    ];

    /// Stable key carried in worker state records.
    pub fn key(self) -> &'static str {
        match self {
            Self::CheckGame => "check_game",
            Self::PrepareFiles => "prepare_files",
            Self::UnlockAccess => "unlock_access",
            Self::Build => "build",
            Self::Write => "write",
            Self::RestoreGameApp => "restore_game_app",
        }
    }

    /// Parse a step key into a typed [`ProgressStep`].
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "check_game" => Some(Self::CheckGame),
            "prepare_files" => Some(Self::PrepareFiles),
            "unlock_access" => Some(Self::UnlockAccess),
            "build" => Some(Self::Build),
            "write" => Some(Self::Write),
            "restore_game_app" => Some(Self::RestoreGameApp),
            _ => None,
        }
    }

    /// 1-based step number (1..=6).
    pub fn number(self) -> u8 {
        self as u8 + 1
    }

    /// The valid step range for `action`, or `None` for actions without progress steps.
    ///
    /// Root runs skip `UnlockAccess` and `RestoreGameApp`, spanning `Build..=Write`.
    pub fn range(action: PatchAction, root: bool) -> Option<RangeInclusive<Self>> {
        match action {
            PatchAction::Prepare => Some(Self::CheckGame..=Self::PrepareFiles),
            PatchAction::Patch | PatchAction::Remove | PatchAction::Redownload => {
                if root {
                    Some(Self::Build..=Self::Write)
                } else {
                    Some(Self::UnlockAccess..=Self::RestoreGameApp)
                }
            }
            PatchAction::Recovery | PatchAction::FirstSetup | PatchAction::FreeUpSpace => None,
        }
    }

    /// Advance the step state machine for `action` given `current` and a `candidate` step.
    ///
    /// A step never goes backward and never skips ahead: it only advances when
    /// `candidate` is the immediate next step inside the action's valid range.
    pub fn transition(
        action: PatchAction,
        current: Option<Self>,
        candidate: Option<Self>,
        root: bool,
    ) -> Option<Self> {
        let range = Self::range(action, root)?;
        let at = current.filter(|step| range.contains(step)).unwrap_or(*range.start());
        match candidate {
            Some(next) if range.contains(&next) && (next as u8) == (at as u8) + 1 => Some(next),
            _ => Some(at),
        }
    }
}

/// Typed wait reasons when a run pauses for user action or external downloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WaitReason {
    /// Device storage is below the required budget.
    Storage,
    /// In-game downloads must finish before taking a snapshot.
    SourceDownloads,
    /// User approval is required before deleting damaged packages for Re-download.
    RedownloadConsent,
    /// Deleted packages are waiting for the game to re-download them.
    RedownloadDownload,
}

impl WaitReason {
    /// Stable key stored in the session journal.
    pub fn key(self) -> &'static str {
        match self {
            Self::Storage => "storage",
            Self::SourceDownloads => "source_download_required",
            Self::RedownloadConsent => "redownload_consent_required",
            Self::RedownloadDownload => "redownload_download_required",
        }
    }

    /// Parse a session journal `waiting_reason` key into a typed [`WaitReason`].
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "storage" => Some(Self::Storage),
            "source_download_required" => Some(Self::SourceDownloads),
            "redownload_consent_required" => Some(Self::RedownloadConsent),
            "redownload_download_required" => Some(Self::RedownloadDownload),
            _ => None,
        }
    }

    /// Whether this wait requires explicit user approval before continuing.
    pub fn requires_user_approval(self) -> bool {
        matches!(self, Self::RedownloadConsent)
    }

    /// Whether this wait is waiting on the game client to finish downloading files.
    pub fn requires_game_download(self) -> bool {
        matches!(self, Self::SourceDownloads | Self::RedownloadDownload)
    }

    /// Whether the wait is cleared as soon as the approved Re-download deletions complete.
    pub fn transitions_to_redownload_download(self) -> bool {
        matches!(self, Self::RedownloadConsent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusal_classifies_structured_details_without_prefix_matching() {
        let running = PyError::new("RuntimeError", "opaque text").with_detail(
            PyErrorDetail::Refusal(Refusal::GameRunning {
                processes: vec!["WXQ.exe".to_owned()],
                message: "opaque text".to_owned(),
            }),
        );
        assert_eq!(
            Refusal::from_py_error(&running),
            Refusal::GameRunning {
                processes: vec!["WXQ.exe".to_owned()],
                message: "opaque text".to_owned(),
            }
        );
        assert_eq!(Refusal::from_py_error(&running).code(), "game_running");

        let disk_full = PyError::new("OSError", "opaque disk message").with_detail(
            PyErrorDetail::Os {
                errno: 28,
                winerror: Some(112),
                paths: Vec::new(),
            },
        );
        assert!(matches!(
            Refusal::from_py_error(&disk_full),
            Refusal::DiskFull { .. }
        ));
        assert_eq!(Refusal::from_py_error(&disk_full).code(), "disk_full");

        let in_use = PyError::new("OSError", "sharing violation").with_detail(
            PyErrorDetail::Os {
                errno: 13,
                winerror: Some(32),
                paths: Vec::new(),
            },
        );
        assert!(matches!(
            Refusal::from_py_error(&in_use),
            Refusal::FileInUse { .. }
        ));
        assert_eq!(Refusal::from_py_error(&in_use).code(), "file_in_use");

        let nothing = PyError::new("PatchError", "any localized text").with_detail(
            PyErrorDetail::Refusal(Refusal::NothingToRedownload {
                message: "any localized text".to_owned(),
            }),
        );
        assert_eq!(
            Refusal::from_py_error(&nothing).code(),
            "nothing_to_redownload"
        );

        let busy = PyError::new("SessionError", "error_run_busy: D:\\Work");
        assert_eq!(
            Refusal::from_py_error(&busy),
            Refusal::SessionState {
                key: "error_run_busy".to_owned(),
                message: "error_run_busy: D:\\Work".to_owned(),
            }
        );

        let missing = PyError::new("SessionError", "error_run_missing: D:\\Gone");
        assert_eq!(
            Refusal::from_py_error(&missing),
            Refusal::SessionState {
                key: "error_run_missing".to_owned(),
                message: "error_run_missing: D:\\Gone".to_owned(),
            }
        );
    }

    #[test]
    fn progress_step_transitions_enforce_order_and_root_bounds() {
        // Prepare spans CheckGame..=PrepareFiles.
        assert_eq!(
            ProgressStep::transition(PatchAction::Prepare, None, None, false),
            Some(ProgressStep::CheckGame)
        );
        assert_eq!(
            ProgressStep::transition(
                PatchAction::Prepare,
                Some(ProgressStep::CheckGame),
                Some(ProgressStep::PrepareFiles),
                false,
            ),
            Some(ProgressStep::PrepareFiles)
        );
        // Cannot advance past PrepareFiles in Prepare.
        assert_eq!(
            ProgressStep::transition(
                PatchAction::Prepare,
                Some(ProgressStep::PrepareFiles),
                Some(ProgressStep::UnlockAccess),
                false,
            ),
            Some(ProgressStep::PrepareFiles)
        );

        // Non-root patch spans UnlockAccess..=RestoreGameApp, never skipping or going backward.
        assert_eq!(
            ProgressStep::transition(PatchAction::Patch, None, None, false),
            Some(ProgressStep::UnlockAccess)
        );
        assert_eq!(
            ProgressStep::transition(
                PatchAction::Patch,
                Some(ProgressStep::UnlockAccess),
                Some(ProgressStep::Write),
                false,
            ),
            Some(ProgressStep::UnlockAccess)
        );
        assert_eq!(
            ProgressStep::transition(
                PatchAction::Patch,
                Some(ProgressStep::Build),
                Some(ProgressStep::UnlockAccess),
                false,
            ),
            Some(ProgressStep::Build)
        );
        assert_eq!(
            ProgressStep::transition(
                PatchAction::Patch,
                Some(ProgressStep::Build),
                Some(ProgressStep::Write),
                false,
            ),
            Some(ProgressStep::Write)
        );

        // Root patch spans Build..=Write.
        assert_eq!(
            ProgressStep::transition(PatchAction::Patch, None, None, true),
            Some(ProgressStep::Build)
        );
        assert_eq!(
            ProgressStep::transition(
                PatchAction::Patch,
                Some(ProgressStep::Write),
                Some(ProgressStep::RestoreGameApp),
                true,
            ),
            Some(ProgressStep::Write)
        );

        // Recovery has no steps.
        assert_eq!(
            ProgressStep::transition(
                PatchAction::Recovery,
                None,
                Some(ProgressStep::CheckGame),
                false
            ),
            None
        );
    }

    #[test]
    fn wait_reason_round_trips_and_classifies_gates() {
        for (reason, key, approval, download) in [
            (WaitReason::Storage, "storage", false, false),
            (
                WaitReason::SourceDownloads,
                "source_download_required",
                false,
                true,
            ),
            (
                WaitReason::RedownloadConsent,
                "redownload_consent_required",
                true,
                false,
            ),
            (
                WaitReason::RedownloadDownload,
                "redownload_download_required",
                false,
                true,
            ),
        ] {
            assert_eq!(reason.key(), key);
            assert_eq!(WaitReason::from_key(key), Some(reason));
            assert_eq!(reason.requires_user_approval(), approval);
            assert_eq!(reason.requires_game_download(), download);
        }
        assert_eq!(WaitReason::from_key("unknown"), None);
        assert!(WaitReason::RedownloadConsent.transitions_to_redownload_download());
        assert!(!WaitReason::Storage.transitions_to_redownload_download());
    }
}
