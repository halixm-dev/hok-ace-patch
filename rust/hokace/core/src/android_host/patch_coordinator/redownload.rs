//! The approved Re-download and every wait a saved action can be in.

use std::path::Path;

use serde_json::{Map, Value, json};

use super::{
    super::{
        engine::{CoordinatorError, Outcome, require},
        game_transaction::GameFileTransaction,
        redownload_plans::PlanInputs,
        storage_budget::StorageShortage,
        worker_status::{REDOWNLOAD_CONSENT, REDOWNLOAD_DOWNLOAD, SOURCE_DOWNLOADS, WorkerStep},
    },
    CoordinatorApks, PatchCoordinator, STORAGE_WAIT, fields, is_plain,
};
use crate::android_stores::{
    PatchPhase, RedownloadConsentRecord, RedownloadState, Run, SessionJournal, policy::sha256_file,
    receipts, redownload_consent::answers_source_download, run_store::REDOWNLOAD_DELETE_OPERATION,
};

/// The plan refusal that means the game replaced the damaged files itself.
const NOTHING_TO_REDOWNLOAD: &str = "No game files hold a translation the patcher cannot rebuild";
const MAX_REDOWNLOADS: usize = 32;

fn last_redownload(journal: &SessionJournal) -> Option<String> {
    journal.snapshot()["redownloaded"].as_array()?.last()?["plan_sha256"]
        .as_str()
        .map(str::to_owned)
}

