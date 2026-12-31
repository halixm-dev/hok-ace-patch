//! Durable worker status descriptions, installer failure guidance, and step progression.
//!
//! Port of `WorkerStatus.kt`, `WorkerStep.kt`, and `InstallerFailure.kt`.

use std::sync::OnceLock;

use regex::Regex;
use serde_json::{Value, json};

use super::storage_budget;

/// Unconfirmed recovery message when the game changed its files after the translation was verified.
pub const UNCONFIRMED: &str = "Recovery finished. Normal game app verified. The translation was written and checked, but the game changed its files afterwards, so they were not checked again. If some text is Chinese, tap Start to patch again.";

/// Wait reason constants shared with `PatchCoordinator` and `RunStore`.
pub const REDOWNLOAD_CONSENT: &str = "redownload_consent_required";
pub const REDOWNLOAD_DOWNLOAD: &str = "redownload_download_required";
pub const SOURCE_DOWNLOADS: &str = "source_download_required";

/// English `setup_update` copy from `resources/ui/strings.json`.
pub const SETUP_UPDATE_ENGLISH: &str = "1. Open the game.\n2. Wait for all downloads to finish.\n3. Close the game.\n4. Confirm in the patcher.\n\nThe patcher prepares the files and continues automatically.";

/// Fixed refusal texts matched by UI/host logic.
pub const ROOT_ACCESS_INSTALLED: &str = "The installed game app is the patcher's temporary access build. Recover the game app with the provider that patched it, then try again.";
pub const OTHER_PROVIDER: &str = "This interrupted run was started with another shell provider. Choose that provider to recover it.";
pub const INSTALLED_CHANGED: &str = "The installed game app changed since this action started. Keep the game closed and save a log for help.";
pub const DIFFERENT_APP: &str = "The installed game app is not the expected one";
pub const PROVIDER_LOST: &str = "Worker disconnected while checking the installed game app";

/// Turn preserved installer codes into next steps while retaining the original error in journals/logs.
pub struct InstallerFailure;

impl InstallerFailure {
    fn code_regex() -> &'static Regex {
        static RE: OnceLock<Regex> = OnceLock::new();
        RE.get_or_init(|| Regex::new(r"INSTALL_(?:FAILED|PARSE_FAILED)_[A-Z0-9_]+").expect("regex"))
    }

    pub fn explain(error: &str, action: &str, recovery_required: bool) -> String {
        if let Some(storage) = storage_budget::explain_failure(error, None) {
            return storage;
        }
        let recovery_action = match action {
            "first_setup" | "setup_recover" | "setup_update" => "Recover or finish game setup",
            _ => "Recover interrupted patch",
        };
        let retry = if !recovery_required {
            "Retry the action after fixing it.".to_owned()
        } else {
            format!("Then choose {recovery_action}.")
        };
        let code = Self::code_regex()
            .find_iter(error)
            .last()
            .map(|m| m.as_str());
        match code {
            Some("INSTALL_FAILED_USER_RESTRICTED") => format!(
                "The phone blocked installation. Unlock it and accept the install prompt. If available, enable Install via USB. On MIUI, also check USB debugging (Security settings). {retry}"
            ),
            Some("INSTALL_FAILED_INSUFFICIENT_STORAGE") => format!(
                "The phone needs more free storage. Keep the patcher's recovery files; free space elsewhere. {retry}"
            ),
            Some("INSTALL_FAILED_UPDATE_INCOMPATIBLE") => "The installed app has a different signing identity. Keep the recovery files and export diagnostic logs. Do not uninstall the game to retry this action.".to_owned(),
            Some("INSTALL_FAILED_ALREADY_EXISTS") => format!(
                "An app is already installed where first setup expected it to be absent. Use {recovery_action} to check it; do not repeat removal."
            ),
            _ => error.to_owned(),
        }
    }
}

/// Describe durable worker results without treating an old running record as a live process.
pub struct WorkerStatus;

