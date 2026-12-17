//! The stages of one run: open access, snapshot, measure, build, and install the normal app again.

use std::{fs, io, path::Path, thread};

use serde_json::{Map, Value, json};

use super::{
    super::{
        engine::{CoordinatorError, Outcome, require},
        redownload_plans::PlanInputs,
        stop_card::{self, DOWNLOAD_UNFINISHED, UPDATE_WAITING},
        storage_budget::install_allocations,
        worker_status::{INSTALLED_CHANGED, REDOWNLOAD_DOWNLOAD, SOURCE_DOWNLOADS, WorkerStep},
    },
    CoordinatorApks, PatchCoordinator, fields, invalidated, is_plain, present, text,
};
use crate::{
    android_stores::{
        ApkIdentity, GAME_SIGNER_CERTIFICATE_SHA256, MutationOperation, PatchPhase,
        PristineDeltaStore, RedownloadState, Run, SessionJournal, durable_files,
        policy::{is_valid_uuid, safe_path, sha256_file},
        receipts,
    },
    mobile_snapshot::build_checkpoint::{IdentityEvidence, Inputs, Request},
    scan::PyError,
};

const MAX_WORK_BYTES: i64 = 8 * 1024 * 1024 * 1024;
const MAX_RETIRED: usize = 32;
const SNAPSHOT_STAGE: &str = "snapshot";
const BUILD_STAGE: &str = "staged";
/// `validate_game_snapshot`'s reasons for a layer the game itself changed.
const GAME_CHANGED: [&str; 2] = ["Game file set changed", "Game file changed: "];

/// Whether the game, and not a transport fault, made the layer differ.
pub(super) fn game_changed(message: &str) -> bool {
    GAME_CHANGED.iter().any(|reason| message.contains(reason))
}

fn attempt_id(id: &str) -> Outcome<&str> {
    require(is_valid_uuid(id), "Invalid checkpoint attempt")?;
    Ok(id)
}

