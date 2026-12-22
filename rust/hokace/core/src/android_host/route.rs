//! Deterministic recovery-first routing, launch classification, and recovery material checks.
//!
//! Port of `AutomaticRoute.kt`, `RecoveryMaterial.kt`, and `PatchCoordinator.freeSpaceScope`.

use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::android_stores::{
    EmergencyRestoreStatus, EmergencyRestoreStore, FirstSetupJournal, FirstSetupPhase,
    RedownloadState, Run, RunStore, SessionJournal, StoreError, durable_files,
    policy::is_valid_sha256,
};

use super::stop_card::{self, SavedWait};
use super::storage_budget;

/// Deterministic step chosen by `choose`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RouteStep {
    Verify,
    RecoverPatch,
    RecoverSetup,
    WaitForDownloads,
    Prepare,
    ContinueRun,
    ResolveStopped,
    Manual,
}

impl RouteStep {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Verify => "VERIFY",
            Self::RecoverPatch => "RECOVER_PATCH",
            Self::RecoverSetup => "RECOVER_SETUP",
            Self::WaitForDownloads => "WAIT_FOR_DOWNLOADS",
            Self::Prepare => "PREPARE",
            Self::ContinueRun => "CONTINUE_RUN",
            Self::ResolveStopped => "RESOLVE_STOPPED",
            Self::Manual => "MANUAL",
        }
    }
}

/// Pending first-setup summary fed into `choose` and `on_launch`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteSetup {
    pub id: String,
    pub waiting_for_downloads: bool,
}

/// Non-terminal durable Start (`RunStore::pending`) summary fed into `choose`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteRun {
    pub id: String,
    pub lifecycle: String,
    pub may_continue: bool,
    pub session_id: String,
    pub redownload_waits: bool,
}

/// Whether `run` waits for the game's downloads or for the player's Re-download answer.
pub fn redownload_waits(run: &Run) -> bool {
    run.source_downloads.as_deref() == Some("required")
        || run.redownload.as_ref().is_some_and(|consent| {
            matches!(
                consent.state,
                RedownloadState::AwaitingConsent
                    | RedownloadState::Declined
                    | RedownloadState::Deleted
            )
        })
}

/// Output of `choose`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteDecision {
    pub step: RouteStep,
    pub id: Option<String>,
}

impl RouteDecision {
    pub fn new(step: RouteStep, id: Option<String>) -> Self {
        Self { step, id }
    }
}

/// What a fresh launch does by itself (resume on reopen, never at boot).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LaunchAction {
    None,
    Continue,
    Stop,
}

impl LaunchAction {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "NONE",
            Self::Continue => "CONTINUE",
            Self::Stop => "STOP",
        }
    }
}

/// A saved Start as a fresh launch sees it; `setup_ready` is whether its first setup finished
/// with the downloads answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedLaunchRun {
    pub id: String,
    pub action: String,
    pub lifecycle: String,
    pub may_continue: bool,
    pub stop_requested: bool,
    pub retry_exhausted: bool,
    pub setup_ready: bool,
}

/// Safety first: emergency verification, then one unfinished patch session, then setup.
/// A patch session linked to the one pending Start that may continue and is not waiting on
/// downloads or re-download consent goes to `ContinueRun`;
/// any other session gets `RecoverPatch`. More than one candidate never guesses (`Manual`).
pub fn choose(
    emergency: Option<&str>,
    patches: &[String],
    setups: &[RouteSetup],
    runs: &[RouteRun],
) -> RouteDecision {
    let single = if runs.len() == 1 {
        Some(&runs[0])
    } else {
        None
    };

    if let Some(id) = emergency {
        return RouteDecision::new(RouteStep::Verify, Some(id.to_owned()));
    }
    if patches.len() > 1 {
        return RouteDecision::new(RouteStep::Manual, None);
    }
    if patches.len() == 1 {
        let patch_id = &patches[0];
        if let Some(run) = single
            && run.session_id == *patch_id
            && run.may_continue
            && run.lifecycle == "claimed"
            && !run.redownload_waits
        {
            return RouteDecision::new(RouteStep::ContinueRun, Some(run.id.clone()));
        }
        return RouteDecision::new(RouteStep::RecoverPatch, Some(patch_id.clone()));
    }
    if setups.len() > 1 {
        return RouteDecision::new(RouteStep::Manual, None);
    }
    if setups.len() == 1 {
        let setup = &setups[0];
        let step = if setup.waiting_for_downloads {
            RouteStep::WaitForDownloads
        } else {
            RouteStep::RecoverSetup
        };
        return RouteDecision::new(step, Some(setup.id.clone()));
    }
    if runs.len() > 1 {
        return RouteDecision::new(RouteStep::Manual, None);
    }
    let Some(run) = single else {
        return RouteDecision::new(RouteStep::Prepare, None);
    };
    if !run.may_continue {
        return RouteDecision::new(RouteStep::ResolveStopped, Some(run.id.clone()));
    }
    match run.lifecycle.as_str() {
        "authorized" => RouteDecision::new(RouteStep::Prepare, Some(run.id.clone())),
        "prepared" | "claimed" => RouteDecision::new(RouteStep::ContinueRun, Some(run.id.clone())),
        _ => RouteDecision::new(RouteStep::Manual, None),
    }
}

