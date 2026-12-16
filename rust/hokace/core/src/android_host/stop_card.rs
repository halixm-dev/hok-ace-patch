//! What ③ offers after a run stopped, from the worker's saved status and error alone.
//!
//! Port of `StopCard.kt`. The retained normal APK makes `RecoveryMaterial::any` true for good,
//! so recovery material alone never takes Start away: a refusal before the worker started, or a
//! stop the worker recovered from itself, offers a retry, with recovery options still below.

use crate::android_stores::RedownloadState;

/// Engine refusal prefix that opens Re-download for an update stuck on translated files.
pub const UPDATE_STUCK: &str = "The game's update stopped on translated files";
/// Engine refusal prefix that opens Re-download for mixed translated/updated packages.
pub const UPDATE_MIXED: &str = "A game update kept part of this patcher's translation";
/// Engine refusal prefix when a package could not be patched safely.
pub const PACKAGE_UNREACHABLE: &str = "A game package could not be patched safely";
/// Engine refusal prefix when the game has not yet downloaded re-downloaded files.
pub const UPDATE_WAITING: &str = "The game has not downloaded the re-downloaded files yet";
/// Engine refusal prefix when the game was still downloading game files.
pub const DOWNLOAD_UNFINISHED: &str = "The game was still downloading game files";
/// Engine refusal prefix for clear-data advice.
pub const CLEAR_DATA: &str = "Clear the game's data (Android Settings";

// Provider refusals (from WirelessDebugging.kt & RootWorkerStarter.kt).
pub const WIRELESS_NO_WIFI: &str =
    "Wireless debugging needs Wi-Fi. Connect this phone to a Wi-Fi network, then tap Start again.";
pub const WIRELESS_NOT_PAIRED: &str = "Pair the patcher with wireless debugging first. Tap Pair, then type the pairing code into the patcher's notification.";
pub const WIRELESS_SWITCHED_OFF: &str =
    "Wireless debugging is off. Turn it on in Developer options, then tap Start again.";
pub const WIRELESS_REFUSED: &str =
    "Wireless debugging no longer trusts the patcher. Tap Pair to pair it again.";
pub const ROOT_NO_ROOT: &str = "Root access is not available to HOK ACE. Allow HOK ACE in your root manager, such as KernelSU, Magisk or APatch, then close and reopen HOK ACE and tap Start.";
pub const ROOT_NOT_ROOT: &str = "Root access did not give HOK ACE root. Check HOK ACE in your root manager, then tap Start again.";

/// All shell provider refusals that occur before any game file is touched.
pub const PROVIDER_REFUSALS: &[&str] = &[
    WIRELESS_NO_WIFI,
    WIRELESS_NOT_PAIRED,
    WIRELESS_SWITCHED_OFF,
    WIRELESS_REFUSED,
    ROOT_NO_ROOT,
    ROOT_NOT_ROOT,
];

/// ③'s exit card after a stopped run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StopExit {
    /// An update stuck on translated files.
    RedownloadStuck,
    /// Packages an update rewrote around the translation.
    RedownloadMixed,
    /// After Re-download, or a package the game was still downloading.
    WaitForGame,
    /// A shell provider's refusal, before the worker started.
    Start,
    /// A stop that left nothing unfinished.
    TryAgain,
    /// Unfinished work, or records that could not be read.
    Recovery,
}

impl StopExit {
    pub const ALL: &[StopExit] = &[
        StopExit::RedownloadStuck,
        StopExit::RedownloadMixed,
        StopExit::WaitForGame,
        StopExit::Start,
        StopExit::TryAgain,
        StopExit::Recovery,
    ];
}

/// A saved action's wait for the player, in the order ③ offers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SavedWait {
    Storage,
    SourceDownloads,
    RedownloadAnswer,
    RedownloadDownload,
}

impl SavedWait {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Storage => "STORAGE",
            Self::SourceDownloads => "SOURCE_DOWNLOADS",
            Self::RedownloadAnswer => "REDOWNLOAD_ANSWER",
            Self::RedownloadDownload => "REDOWNLOAD_DOWNLOAD",
        }
    }
}

/// ③'s way out for `status` and `error`, or `None` when the status is no stop.
/// `pending` is whether a patch session, first setup, or emergency restore is unfinished
/// (`None`: unreadable); `recoverable` is whether recovery material exists.
pub fn decide(
    status: Option<&str>,
    error: &str,
    pending: Option<bool>,
    recoverable: bool,
) -> Option<StopExit> {
    let status = status?;
    if status != "error" && status != "recovery_required" {
        return None;
    }
    if status == "error" {
        if error.contains(UPDATE_STUCK) && pending == Some(false) {
            return Some(StopExit::RedownloadStuck);
        }
        if error.contains(UPDATE_MIXED) && pending == Some(false) {
            return Some(StopExit::RedownloadMixed);
        }
        if (error.contains(UPDATE_WAITING) || error.contains(DOWNLOAD_UNFINISHED))
            && pending == Some(false)
        {
            return Some(StopExit::WaitForGame);
        }
        if provider_refusal(error) {
            return Some(StopExit::Start);
        }
        if pending == Some(false) {
            return Some(StopExit::TryAgain);
        }
    }
    Some(if recoverable {
        StopExit::Recovery
    } else {
        StopExit::TryAgain
    })
}

