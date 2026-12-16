//! Rust-owned Android run state machine, routing, policies, and coordinator host (Ticket 08).
//!
//! Slice 1 covers the pure decision, routing, status, storage budget, first-setup profile policy,
//! and app update checker layers. Slice 2 adds the platform-agnostic `AndroidWorker` trait +
//! desktop `FakeAndroidWorker`, installed APK verifier, whole-set `GameFileTransaction`,
//! `SessionCleanup`, and `RedownloadPlans`.

pub mod apk_verifier;
pub mod first_setup_policy;
pub mod game_transaction;
pub mod redownload_plans;
pub mod route;
pub mod session_cleanup;
pub mod stop_card;
pub mod storage_budget;
pub mod update_checker;
pub mod worker;
pub mod worker_status;

#[cfg(test)]
mod boundary_reopen_tests;

pub use apk_verifier::{provider_lost, verify_installed, verify_manifest_only_source};
pub use first_setup_policy::{
    DUMPSYS_FILTER, FIXTURE_PACKAGE, GAME_MISSING, MissingGameReason, OTHER_PROFILE,
    UNCHECKED_PROFILE,
};
pub use game_transaction::{GameFileTransaction, RecoveryFilePolicy, VerifiedOriginals};
pub use redownload_plans::{PlanInputs, REDOWNLOAD_CONSEQUENCES, RedownloadPlans, RunApks};
pub use route::{
    FreeSpaceScope, LaunchAction, RecoveryMaterial, ReopenEvaluation, RouteDecision, RouteRun,
    RouteSetup, RouteStep, SavedLaunchRun, allowed_while_stopping, choose, evaluate_saved_state,
    finished, free_space_scope, on_launch,
};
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
    API_URL, INVALID_RELEASE, MAX_APK_BYTES, MAX_CHANGELOG_CHARS, MAX_RESPONSE_BYTES, UpdateApk,
    UpdateCheckResult, UpdateTransportError,
};
pub use worker::{
    AndroidWorker, FakeAndroidWorker, FakeWorkerState, InstalledPackageMeta,
    PackageMetadataProvider, WorkerError,
};
pub use worker_status::{
    DIFFERENT_APP, INSTALLED_CHANGED, InstallerFailure, OTHER_PROVIDER, PROVIDER_LOST,
    REDOWNLOAD_CONSENT, REDOWNLOAD_DOWNLOAD, ROOT_ACCESS_INSTALLED, SOURCE_DOWNLOADS, UNCONFIRMED,
    WorkerStatus, WorkerStep,
};