/// After Stop safely only safety work and closing the stopped record may start.
pub const fn allowed_while_stopping(step: RouteStep) -> bool {
    matches!(
        step,
        RouteStep::Verify
            | RouteStep::RecoverPatch
            | RouteStep::RecoverSetup
            | RouteStep::ResolveStopped
    )
}

/// Decide what a fresh launch starts automatically.
pub fn on_launch(
    run: Option<&SavedLaunchRun>,
    runs_count: usize,
    setups: &[RouteSetup],
) -> LaunchAction {
    if runs_count > 1 || setups.len() > 1 {
        return LaunchAction::None;
    }
    if let Some(r) = run
        && r.stop_requested
        && r.lifecycle != "complete"
        && r.lifecycle != "stopped"
    {
        return LaunchAction::Stop;
    }
    if setups.len() == 1 && !setups[0].waiting_for_downloads {
        return LaunchAction::Continue;
    }
    let Some(r) = run else {
        return LaunchAction::None;
    };
    if !r.may_continue || r.retry_exhausted {
        return LaunchAction::None;
    }
    if setups.len() == 1 {
        return LaunchAction::Continue;
    }
    if matches!(r.lifecycle.as_str(), "prepared" | "claimed")
        && matches!(r.action.as_str(), "translate" | "remove")
    {
        return LaunchAction::Continue;
    }
    if r.lifecycle == "authorized" && r.setup_ready {
        return LaunchAction::Continue;
    }
    LaunchAction::None
}

/// A previous result, or a still-live service, cannot trigger the next automatic operation.
pub fn finished(value: Option<&Value>, token: Option<&str>, worker_alive: bool) -> bool {
    let (Some(value), Some(token)) = (value, token) else {
        return false;
    };
    if worker_alive {
        return false;
    }
    if value.get("flow").and_then(Value::as_str) != Some(token) {
        return false;
    }
    matches!(
        value.get("status").and_then(Value::as_str),
        Some(
            "prepared"
                | "verified"
                | "recovered"
                | "recovered_unconfirmed"
                | "setup_ready"
                | "setup_waiting"
                | "setup_cancelled"
                | "complete"
                | "cancelled"
                | "error"
                | "recovery_required"
                | "waiting"
                | "stopped_consistent"
                | "space_freed"
        )
    )
}

/// What Free up space may do beside the saved actions still pending (`PatchCoordinator.freeSpaceScope`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FreeSpaceScope {
    Everything,
    ShortageReclaim,
    Refused,
}

pub fn free_space_scope(pending: &[Run]) -> FreeSpaceScope {
    if pending.is_empty() {
        FreeSpaceScope::Everything
    } else if pending
        .iter()
        .all(|r| r.may_continue() && r.waiting.as_deref() == Some("storage"))
    {
        FreeSpaceScope::ShortageReclaim
    } else {
        FreeSpaceScope::Refused
    }
}

/// What the saved records let recovery do (`RecoveryMaterial.kt`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RecoveryMaterial {
    pub patch: bool,
    pub setup: bool,
    pub saved_apk: bool,
    pub saved_bytes: u64,
    pub prepare_bytes: i64,
}

impl RecoveryMaterial {
    pub const fn any(self) -> bool {
        self.patch || self.setup || self.saved_apk
    }

