//! Free up space without starting a patch.

use std::{fs, time::SystemTime};

use serde_json::{Value, json};

use super::{
    super::{
        engine::{Outcome, require},
        route::{FreeSpaceScope, free_space_scope},
        saved_apks::SavedApks,
    },
    PatchCoordinator, is_plain,
};
use crate::android_stores::{
    ApkIdentity, EmergencyRestoreStore, FirstSetupJournal, GAME_SIGNER_CERTIFICATE_SHA256,
    PristineDeltaStore, Run, SessionJournal, policy::is_valid_sha256,
};

const ACTION_OPEN: &str = "Stop or finish the authorized action before freeing space";

impl PatchCoordinator<'_> {
    /// Free what a run frees before its first budget, and close each unfinished run that left no game
    /// file mid-change. A saved action that waits for storage gets only the measured-shortage reclaim;
    /// any other unresolved saved action refuses.
    pub fn free_space(&self, remove_saved_apks: bool) -> Outcome<Value> {
        self.free_space_for(remove_saved_apks, false)
    }

    /// Same as [`Self::free_space`], skipping `release_replaced_game_apks()` on Root (which never
    /// replaces APKs).
    pub fn free_space_for(&self, remove_saved_apks: bool, is_root: bool) -> Outcome<Value> {
        self.exclusive(|| {
            let pending = self.runs.pending()?;
            let scope = free_space_scope(&pending);
            require(scope != FreeSpaceScope::Refused, ACTION_OPEN)?;
            EmergencyRestoreStore::new(self.files_dir.clone()).require_resolved()?;
            require(
                FirstSetupJournal::pending(&self.files_dir)?.is_empty(),
                "Finish or recover first-time setup before freeing space",
            )?;
            let before = self.platform.usable_bytes();
            let mut result = if scope == FreeSpaceScope::ShortageReclaim {
                self.free_while_waiting(&pending, remove_saved_apks, is_root)?
            } else {
                self.free_idle(remove_saved_apks, is_root)?
            };
            let free = self.platform.usable_bytes();
            result["status"] = "space_freed".into();
            result["action"] = "free_space".into();
            result["freed_bytes"] = (free - before).max(0).into();
            result["free_bytes"] = free.into();
            Ok(result)
        })
    }

    /// Each pending run's session, its preparation and every recovery APK stay pinned.
    fn free_while_waiting(
        &self,
        pending: &[Run],
        remove_saved_apks: bool,
        is_root: bool,
    ) -> Outcome<Value> {
        require(
            SessionJournal::pending(&self.sessions)?.is_empty(),
            ACTION_OPEN,
        )?;
        // A storage wait inside a session leaves it consistent. One refused earlier has no session.
        let mut journals = Vec::new();
        for run in pending {
            let directory = self.sessions.join(&run.session_id);
            if is_plain(&directory, true) {
                let journal = SessionJournal::load(&directory)?;
                require(
                    journal.run_id() == Some(&run.id),
                    "Cannot correlate Start and journal",
                )?;
                journals.push(journal);
            }
        }
        if !is_root {
            self.release_replaced_game_apks();
        }
        if journals.is_empty() {
            self.reclaim(None);
        }
        for journal in &mut journals {
            self.reclaim(Some(journal));
        }
        if remove_saved_apks {
            self.report("Kept the saved game apps: the saved action still needs them");
        }
        Ok(json!({"closed_runs": 0, "removed_saved_apks": false, "storage_wait": true}))
    }

    fn free_idle(&self, remove_saved_apks: bool, is_root: bool) -> Outcome<Value> {
        let mut unfinished = SessionJournal::pending(&self.sessions)?;
        require(
            !unfinished.iter().any(SessionJournal::dirty_packages),
            "Restore the interrupted patch first: it stopped while changing game files",
        )?;
        let mut known = None;
        for journal in &mut unfinished {
            self.report("Checking the installed normal game app");
            let root = journal.root_installed();
            let normal = match &root {
                Some(installed) => installed.clone(),
                None => self.recovery_apk(journal.recovery_id())?,
            };
            require(
                self.installed(&normal)?,
                "Restore the interrupted patch first: the normal game app is not installed",
            )?;
            if root.is_none() {
                known = Some(normal);
            }
            journal.close_unconfirmed(
                "Closed by Free up space; the game files were not checked again",
            )?;
            self.report("Closed an interrupted run that left no game file half-changed");
        }
        let has_legacy_delta = fs::read_dir(&self.sessions)
            .into_iter()
            .flatten()
            .flatten()
            .any(|entry| entry.path().join(PristineDeltaStore::SESSION_DELTA).is_file());
        if has_legacy_delta {
            self.promote_legacy_session_delta();
        }
        self.cleanup()
            .release_resolved_sessions(false, &mut |line| self.report(line));
        if let Ok(saved) = SavedApks::new(&self.files_dir) {
            saved.release_abandoned(&mut |line| self.report(line));
        }
        if let Ok(engine) = self.platform.engine()
            && let Some(engine_id) = engine.file_name().and_then(|name| name.to_str())
        {
            self.cleanup()
                .release_stale_engines(engine_id, &mut |line| self.report(line));
        }
        if !is_root {
            self.release_replaced_game_apks();
        }
        let needs_check = if remove_saved_apks {
            true
        } else {
            self.metadata.installed_game_meta().ok().is_some_and(|meta| {
                !meta.debuggable
                    && meta.certificate_sha256 == GAME_SIGNER_CERTIFICATE_SHA256
                    && u64::try_from(meta.version_code).ok().is_some_and(|vc| {
                        SavedApks::new(&self.files_dir).ok().is_some_and(|saved| {
                            saved.has_unneeded_candidates(vc, &meta.version_name)
                        })
                    })
            })
        };
        let known = if !needs_check {
            None
        } else {
            match known {
                Some(known) => Some(known),
                None => self.installed_recovery_apk()?,
            }
        };
        let removed = match (&known, remove_saved_apks) {
            (Some(known), true) => self
                .platform
                .remove_saved(known, &mut |line| self.report(line))?,
            (None, true) => {
                self.report("Kept the saved game apps: the installed game app is not one of them");
                false
            }
            (Some(known), false) => {
                self.release_unneeded(known, None);
                false
            }
            (None, false) => false,
        };
        Ok(json!({"closed_runs": unfinished.len(), "removed_saved_apks": removed}))
    }

    /// The newest saved recovery APK that is the installed game app.
    ///
    /// Pre-checks `installed_game_meta()` and each folder's `identity.json` before calling
    /// `recovery_apk()` (which hashes ~2.4 GB) or `installed()`.
    fn installed_recovery_apk(&self) -> Outcome<Option<ApkIdentity>> {
        let meta = match self.metadata.installed_game_meta() {
            Ok(meta) => meta,
            Err(_) => return Ok(None),
        };
        if meta.debuggable || meta.certificate_sha256 != GAME_SIGNER_CERTIFICATE_SHA256 {
            return Ok(None);
        }
        let Ok(installed_vc) = u64::try_from(meta.version_code) else {
            return Ok(None);
        };
        let mut saved: Vec<_> = fs::read_dir(self.files_dir.join("recovery"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let found = entry.metadata().ok()?;
                (found.is_dir() && is_valid_sha256(&name))
                    .then(|| (found.modified().unwrap_or(SystemTime::UNIX_EPOCH), name))
            })
            .collect();
        saved.sort_by(|left, right| right.cmp(left));
        for (_, id) in saved {
            let Ok(expected) = self.recovery.expected(&id) else {
                continue;
            };
            if expected.version_code != installed_vc || expected.version_name != meta.version_name {
                continue;
            }
            if let Ok(identity) = self.recovery_apk(&id)
                && self.installed(&identity)?
            {
                return Ok(Some(identity));
            }
        }
        Ok(None)
    }
}
