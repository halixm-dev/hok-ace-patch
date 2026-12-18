//! What the coordinators need from the offline engine and from the Android platform (Ticket 08).
//!
//! [`NativeEngine`] calls the Rust engine directly; Kotlin reached the same functions through the
//! `NativeEngine` JNI exports. [`CoordinatorPlatform`] holds what only Android can answer: package
//! parsing, the extracted engine folder, free space, and the phone's local time.

use std::{
    fmt,
    io::Read,
    path::{Path, PathBuf},
};

use serde_json::Value;

use super::{
    game_signer::GameSigner,
    storage_budget::{StorageBudgetError, StorageShortage},
    worker::WorkerError,
};
use crate::{
    android_engine,
    android_stores::{
        ApkIdentity, PreparedPreparation, RedownloadConsentRecord, RootPrepared, StoreError, Target,
    },
    apk_preparation,
    facade::Refusal,
    mobile_snapshot::{
        self,
        build_checkpoint::{self, Inputs, Request},
        mixed::cache::Cache,
        redownload,
    },
    patch_summary,
    scan::{PyError, PyErrorDetail},
};

/// Why a coordinator stopped. Waiting is a result for the player, not a fault.
#[derive(Debug)]
pub enum CoordinatorError {
    Store(StoreError),
    Worker(WorkerError),
    Engine(PyError),
    Shortage(StorageShortage),
    /// The action waits for the player (`PatchCoordinator.WaitingForUser`).
    WaitingForUser(String),
    /// The build found damaged files whose Re-download is already approved.
    RedownloadApproved(Box<RedownloadConsentRecord>),
    Refused(String),
}

pub type Outcome<T> = Result<T, CoordinatorError>;

impl CoordinatorError {
    pub fn message(&self) -> String {
        match self {
            Self::Store(error) => error.to_string(),
            Self::Worker(error) => error.message().to_owned(),
            Self::Engine(error) => error.message.clone(),
            Self::Shortage(shortage) => shortage.message(),
            Self::WaitingForUser(message) | Self::Refused(message) => message.clone(),
            Self::RedownloadApproved(_) => "The Re-download is approved".to_owned(),
        }
    }

    /// The short class name progress lines put in brackets.
    pub fn class(&self) -> &'static str {
        match self {
            Self::Store(error) => match error {
                StoreError::Io(_) => "Io",
                StoreError::Validation(_) => "Validation",
                StoreError::Integrity(_) => "Integrity",
                StoreError::LockBusy(_) => "LockBusy",
                StoreError::Conflict(_) => "Conflict",
                StoreError::NotFound(_) => "NotFound",
                StoreError::Expired(_) => "Expired",
                StoreError::Receipt(_) => "Receipt",
            },
            Self::Worker(_) => "Worker",
            Self::Engine(error) => error.class,
            Self::Shortage(_) => "StorageShortage",
            Self::WaitingForUser(_) => "WaitingForUser",
            Self::RedownloadApproved(_) => "RedownloadApproved",
            Self::Refused(_) => "Refused",
        }
    }
}

impl fmt::Display for CoordinatorError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message())
    }
}

impl std::error::Error for CoordinatorError {}

impl From<StoreError> for CoordinatorError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<std::io::Error> for CoordinatorError {
    fn from(error: std::io::Error) -> Self {
        Self::Store(error.into())
    }
}

impl From<WorkerError> for CoordinatorError {
    fn from(error: WorkerError) -> Self {
        Self::Worker(error)
    }
}

impl From<PyError> for CoordinatorError {
    fn from(error: PyError) -> Self {
        Self::Engine(error)
    }
}

impl From<StorageBudgetError> for CoordinatorError {
    fn from(error: StorageBudgetError) -> Self {
        match error {
            StorageBudgetError::Shortage(shortage) => Self::Shortage(shortage),
            other => Self::Refused(other.to_string()),
        }
    }
}

/// Fail with `message` unless `holds`, as Kotlin's `check`.
pub(super) fn require(holds: bool, message: &str) -> Outcome<()> {
    if holds {
        Ok(())
    } else {
        Err(CoordinatorError::Refused(message.to_owned()))
    }
}

