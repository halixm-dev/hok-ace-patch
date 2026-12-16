//! Rust-owned Android durable stores, policy, receipts, preferences, and Re-download consent.

pub mod durable_files;
pub mod emergency_restore_store;
pub mod error;
pub mod first_setup_journal;
pub mod first_setup_request_store;
pub mod patch_request_store;
pub mod policy;
pub mod preferences;
pub mod pristine_delta_store;
pub mod receipts;
pub mod recovery_store;
pub mod redownload_consent;
pub mod run_store;
pub mod session_journal;

#[cfg(test)]
pub(crate) mod boundary_fixtures;

pub use emergency_restore_store::{
    EmergencyRestoreRecord, EmergencyRestoreStatus, EmergencyRestoreStore,
};
pub use error::StoreError;
pub use first_setup_journal::{FirstSetupJournal, FirstSetupPhase};
pub use first_setup_request_store::{FirstSetupRequestStore, PreparedPreparation};
pub use patch_request_store::{
    PatchRequestStore, PreparationReceipt, PreparedBinding, RootPrepared,
};
pub use policy::{
    ApkIdentity, GAME_PACKAGE, GAME_SIGNER_CERTIFICATE_SHA256, MAX_APK_BYTES, PATCH_LANGUAGES,
};
pub use preferences::{
    AndroidPreferences, AndroidPreferencesStore, SharedPrefsMap, ShellProvider, WorkerAccess,
};
pub use pristine_delta_store::PristineDeltaStore;
pub use recovery_store::RecoveryStore;
pub use redownload_consent::{
    ApprovalSource, RedownloadApproval, RedownloadConsentRecord, RedownloadState,
};
pub use run_store::{Run, RunStore, Target};
pub use session_journal::{
    MutationOperation, PatchPhase, RetiredSnapshots, SessionJournal,
};