impl WorkerStatus {
    /// Exact sentences for space-freed results; GB/MB figures follow on their own lines.
    pub fn freed(bytes: i64, free: i64, removed_apks: bool) -> String {
        let lead = if removed_apks {
            "Space freed. The record for switching languages was kept. The saved game apps were removed; the next patch prepares them again."
        } else {
            "Space freed. The record for switching languages and the saved game app were kept."
        };
        format!(
            "{lead}\nFreed: {}\nFree now: {}",
            storage_budget::free_space_label(bytes),
            storage_budget::free_space_label(free)
        )
    }

    /// A resolved session's terminal `result` as the player should read it given `journal`.
    /// A Stop that took effect only after the payload was verified and the pristine delta finalized
    /// left the action done on the game, so it reports that outcome and its counts (or
    /// `recovered_unconfirmed` when the layer is unconfirmed), never a plain stop.
    pub fn after_stop(mut result: Value, journal: &Value) -> Value {
        let Some(obj) = result.as_object_mut() else {
            return result;
        };
        let status = obj.get("status").and_then(Value::as_str).unwrap_or("");
        let verified = journal
            .get("patch_payload_verified")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let finalized = journal
            .get("finalized")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if status != "stopped_consistent" || !verified || !finalized {
            return result;
        }
        let unconfirmed = journal
            .get("layer_unconfirmed")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !unconfirmed.is_empty() {
            obj.insert("status".to_owned(), json!("recovered_unconfirmed"));
            return result;
        }
        obj.insert("status".to_owned(), json!("complete"));
        obj.insert("stopped_after_finish".to_owned(), json!(true));
        obj.insert(
            "counts".to_owned(),
            journal.get("counts").cloned().unwrap_or(Value::Null),
        );
        if journal.get("foreign_base").and_then(Value::as_bool) == Some(true) {
            obj.insert("foreign_base".to_owned(), json!(true));
        }
        if let Some(removed) = journal.get("removed_count").and_then(Value::as_i64) {
            obj.insert("removed".to_owned(), json!(removed));
        }
        result
    }