impl PatchCoordinator<'_> {
    /// Replace the game app with `file`, saving the intent first and checking the result.
    pub(super) fn install(
        &self,
        journal: &mut SessionJournal,
        file: &Path,
        access: bool,
        next: PatchPhase,
        mut updates: Map<String, Value>,
    ) -> Outcome<()> {
        let identity = self.platform.read_apk(file)?;
        let (phase, operation, line) = if access {
            require(
                identity.debuggable
                    && identity.certificate_sha256 == GAME_SIGNER_CERTIFICATE_SHA256,
                "The access APK is not this patcher's access build",
            )?;
            (
                "access APK install",
                MutationOperation::InstallAccess,
                "Opening game data access",
            )
        } else {
            identity.require_recovery()?;
            (
                "normal APK install",
                MutationOperation::InstallNormal,
                "Restoring normal game APK",
            )
        };
        self.require_space(
            Some(journal),
            phase,
            &install_allocations(file, identity.bytes as i64)?,
        )?;
        journal.intent(operation, identity.to_json())?;
        self.report(line);
        self.worker.replace_game_apk(file, identity.bytes)?;
        self.verify_installed(&identity)?;
        updates.insert("normal_verified".into(), (!access).into());
        journal.outcome(next, Some(&updates))?;
        Ok(())
    }

    /// [`Self::install`] of the session's own access copy, which must still be `expected`.
    pub(super) fn install_access(
        &self,
        journal: &mut SessionJournal,
        expected: &ApkIdentity,
        next: PatchPhase,
    ) -> Outcome<()> {
        let file = journal.directory().join("access.apk");
        require(
            self.platform.read_apk(&file)? == *expected,
            "The session's APK changed after it was checked",
        )?;
        self.install(journal, &file, true, next, Map::new())
    }

    /// The run's last step: the shell path installs the normal APK. Root checks the game app it
    /// never replaced.
    pub(super) fn restore_game_app(
        &self,
        journal: &mut SessionJournal,
        apks: &CoordinatorApks,
        next: PatchPhase,
        mut updates: Map<String, Value>,
    ) -> Outcome<()> {
        let Some(installed) = &apks.installed else {
            let normal = self.recovery.normal_path(&apks.plan.recovery_id)?;
            return self.install(journal, &normal, false, next, updates);
        };
        self.report("Checking the installed game app");
        self.verify_installed(installed)?;
        updates.insert("normal_verified".into(), true.into());
        journal.outcome(next, Some(&updates))?;
        self.report(WorkerStep::ROOT_SKIPS_RESTORE);
        Ok(())
    }

    /// Unlock game data. The shell path installs the access APK unless it is installed already.
    pub(super) fn open_access(
        &self,
        journal: &mut SessionJournal,
        apks: &CoordinatorApks,
    ) -> Outcome<()> {
        if let Some(installed) = &apks.installed {
            self.report(WorkerStep::ROOT_SKIPS_ACCESS);
            // Root reads the game's files as they are: no access APK to install (ADR 0007).
            require(self.installed(installed)?, INSTALLED_CHANGED)?;
            if journal.phase() == PatchPhase::Prepared {
                journal.outcome(PatchPhase::SnapshotAccessInstalled, None)?;
            }
            return Ok(());
        }
        let access = apks.access()?;
        if self.installed(access)? {
            self.report("Game data access is already open");
            if journal.phase() == PatchPhase::Prepared {
                journal.outcome(
                    PatchPhase::SnapshotAccessInstalled,
                    Some(&fields(json!({"normal_verified": false}))),
                )?;
            }
            return Ok(());
        }
        // Never install over an identity this action did not prepare: a store update, another build.
        let mut known = self.installed(&self.recovery_apk(&apks.plan.recovery_id)?)?;
        if let Some(source) = &apks.source
            && !known
        {
            known = self.installed(source)?;
        }
        require(known, INSTALLED_CHANGED)?;
        require(
            journal.phase() == PatchPhase::Prepared,
            "Access install outside its checkpoint",
        )?;
        self.require_space(
            Some(journal),
            "APK install and normal restore",
            &[(access.bytes as i64).max(apks.restore_bytes)],
        )?;
        self.operation(journal, "access_install")?;
        self.install_access(journal, access, PatchPhase::SnapshotAccessInstalled)
    }

    /// The owned snapshot verified against the live layer, plus the complete measured inputs. The
    /// inputs are `None` when the producer cannot be measured: ordinary work without reuse.
    ///
    /// A layer the game changed since retires the old snapshot and takes a fresh one, once per call.
    pub(super) fn snapshot_stage(
        &self,
        journal: &mut SessionJournal,
        apks: &CoordinatorApks,
        engine: &Path,
        run: &Run,
    ) -> Outcome<Option<Value>> {
        let snapshot = journal.directory().join("snapshot");
        let manifest = snapshot.join("manifest.json");
        let mut retired = false;
        loop {
            // A snapshot taken here was matched against the live layer before its rename.
            let fresh = !present(&snapshot);
            if fresh {
                self.take_snapshot(journal, apks, run)?;
            }
            self.require_owned_snapshot(journal, run)?;
            if !fresh && let Err(changed) = self.worker.validate_game_snapshot(&manifest) {
                if !game_changed(changed.message()) || retired {
                    return Err(changed.into());
                }
                retired = true;
                let digest = sha256_file(&manifest)?;
                self.runs
                    .require_source_downloads(&run.id, &self.target, &digest)?;
                if !self.runs.source_downloads_confirmed(&run.id, &digest)? {
                    journal.record(&fields(json!({"waiting_reason": SOURCE_DOWNLOADS})))?;
                    return Err(CoordinatorError::WaitingForUser(
                        "The game files changed; finish all in-game downloads before continuing"
                            .to_owned(),
                    ));
                }
                self.report(
                    "Downloads confirmed; taking a fresh snapshot of the changed game files",
                );
                self.retire_snapshot(journal, run)?;
                self.runs.consume_source_downloads(&run.id, &self.target)?;
                continue;
            }
            // A download answer the layer no longer needs is spent here, so it never carries over to
            // a later, unrelated change of the same snapshot.
            let kept = self.runs.load(&run.id)?;
            if kept.may_continue() && kept.source_downloads.as_deref() == Some("confirmed") {
                self.runs.consume_source_downloads(&run.id, &self.target)?;
            }
            let identity = self.measure_inputs(journal, apks, engine, run, &manifest)?;
            if let Some(identity) = &identity {
                let publish = !snapshot.join(receipts::NAME).exists();
                if let Err(error) = self
                    .engine
                    .snapshot_checkpoint(&snapshot, identity, &run.id, publish)
                {
                    if retired {
                        return Err(error.into());
                    }
                    retired = true;
                    self.report(
                        "The saved snapshot no longer matches its inputs; taking a fresh one",
                    );
                    self.retire_snapshot(journal, run)?;
                    continue;
                }
            }
            journal.record(&fields(json!({"snapshot_ready": true})))?;
            return Ok(identity);
        }
    }

    /// A fresh owned transport: the attempt is saved before its bytes, and the rename intent before
    /// publication.
    fn take_snapshot(
        &self,
        journal: &mut SessionJournal,
        apks: &CoordinatorApks,
        run: &Run,
    ) -> Outcome<()> {
        let session = journal.directory().to_path_buf();
        let saved = text(&journal.snapshot(), "snapshot_attempt").to_owned();
        if !saved.is_empty() {
            // Transport or rename was cut: only that attempt's incomplete destination is removed.
            self.engine
                .reset_attempt(&session, &run.id, attempt_id(&saved)?, SNAPSHOT_STAGE)?;
            journal.record(&fields(
                json!({"snapshot_attempt": "", "snapshot_rename": false}),
            ))?;
        }
        self.report("Measuring downloaded game data and required backup space");
        let estimate = receipts::parse(self.worker.estimate_game_snapshot()?.as_bytes())?;
        let budget = estimate["archive_budget"].as_i64().unwrap_or(0);
        require(
            (1..=MAX_WORK_BYTES).contains(&budget),
            "Invalid snapshot estimate",
        )?;
        // The snapshot stays while the build adds its own files. Reserve both now, so a copy that
        // fits is not followed by a build that cannot, plus installer space for the normal restore.
        self.require_space(
            Some(journal),
            "measured snapshot, extraction, build and normal restore",
            &[budget, self.previous_build_estimate(), apks.restore_bytes],
        )?;
        self.operation(journal, "snapshot")?;
        let attempt = self.engine.begin_snapshot_attempt(&session, &run.id)?;
        let id = attempt_id(text(&attempt, "attempt"))?;
        let owned = session.join("snapshot-attempts").join(id);
        let destination = owned.join("snapshot");
        require(
            Path::new(text(&attempt, "destination"))
                .parent()
                .map(fs::canonicalize)
                .transpose()?
                == Some(owned.canonicalize()?)
                && Path::new(text(&attempt, "destination")).file_name() == destination.file_name(),
            "Unexpected snapshot attempt",
        )?;
        journal.record(&fields(json!({
            "snapshot_attempt": id, "snapshot_rename": false, "snapshot_ready": false,
        })))?;
        self.report("Saving complete game data and Watchdog snapshot");
        self.stream_snapshot(&destination, budget as u64)?;
        self.worker
            .validate_game_snapshot(&destination.join("manifest.json"))?;
        journal.record(&fields(json!({"snapshot_rename": true})))?;
        let snapshot = session.join("snapshot");
        require(
            !present(&snapshot) && fs::rename(&destination, &snapshot).is_ok(),
            "Cannot publish owned snapshot",
        )?;
        durable_files::sync_directory(&session)?;
        durable_files::sync_directory(&owned)?;
        Ok(())
    }

    /// The privileged tar streams through a pipe into the engine's extraction, with no archive on
    /// disk. Both ends hash the stream: a short, extra or different byte refuses the snapshot. The
    /// worker writes from its own thread, so an Android worker must attach that thread.
    fn stream_snapshot(&self, destination: &Path, budget: u64) -> Outcome<()> {
        let (mut reader, mut writer) = io::pipe()?;
        let (received, sent) = thread::scope(|scope| {
            // The write end drops when the call returns, which ends the extraction's stream.
            let sender = scope.spawn(move || self.worker.snapshot_game(&mut writer, budget));
            let received = self.engine.unpack(&mut reader, destination, budget);
            drop(reader);
            (received, sender.join())
        });
        let received = received?;
        let sent = sent.map_err(|_| {
            CoordinatorError::Refused("The snapshot transport stopped".to_owned())
        })??;
        let sent = receipts::parse(sent.as_bytes())?;
        require(
            received["bytes"] == sent["bytes"] && received["sha256"] == sent["sha256"],
            "Snapshot transport differs",
        )
    }

    /// The snapshot belongs to this run only through its saved attempt and rename intent.
    fn require_owned_snapshot(&self, journal: &SessionJournal, run: &Run) -> Outcome<()> {
        let base = self.files_dir.canonicalize()?;
        let session = base.join("sessions").join(journal.id());
        safe_path(&base, &session.join("snapshot"), true)?;
        let saved = journal.snapshot();
        require(
            saved["snapshot_rename"] == true,
            "Snapshot has no rename ownership",
        )?;
        let id = attempt_id(text(&saved, "snapshot_attempt"))?;
        let owner = session
            .join("snapshot-attempts")
            .join(id)
            .join("attempt-owner.json");
        safe_path(&base, &owner, false)?;
        let record = receipts::parse(&fs::read(owner)?)?;
        require(
            record["run_id"] == run.id.as_str() && record["stage"] == SNAPSHOT_STAGE,
            "Snapshot owner differs",
        )
    }

    /// Move an unusable snapshot back under its own attempt, kept for diagnosis until a measured
    /// shortage releases it, and drop every checkpoint derived from it. Only a consistent journal
    /// reaches here: the snapshot is not rollback material for any file change in flight.
    fn retire_snapshot(&self, journal: &mut SessionJournal, run: &Run) -> Outcome<()> {
        require(
            !journal.dirty_packages()
                && !journal.has_mutation_intent()
                && !journal.payload_verified(),
            "The saved snapshot still protects game files",
        )?;
        let saved = journal.snapshot();
        let id = attempt_id(text(&saved, "snapshot_attempt"))?;
        let retired = journal
            .directory()
            .join("snapshot-attempts")
            .join(id)
            .join("retired");
        require(
            !present(&retired)
                && fs::rename(journal.directory().join("snapshot"), &retired).is_ok(),
            "Cannot retire the saved snapshot",
        )?;
        durable_files::sync_directory(journal.directory())?;
        let mut history = saved["retired_snapshots"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        require(history.len() < MAX_RETIRED, "Too many retired snapshots")?;
        history.push(id.into());
        journal.record(&fields(json!({
            "retired_snapshots": history, "snapshot_attempt": "", "snapshot_rename": false,
            "snapshot_ready": false, "build_attempt": "", "inputs_invalidated": invalidated(&saved) + 1,
        })))?;
        if self.runs.load(&run.id)?.input_identity.is_some() {
            self.runs.invalidate_inputs(&run.id, &self.target)?;
        }
        Ok(())
    }

    /// The complete current inputs. The live layer was just validated against the manifest, so the
    /// manifest is the independently measured source set. A changed identity invalidates the saved
    /// one first; it is never rebound silently.
    fn measure_inputs(
        &self,
        journal: &mut SessionJournal,
        apks: &CoordinatorApks,
        engine: &Path,
        run: &Run,
        manifest: &Path,
    ) -> Outcome<Option<Value>> {
        let parsed = receipts::parse(&fs::read(manifest)?)?;
        let files: Map<String, Value> = parsed["files"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(name, entry)| {
                let identity = json!({"size": entry["bytes"], "sha256": entry["sha256"]});
                (name.clone(), identity)
            })
            .collect();
        let mut target = run.target.to_json();
        target["provider"] = run.provider.key().into();
        let request = json!({"action": run.action, "language": run.language, "options": {}});
        let readiness =
            json!({"live_layer": "validated_against_snapshot", "game": "force_stopped"});
        let prepared = run.preparation.clone().unwrap_or(Value::Null);
        let producer = self.platform.producer_identity().unwrap_or(Value::Null);
        let measured = self.engine.measure_identity(
            &self.inputs(engine, journal.directory(), apks, &run.id, &Value::Null),
            &IdentityEvidence {
                target: &target.to_string(),
                request: &request.to_string(),
                current_files: &Value::Object(files).to_string(),
                readiness: &readiness.to_string(),
                prepared_apks: &prepared.to_string(),
                producer: &producer.to_string(),
            },
        )?;
        let identity = &measured["identity"];
        if identity.is_null() {
            return Ok(None);
        }
        if let Some(saved) = self.runs.load(&run.id)?.input_identity
            && receipts::identity_key(&saved)? != receipts::identity_key(identity)?
        {
            self.report(
                "Inputs changed since the saved checkpoint; reusing only what still matches",
            );
            self.runs.invalidate_inputs(&run.id, &self.target)?;
            let count = invalidated(&journal.snapshot()) + 1;
            journal.record(&fields(json!({"inputs_invalidated": count})))?;
        }
        self.runs.bind_inputs(&run.id, &self.target, identity)?;
        Ok(Some(identity.clone()))
    }

    pub(super) fn inputs<'a>(
        &'a self,
        engine: &'a Path,
        session: &'a Path,
        apks: &'a CoordinatorApks,
        run_id: &'a str,
        identity: &'a Value,
    ) -> Inputs<'a> {
        Inputs {
            engine,
            session,
            keep: Some(&self.pristine),
            apk: &apks.build_apk,
            run_id,
            identity,
        }
    }

    /// A published build of exactly these inputs is reused. Anything else builds in a fresh owned
    /// attempt. The chosen attempt is pinned in the journal, and its finalization plan sealed,
    /// before any game file is written.
    pub(super) fn build_stage(
        &self,
        journal: &mut SessionJournal,
        apks: &CoordinatorApks,
        engine: &Path,
        run: &Run,
        identity: Option<&Value>,
        reused: Option<Value>,
    ) -> Outcome<()> {
        let session = journal.directory().to_path_buf();
        let remove = run.action == "remove";
        let evidence = identity.cloned().unwrap_or(Value::Null);
        let inputs = self.inputs(engine, &session, apks, &run.id, &evidence);
        let mut built = reused;
        let saved = text(&journal.snapshot(), "build_attempt").to_owned();
        if !saved.is_empty() && identity.is_some() {
            built = match self.engine.inspect(&inputs, attempt_id(&saved)?) {
                Ok(result) => {
                    self.report("Reusing the verified build from the interrupted run");
                    Some(result)
                }
                Err(_) => {
                    self.report("The saved build no longer matches its inputs; building again");
                    None
                }
            };
        }
        if journal.phase() == PatchPhase::SnapshotReady {
            journal.outcome(PatchPhase::Building, None)?;
        }
        let built = match built {
            Some(built) => built,
            None => self.build(journal, apks, &inputs, run, remove)?,
        };
        let attempt = attempt_id(text(&built, "attempt"))?;
        journal.record(&fields(
            json!({"build_attempt": attempt, "build_identity": identity, "remove": remove}),
        ))?;
        let root = journal.result_root()?;
        require(
            Path::new(text(&built, "result_root")).canonicalize()? == root.canonicalize()?,
            "Unexpected build result",
        )?;
        let plan = self.engine.finalization_plan(&root, remove)?;
        PristineDeltaStore::seal(&self.files_dir, journal, &plan)?;
        if journal.phase() == PatchPhase::Building {
            let summary = &built["summary"];
            let mut updates = fields(json!({"counts": self.engine.result_counts(summary)?}));
            if let Some(removed) = summary["removed"].as_array() {
                updates.insert("removed_count".into(), removed.len().into());
            }
            journal.outcome(PatchPhase::Staged, Some(&updates))?;
        }
        Ok(())
    }

    fn build(
        &self,
        journal: &mut SessionJournal,
        apks: &CoordinatorApks,
        inputs: &Inputs<'_>,
        run: &Run,
        remove: bool,
    ) -> Outcome<Value> {
        self.reset_incomplete_builds(journal, run);
        let mut updates = fields(json!({"language": run.language}));
        if remove {
            let bytes = self.engine.removal_bytes(inputs.session, &self.pristine)?;
            let bytes = i64::try_from(bytes)
                .map_err(|_| CoordinatorError::Refused("Invalid removal estimate".to_owned()))?;
            updates.insert(
                "build_storage_check".into(),
                self.require_space(
                    Some(journal),
                    "original game files and normal restore",
                    &[bytes, apks.restore_bytes],
                )?,
            );
            self.report("Rebuilding the original game files from the pristine delta");
        } else {
            // With a kept pristine delta the estimate includes the build input's copy of the files
            // it names, so the check below reserves it before the build makes it.
            let estimate = self.engine.estimate(inputs, &run.language)?;
            let bytes = estimate["additional_bytes"].as_i64().unwrap_or(0);
            require(
                estimate["schema"] == 2 && estimate["estimate_only"] == true && bytes > 0,
                "Invalid offline build storage estimate",
            )?;
            updates.insert("build_storage_estimate".into(), estimate);
            updates.insert(
                "build_storage_check".into(),
                self.require_space(
                    Some(journal),
                    "offline build and normal restore",
                    &[bytes, apks.restore_bytes],
                )?,
            );
            self.report("Building text and graphics from the verified private snapshot");
        }
        journal.record(&updates)?;
        self.operation(journal, "build")?;
        // Refuses, before any game file is written, a layer it can neither rebuild nor read as
        // pristine.
        let built = self.engine.build(
            &Request {
                inputs: Inputs {
                    engine: inputs.engine,
                    session: inputs.session,
                    keep: inputs.keep,
                    apk: inputs.apk,
                    run_id: inputs.run_id,
                    identity: inputs.identity,
                },
                apk_sha256: &apks.plan.recovery_id,
                language: &run.language,
                remove,
            },
            &mut || {
                self.platform
                    .local_time()
                    .map_err(|error| PyError::new("RuntimeError", error.to_string()))
            },
        );
        let built = match built {
            Ok(built) => built,
            Err(refusal) => {
                self.await_user(journal, apks, inputs.engine, run, &refusal.message)?;
                return Err(refusal.into());
            }
        };
        let pristine = &built["summary"]["pristine"];
        if pristine.is_object() {
            for line in PristineDeltaStore::describe(pristine) {
                self.report(&line);
            }
        }
        Ok(built)
    }

    /// A build refusal that needs the game's own download rather than a retry.
    ///
    /// Damaged files: the exact plan is measured, pinned and approved automatically, so the same run
    /// goes on to delete it. The loop guard holds back a package this run already downloaded again:
    /// that plan waits for the user's review. A plan that cannot be measured leaves the refusal as
    /// it is, because nothing is deleted that is not bound to verified inputs.
    fn await_user(
        &self,
        journal: &mut SessionJournal,
        apks: &CoordinatorApks,
        engine: &Path,
        run: &Run,
        refusal: &str,
    ) -> Outcome<()> {
        if stop_card::damaged_files(refusal) {
            let plans = self.plans();
            let manifest = journal.directory().join("snapshot").join("manifest.json");
            let inputs = PlanInputs {
                apks: &apks.plan,
                engine_dir: engine,
                run,
                manifest: &manifest,
            };
            let (id, plan) = match plans.plan_redownload(journal, inputs) {
                Ok(measured) => measured,
                Err(error) => {
                    self.report(&format!(
                        "Damaged game files found, but their Re-download could not be planned ({})",
                        CoordinatorError::from(error).class()
                    ));
                    return Ok(());
                }
            };
            plans.pin_redownload(journal, run, &self.target, &id, &plan, true)?;
            return Err(match plans.approved_plan(run, &plan)? {
                Some(consent) => CoordinatorError::RedownloadApproved(Box::new(consent)),
                None => CoordinatorError::WaitingForUser(plans.held_back_message(run, &plan)?),
            });
        }
        // The game is still downloading after a Re-download the user said was finished: wait for
        // the download again, without a new approval.
        if (refusal.contains(UPDATE_WAITING) || refusal.contains(DOWNLOAD_UNFINISHED))
            && let Some(consent) = self.runs.load(&run.id)?.redownload
            && consent.state == RedownloadState::DownloadsConfirmed
        {
            self.runs.redownload_progress(
                &run.id,
                &self.target,
                &consent.plan_sha256,
                RedownloadState::Deleted,
            )?;
            journal.record(&fields(json!({"waiting_reason": REDOWNLOAD_DOWNLOAD})))?;
            return Err(CoordinatorError::WaitingForUser(
                "The game has not finished downloading the re-downloaded files yet".to_owned(),
            ));
        }
        Ok(())
    }

    /// Reset only this run's incomplete, unreferenced build attempts.
    fn reset_incomplete_builds(&self, journal: &SessionJournal, run: &Run) {
        let saved = journal.snapshot();
        let referenced = text(&saved, "build_attempt");
        let parent = journal.directory().join("build-attempts");
        for entry in fs::read_dir(parent).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == referenced
                || !is_plain(&path, true)
                || path.join("result").join(receipts::NAME).exists()
            {
                continue;
            }
            // An attempt another run owns, or a malformed one, stays for diagnosis.
            let _ = self
                .engine
                .reset_attempt(journal.directory(), &run.id, &name, BUILD_STAGE);
        }
    }
}
