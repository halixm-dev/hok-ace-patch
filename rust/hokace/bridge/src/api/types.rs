//! Shared typed enums, error mappings, and stream events across the Dart bridge.

use std::fmt;

use flutter_rust_bridge::frb;
use hokace_core::{
    facade::{PatchAction, ProgressStep, Refusal, WaitReason},
    pc_edition::job,
    scan::{PyError, PyErrorDetail},
};

/// Key-value placeholder pair for localized `resources/ui/strings.json` messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StringPair {
    pub key: String,
    pub value: String,
}

/// Typed bridge error carrying a machine-readable code, `strings.json` keys, placeholders, and
/// fallback detail text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeError {
    pub code: String,
    pub keys: Vec<String>,
    pub values: Vec<StringPair>,
    pub detail: String,
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.detail.is_empty() {
            write!(f, "{}", self.code)
        } else {
            write!(f, "{}: {}", self.code, self.detail)
        }
    }
}

impl std::error::Error for BridgeError {}

impl BridgeError {
    #[frb(ignore)]
    pub(crate) fn from_py_error(error: &PyError) -> Self {
        if let Some(PyErrorDetail::PatchKey { key, values }) = error.detail.as_deref() {
            let pairs = values
                .iter()
                .map(|(k, v)| StringPair {
                    key: k.clone(),
                    value: v.clone(),
                })
                .collect();
            return Self {
                code: Refusal::from_py_error(error).code().to_owned(),
                keys: vec![key.clone()],
                values: pairs,
                detail: error.message.clone(),
            };
        }

        let refusal = Refusal::from_py_error(error);
        let code = refusal.code().to_owned();
        let (keys, values) = match &refusal {
            Refusal::GameRunning { processes, .. } => (
                vec!["pc_close_game".to_owned()],
                vec![StringPair {
                    key: "processes".to_owned(),
                    value: processes.join(", "),
                }],
            ),
            Refusal::NoRestoreBackup { .. } => (
                vec!["pc_no_receipt".to_owned(), "pc_repair_advice".to_owned()],
                Vec::new(),
            ),
            Refusal::FileInUse { paths, .. } => (
                vec!["pc_file_in_use".to_owned()],
                vec![StringPair {
                    key: "file".to_owned(),
                    value: paths
                        .first()
                        .map(|path| path.display().to_string())
                        .unwrap_or_default(),
                }],
            ),
            Refusal::DiskFull { .. } => (vec!["pc_disk_full".to_owned()], Vec::new()),
            Refusal::SessionState { key, message } => {
                let detail = message
                    .split_once(": ")
                    .map_or(message.as_str(), |(_, d)| d);
                (
                    vec![key.clone()],
                    vec![StringPair {
                        key: "detail".to_owned(),
                        value: detail.to_owned(),
                    }],
                )
            }
            Refusal::MissingCatalog { .. }
            | Refusal::CodecFailure { .. }
            | Refusal::DamagedDelta { .. }
            | Refusal::NothingToRedownload { .. }
            | Refusal::InvalidInput { .. }
            | Refusal::Engine { .. } => (Vec::new(), Vec::new()),
        };

        Self {
            code,
            keys,
            values,
            detail: refusal.message().to_owned(),
        }
    }

    #[frb(ignore)]
    pub(crate) fn from_pc_error(error: job::Error) -> Self {
        match error {
            job::Error::User { keys, values } => {
                let pairs = values
                    .as_object()
                    .map(|map| {
                        map.iter()
                            .map(|(k, v)| StringPair {
                                key: k.clone(),
                                value: match v {
                                    serde_json::Value::String(s) => s.clone(),
                                    other => other.to_string(),
                                },
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let code = keys.first().copied().unwrap_or("pc_engine_failed").to_owned();
                let detail = if values.is_null() {
                    code.clone()
                } else {
                    values.to_string()
                };
                Self {
                    code,
                    keys: keys.into_iter().map(str::to_owned).collect(),
                    values: pairs,
                    detail,
                }
            }
            job::Error::Core(err) => Self::from_py_error(&err),
        }
    }
}

/// Supported translation languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeLanguage {
    En,
    Id,
}

impl BridgeLanguage {
    #[frb(ignore)]
    pub(crate) fn as_code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Id => "id",
        }
    }
}

/// High-level mobile patcher actions that govern progress step ranges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgePatchAction {
    Prepare,
    Patch,
    Remove,
    Redownload,
    Recovery,
    FirstSetup,
    FreeUpSpace,
}