    pub fn describe(value: &Value) -> String {
        let status = value.get("status").and_then(Value::as_str).unwrap_or("");
        match status {
            "running" => {
                let prefix = if value
                    .get("stopping")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    "Stopping safely. The current step finishes or is restored first.\n"
                } else {
                    ""
                };
                let progress = value
                    .get("progress")
                    .and_then(Value::as_str)
                    .unwrap_or("Starting");
                format!("{prefix}Last saved progress: {progress}")
            }
            "prepared" => {
                let extra = if value
                    .get("requires_signature_conversion")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    "\nFirst setup needs separate consent to delete local game data and use Scan to login."
                } else {
                    ""
                };
                format!("Game files prepared. Translation has not started.{extra}")
            }
            "verified" => {
                "Normal game app verified. Unfinished game-data changes still require recovery."
                    .to_owned()
            }
            "recovered" => "Original game files and normal game app restored.".to_owned(),
            "recovered_unconfirmed" => UNCONFIRMED.to_owned(),
            "space_freed" => Self::freed(
                value.get("freed_bytes").and_then(Value::as_i64).unwrap_or(0),
                value.get("free_bytes").and_then(Value::as_i64).unwrap_or(0),
                value
                    .get("removed_saved_apks")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            ),
            "setup_waiting" => {
                let extra = if value
                    .get("automatic_recovery")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    "\nThe normal app was restored after a setup error."
                } else {
                    ""
                };
                format!(
                    "Game app installed. Translation has not started. Open the game, finish every download, then close it.{extra}"
                )
            }
            "setup_ready" => "Game setup finished. Translation has not started. Prepare game files again, then confirm the update checkpoint to patch.".to_owned(),
            "setup_cancelled" => {
                let data_loss = if value
                    .get("data_loss_may_have_happened")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    " Local data may need downloading again."
                } else {
                    ""
                };
                let consent = if value
                    .get("fresh_consent_required")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    "\nSetting up again needs your approval to delete local game data."
                } else {
                    ""
                };
                format!(
                    "Setup stopped. The original game app was verified. Translation has not started.{data_loss}{consent}"
                )
            }
            "waiting" => match value.get("reason").and_then(Value::as_str).unwrap_or("") {
                "storage" => {
                    let error = value.get("error").and_then(Value::as_str).unwrap_or("");
                    storage_budget::explain_failure(error, None)
                        .unwrap_or_else(|| error.to_owned())
                }
                REDOWNLOAD_DOWNLOAD => {
                    "Damaged files deleted. The translation waits until the game downloads them again."
                        .to_owned()
                }
                SOURCE_DOWNLOADS => SETUP_UPDATE_ENGLISH.to_owned(),
                _ => "Damaged game files need your review before they are deleted again. Nothing was deleted."
                    .to_owned(),
            },
            "stopped_consistent" => "Stopped safely. The game files and app are consistent. Start when you want to patch again.".to_owned(),
            "complete" => Self::completed(value),
            "recovery_required" => format!(
                "Recovery required. Keep the game closed.\n{}",
                InstallerFailure::explain(
                    value.get("error").and_then(Value::as_str).unwrap_or(""),
                    value.get("action").and_then(Value::as_str).unwrap_or(""),
                    true
                )
            ),
            "cancelled" => "Preparation cancelled. No game files changed.".to_owned(),
            "error" => format!(
                "Stopped: {}",
                InstallerFailure::explain(
                    value
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("Unknown error"),
                    value.get("action").and_then(Value::as_str).unwrap_or(""),
                    false
                )
            ),
            _ => "No saved worker result.".to_owned(),
        }
    }

    fn completed(value: &Value) -> String {
        let app = if value.get("root").and_then(Value::as_bool).unwrap_or(false) {
            "The game app was not replaced"
        } else {
            "Normal game app verified"
        };
        if let Some(redownloaded) = value.get("redownloaded").and_then(Value::as_i64) {
            format!(
                "Damaged files deleted. {app}.\nPackage files deleted: {redownloaded}\nOpen the game, let it finish the update to the login screen, close it, then tap Start to patch again."
            )
        } else if let Some(removed) = value.get("removed").and_then(Value::as_i64) {
            format!(
                "Translation removed. {app}.\nOriginal game files restored: {removed}\nKeep using Scan to login. For the official app, reinstall the game from the store."
            )
        } else if let Some(counts) = value.get("counts").and_then(Value::as_object) {
            let text_tables = counts
                .get("text_tables")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let applied_textures = counts
                .get("applied_textures")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let skipped_tables = counts
                .get("skipped_tables")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let skipped_textures = counts
                .get("skipped_textures")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            format!(
                "Patch complete. {app}.\nText tables applied: {text_tables}\nImages applied: {applied_textures}\nText tables skipped: {skipped_tables}\nImages skipped: {skipped_textures}"
            )
        } else {
            format!("Patch complete. {app}; counts unavailable.")
        }
    }
}

/// The six progress steps a patch, removal, or re-download reports, as stable keys.
pub struct WorkerStep;

impl WorkerStep {
    pub const KEYS: &[&str] = &[
        "check_game",
        "prepare_files",
        "unlock_access",
        "build",
        "write",
        "restore_game_app",
    ];
    pub const ROOT_SKIPS_ACCESS: &str =
        "Skipped Unlock access: Root reads the game files directly, with no access app";
    pub const ROOT_SKIPS_RESTORE: &str =
        "Skipped Restore game app: Root never replaced the game app";
    /// Step lines that the USB patcher logs too.
    pub const PREPARING_APKS: &str = "Preparing normal and access APKs using the stable game key";
    pub const BUILDING_TRANSLATION: &str =
        "Building text and graphics from the verified private snapshot";
    pub const DAMAGED_FILES_FOUND: &str =
        "Damaged game files found; deleting them so the game downloads them again";