    /// Under Root a retained normal APK is a shell run's leftover: a root run never replaces the
    /// game app, so only a pending emergency restore offers the reinstall there.
    pub const fn of(
        patch: bool,
        setup: bool,
        emergency: bool,
        retained: bool,
        root: bool,
    ) -> Self {
        Self {
            patch,
            setup,
            saved_apk: emergency || (retained && !root),
            saved_bytes: 0,
            prepare_bytes: 0,
        }
    }

    /// Read recovery material state from `files_dir` and whether the active provider is Root.
    pub fn read(files_dir: &Path, root: bool) -> Result<Self, StoreError> {
        let emergency = EmergencyRestoreStore::new(files_dir.to_path_buf())
            .snapshot()?
            .is_some_and(|r| r.status == EmergencyRestoreStatus::VerificationPending);
        let patch = !SessionJournal::pending(&files_dir.join("sessions"))?.is_empty();
        let setup = !FirstSetupJournal::pending(files_dir)?.is_empty();
        let recovery_dir = files_dir.join("recovery");
        let retained = if recovery_dir.is_dir() {
            std::fs::read_dir(&recovery_dir)?
                .filter_map(Result::ok)
                .any(|entry| {
                    entry.file_type().is_ok_and(|ft| ft.is_dir())
                        && entry
                            .file_name()
                            .to_str()
                            .is_some_and(is_valid_sha256)
                })
        } else {
            false
        };
        let (saved_bytes, prepare_bytes) = saved_apk_bytes(files_dir);
        let mut material = Self::of(patch, setup, emergency, retained, root);
        material.saved_bytes = saved_bytes;
        material.prepare_bytes = prepare_bytes;
        Ok(material)
    }
}

/// Returns `(saved_bytes, prepare_bytes)` across `files_dir/preparations` and `files_dir/recovery`.
///
/// Mirrors legacy Android `MainActivityDialogs.showFreeSpaceConfirmation`: walks up to depth 4
/// using `symlink_metadata` so symlinks are never traversed or double-counted, sums regular file
/// lengths into `saved_bytes`, and computes `storage_budget::required(&[apk, apk, apk, apk])`
/// from the largest regular `normal.apk` under `files_dir/recovery` (or `0` when absent).
pub fn saved_apk_bytes(files_dir: &Path) -> (u64, i64) {
    let mut saved_bytes: u64 = 0;
    let mut normal_apk_bytes: u64 = 0;
    for (dir_name, track_normal_apk) in [("preparations", false), ("recovery", true)] {
        accumulate_saved_tree(
            &files_dir.join(dir_name),
            0,
            4,
            track_normal_apk,
            &mut saved_bytes,
            &mut normal_apk_bytes,
        );
    }
    let prepare_bytes = if normal_apk_bytes == 0 {
        0
    } else {
        i64::try_from(normal_apk_bytes)
            .ok()
            .and_then(|apk| storage_budget::required(&[apk, apk, apk, apk]).ok())
            .unwrap_or(i64::MAX)
    };
    (saved_bytes, prepare_bytes)
}

fn accumulate_saved_tree(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    track_normal_apk: bool,
    saved_bytes: &mut u64,
    normal_apk_bytes: &mut u64,
) {
    if depth >= max_depth {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        let ft = meta.file_type();
        if ft.is_dir() {
            accumulate_saved_tree(
                &path,
                depth + 1,
                max_depth,
                track_normal_apk,
                saved_bytes,
                normal_apk_bytes,
            );
        } else if ft.is_file() {
            let len = meta.len();
            *saved_bytes = saved_bytes.saturating_add(len);
            if track_normal_apk && path.file_name().is_some_and(|name| name == "normal.apk") {
                *normal_apk_bytes = (*normal_apk_bytes).max(len);
            }
        }
    }
}