/// The saved action's wait ③ shows, or `None`. Required recovery comes first: while the worker
/// reports `recovery_required` or a patch session, first setup, or emergency restore is
/// unfinished (`pending`), no wait is offered.
pub fn saved_wait(
    status: Option<&str>,
    pending: bool,
    may_continue: bool,
    waiting: Option<&str>,
    source_downloads: Option<&str>,
    redownload_needs_answer: bool,
    redownload_state: Option<&str>,
) -> Option<SavedWait> {
    if pending || status == Some("recovery_required") || !may_continue {
        return None;
    }
    if waiting == Some("storage") {
        Some(SavedWait::Storage)
    } else if source_downloads == Some("required") {
        Some(SavedWait::SourceDownloads)
    } else if redownload_needs_answer {
        Some(SavedWait::RedownloadAnswer)
    } else if redownload_state == Some(RedownloadState::Deleted.as_str()) {
        Some(SavedWait::RedownloadDownload)
    } else {
        None
    }
}

/// Whether the stop's own line points at the recovery options rather than at a retry.
pub const fn points_at_recovery(exit: StopExit, recoverable: bool) -> bool {
    recoverable && !matches!(exit, StopExit::TryAgain)
}

/// True when a patch run's build refused over files only the game's own download can replace.
pub fn damaged_files(message: &str) -> bool {
    message.contains(UPDATE_STUCK)
        || message.contains(UPDATE_MIXED)
        || message.contains(PACKAGE_UNREACHABLE)
}

/// Whether ③'s line stands in for the stop's own explanation, so the result message stays empty.
pub const fn own_card(exit: StopExit) -> bool {
    matches!(
        exit,
        StopExit::RedownloadStuck | StopExit::RedownloadMixed | StopExit::WaitForGame
    )
}