/// The offline engine steps of one saved action. Paths always name the session that owns them.
pub trait CoordinatorEngine: Send + Sync {
    fn mixed_cache(&self) -> &Cache;
    fn preflight(&self, engine: &Path) -> Result<(), PyError>;
    /// Build `normal.apk` and `access.apk` of `source` in the new folder `destination`.
    fn prepare_game_apks(
        &self,
        engine: &Path,
        source: &Path,
        destination: &Path,
    ) -> Result<Value, PyError>;
    fn keep_delta(&self, result: &Path, keep: &Path) -> Result<Value, PyError>;
    fn parse_hash_stream(
        &self,
        stream: &mut dyn Read,
        budget: u64,
    ) -> Result<Value, PyError>;
    fn unpack_metadata(
        &self,
        stream: &mut dyn Read,
        destination: &Path,
        full_manifest: &Value,
        budget: u64,
    ) -> Result<Value, PyError>;
    #[allow(clippy::too_many_arguments)]
    fn select_snapshot_files(
        &self,
        snapshot: &Path,
        manifest: &Value,
        engine: &Path,
        language: &str,
        apk: &Path,
        keep: Option<&Path>,
        session: Option<&Path>,
        scratch: &Path,
    ) -> Result<Value, PyError>;
    fn unpack_selected_files(
        &self,
        stream: &mut dyn Read,
        destination: &Path,
        selection: &std::collections::BTreeSet<String>,
        budget: u64,
    ) -> Result<Value, PyError>;
    fn reuse_snapshot_shards(
        &self,
        retired: &Path,
        destination: &Path,
        selection: &std::collections::BTreeSet<String>,
    ) -> Result<Value, PyError>;
    fn unpack(
        &self,
        stream: &mut dyn Read,
        destination: &Path,
        budget: u64,
    ) -> Result<Value, PyError>;
    fn snapshot_checkpoint(
        &self,
        snapshot: &Path,
        identity: &Value,
        run_id: &str,
        publish: bool,
    ) -> Result<(), PyError>;
    fn begin_snapshot_attempt(&self, session: &Path, run_id: &str) -> Result<Value, PyError>;
    fn reset_attempt(
        &self,
        session: &Path,
        run_id: &str,
        attempt: &str,
        stage: &str,
    ) -> Result<(), PyError>;
    fn measure_identity(
        &self,
        inputs: &Inputs<'_>,
        evidence: &build_checkpoint::IdentityEvidence<'_>,
    ) -> Result<Value, PyError>;
    fn inspect(&self, inputs: &Inputs<'_>, attempt: &str) -> Result<Value, PyError>;
    fn removal_bytes(&self, session: &Path, keep: &Path) -> Result<i128, PyError>;
    fn estimate(&self, inputs: &Inputs<'_>, language: &str) -> Result<Value, PyError>;
    fn build(
        &self,
        request: &Request<'_>,
        local_time: &mut dyn FnMut() -> Result<String, PyError>,
    ) -> Result<Value, PyError>;
    fn finalization_plan(&self, result: &Path, remove: bool) -> Result<Value, PyError>;
    fn result_counts(&self, summary: &Value) -> Result<Value, PyError>;
    fn copy_completed(
        &self,
        inputs: &Inputs<'_>,
        prior: &Path,
        completion_sha256: &str,
    ) -> Result<Value, PyError>;
    fn keep_redownload(
        &self,
        session: &Path,
        keep: &Path,
        plan_root: &Path,
    ) -> Result<Value, PyError>;
}

/// The Rust engine, with the decision cache one process keeps between runs.
#[derive(Default)]
pub struct NativeEngine {
    cache: Cache,
}

fn damaged_delta(error: PyError, _cause: PyError) -> PyError {
    let message = error.message.clone();
    error.with_detail(PyErrorDetail::Refusal(Refusal::DamagedDelta { message }))
}

impl CoordinatorEngine for NativeEngine {
    fn mixed_cache(&self) -> &Cache {
        &self.cache
    }

    fn preflight(&self, engine: &Path) -> Result<(), PyError> {
        android_engine::preflight(engine).map(drop)
    }

    fn prepare_game_apks(
        &self,
        engine: &Path,
        source: &Path,
        destination: &Path,
    ) -> Result<Value, PyError> {
        let mut signer = GameSigner::new(engine)?;
        apk_preparation::android::prepare(engine, source, destination, &mut signer)
    }

    fn parse_hash_stream(
        &self,
        stream: &mut dyn Read,
        budget: u64,
    ) -> Result<Value, PyError> {
        mobile_snapshot::parse_hash_stream(stream, budget)
    }

    fn unpack_metadata(
        &self,
        stream: &mut dyn Read,
        destination: &Path,
        full_manifest: &Value,
        budget: u64,
    ) -> Result<Value, PyError> {
        mobile_snapshot::extract_metadata_stream(stream, destination, full_manifest, budget)
    }

    fn select_snapshot_files(
        &self,
        snapshot: &Path,
        manifest: &Value,
        engine: &Path,
        language: &str,
        apk: &Path,
        keep: Option<&Path>,
        session: Option<&Path>,
        scratch: &Path,
    ) -> Result<Value, PyError> {
        let plan = mobile_snapshot::select_snapshot_files(&mobile_snapshot::SelectionInputs {
            manifest,
            snapshot_dir: snapshot,
            engine,
            language,
            apk,
            keep,
            session,
            scratch,
        })?;
        Ok(plan.to_json())
    }

    fn unpack_selected_files(
        &self,
        stream: &mut dyn Read,
        destination: &Path,
        selection: &std::collections::BTreeSet<String>,
        budget: u64,
    ) -> Result<Value, PyError> {
        mobile_snapshot::extract_selected_files_stream(stream, destination, selection, budget)
    }

    fn reuse_snapshot_shards(
        &self,
        retired: &Path,
        destination: &Path,
        selection: &std::collections::BTreeSet<String>,
    ) -> Result<Value, PyError> {
        mobile_snapshot::reuse_shards_from_snapshot(retired, destination, selection)
    }

    fn keep_delta(&self, result: &Path, keep: &Path) -> Result<Value, PyError> {
        build_checkpoint::keep_delta(result, keep)
    }

    fn unpack(
        &self,
        stream: &mut dyn Read,
        destination: &Path,
        budget: u64,
    ) -> Result<Value, PyError> {
        mobile_snapshot::extract_snapshot_stream(stream, destination, budget)
    }

    fn snapshot_checkpoint(
        &self,
        snapshot: &Path,
        identity: &Value,
        run_id: &str,
        publish: bool,
    ) -> Result<(), PyError> {
        mobile_snapshot::checkpoint_snapshot(snapshot, identity, run_id, publish).map(drop)
    }

    fn begin_snapshot_attempt(&self, session: &Path, run_id: &str) -> Result<Value, PyError> {
        build_checkpoint::begin_snapshot_attempt(session, run_id)
    }

    fn reset_attempt(
        &self,
        session: &Path,
        run_id: &str,
        attempt: &str,
        stage: &str,
    ) -> Result<(), PyError> {
        build_checkpoint::reset_attempt(session, run_id, attempt, stage).map(drop)
    }

    fn measure_identity(
        &self,
        inputs: &Inputs<'_>,
        evidence: &build_checkpoint::IdentityEvidence<'_>,
    ) -> Result<Value, PyError> {
        build_checkpoint::measure_identity(
            inputs.engine,
            inputs.session,
            inputs.apk,
            inputs.keep,
            evidence,
            damaged_delta,
        )
    }

    fn inspect(&self, inputs: &Inputs<'_>, attempt: &str) -> Result<Value, PyError> {
        build_checkpoint::inspect(inputs, attempt, damaged_delta)
    }

    fn removal_bytes(&self, session: &Path, keep: &Path) -> Result<i128, PyError> {
        build_checkpoint::removal_bytes(session, Some(keep))
    }

    fn estimate(&self, inputs: &Inputs<'_>, language: &str) -> Result<Value, PyError> {
        build_checkpoint::estimate_snapshot_build(
            inputs.engine,
            inputs.session,
            inputs.apk,
            language,
            inputs.keep,
        )
    }

    fn build(
        &self,
        request: &Request<'_>,
        local_time: &mut dyn FnMut() -> Result<String, PyError>,
    ) -> Result<Value, PyError> {
        build_checkpoint::build_native(request, &self.cache, local_time, damaged_delta, &mut None)
    }

    fn finalization_plan(&self, result: &Path, remove: bool) -> Result<Value, PyError> {
        build_checkpoint::finalization_plan(result, remove)
    }

    fn result_counts(&self, summary: &Value) -> Result<Value, PyError> {
        patch_summary::result_counts(summary)
    }

    fn copy_completed(
        &self,
        inputs: &Inputs<'_>,
        prior: &Path,
        completion_sha256: &str,
    ) -> Result<Value, PyError> {
        build_checkpoint::copy_completed(inputs, prior, completion_sha256, damaged_delta)
    }

    fn keep_redownload(
        &self,
        session: &Path,
        keep: &Path,
        plan_root: &Path,
    ) -> Result<Value, PyError> {
        redownload::remember(session, keep, Some(plan_root))
    }
}

/// What only the Android app can answer.
pub trait CoordinatorPlatform: Send + Sync {
    /// The verified engine folder of this build, named by its manifest digest
    /// (`EngineAssets.prepare`).
    fn engine(&self) -> Result<PathBuf, StoreError>;
    /// `EngineAssets.producerIdentity`: `None` means ordinary work without checkpoint reuse.
    fn producer_identity(&self) -> Option<Value>;
    fn local_target(&self) -> Result<Target, StoreError>;
    /// Parse and measure one APK file.
    fn read_apk(&self, path: &Path) -> Result<ApkIdentity, StoreError>;
    fn usable_bytes(&self) -> i64;
    /// Local time as `YYYY-MM-DDTHH:MM:SS`, for the kept delta's metadata.
    fn local_time(&self) -> Result<String, StoreError>;
    fn load_prepared(&self, id: &str) -> Result<PreparedPreparation, StoreError>;
    fn load_root(&self, id: &str) -> Result<RootPrepared, StoreError>;
    /// `ApkPreparation.releaseUnneeded`: drop saved APKs the game version `keep` does not need,
    /// except the preparation folder in use.
    fn release_unneeded(
        &self,
        keep: &ApkIdentity,
        in_use: Option<&Path>,
        report: &mut dyn FnMut(&str),
    ) -> Result<(), StoreError>;
    /// `ApkPreparation.removeSaved`: drop every saved APK the installed game app does not need.
    /// Returns whether everything went.
    fn remove_saved(
        &self,
        installed: &ApkIdentity,
        report: &mut dyn FnMut(&str),
    ) -> Result<bool, StoreError>;
    /// `ApkPreparation.shareDuplicates`: on a shortage, let identical saved APKs share one file.
    fn share_duplicates(&self, report: &mut dyn FnMut(&str)) -> Result<(), StoreError>;
}