/// Returns the 64-hex SHA-256 recovery APK identity for emergency or retained normal APK reinstall.
///
/// Prefers a pending emergency restore's `normal` SHA-256; otherwise (for non-root providers) picks
/// the most recently modified verified `<sha256>/normal.apk` under `files_dir/recovery/`.
pub fn latest_recovery_apk_id(files_dir: &Path, root: bool) -> Result<Option<String>, StoreError> {
    if let Some(emergency) = EmergencyRestoreStore::new(files_dir.to_path_buf())
        .snapshot()?
        .filter(|r| r.status == EmergencyRestoreStatus::VerificationPending)
        && is_valid_sha256(&emergency.normal)
    {
        return Ok(Some(emergency.normal));
    }
    if root {
        return Ok(None);
    }
    let recovery_dir = files_dir.join("recovery");
    if !recovery_dir.is_dir() {
        return Ok(None);
    }
    let mut best: Option<(std::time::SystemTime, String)> = None;
    for entry in std::fs::read_dir(&recovery_dir)?.filter_map(Result::ok) {
        if !entry.file_type().is_ok_and(|ft| ft.is_dir()) {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !is_valid_sha256(&name) {
            continue;
        }
        let apk = entry.path().join("normal.apk");
        let Ok(meta) = std::fs::metadata(&apk) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
        let replace = match &best {
            None => true,
            Some((best_time, best_name)) => (modified, &name) > (*best_time, best_name),
        };
        if replace {
            best = Some((modified, name));
        }
    }
    Ok(best.map(|(_, id)| id))
}

/// Combined reopen evaluation matching Kotlin's `MainActivity` + `AutomaticRoute` + `StopCard`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReopenEvaluation {
    pub launch: LaunchAction,
    pub decision: RouteDecision,
    pub pending_work: bool,
    pub wait: Option<SavedWait>,
}

pub(super) fn read_worker_state(files_dir: &Path) -> Result<Option<Value>, StoreError> {
    let file = files_dir.join("worker-state.json");
    let bak = files_dir.join("worker-state.json.bak");
    if !file.exists() && !bak.exists() {
        return Ok(None);
    }
    let bytes = durable_files::read_committed(&file)?;
    let parsed: Value = serde_json::from_slice(&bytes)
        .map_err(|e| StoreError::Validation(format!("Invalid worker-state.json: {e}")))?;
    Ok(Some(parsed))
}

