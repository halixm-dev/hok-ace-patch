//! Safety recovery. It uses only saved bytes, saved APKs and the journal: no engine or codec.

use std::path::Path;

use serde_json::{Map, Value, json};

use super::{
    super::{
        engine::{CoordinatorError, Outcome, require},
        game_transaction::GameFileTransaction,
        storage_budget::install_allocations,
        worker_status::INSTALLED_CHANGED,
    },
    OTHER_PROVIDER, PatchCoordinator, WorkerStatus, fields, is_resolved, largest_file, locked,
    stages::game_changed,
};
use crate::android_stores::{
    ApkIdentity, PatchPhase, PristineDeltaStore, SessionJournal, StoreError, policy::is_valid_uuid,
};

const MAX_REASON_CHARS: usize = 4096;

impl PatchCoordinator<'_> {
    /// Finish one interrupted session. `root` is whether the worker runs as Root: a run recovers only
    /// through the kind of provider that started it. It never continues a saved action.
    pub fn recover(&self, session: &str, root: bool) -> Outcome<Value> {
        self.exclusive(|| {
            self.clear_applied_verification();
            require(is_valid_uuid(session), "Invalid session")?;
            let mut journal = SessionJournal::load(&self.sessions.join(session))?;
            require(journal.is_root() == root, OTHER_PROVIDER)?;
            if journal.phase() == PatchPhase::Complete
                && let Some(id) = journal.run_id()
                && self.runs.load(id)?.lifecycle != "complete"
            {
                journal.recovery_required(
                    "Completion publication was interrupted; auditing current game bytes",
                )?;
            }
            require(!is_resolved(&journal), "Session already resolved")?;
            *locked(&self.active) = Some(journal.directory().to_path_buf());
            self.recover_or_restore_normal(&mut journal)?;
            self.keep_resolved_delta(&journal);
            self.release_if_resolved(&journal);
            self.settle(&mut journal);
            Ok(WorkerStatus::after_stop(
                journal.terminal_result()?,
                &journal.snapshot(),
            ))
        })
    }

    /// Safety recovery for a run about to continue.
    pub(super) fn recover_with_normal_fallback(&self, journal: &mut SessionJournal) -> Outcome<()> {
        if journal.phase() != PatchPhase::RecoveryRequired {
            journal.recovery_required("Continuing after an interruption")?;
        }
        self.recover_or_restore_normal(journal)
    }

    /// A recovery that fails still tries to leave the verified normal APK installed.
    fn recover_or_restore_normal(&self, journal: &mut SessionJournal) -> Outcome<()> {
        let Err(error) = self.recover_locked(journal) else {
            return Ok(());
        };
        let reason = error.message();
        journal.recovery_required(&reason)?;
        self.restore_normal_after_failure(journal, &reason)?;
        Err(error)
    }

    /// A schema-1 recovery keeps its pristine delta now, not only at the next patch run.
    fn keep_resolved_delta(&self, journal: &SessionJournal) {
        if journal.run_id().is_none()
            && (journal.phase() == PatchPhase::Complete || journal.layer_unconfirmed())
            && journal
                .directory()
                .join(PristineDeltaStore::SESSION_DELTA)
                .is_file()
        {
            self.promote_legacy_session_delta();
        }
    }

    /// A blocked install failed recovery's normal restore, the emergency restore then verified the
    /// normal APK, and no game file is mid-change: the run is over. Left open, its refusal would read
    /// as recovery and never offer Re-download.
    pub(super) fn close_if_nothing_to_recover(&self, journal: &mut SessionJournal) -> Outcome<()> {
        if journal.dirty_packages()
            || journal.payload_verified()
            || journal.has_pending_forced_redownload()
        {
            return Ok(());
        }
        let blocked = journal.snapshot()["last_error"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        match journal.close_unconfirmed("Normal APK verified after a blocked install") {
            Ok(()) => self.report("No game file is mid-change; the run is closed"),
            Err(_) => journal.recovery_required(&blocked)?,
        }
        Ok(())
    }

    /// Whether the normal APK is now verified installed. Root never replaced it, so it restores
    /// nothing.
    pub(super) fn restore_normal_after_failure(
        &self,
        journal: &mut SessionJournal,
        cause: &str,
    ) -> Outcome<bool> {
        if journal.is_root() {
            return Ok(false);
        }
        match self.restore_normal(journal) {
            Ok(()) => {
                self.report(
                    "Normal APK verified; do not launch until package recovery is resolved",
                );
                Ok(true)
            }
            Err(restore) => {
                journal.recovery_required(&format!("{cause}; normal APK restore: {restore}"))?;
                Ok(false)
            }
        }
    }

    fn restore_normal(&self, journal: &mut SessionJournal) -> Outcome<()> {
        let normal = self.recovery_apk(journal.recovery_id())?;
        require(
            self.worker.is_alive(),
            "Worker disconnected before normal APK restoration",
        )?;
        if !self.installed(&normal)? {
            require(
                self.installed(&self.session_access(journal)?)?,
                INSTALLED_CHANGED,
            )?;
            let file = self.recovery.normal_path(&normal.sha256)?;
            self.require_space(
                Some(journal),
                "emergency normal APK restore",
                &install_allocations(&file, normal.bytes as i64)?,
            )?;
            self.safety_operation(journal, "recovery_emergency_normal")?;
            journal.begin_recovery_normal(&normal)?;
            self.report("Restoring normal APK; package recovery remains required");
            self.worker.replace_game_apk(&file, normal.bytes)?;
            self.verify_installed(&normal)?;
        }
        journal.recovery_normal_verified()?;
        Ok(())
    }

    fn session_access(&self, journal: &SessionJournal) -> Result<ApkIdentity, StoreError> {
        self.platform
            .read_apk(&journal.directory().join("access.apk"))
    }

    /// Install the session's access APK for recovery, unless it is installed already.
    fn recovery_access(
        &self,
        journal: &mut SessionJournal,
        access: &ApkIdentity,
        normal: &ApkIdentity,
        operation: &str,
    ) -> Outcome<()> {
        if self.installed(access)? {
            return Ok(());
        }
        require(self.installed(normal)?, INSTALLED_CHANGED)?;
        self.safety_operation(journal, operation)?;
        self.install_access(journal, access, PatchPhase::Restoring)
    }

    /// Finish a verified payload forward, or roll unfinished file changes back, then leave the normal
    /// app verified. Under Root nothing is installed (ADR 0007).
    pub(super) fn recover_locked(&self, journal: &mut SessionJournal) -> Outcome<()> {
        self.clear_applied_verification();
        require(!is_resolved(journal), "Session already resolved")?;
        let root = journal.root_installed();
        let normal = match &root {
            Some(installed) => installed.clone(),
            None => self.recovery_apk(journal.recovery_id())?,
        };
        self.worker.force_stop_game()?;
        let access = if root.is_some() {
            self.verify_installed(&normal)?;
            None
        } else {
            let access = self.session_access(journal)?;
            require(
                self.installed(&normal)? || self.installed(&access)?,
                INSTALLED_CHANGED,
            )?;
            self.release_replaced_game_apks();
            Some(access)
        };
        let unconfirmed = if journal.dirty_packages() || journal.has_pending_forced_redownload() {
            self.roll_back(journal, &normal, access.as_ref())?;
            if journal.forced_redownload_stage() == Some("deleted")
                && let Some(run_id) = journal.run_id().map(str::to_owned)
                && let Some(digest) = journal
                    .forced_redownload()
                    .and_then(|m| m.get("manifest_sha256"))
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            {
                self.runs
                    .require_source_downloads(&run_id, &self.target, &digest)?;
            }
            None
        } else if journal.payload_verified() {
            self.audit_applied(journal, &normal, access.as_ref())?
        } else {
            journal.outcome(PatchPhase::Restoring, None)?;
            None
        };

        let closing = match unconfirmed {
            Some(reason) => {
                let reason: String = reason.chars().take(MAX_REASON_CHARS).collect();
                fields(json!({"layer_unconfirmed": reason}))
            }
            None => Map::new(),
        };
        let completion = if closing.is_empty() {
            journal.recovery_completion_phase()
        } else {
            PatchPhase::Cancelled
        };
        let Some(access) = access else {
            self.report("Checking the installed game app");
            self.verify_installed(&normal)?;
            self.finish_recovery(journal, completion, closing)?;
            self.report("Game app verified; interrupted session recovered");
            return Ok(());
        };
        // A failed build may fill storage while the verified normal APK stays installed. Check that
        // before spending another APK-sized allocation.
        if !self.installed(&normal)? {
            require(self.installed(&access)?, INSTALLED_CHANGED)?;
            self.require_space(Some(journal), "normal APK restore", &[normal.bytes as i64])?;
            self.safety_operation(journal, "recovery_normal_restore")?;
            let file = self.recovery.normal_path(&normal.sha256)?;
            self.install(
                journal,
                &file,
                false,
                PatchPhase::Restoring,
                closing.clone(),
            )?;
        }
        self.finish_recovery(journal, completion, closing)?;
        self.report("Normal game APK verified; interrupted session recovered");
        Ok(())
    }

    /// Check the applied layer again: an earlier verification proves nothing after a restart. The
    /// reason when the game changed its files since, which closes the run unconfirmed.
    fn audit_applied(
        &self,
        journal: &mut SessionJournal,
        normal: &ApkIdentity,
        access: Option<&ApkIdentity>,
    ) -> Outcome<Option<String>> {
        let applied = GameFileTransaction::new(journal, self.worker).verify_applied_manifest()?;
        journal.outcome(PatchPhase::Restoring, None)?;
        if let Some(access) = access {
            require(
                access.debuggable
                    && access.certificate_sha256 == normal.certificate_sha256
                    && access.version_code == normal.version_code
                    && access.version_name == normal.version_name,
                "Retained access and recovery APK identities differ",
            )?;
            self.require_space(
                Some(journal),
                "applied-layer recovery audit and normal restore",
                &[normal.bytes.max(access.bytes) as i64],
            )?;
            self.recovery_access(journal, access, normal, "recovery_access_audit")?;
        }
        match self.worker.validate_game_snapshot(&applied) {
            Ok(_) => Ok(None),
            Err(error) if game_changed(error.message()) => {
                self.report(
                    "The game changed its files after the translation was written; \
                     closing the run without checking them again",
                );
                Ok(Some(error.message().to_owned()))
            }
            Err(error) => Err(error.into()),
        }
    }

    fn roll_back(
        &self,
        journal: &mut SessionJournal,
        normal: &ApkIdentity,
        access: Option<&ApkIdentity>,
    ) -> Outcome<()> {
        let saved_action = journal.run_id().is_some();
        let mut transaction = GameFileTransaction::new(journal, self.worker);
        // Refusing damaged originals must keep the earlier unresolved file intent.
        self.report("Checking the original game files");
        let originals = transaction.verify_originals()?;
        transaction.prepare_rollback(&originals)?;
        let passes = transaction.original_hash_passes();
        let journal = transaction.journal_mut();
        if saved_action {
            // A metric only: a schema-1 journal records no checkpoints and must still roll back.
            journal.record(&fields(json!({"recovery_original_hash_passes": passes})))?;
        }
        journal.outcome(PatchPhase::Restoring, None)?;
        let largest = largest_file(&originals.files()?);
        let restore_bytes = if let Some(access) = access {
            self.require_space(
                Some(journal),
                "complete rollback and normal restore",
                &[normal.bytes.max(access.bytes) as i64, largest],
            )?;
            self.recovery_access(journal, access, normal, "recovery_rollback_access")?;
            normal.bytes as i64
        } else {
            self.require_space(Some(journal), "complete rollback", &[largest])?;
            0
        };
        self.report("Restoring the original game files");
        // The transaction speaks store errors, so a shortage is kept beside it.
        let mut stopped = None;
        let rolled_back = transaction.rollback(
            Some(&originals),
            &mut |journal: &mut SessionJournal, source: &Path| {
                let bytes = source.metadata()?.len() as i64;
                self.require_space(
                    Some(journal),
                    "rollback file and normal restore",
                    &[restore_bytes, bytes],
                )
                .map(drop)
                .map_err(|error| {
                    let message = error.to_string();
                    stopped = Some(error);
                    StoreError::Io(message)
                })
            },
        );
        match (rolled_back, stopped) {
            (Err(_), Some(shortage)) => Err(shortage.into()),
            (result, _) => result.map_err(CoordinatorError::from),
        }
    }

    fn finish_recovery(
        &self,
        journal: &mut SessionJournal,
        completion: PatchPhase,
        mut closing: Map<String, Value>,
    ) -> Outcome<()> {
        let run_id = journal.run_id().map(str::to_owned);
        if run_id.is_some() && journal.payload_verified() {
            journal.outcome(
                PatchPhase::Restoring,
                Some(&fields(
                    json!({"normal_verified": true, "final_normal_verified": true}),
                )),
            )?;
            // The pristine delta must settle even after Stop or an unconfirmed recovery. A failure
            // stays actionable and pins the attempt.
            PristineDeltaStore::finalize(&self.files_dir, journal)?;
        }
        let stopped = match &run_id {
            Some(id) => self.runs.load(id)?.stop_requested,
            None => false,
        };
        if run_id.is_some() && completion == PatchPhase::Complete {
            return self.finish_finalized(journal);
        }
        closing.insert("normal_verified".into(), true.into());
        closing.insert("stopped".into(), stopped.into());
        let next = if stopped {
            PatchPhase::Cancelled
        } else {
            completion
        };
        journal.outcome(next, Some(&closing))?;
        Ok(())
    }
}