impl PatchCoordinator<'_> {
    /// Delete exactly the approved plan's files from a snapshot just revalidated against the live
    /// layer. A changed plan deletes nothing under the old approval. `None` when nothing is left to
    /// delete, so the action goes on to its build.
    ///
    /// The deleting state, the attempt and each file's intent are saved before their change. An
    /// interruption rolls back from the verified snapshot, and a later dispatch resumes this plan.
    pub(super) fn redownload_stage(
        &self,
        transaction: &mut GameFileTransaction<'_>,
        apks: &CoordinatorApks,
        engine: &Path,
        run: &Run,
        approved: &RedownloadConsentRecord,
        manifest: &Path,
    ) -> Outcome<Option<Value>> {
        self.report(WorkerStep::DAMAGED_FILES_FOUND);
        let plans = self.plans();
        let inputs = PlanInputs {
            apks: &apks.plan,
            engine_dir: engine,
            run,
            manifest,
        };
        let journal = transaction.journal_mut();
        if journal.phase() == PatchPhase::SnapshotReady {
            journal.outcome(PatchPhase::Building, None)?;
        }
        let deleting = approved.state == RedownloadState::Deleting;
        let mut pinned = None;
        if let Some((id, plan)) = plans.saved_plan(journal)?
            && receipts::identity_key(&plan)? == approved.plan_sha256
            && plans.pinned_plan_holds(journal, &plan, inputs, deleting)
        {
            pinned = Some((id, plan));
        }
        let (id, plan) = match pinned {
            Some(pinned) => pinned,
            None => {
                self.report("Finding the package files the game update could not change");
                let (id, plan) =
                    match plans.plan_redownload(journal, inputs, self.engine.mixed_cache()) {
                    Ok(measured) => measured,
                    Err(error) if error.to_string().contains(NOTHING_TO_REDOWNLOAD) => {
                        journal.record(&fields(json!({
                            "waiting_reason": "", "redownload_plan": "",
                            "redownload_plan_sha256": "",
                        })))?;
                        self.report(
                            "No damaged game files are left; continuing without Re-download",
                        );
                        return Ok(None);
                    }
                    Err(error) => return Err(error.into()),
                };
                plans.pin_redownload(journal, run, &self.target, &id, &plan, true)?;
                if receipts::identity_key(&plan)? != approved.plan_sha256 {
                    self.report(
                        "The game files changed since the Re-download was approved; nothing was deleted",
                    );
                    if plans.approved_plan(run, &plan)?.is_none() {
                        return Err(CoordinatorError::WaitingForUser(
                            plans.held_back_message(run, &plan)?,
                        ));
                    }
                    self.report("Re-download planned again for the changed files");
                }
                (id, plan)
            }
        };
        let digest = receipts::identity_key(&plan)?;
        let root = journal.redownload_plan_root()?.ok_or_else(|| {
            CoordinatorError::Refused("Re-download plan is not pinned".to_owned())
        })?;
        require(
            journal.result_root()?.canonicalize()? == root.canonicalize()?
                && root.file_name().is_some_and(|name| name == id.as_str()),
            "Re-download plan is not pinned",
        )?;
        let hashes = self.read_hashes(&root)?;
        transaction.verify_originals()?;
        self.require_space(
            Some(transaction.journal_mut()),
            "normal restore",
            &[apks.restore_bytes],
        )?;
        self.checkpoint()?;
        self.runs
            .redownload_progress(&run.id, &self.target, &digest, RedownloadState::Deleting)?;
        self.operation(transaction.journal_mut(), REDOWNLOAD_DELETE_OPERATION)?;
        self.worker.force_stop_game()?;
        self.worker.validate_game_snapshot(manifest)?;
        // Kept before the first deletion: until the game downloads the packages again, a patch would
        // read a layer without them. A rollback puts them back, and the next run drops the record.
        let journal = transaction.journal_mut();
        let kept = self
            .engine
            .keep_redownload(journal.directory(), &self.pristine, &root)?;
        journal.record(&fields(json!({
            "redownload_kept": {"plan_sha256": digest, "record": kept["record"]},
        })))?;
        journal.outcome(PatchPhase::Staged, None)?;
        journal.outcome(PatchPhase::Applying, None)?;
        let mut names: Vec<&String> = hashes.keys().collect();
        names.sort();
        for name in names {
            self.checkpoint()?;
            self.report(&format!("Deleting package file {name}"));
            transaction.delete(
                &format!("packages/{name}"),
                hashes[name].as_str().unwrap_or_default(),
            )?;
        }
        self.checkpoint()?;
        transaction.finish_deletion()?;
        // Consumed: the files are gone. Saved before the normal APK, so a cut from here waits for
        // the download.
        let journal = transaction.journal_mut();
        let mut history = journal.snapshot()["redownloaded"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        require(
            history.len() < MAX_REDOWNLOADS,
            "Too many Re-downloads in one action",
        )?;
        history.push(json!({"plan_sha256": digest, "files": hashes.len()}));
        journal.record(&fields(json!({
            "redownloaded": history, "waiting_reason": REDOWNLOAD_DOWNLOAD,
        })))?;
        self.runs
            .redownload_progress(&run.id, &self.target, &digest, RedownloadState::Deleted)?;
        self.restore_game_app(journal, apks, PatchPhase::Restoring, Map::new())?;
        journal.outcome(
            PatchPhase::Cancelled,
            Some(&fields(json!({"normal_verified": true}))),
        )?;
        self.report(
            "Damaged files deleted; the game downloads them again before the translation continues",
        );
        self.waiting_result(journal, run).map(Some)
    }

    /// Answer a saved wait. `None` lets the action continue; anything else stays waiting with the
    /// normal APK verified first, and a Stop resolves the action consistent.
    pub(super) fn waiting_step(
        &self,
        journal: &mut SessionJournal,
        run: &Run,
        apks: &CoordinatorApks,
    ) -> Outcome<Option<Value>> {
        let Some(reason) = journal.waiting_reason().map(str::to_owned) else {
            return Ok(None);
        };
        let saved = self.runs.load(&run.id)?;
        if saved.stop_requested {
            if journal.phase() != PatchPhase::Cancelled {
                self.recover_with_normal_fallback(journal)?;
            }
            self.settle(journal);
            return self.completed_result(journal, run).map(Some);
        }
        if saved.may_continue() {
            let answered = match reason.as_str() {
                STORAGE_WAIT => self.storage_returned(journal, run)?,
                SOURCE_DOWNLOADS => {
                    if saved.source_downloads.is_none()
                        && journal.forced_redownload_stage() == Some("deleted")
                        && let Some(digest) = journal
                            .forced_redownload()
                            .and_then(|marker| marker["manifest_sha256"].as_str())
                    {
                        self.runs
                            .require_source_downloads(&run.id, &self.target, digest)?;
                    }
                    let confirmed = saved.source_downloads.as_deref() == Some("confirmed");
                    if confirmed {
                        journal.record(&fields(json!({"waiting_reason": ""})))?;
                    }
                    confirmed
                }
                REDOWNLOAD_CONSENT => match self.redownload_answer(journal, run)? {
                    Answer::Waiting => false,
                    Answer::Continue => true,
                    Answer::Approved(consent) => {
                        if journal.phase() != PatchPhase::Prepared {
                            journal.resume_consistent()?;
                        }
                        self.report("Continuing the approved Re-download");
                        return self
                            .continue_locked(
                                journal,
                                apks,
                                run,
                                run.action == "remove",
                                Some(&consent),
                            )
                            .map(Some);
                    }
                },
                REDOWNLOAD_DOWNLOAD => self.redownload_finished(journal, run, &saved)?,
                _ => false,
            };
            if answered {
                return Ok(None);
            }
        } else if reason == REDOWNLOAD_DOWNLOAD {
            self.reconcile_deleted(journal, run, &saved)?;
        }
        if journal.phase() != PatchPhase::Cancelled {
            self.recover_with_normal_fallback(journal)?;
        }
        self.waiting_result(journal, run).map(Some)
    }

    fn storage_returned(&self, journal: &mut SessionJournal, run: &Run) -> Outcome<bool> {
        let required = journal.snapshot()["storage_wait"]["required_bytes"]
            .as_i64()
            .unwrap_or(0);
        require(required > 0, "Invalid saved storage budget")?;
        if self.platform.usable_bytes() < required {
            self.reclaim(Some(journal));
        }
        if self.platform.usable_bytes() < required {
            return Ok(false);
        }
        journal.record(&fields(json!({"waiting_reason": "", "storage_wait": null})))?;
        self.runs.wait_for(&run.id, &self.target, None)?;
        Ok(true)
    }

    fn redownload_answer(&self, journal: &mut SessionJournal, run: &Run) -> Outcome<Answer> {
        let plans = self.plans();
        let Some((id, plan)) = plans.saved_plan(journal)? else {
            // A wait saved before plans existed: nothing is approved, so the build measures one.
            journal.record(&fields(json!({"waiting_reason": ""})))?;
            return Ok(Answer::Continue);
        };
        let digest = receipts::identity_key(&plan)?;
        let saved = self.runs.load(&run.id)?;
        // A cut between the journal and the run record: offer the pinned plan. The same digest keeps
        // its answer.
        if !saved
            .redownload
            .as_ref()
            .is_some_and(|consent| consent.plan_sha256 == digest && consent.plan_id == id)
        {
            plans.offer_redownload(run, &self.target, &id, &plan)?;
        }
        let saved = self.runs.load(&run.id)?;
        let attempts = saved
            .attempts
            .get(REDOWNLOAD_DELETE_OPERATION)
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let Some(consent) = saved
            .redownload
            .filter(|consent| consent.is_approved() && consent.plan_sha256 == digest)
        else {
            return Ok(Answer::Waiting);
        };
        if attempts >= 2 {
            // Two attempts already used this approval: ask again rather than delete a third time.
            self.runs
                .require_fresh_redownload_consent(&run.id, &self.target, &digest)?;
            self.report("The approved Re-download was interrupted twice; it needs a new approval");
            return Ok(Answer::Waiting);
        }
        Ok(Answer::Approved(Box::new(consent)))
    }

    /// A cut after the deletion but before the run record: the journal is the truth.
    fn reconcile_deleted(&self, journal: &SessionJournal, run: &Run, saved: &Run) -> Outcome<()> {
        if let Some(consent) = &saved.redownload
            && consent.state == RedownloadState::Deleting
            && last_redownload(journal).as_deref() == Some(consent.plan_sha256.as_str())
        {
            self.runs.redownload_progress(
                &run.id,
                &self.target,
                &consent.plan_sha256,
                RedownloadState::Deleted,
            )?;
        }
        Ok(())
    }

    fn redownload_finished(
        &self,
        journal: &mut SessionJournal,
        run: &Run,
        saved: &Run,
    ) -> Outcome<bool> {
        self.reconcile_deleted(journal, run, saved)?;
        let answered = self.runs.load(&run.id)?;
        if answered.redownload.as_ref().map(|consent| consent.state)
            != Some(RedownloadState::DownloadsConfirmed)
        {
            return Ok(false);
        }
        // The deletion made the saved snapshot stale on purpose, and the user just said the game's
        // downloads finished. That answer covers this one snapshot's source-download gate. The
        // snapshot is still retired and retaken, and the build still sends an unfinished download
        // back here.
        let deleted = last_redownload(journal);
        let snapshot = journal.directory().join("snapshot");
        let manifest = snapshot.join("manifest.json");
        if answers_source_download(
            answered.may_continue(),
            answered.redownload.as_ref(),
            deleted.as_deref(),
        ) && is_plain(&snapshot, true)
            && is_plain(&manifest, false)
        {
            self.runs.confirm_source_downloads_after_redownload(
                &run.id,
                &self.target,
                &sha256_file(&manifest)?,
                deleted.as_deref(),
            )?;
        }
        journal.record(&fields(json!({"waiting_reason": ""})))?;
        self.report("Continuing the saved action after the game's download");
        Ok(true)
    }

    /// What the saved action waits for, with the plan's summary the screen shows before approval.
    pub(super) fn waiting_result(&self, journal: &SessionJournal, run: &Run) -> Outcome<Value> {
        let mut result = json!({
            "status": "waiting", "action": super::result_action(run),
            "reason": journal.waiting_reason(), "session": journal.id(), "run": run.id,
            "launch_allowed": journal.phase() == PatchPhase::Cancelled,
        });
        if journal.is_root() {
            result["root"] = true.into();
        }
        if journal.waiting_reason() == Some(STORAGE_WAIT) {
            let saved = journal.snapshot();
            let budget = &saved["storage_wait"];
            let shortage = StorageShortage {
                phase: budget["phase"].as_str().unwrap_or_default().to_owned(),
                required_bytes: budget["required_bytes"].as_i64().unwrap_or(0),
                available_bytes: self.platform.usable_bytes(),
            };
            result["error"] = shortage.message().into();
            result["storage_wait"] = shortage.json();
        }
        if let Some(forced) = journal.forced_redownload() {
            result["forced_redownload"] = Value::Object(forced.clone());
        }
        if let Some(consent) = self.runs.load(&run.id)?.redownload {
            result["redownload"] = json!({
                "plan_sha256": consent.plan_sha256, "state": consent.state.as_str(),
                "files": consent.files, "packages": consent.packages, "bytes": consent.bytes,
            });
        }
        Ok(result)
    }
}

enum Answer {
    Waiting,
    Continue,
    Approved(Box<RedownloadConsentRecord>),
}