/// True when `message` is a shell provider's refusal to start the worker, before any game file is touched.
pub fn provider_refusal(message: &str) -> bool {
    PROVIDER_REFUSALS
        .iter()
        .any(|refusal| message.contains(refusal))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn err(message: &str, pending: Option<bool>, recoverable: bool) -> Option<StopExit> {
        decide(Some("error"), message, pending, recoverable)
    }

    #[test]
    fn a_run_that_did_not_stop_has_no_stop_card() {
        assert_eq!(decide(Some("complete"), "", Some(false), true), None);
        assert_eq!(decide(None, "", Some(false), true), None);
    }

    #[test]
    fn an_update_stuck_on_translated_files_offers_redownload() {
        assert_eq!(
            err(
                &format!("PatchError: {UPDATE_STUCK}: package 1 (45 assets)"),
                Some(false),
                true,
            ),
            Some(StopExit::RedownloadStuck)
        );
    }

    #[test]
    fn an_update_that_kept_part_of_the_translation_offers_redownload() {
        assert_eq!(
            err(
                &format!("PatchError: {UPDATE_MIXED}: package 15"),
                Some(false),
                true,
            ),
            Some(StopExit::RedownloadMixed)
        );
    }

    #[test]
    fn a_patch_run_deletes_stuck_and_mixed_files_itself() {
        assert!(damaged_files(&format!(
            "com.chaquo.python.PyException: PatchError: {UPDATE_STUCK}: package 1 (332 assets)"
        )));
        assert!(damaged_files(&format!(
            "PatchError: {UPDATE_MIXED}: package 15"
        )));
        assert!(damaged_files(&format!(
            "PatchError: {PACKAGE_UNREACHABLE}: package 15"
        )));
        assert!(!damaged_files(
            "RuntimeError: 15_0.db: slot 0x1dd2c4 not in the B-tree"
        ));
        assert!(!damaged_files(&format!(
            "PatchError: {UPDATE_WAITING}: package 1"
        )));
        assert!(!damaged_files(&format!(
            "PatchError: {DOWNLOAD_UNFINISHED}: package 1"
        )));
        assert!(!damaged_files(&format!("PatchError: {CLEAR_DATA}")));
    }

    #[test]
    fn a_redownload_not_yet_fetched_waits_for_the_game() {
        assert_eq!(
            err(
                &format!("PatchError: {UPDATE_WAITING}: package 1"),
                Some(false),
                true
            ),
            Some(StopExit::WaitForGame)
        );
    }

    #[test]
    fn a_package_still_downloading_waits_for_the_game() {
        assert_eq!(
            err(
                &format!("PatchError: {DOWNLOAD_UNFINISHED}: package 1060101007"),
                Some(false),
                true
            ),
            Some(StopExit::WaitForGame)
        );
    }

    #[test]
    fn a_download_wait_with_unfinished_work_recovers_before_open_game() {
        assert_eq!(
            err(
                &format!("PatchError: {UPDATE_WAITING}: package 1"),
                Some(true),
                true
            ),
            Some(StopExit::Recovery)
        );
        assert_eq!(
            err(
                &format!("PatchError: {DOWNLOAD_UNFINISHED}: package 1"),
                None,
                true
            ),
            Some(StopExit::Recovery)
        );
    }

    #[test]
    fn a_provider_refusal_offers_start_even_with_work_pending() {
        assert_eq!(
            err(WIRELESS_SWITCHED_OFF, Some(true), true),
            Some(StopExit::Start)
        );
        assert_eq!(err(ROOT_NO_ROOT, Some(true), true), Some(StopExit::Start));
    }

    #[test]
    fn a_stop_that_recovered_itself_offers_try_again_despite_the_retained_apk() {
        let exit = err(
            "FileNotFoundError: /data/.../1060101007.db",
            Some(false),
            true,
        )
        .expect("stop exit");
        assert_eq!(exit, StopExit::TryAgain);
        assert!(!points_at_recovery(exit, true));
    }

    #[test]
    fn a_stop_with_unfinished_work_opens_recovery() {
        let exit = err("Worker lost", Some(true), true).expect("stop exit");
        assert_eq!(exit, StopExit::Recovery);
        assert!(points_at_recovery(exit, true));
    }

    #[test]
    fn unreadable_records_open_recovery() {
        assert_eq!(err("Worker lost", None, true), Some(StopExit::Recovery));
    }

    #[test]
    fn recovery_required_opens_recovery_even_with_a_stuck_update_line() {
        assert_eq!(
            decide(Some("recovery_required"), UPDATE_STUCK, Some(false), true),
            Some(StopExit::Recovery)
        );
    }

    #[test]
    fn with_no_recovery_material_every_stop_offers_try_again() {
        assert_eq!(
            err("Worker lost", Some(true), false),
            Some(StopExit::TryAgain)
        );
        assert_eq!(
            decide(Some("recovery_required"), "", Some(true), false),
            Some(StopExit::TryAgain)
        );
    }

    #[test]
    fn only_the_update_cards_replace_the_stops_own_line() {
        let actual: HashSet<_> = StopExit::ALL
            .iter()
            .copied()
            .filter(|&e| own_card(e))
            .collect();
        let expected: HashSet<_> = [
            StopExit::RedownloadStuck,
            StopExit::RedownloadMixed,
            StopExit::WaitForGame,
        ]
        .into_iter()
        .collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn a_stuck_or_mixed_update_with_unfinished_work_recovers_before_redownload() {
        assert_eq!(
            err(
                &format!("PatchError: {UPDATE_STUCK}: package 1"),
                Some(true),
                true
            ),
            Some(StopExit::Recovery)
        );
        assert_eq!(
            err(
                &format!("PatchError: {UPDATE_MIXED}: package 15"),
                None,
                true
            ),
            Some(StopExit::Recovery)
        );
    }

    #[test]
    fn a_consistent_saved_action_shows_its_wait() {
        assert_eq!(
            saved_wait(Some("waiting"), false, true, Some("storage"), None, false, None),
            Some(SavedWait::Storage)
        );
        assert_eq!(
            saved_wait(Some("waiting"), false, true, None, Some("required"), false, None),
            Some(SavedWait::SourceDownloads)
        );
        assert_eq!(
            saved_wait(
                Some("waiting"),
                false,
                true,
                None,
                None,
                true,
                Some(RedownloadState::AwaitingConsent.as_str())
            ),
            Some(SavedWait::RedownloadAnswer)
        );
        assert_eq!(
            saved_wait(
                Some("waiting"),
                false,
                true,
                None,
                None,
                false,
                Some(RedownloadState::Deleted.as_str())
            ),
            Some(SavedWait::RedownloadDownload)
        );
        assert_eq!(
            saved_wait(Some("waiting"), false, true, None, None, false, None),
            None
        );
    }

    #[test]
    fn required_recovery_leads_before_every_wait() {
        let status = Some("recovery_required");
        assert_eq!(
            saved_wait(status, false, true, None, None, true, Some("awaiting")),
            None
        );
        assert_eq!(
            saved_wait(status, false, true, None, Some("required"), false, None),
            None
        );
        assert_eq!(
            saved_wait(status, false, true, None, None, false, Some("deleted")),
            None
        );
        assert_eq!(
            saved_wait(status, false, true, Some("storage"), None, false, None),
            None
        );
        assert_eq!(
            saved_wait(Some("waiting"), true, true, None, None, true, Some("awaiting")),
            None
        );
        assert_eq!(
            saved_wait(Some("waiting"), true, true, None, Some("required"), false, None),
            None
        );
        assert_eq!(
            saved_wait(Some("waiting"), true, true, None, None, false, Some("deleted")),
            None
        );
        assert_eq!(
            saved_wait(Some("waiting"), true, true, Some("storage"), None, false, None),
            None
        );
    }

    #[test]
    fn a_stopped_action_offers_no_wait() {
        assert_eq!(
            saved_wait(Some("waiting"), false, false, None, None, true, Some("awaiting")),
            None
        );
    }
}
