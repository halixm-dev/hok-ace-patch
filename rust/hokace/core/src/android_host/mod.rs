//! Rust-owned Android run state machine, routing, policies, and coordinator host (Ticket 08).
//!
//! Slice 1 covers the pure decision, routing, status, storage budget, first-setup profile policy,
//! and app update checker layers. Slice 2 adds the platform-agnostic `AndroidWorker` trait +
//! desktop `FakeAndroidWorker`, installed APK verifier, whole-set `GameFileTransaction`,
//! `SessionCleanup`, and `RedownloadPlans`. Slice 3 adds the coordinators that run a saved action
//! through those parts: `PatchCoordinator`, `FirstSetupCoordinator` and `AutomaticFlow`, with the
//! engine and the Android platform behind `CoordinatorEngine` and `CoordinatorPlatform`.

pub mod android_platform;
pub mod apk_verifier;
pub mod automatic_flow;
pub mod engine;
pub mod engine_assets;
pub mod first_setup_coordinator;
pub mod first_setup_policy;
pub mod game_signer;
pub mod game_transaction;
pub mod patch_coordinator;
pub mod preparation;
pub mod redownload_plans;
pub mod route;
pub mod s2_update;
pub mod saved_apks;
pub mod session_cleanup;
pub mod stop_card;
pub mod storage_budget;
pub mod update_checker;
pub mod worker;
pub mod worker_actions;
pub mod worker_service;
pub mod worker_status;
pub mod worker_stream;

#[cfg(test)]
mod boundary_reopen_tests;
#[cfg(test)]
mod coordinator_tests;

pub use android_platform::{
    AndroidPlatform, AndroidSystem, parse_installed_meta, parse_installed_patcher,
};
pub use apk_verifier::{provider_lost, verify_installed, verify_manifest_only_source};
pub use automatic_flow::{
    AutomaticFlow, Choices, FlowEnd, FlowState, FlowStep, Moment, ProviderState, WorkerRequest,
    dispatch_flow,
};
pub use engine::{
    CoordinatorEngine, CoordinatorError, CoordinatorPlatform, NativeEngine, Outcome,
};
pub use engine_assets::{AssetSource, EngineAssets, InstalledPatcher};
pub use first_setup_coordinator::{FirstSetupCoordinator, FirstSetupHost};
pub use first_setup_policy::{
    DUMPSYS_FILTER, FIXTURE_PACKAGE, GAME_MISSING, MissingGameReason, OTHER_PROFILE,
    UNCHECKED_PROFILE,
};
pub use game_transaction::{GameFileTransaction, RecoveryFilePolicy, VerifiedOriginals};
pub use patch_coordinator::{CoordinatorHost, PatchCoordinator};
pub use preparation::{ApkPreparation, PreparationHost};
pub use redownload_plans::{PlanInputs, REDOWNLOAD_CONSEQUENCES, RedownloadPlans, RunApks};
pub use route::{
    FreeSpaceScope, LaunchAction, RecoveryMaterial, ReopenEvaluation, RouteDecision, RouteRun,
    RouteSetup, RouteStep, SavedLaunchRun, allowed_while_stopping, choose, evaluate_saved_state,
    finished, free_space_scope, on_launch,
};
pub use saved_apks::SavedApks;
pub use session_cleanup::{
    SessionCleanup, link_targets, require_preparation_space_with, stale_engine_folders,
};
pub use stop_card::{
    CLEAR_DATA, DOWNLOAD_UNFINISHED, PACKAGE_UNREACHABLE, SavedWait, StopExit, UPDATE_MIXED,
    UPDATE_STUCK, UPDATE_WAITING,
};
pub use storage_budget::{
    ANDROID_LOW_STORAGE_BYTES, REPLACED_APK_MIN_BYTES, StorageBudgetError, StorageShortage,
};
pub use update_checker::{
    ANDROID_ASSET_NAME, API_URL, AVAILABLE_MESSAGE, INVALID_RELEASE, MAX_APK_BYTES,
    MAX_ASSET_BYTES, MAX_CHANGELOG_CHARS, MAX_RESPONSE_BYTES, MISSING_ANDROID_ASSET,
    MISSING_WINDOWS_ASSET, NEWER_THAN_RELEASE_MESSAGE, OUTCOME_AVAILABLE, OUTCOME_INVALID,
    OUTCOME_NEWER_INSTALLED, OUTCOME_NO_APK, OUTCOME_UP_TO_DATE, UP_TO_DATE_MESSAGE, UpdateApk,
    UpdateCheckResult, UpdateTransportError, WINDOWS_ASSET_NAME, outcome_code, parse_for_asset,
    parse_windows,
};
pub use worker::{
    AndroidWorker, FakeAndroidWorker, FakeWorkerState, InstalledPackageMeta,
    PackageMetadataProvider, WorkerError,
};
pub use worker_actions::{WorkerAction, WorkerActions};
pub use worker_service::{WorkerHost, WorkerSignal, run_worker};
pub use worker_status::{
    DIFFERENT_APP, INSTALLED_CHANGED, InstallerFailure, OTHER_PROVIDER, PROVIDER_LOST,
    REDOWNLOAD_CONSENT, REDOWNLOAD_DOWNLOAD, ROOT_ACCESS_INSTALLED, SOURCE_DOWNLOADS, UNCONFIRMED,
    WorkerStatus, WorkerStep,
};