    const STARTS: &[(&str, &str)] = &[
        ("Checking other Android profiles for the game", "check_game"),
        ("Checking saved normal and access APKs", "check_game"),
        ("Checking the saved copy of the game app", "check_game"),
        (
            "Copying and verifying the installed source APK",
            "prepare_files",
        ),
        (Self::PREPARING_APKS, "prepare_files"),
        ("Reusing verified saved APKs", "prepare_files"),
        (
            "Reusing the verified saved copy of the game app",
            "prepare_files",
        ),
        ("Opening game data access", "unlock_access"),
        ("Measuring downloaded game data", "unlock_access"),
        ("Saving complete game data", "unlock_access"),
        (Self::BUILDING_TRANSLATION, "build"),
        ("Rebuilding the original game files", "build"),
        ("Finding the package files the game update", "build"),
        ("Applying package file", "write"),
        ("Deleting package file", "write"),
        ("Restoring normal game APK", "restore_game_app"),
    ];

    fn range(action: &str, root: bool) -> Option<(usize, usize)> {
        match action {
            "prepare" => Some((0, 1)),
            "patch" | "remove" | "redownload" => Some(if root { (3, 4) } else { (2, 5) }),
            _ => None,
        }
    }

    /// Advance the step after `action` reports `message` at `current`, or `None` for actions
    /// without steps. Never goes backward and never skips a step.
    pub fn next(
        action: &str,
        current: Option<&str>,
        message: &str,
        root: bool,
    ) -> Option<&'static str> {
        let (start, end) = Self::range(action, root)?;
        let at = current
            .and_then(|c| Self::KEYS.iter().position(|&k| k == c))
            .filter(|&i| i >= start && i <= end)
            .unwrap_or(start);
        let started = Self::STARTS
            .iter()
            .find(|&&(prefix, _)| message.starts_with(prefix))
            .and_then(|&(_, key)| Self::KEYS.iter().position(|&k| k == key));
        let next_idx = match started {
            Some(idx) if idx == at + 1 && idx >= start && idx <= end => idx,
            _ => at,
        };
        Some(Self::KEYS[next_idx])
    }

    /// What a run saves while it goes on: between two actions, while it waits for the player, or when
    /// the process died at work. `AndroidWorkerRecord.goesOn` lists the same.
    const GOES_ON: [&str; 8] = [
        "running",
        "waiting",
        "prepared",
        "verified",
        "recovered",
        "setup_ready",
        "setup_waiting",
        "setup_cancelled",
    ];

    /// The log lines, and the milliseconds worked, that `action` of `run` carries forward from the
    /// record it replaces: that of its preparation, or any that the same run goes on from. Free up
    /// space keeps those of the run in [`Self::paused_run`].
    pub fn carried(action: &str, run: Option<&str>, saved: Option<&Value>) -> (Vec<String>, u64) {
        let Some(saved) = saved else {
            return Default::default();
        };
        let text = |key: &str| saved.get(key).and_then(Value::as_str);
        let goes_on = text("status").is_some_and(|status| Self::GOES_ON.contains(&status));
        let same_run =
            run.is_some() && (text("run") == run && goes_on || text("paused_run") == run);
        let after_preparation = matches!(action, "patch" | "remove" | "redownload")
            && text("status") == Some("prepared")
            && text("action") == Some("prepare");
        if !same_run && !after_preparation {
            return Default::default();
        }
        let messages = saved.get("messages").and_then(Value::as_array);
        (
            messages
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(ToOwned::to_owned)
                .collect(),
            saved.get("worked_ms").and_then(Value::as_u64).unwrap_or(0),
        )
    }

    /// The run that waits for free space behind `action`, when `action` frees it. Its record names it
    /// `paused_run`: a `run` would make a failed cleanup spend that run's automatic retries.
    pub fn paused_run<'v>(action: &str, saved: Option<&'v Value>) -> Option<&'v str> {
        let saved = saved.filter(|_| action == "free_space")?;
        if saved["status"] == "waiting" && saved["reason"] == "storage" {
            return saved["run"].as_str();
        }
        saved["paused_run"].as_str()
    }

    /// The 1-based step number a running `state` reports, or `None` when it carries none.
    pub fn number(state: &Value) -> Option<usize> {
        let action = state.get("action").and_then(Value::as_str).unwrap_or("");
        let (start, end) = Self::range(action, false)?;
        let step = state.get("step").and_then(Value::as_str).unwrap_or("");
        let index = Self::KEYS.iter().position(|&k| k == step)?;
        if state.get("status").and_then(Value::as_str) == Some("running")
            && index >= start
            && index <= end
        {
            Some(index + 1)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waiting(reason: &str) -> String {
        WorkerStatus::describe(&json!({"status": "waiting", "reason": reason}))
    }

    fn stopped() -> Value {
        json!({"status": "stopped_consistent", "action": "recover", "phase": "CANCELLED"})
    }

    fn counts() -> Value {
        json!({"text_tables": 120, "applied_textures": 34, "skipped_tables": 0, "skipped_textures": 2})
    }

    fn journal(verified: bool, finalized: bool) -> Value {
        json!({
            "phase": "CANCELLED",
            "stopped": true,
            "patch_payload_verified": verified,
            "finalized": finalized,
            "counts": counts(),
        })
    }

    #[test]
    fn a_download_wait_says_to_finish_the_downloads_not_that_files_are_damaged() {
        let line = waiting(SOURCE_DOWNLOADS);
        assert_eq!(line, SETUP_UPDATE_ENGLISH);
        assert!(!line.contains("Damaged"));
    }

    #[test]
    fn the_redownload_waits_keep_their_lines() {
        assert_eq!(
            waiting(REDOWNLOAD_CONSENT),
            "Damaged game files need your review before they are deleted again. Nothing was deleted."
        );
        assert_eq!(
            waiting(REDOWNLOAD_DOWNLOAD),
            "Damaged files deleted. The translation waits until the game downloads them again."
        );
    }

    #[test]
    fn a_stop_after_the_verified_translation_reports_the_translation_and_its_counts() {
        let result = WorkerStatus::after_stop(stopped(), &journal(true, true));
        assert_eq!(result["status"], "complete");
        assert_eq!(result["stopped_after_finish"], true);
        let described = WorkerStatus::describe(&result);
        assert!(!described.contains("Start when you want to patch again"));
        assert!(described.starts_with("Patch complete."));
        assert!(described.contains("Text tables applied: 120"));
    }

    #[test]
    fn a_stop_after_a_verified_removal_reports_the_removal() {
        let mut j = journal(true, true);
        j["removed_count"] = json!(7);
        let result = WorkerStatus::after_stop(stopped(), &j);
        assert_eq!(result["status"], "complete");
        assert_eq!(result["removed"], 7);
        assert!(WorkerStatus::describe(&result).starts_with("Translation removed."));
    }

    #[test]
    fn a_stop_after_an_unconfirmed_layer_stays_unconfirmed() {
        let mut j = journal(true, true);
        j["layer_unconfirmed"] = json!("Watchdog changed");
        let result = WorkerStatus::after_stop(stopped(), &j);
        assert_eq!(result["status"], "recovered_unconfirmed");
        assert!(result.get("counts").is_none());
    }

    #[test]
    fn a_stop_before_the_payload_was_verified_stays_a_plain_stop() {
        for record in [journal(false, false), journal(true, false), json!({})] {
            let result = WorkerStatus::after_stop(stopped(), &record);
            assert_eq!(result["status"], "stopped_consistent");
            assert!(result.get("counts").is_none());
        }
    }

    #[test]
    fn other_results_are_unchanged() {
        let j = journal(true, true);
        for status in ["complete", "recovered", "recovered_unconfirmed"] {
            let result = json!({"status": status});
            assert_eq!(WorkerStatus::after_stop(result.clone(), &j), result);
        }
    }

    #[test]
    fn root_results_say_the_game_app_was_not_replaced() {
        assert!(
            WorkerStatus::describe(&json!({"status": "complete", "counts": counts(), "root": true}))
                .starts_with("Patch complete. The game app was not replaced.\n")
        );
        assert!(
            WorkerStatus::describe(&json!({"status": "complete", "counts": counts()}))
                .starts_with("Patch complete. Normal game app verified.\n")
        );
    }

    #[test]
    fn the_provider_loss_line_reads_as_disconnected() {
        assert!(PROVIDER_LOST.to_ascii_lowercase().contains("disconnected"));
        assert!(!PROVIDER_LOST.contains(INSTALLED_CHANGED));
    }

    fn steps(action: &str, root: bool, messages: &[&str]) -> Vec<Option<&'static str>> {
        let mut cur = None;
        messages
            .iter()
            .map(|msg| {
                cur = WorkerStep::next(action, cur, msg, root);
                cur
            })
            .collect()
    }

    #[test]
    fn preparation_reports_steps_one_and_two_even_when_it_reuses_saved_apks() {
        assert_eq!(
            steps(
                "prepare",
                false,
                &[
                    "Preparing verified recovery material",
                    "Checking saved normal and access APKs",
                    "Reusing verified saved APKs — no new APK copies needed",
                    "Freed 1.0 GB by sharing identical saved APKs. Recovery copies kept.",
                ]
            ),
            vec![
                Some("check_game"),
                Some("check_game"),
                Some("prepare_files"),
                Some("prepare_files"),
            ]
        );
    }

    #[test]
    fn a_patch_counts_three_to_six_across_the_confirmation() {
        assert_eq!(
            steps(
                "patch",
                false,
                &[
                    "Preparing verified recovery material",
                    "Opening game data access",
                    "Saving complete game data and Watchdog snapshot",
                    "Building text and graphics from the verified private snapshot",
                    "Applying package file 21",
                    "Applying package file 30",
                    "Restoring normal game APK",
                ]
            ),
            vec![
                Some("unlock_access"),
                Some("unlock_access"),
                Some("unlock_access"),
                Some("build"),
                Some("write"),
                Some("write"),
                Some("restore_game_app"),
            ]
        );
    }

    #[test]
    fn a_failed_build_restoring_the_game_app_is_not_step_six() {
        assert_eq!(
            steps(
                "remove",
                false,
                &[
                    "Opening game data access",
                    "Rebuilding the original game files from the pristine delta",
                    "Restoring normal game APK",
                ]
            ),
            vec![Some("unlock_access"), Some("build"), Some("build")]
        );
    }

    #[test]
    fn a_redownload_counts_three_to_six() {
        assert_eq!(
            steps(
                "redownload",
                false,
                &[
                    "Opening game data access",
                    "Finding the package files the game update could not change",
                    "Deleting package file 1/1.db",
                    "Deleting package file 1/1_0.db",
                    "Restoring normal game APK",
                ]
            ),
            vec![
                Some("unlock_access"),
                Some("build"),
                Some("write"),
                Some("write"),
                Some("restore_game_app"),
            ]
        );
    }

    #[test]
    fn a_root_patch_skips_unlock_access_and_restore_game_app() {
        assert_eq!(
            steps(
                "patch",
                true,
                &[
                    "Preparing verified recovery material",
                    WorkerStep::ROOT_SKIPS_ACCESS,
                    "Saving complete game data and Watchdog snapshot",
                    "Building text and graphics from the verified private snapshot",
                    "Applying package file 21",
                    "Checking the installed game app",
                    WorkerStep::ROOT_SKIPS_RESTORE,
                ]
            ),
            vec![
                Some("build"),
                Some("build"),
                Some("build"),
                Some("build"),
                Some("write"),
                Some("write"),
                Some("write"),
            ]
        );
        assert_eq!(
            WorkerStep::next("remove", Some("prepare_files"), "Removing the translation", true),
            Some("build")
        );
    }

    #[test]
    fn a_root_preparation_reports_steps_one_and_two() {
        assert_eq!(
            steps(
                "prepare",
                true,
                &[
                    "Preparing verified recovery material",
                    "Checking the saved copy of the game app",
                    "Copying and verifying the installed source APK",
                ]
            ),
            vec![Some("check_game"), Some("check_game"), Some("prepare_files")]
        );
        assert_eq!(
            steps(
                "prepare",
                true,
                &[
                    "Checking the saved copy of the game app",
                    "Reusing the verified saved copy of the game app",
                ]
            ),
            vec![Some("check_game"), Some("prepare_files")]
        );
    }

    #[test]
    fn recovery_and_free_up_space_report_no_step() {
        assert_eq!(
            steps(
                "recover",
                false,
                &["Opening game data access", "Restoring normal game APK"]
            ),
            vec![None, None]
        );
        assert_eq!(
            steps("free_space", false, &["Checking the installed normal game app"]),
            vec![None]
        );
    }

    #[test]
    fn carried_messages_and_step_numbers_match_kotlin() {
        let prepared_log = vec![
            "09:21:12  Checking saved normal and access APKs".to_owned(),
            "09:21:58  Reusing verified saved APKs — no new APK copies needed".to_owned(),
        ];
        let saved = json!({
            "status": "prepared",
            "action": "prepare",
            "messages": prepared_log,
            "worked_ms": 46_000,
        });
        fn carried(action: &str, saved: Option<&Value>) -> (Vec<String>, u64) {
            WorkerStep::carried(action, Some("run-1"), saved)
        }
        let kept = (prepared_log.clone(), 46_000);
        let nothing = (Vec::new(), 0);
        assert_eq!(carried("patch", Some(&saved)), kept);
        assert_eq!(carried("remove", Some(&saved)), kept);
        assert_eq!(carried("prepare", Some(&saved)), nothing);
        assert_eq!(carried("recover", Some(&saved)), nothing);
        assert_eq!(carried("patch", None), nothing);

        // After the game downloaded its files again, the same run goes on.
        let mut waiting = saved;
        waiting["status"] = json!("waiting");
        waiting["action"] = json!("patch");
        waiting["run"] = json!("run-1");
        assert_eq!(carried("prepare", Some(&waiting)), kept);
        assert_eq!(carried("patch", Some(&waiting)), kept);
        assert_eq!(WorkerStep::carried("patch", Some("run-2"), Some(&waiting)), nothing);
        assert_eq!(WorkerStep::carried("free_space", None, Some(&waiting)), nothing);

        // A run whose process died goes on; one that ended does not.
        waiting["status"] = json!("running");
        assert_eq!(carried("recover", Some(&waiting)), kept);
        waiting["status"] = json!("recovery_required");
        assert_eq!(carried("recover", Some(&waiting)), nothing);

        // Free up space keeps the run that waits for it, however the cleanup ends.
        waiting["status"] = json!("waiting");
        assert_eq!(WorkerStep::paused_run("free_space", Some(&waiting)), None);
        waiting["reason"] = json!("storage");
        assert_eq!(
            WorkerStep::paused_run("free_space", Some(&waiting)),
            Some("run-1")
        );
        assert_eq!(WorkerStep::paused_run("patch", Some(&waiting)), None);
        let freed = json!({
            "status": "error", "action": "free_space", "paused_run": "run-1",
            "messages": prepared_log, "worked_ms": 46_000,
        });
        assert_eq!(
            WorkerStep::paused_run("free_space", Some(&freed)),
            Some("run-1")
        );
        assert_eq!(carried("patch", Some(&freed)), kept);
        assert_eq!(WorkerStep::carried("patch", Some("run-2"), Some(&freed)), nothing);

        assert_eq!(
            WorkerStep::number(&json!({"status": "running", "action": "patch", "step": "unlock_access"})),
            Some(3)
        );
        assert_eq!(
            WorkerStep::number(&json!({"status": "running", "action": "recover", "step": "unlock_access"})),
            None
        );
        assert_eq!(WorkerStep::number(&json!({"status": "complete"})), None);
    }
}