impl From<BridgePatchAction> for PatchAction {
    fn from(value: BridgePatchAction) -> Self {
        match value {
            BridgePatchAction::Prepare => Self::Prepare,
            BridgePatchAction::Patch => Self::Patch,
            BridgePatchAction::Remove => Self::Remove,
            BridgePatchAction::Redownload => Self::Redownload,
            BridgePatchAction::Recovery => Self::Recovery,
            BridgePatchAction::FirstSetup => Self::FirstSetup,
            BridgePatchAction::FreeUpSpace => Self::FreeUpSpace,
        }
    }
}

/// The six ordered progress steps reported during prepare, patch, remove, and re-download runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeProgressStep {
    CheckGame,
    PrepareFiles,
    UnlockAccess,
    Build,
    Write,
    RestoreGameApp,
}

impl From<BridgeProgressStep> for ProgressStep {
    fn from(value: BridgeProgressStep) -> Self {
        match value {
            BridgeProgressStep::CheckGame => Self::CheckGame,
            BridgeProgressStep::PrepareFiles => Self::PrepareFiles,
            BridgeProgressStep::UnlockAccess => Self::UnlockAccess,
            BridgeProgressStep::Build => Self::Build,
            BridgeProgressStep::Write => Self::Write,
            BridgeProgressStep::RestoreGameApp => Self::RestoreGameApp,
        }
    }
}

impl From<ProgressStep> for BridgeProgressStep {
    fn from(value: ProgressStep) -> Self {
        match value {
            ProgressStep::CheckGame => Self::CheckGame,
            ProgressStep::PrepareFiles => Self::PrepareFiles,
            ProgressStep::UnlockAccess => Self::UnlockAccess,
            ProgressStep::Build => Self::Build,
            ProgressStep::Write => Self::Write,
            ProgressStep::RestoreGameApp => Self::RestoreGameApp,
        }
    }
}

/// Typed wait reasons when a run pauses for user action or external downloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeWaitReason {
    Storage,
    SourceDownloads,
    RedownloadConsent,
    RedownloadDownload,
}

impl From<WaitReason> for BridgeWaitReason {
    fn from(value: WaitReason) -> Self {
        match value {
            WaitReason::Storage => Self::Storage,
            WaitReason::SourceDownloads => Self::SourceDownloads,
            WaitReason::RedownloadConsent => Self::RedownloadConsent,
            WaitReason::RedownloadDownload => Self::RedownloadDownload,
        }
    }
}

/// Streamed progress, status, log, and terminal events for long-running jobs.
#[derive(Debug, Clone, PartialEq)]
pub enum JobEvent {
    Log {
        message: String,
    },
    Status {
        status: String,
    },
    Progress {
        done: u64,
        total: u64,
    },
    Phase {
        state: String,
        next_action: String,
        run_id: String,
    },
    Completed {
        report_json: String,
    },
    Failed {
        error: BridgeError,
    },
    Step {
        key: String,
        state: String,
        detail: String,
    },
    Device {
        status: String,
        name: String,
        release: String,
        connected: bool,
    },
    PullProgress {
        bytes_done: u64,
        bytes_per_second: f64,
    },
    Prompt {
        prompt_id: String,
        kind: BridgePromptKind,
        plan_json: String,
    },
}

/// Interactive operator prompts raised during Windows phone preparation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgePromptKind {
    SetupConsent,
    DownloadsWait,
}