/// Evaluate the persisted Kotlin/Rust saved state under `files_dir` to determine the exact reopen
/// launch action, route decision, pending-work flag, and saved-wait card.
pub fn evaluate_saved_state(
    files_dir: &Path,
    work_root: Option<&str>,
) -> Result<ReopenEvaluation, StoreError> {
    let emergency = EmergencyRestoreStore::new(files_dir.to_path_buf())
        .snapshot()?
        .filter(|r| r.status == EmergencyRestoreStatus::VerificationPending);

    let sessions_dir = files_dir.join("sessions");
    let patches: Vec<String> = if sessions_dir.is_dir() {
        SessionJournal::pending(&sessions_dir)?
            .into_iter()
            .map(|j| j.id().to_owned())
            .collect()
    } else {
        Vec::new()
    };

    let setups: Vec<RouteSetup> = FirstSetupJournal::pending(files_dir)?
        .into_iter()
        .map(|s| RouteSetup {
            id: s.id().to_owned(),
            waiting_for_downloads: s.phase() == FirstSetupPhase::WaitingForGameUpdate,
        })
        .collect();

    let run_store = match work_root {
        Some(wr) => RunStore::with_work_root(files_dir, wr)?,
        None => RunStore::new(files_dir)?,
    };
    let pending_runs = run_store.pending()?;
    let route_runs: Vec<RouteRun> = pending_runs
        .iter()
        .map(|r| RouteRun {
            id: r.id.clone(),
            lifecycle: r.lifecycle.clone(),
            may_continue: r.may_continue(),
            session_id: r.session_id.clone(),
            redownload_waits: redownload_waits(r),
        })
        .collect();

    let decision = choose(
        emergency.as_ref().map(|e| e.id.as_str()),
        &patches,
        &setups,
        &route_runs,
    );

    let single_run = if pending_runs.len() == 1 {
        Some(&pending_runs[0])
    } else {
        None
    };

    let saved_launch = match single_run {
        Some(r) => {
            let setup_ready = FirstSetupJournal::ready_for(files_dir, &r.id)?;
            Some(SavedLaunchRun {
                id: r.id.clone(),
                action: r.action.clone(),
                lifecycle: r.lifecycle.clone(),
                may_continue: r.may_continue(),
                stop_requested: r.stop_requested,
                retry_exhausted: r.retry_exhausted(),
                setup_ready,
            })
        }
        None => None,
    };

    let launch = on_launch(saved_launch.as_ref(), pending_runs.len(), &setups);
    let pending_work = emergency.is_some() || !patches.is_empty() || !setups.is_empty();

    let worker_state = read_worker_state(files_dir)?;
    let worker_status = worker_state
        .as_ref()
        .and_then(|v| v.get("status"))
        .and_then(Value::as_str);

    let wait = single_run.and_then(|r| {
        stop_card::saved_wait(
            worker_status,
            pending_work,
            r.may_continue(),
            r.waiting.as_deref(),
            r.source_downloads.as_deref(),
            r.redownload.as_ref().is_some_and(|rd| rd.needs_answer()),
            r.redownload.as_ref().map(|rd| rd.state.as_str()),
        )
    });

    Ok(ReopenEvaluation {
        launch,
        decision,
        pending_work,
        wait,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn stopped_idle_action_routes_to_resolve_stopped() {
        let decision = choose(
            None,
            &[],
            &[],
            &[RouteRun {
                id: "saved-stop".to_owned(),
                lifecycle: "claimed".to_owned(),
                may_continue: false,
                session_id: "session".to_owned(),
                redownload_waits: false,
            }],
        );
        assert_eq!(
            decision,
            RouteDecision::new(RouteStep::ResolveStopped, Some("saved-stop".to_owned()))
        );
        assert!(allowed_while_stopping(decision.step));
    }

    #[test]
    fn unknown_pending_recovery_prevents_stopped_resolution() {
        let decision = choose(
            None,
            &["unknown-session".to_owned()],
            &[],
            &[RouteRun {
                id: "saved-stop".to_owned(),
                lifecycle: "claimed".to_owned(),
                may_continue: false,
                session_id: "session".to_owned(),
                redownload_waits: false,
            }],
        );
        assert_eq!(
            decision,
            RouteDecision::new(
                RouteStep::RecoverPatch,
                Some("unknown-session".to_owned())
            )
        );
    }

    #[test]
    fn pending_patch_with_redownload_wait_routes_to_recover_patch() {
        let decision = choose(
            None,
            &["session".to_owned()],
            &[],
            &[RouteRun {
                id: "run-1".to_owned(),
                lifecycle: "claimed".to_owned(),
                may_continue: true,
                session_id: "session".to_owned(),
                redownload_waits: true,
            }],
        );
        assert_eq!(
            decision,
            RouteDecision::new(RouteStep::RecoverPatch, Some("session".to_owned()))
        );
    }

    #[test]
    fn pending_patch_without_redownload_wait_routes_to_continue_run() {
        let decision = choose(
            None,
            &["session".to_owned()],
            &[],
            &[RouteRun {
                id: "run-1".to_owned(),
                lifecycle: "claimed".to_owned(),
                may_continue: true,
                session_id: "session".to_owned(),
                redownload_waits: false,
            }],
        );
        assert_eq!(
            decision,
            RouteDecision::new(RouteStep::ContinueRun, Some("run-1".to_owned()))
        );
    }

    #[test]
    fn claimed_run_with_redownload_wait_and_no_patch_routes_to_continue_run() {
        let decision = choose(
            None,
            &[],
            &[],
            &[RouteRun {
                id: "run-1".to_owned(),
                lifecycle: "claimed".to_owned(),
                may_continue: true,
                session_id: "session".to_owned(),
                redownload_waits: true,
            }],
        );
        assert_eq!(
            decision,
            RouteDecision::new(RouteStep::ContinueRun, Some("run-1".to_owned()))
        );
    }

    #[test]
    fn allowed_while_stopping_permits_only_safety_and_resolve() {
        assert!(allowed_while_stopping(RouteStep::Verify));
        assert!(allowed_while_stopping(RouteStep::RecoverPatch));
        assert!(allowed_while_stopping(RouteStep::RecoverSetup));
        assert!(allowed_while_stopping(RouteStep::ResolveStopped));
        assert!(!allowed_while_stopping(RouteStep::Prepare));
        assert!(!allowed_while_stopping(RouteStep::ContinueRun));
        assert!(!allowed_while_stopping(RouteStep::WaitForDownloads));
        assert!(!allowed_while_stopping(RouteStep::Manual));
    }

    #[test]
    fn root_offers_the_saved_app_only_for_an_emergency_restore() {
        assert!(!RecoveryMaterial::of(false, false, false, true, true).saved_apk);
        assert!(RecoveryMaterial::of(false, false, true, true, true).saved_apk);
        assert!(RecoveryMaterial::of(false, false, false, true, false).saved_apk);
    }

    #[test]
    fn finished_requires_matching_token_terminal_status_and_dead_worker() {
        let done = json!({"flow": "tok-1", "status": "complete"});
        assert!(finished(Some(&done), Some("tok-1"), false));
        assert!(!finished(Some(&done), Some("tok-1"), true));
        assert!(!finished(Some(&done), Some("tok-2"), false));
        let freed = json!({"flow": "tok-1", "status": "space_freed"});
        assert!(finished(Some(&freed), Some("tok-1"), false));
        assert!(!finished(Some(&freed), Some("tok-1"), true));
        assert!(!finished(
            Some(&json!({"flow": "tok-1", "status": "running"})),
            Some("tok-1"),
            false
        ));
    }

    #[test]
    fn saved_apk_bytes_handles_missing_dirs_preparations_only_and_recovery_apk() {
        let base = std::env::temp_dir().join(format!(
            "hokace-route-saved-bytes-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).expect("mkdir base");

        // Missing directories yield (0, 0).
        assert_eq!(saved_apk_bytes(&base), (0, 0));

        // Empty recovery/<sha256> directory yields (0, 0).
        let sha = "a".repeat(64);
        let recovery_dir = base.join("recovery").join(&sha);
        fs::create_dir_all(&recovery_dir).expect("mkdir recovery");
        assert_eq!(saved_apk_bytes(&base), (0, 0));

        // Files in preparations/ without recovery normal.apk keep prepare_bytes == 0 (never 256 MiB margin).
        let prep_dir = base.join("preparations").join("prep-1").join("apks");
        fs::create_dir_all(&prep_dir).expect("mkdir prep");
        fs::write(prep_dir.join("access.apk"), vec![1u8; 1024]).expect("write access.apk");
        assert_eq!(saved_apk_bytes(&base), (1024, 0));

        // Adding recovery/<sha256>/normal.apk populates both saved_bytes and prepare_bytes.
        let apk_bytes = 4096u64;
        fs::write(recovery_dir.join("normal.apk"), vec![2u8; apk_bytes as usize])
            .expect("write normal.apk");
        let expected_prepare =
            storage_budget::required(&[4096, 4096, 4096, 4096]).expect("required budget");
        assert_eq!(saved_apk_bytes(&base), (1024 + apk_bytes, expected_prepare));

        // Root RecoveryMaterial::read hides saved_apk but still exposes saved_bytes and prepare_bytes.
        let root_material = RecoveryMaterial::read(&base, true).expect("read root material");
        assert!(!root_material.saved_apk);
        assert_eq!(root_material.saved_bytes, 1024 + apk_bytes);
        assert_eq!(root_material.prepare_bytes, expected_prepare);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn saved_apk_bytes_ignores_symlinks_and_depth_limit() {
        let base = std::env::temp_dir().join(format!(
            "hokace-route-saved-symlink-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let outside = base.join("outside.apk");
        let recovery_dir = base.join("recovery").join("b".repeat(64));
        fs::create_dir_all(&recovery_dir).expect("mkdir recovery");
        fs::write(&outside, vec![9u8; 2048]).expect("write outside");

        // File deeper than max_depth (4) under recovery/ is ignored.
        let too_deep = recovery_dir.join("d1").join("d2").join("d3");
        fs::create_dir_all(&too_deep).expect("mkdir too_deep");
        fs::write(too_deep.join("normal.apk"), vec![3u8; 512]).expect("write deep");

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, recovery_dir.join("normal.apk"))
                .expect("symlink normal.apk");
            std::os::unix::fs::symlink(&recovery_dir, recovery_dir.join("loop"))
                .expect("symlink loop");
        }
        #[cfg(windows)]
        {
            // Symlink creation may require Developer Mode / elevation on Windows; test only when permitted.
            let _ = std::os::windows::fs::symlink_file(&outside, recovery_dir.join("normal.apk"));
            let _ = std::os::windows::fs::symlink_dir(&recovery_dir, recovery_dir.join("loop"));
        }

        assert_eq!(saved_apk_bytes(&base), (0, 0));
        let _ = fs::remove_dir_all(&base);
    }
}
