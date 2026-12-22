//! Finishing a verified run, adopting an earlier one's output, and closing the saved action.

use std::{collections::HashSet, fs, path::Path, time::Instant};

use serde_json::{Value, json};

use super::{
    super::{
        apk_verifier::verify_manifest_only_source,
        engine::{CoordinatorError, Outcome, require},
        game_transaction::GameFileTransaction,
        storage_budget::free_space_label,
    },
    CoordinatorApks, PatchCoordinator, fields, is_plain, is_resolved, locked, text,
};
use crate::android_stores::{
    ApkIdentity, EmergencyRestoreStore, FirstSetupJournal, PatchPhase, PristineDeltaStore, Run,
    SessionJournal, durable_files, policy::sha256_file, receipts,
};

const COMPLETION_RECEIPT: &str = "completion-receipt.json";
const BUILD_SUMMARY: &str = "bridge-summary.json";
const BUILD_STAGE: &str = "staged";
const NOT_REUSABLE: &str = "The completed run no longer matches";

fn same(left: &Value, right: &Value) -> Outcome<()> {
    require(
        receipts::canonical(left)? == receipts::canonical(right)?,
        NOT_REUSABLE,
    )
}

fn read_record(path: &Path) -> Outcome<Value> {
    Ok(receipts::parse(&durable_files::read_committed(path)?)?)
}

fn protect(path: &Path, message: &str) -> Outcome<()> {
    let protected = fs::metadata(path).and_then(|found| {
        let mut permissions = found.permissions();
        permissions.set_readonly(true);
        fs::set_permissions(path, permissions)
    });
    require(protected.is_ok(), message)
}

fn symlink_file(target: &Path, link: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    return std::os::windows::fs::symlink_file(target, link);
}

impl PatchCoordinator<'_> {
    /// Complete provenance, measured outside the short Stop and completion section.
    fn completion_record(&self, journal: &mut SessionJournal) -> Outcome<Option<Value>> {
        let saved = journal.snapshot();
        let identity = &saved["build_identity"];
        if !identity.is_object() {
            return Ok(None);
        }
        let root = journal.result_root()?;
        let stage = receipts::verify(&root, Some(identity), None, Some(BUILD_STAGE))?;
        require(
            stage["run_id"].as_str() == journal.run_id(),
            "The build belongs to another run",
        )?;
        let expected = {
            let proof = locked(&self.applied_verified)
                .take()
                .filter(|item| item.session == journal.directory());
            if let Some(proof) = proof {
                let manifest_path = journal.directory().join("applied-manifest.json");
                let actual = read_record(&manifest_path)?;
                require(
                    actual == proof.manifest,
                    "Applied manifest changed after verification",
                )?;
                actual
            } else {
                let manifest = GameFileTransaction::new(journal, self.worker).verify_applied_manifest()?;
                read_record(&manifest)?
            }
        };
        let installed = match journal.root_installed() {
            Some(installed) => installed,
            None => self.recovery_apk(journal.recovery_id())?,
        };
        Ok(Some(json!({
            "schema": 1, "run_id": journal.run_id(), "identity": identity,
            "input_key": receipts::identity_key(identity)?, "expected": expected,
            "installed": installed.to_json(),
            "delta": PristineDeltaStore::active_identity(&self.files_dir)?,
            "build_receipt": receipts::file_identity(&root.join(receipts::NAME))?,
            "summary": read_record(&root.join(BUILD_SUMMARY))?, "counts": saved["counts"],
        })))
    }

    pub(super) fn finish_finalized(&self, journal: &mut SessionJournal) -> Outcome<()> {
        let record = self.completion_record(journal)?;
        let path = journal.directory().join(COMPLETION_RECEIPT);
        let id = journal.run_id().unwrap_or_default().to_owned();
        self.runs
            .finish_verified(&id, &self.target, journal, |stopped| {
                let Some(mut record) = record else {
                    return Ok(());
                };
                record["outcome"] = if stopped {
                    "stopped_consistent"
                } else {
                    "verified_complete"
                }
                .into();
                durable_files::write_atomic_verified(&path, &receipts::canonical_bytes(&record)?)
            })?;
        Ok(())
    }

    /// Adopt an earlier completed run's output when every input and the live layer still match.
    pub(super) fn reuse_completion(
        &self,
        journal: &mut SessionJournal,
        apks: &CoordinatorApks,
        engine: &Path,
        run: &Run,
        identity: &Value,
    ) -> Outcome<Option<Value>> {
        if run.action != "translate" {
            return Ok(None); // Remove makes every saved translation stale.
        }
        let started = Instant::now();
        for mut old in SessionJournal::history(&self.sessions)? {
            let marker = old.directory().join(COMPLETION_RECEIPT);
            if old.id() == journal.id()
                || old.phase() != PatchPhase::Complete
                || !is_plain(&marker, false)
                || self
                    .require_reusable(journal, &mut old, &marker, apks, identity)
                    .is_err()
            {
                continue;
            }
            self.checkpoint()?;
            let copied = self.engine.copy_completed(
                &self.inputs(engine, journal.directory(), apks, &run.id, identity),
                &old.result_root()?,
                &sha256_file(&marker)?,
            )?;
            journal.record(&fields(json!({"completion_reuse": {
                "source_run": old.run_id(),
                "validation_and_copy_ms": started.elapsed().as_millis() as u64,
                "skipped": ["pristine_reconstruction", "translation_build"],
            }})))?;
            self.report(
                "Reusing verified completed output; \
                 pristine reconstruction and translation build skipped",
            );
            self.checkpoint()?;
            return Ok(Some(copied));
        }
        Ok(None)
    }

    /// Check the current full bytes behind a completed run. Its saved receipt alone proves nothing
    /// about the phone.
    fn require_reusable(
        &self,
        journal: &mut SessionJournal,
        old: &mut SessionJournal,
        marker: &Path,
        apks: &CoordinatorApks,
        identity: &Value,
    ) -> Outcome<()> {
        let run_id = old.run_id().unwrap_or_default().to_owned();
        let prior = self.runs.load(&run_id)?;
        let saved = read_record(marker)?;
        require(
            prior.lifecycle == "complete"
                && !prior.stop_requested
                && !old.layer_unconfirmed()
                && saved["schema"] == 1
                && saved["run_id"] == run_id.as_str()
                && saved["outcome"] == "verified_complete",
            NOT_REUSABLE,
        )?;
        let input = &saved["identity"];
        for key in ["target", "request", "translation", "producer"] {
            same(&input[key], &identity[key])?;
        }
        let record = old.snapshot();
        same(input, &record["build_identity"])?;
        require(
            saved["input_key"] == receipts::identity_key(input)?,
            NOT_REUSABLE,
        )?;

        let prior_apks = self.run_apks(&prior)?;
        let normal_file = receipts::file_identity(&prior_apks.build_apk)?;
        same(&normal_file, &input["apks"]["normal"])?;
        same(&normal_file, &receipts::file_identity(&apks.build_apk)?)?;
        self.require_original_source(&prior, &prior_apks)?;
        same(&saved["installed"], &self.normal(apks)?.to_json())?;

        let root = old.result_root()?;
        let stage = receipts::verify(&root, Some(input), None, Some(BUILD_STAGE))?;
        require(stage["run_id"] == run_id.as_str(), NOT_REUSABLE)?;
        same(
            &saved["build_receipt"],
            &receipts::file_identity(&root.join(receipts::NAME))?,
        )?;
        let manifest = GameFileTransaction::new(old, self.worker).verify_applied_manifest()?;
        same(&saved["expected"], &read_record(&manifest)?)?;
        same(&saved["summary"], &read_record(&root.join(BUILD_SUMMARY))?)?;
        same(&saved["counts"], &record["counts"])?;
        same(
            &saved["delta"],
            &PristineDeltaStore::active_identity(&self.files_dir)?,
        )?;
        // Reads the sealed final delta and record again, without the engine.
        PristineDeltaStore::finalize(&self.files_dir, old)?;
        self.worker.validate_game_snapshot(&manifest)?;

        let sizes: Vec<i64> = stage["artifacts"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(_, artifact)| artifact["size"].as_i64())
            .collect();
        let adopting = |change: fn(&mut HashSet<String>, &str)| {
            change(&mut locked(&self.adopting), old.id());
        };
        adopting(|set, id| {
            set.insert(id.to_owned());
        });
        let space = self.require_space(
            Some(journal),
            "verified output copy and normal restore",
            &[
                sizes.iter().sum(),
                apks.restore_bytes,
                sizes.iter().copied().max().unwrap_or(0),
            ],
        );
        adopting(|set, id| {
            set.remove(id);
        });
        space?;
        Ok(())
    }

    fn normal(&self, apks: &CoordinatorApks) -> Outcome<ApkIdentity> {
        match &apks.installed {
            Some(installed) => Ok(installed.clone()),
            None => Ok(self.recovery_apk(&apks.plan.recovery_id)?),
        }
    }

    /// The prior run's actual original app must still be readable: a normalized APK never stands in
    /// for it.
    fn require_original_source(&self, prior: &Run, apks: &CoordinatorApks) -> Outcome<()> {
        let normal = self.normal(apks)?;
        let expected = apks
            .installed
            .as_ref()
            .or(apks.source.as_ref())
            .unwrap_or(&normal);
        let source = if *expected == normal {
            apks.build_apk.clone()
        } else {
            let preparation = prior.preparation.as_ref().unwrap_or(&Value::Null);
            self.files_dir
                .join("preparations")
                .join(text(preparation, "id"))
                .join("original.apk")
        };
        require(self.platform.read_apk(&source)? == *expected, NOT_REUSABLE)?;
        if expected.sha256 != normal.sha256 {
            verify_manifest_only_source(&source, &apks.build_apk)
                .map_err(CoordinatorError::Refused)?;
        }
        Ok(())
    }

    /// Keep or drop the pristine delta, byte-only and repeatable, then write the final record.
    pub(super) fn finalize_and_complete(&self, journal: &mut SessionJournal) -> Outcome<()> {
        let remove = journal.snapshot()["remove"] == true;
        PristineDeltaStore::finalize(&self.files_dir, journal)?;
        self.report(if remove {
            "The original game files are back; no pristine delta is kept"
        } else {
            "Kept the pristine delta for the next language switch"
        });
        self.finish_finalized(journal)
    }

    /// Resolve the saved action from its session, never from a status projection. A consistent
    /// CANCELLED resolves it only after an explicit Stop; an interruption keeps it open.
    pub(super) fn settle(&self, journal: &mut SessionJournal) {
        if let Err(error) = self.try_settle(journal) {
            self.report(&format!(
                "The saved action stays open until its records can be resolved ({})",
                error.class()
            ));
        }
    }

    fn try_settle(&self, journal: &mut SessionJournal) -> Outcome<()> {
        let Some(id) = journal.run_id().map(str::to_owned) else {
            return Ok(());
        };
        let run = self.runs.load(&id)?;
        if matches!(run.lifecycle.as_str(), "complete" | "stopped") {
            return Ok(());
        }
        if journal.phase() == PatchPhase::Complete {
            journal.recovery_required(
                "Completion publication needs a fresh live audit before resolution",
            )?;
            self.report(
                "Completion publication is unfinished; recovery must audit current game bytes",
            );
        } else if journal.phase() == PatchPhase::Cancelled && run.stop_requested {
            journal.record(&fields(json!({"stopped": true})))?;
            let emergency = EmergencyRestoreStore::new(self.files_dir.clone());
            self.runs.resolve(
                &id,
                &self.target,
                !FirstSetupJournal::pending(&self.files_dir)?.is_empty(),
                emergency.require_resolved().is_ok(),
            )?;
            self.report("Stopped safely; the game files and app are consistent");
        }
        Ok(())
    }

    /// Keep the access APK reachable from the session without another 2 GB copy.
    pub(super) fn link_session_access(
        &self,
        journal: &mut SessionJournal,
        access_apk: &Path,
        apks: &CoordinatorApks,
    ) -> Outcome<()> {
        let link = journal.directory().join("access.apk");
        protect(access_apk, "Cannot protect the access APK")?;
        if fs::hard_link(access_apk, &link).is_err() {
            let target = access_apk.canonicalize()?;
            require(
                target.starts_with(self.files_dir.canonicalize()?),
                "Access APK reference leaves private storage",
            )?;
            if symlink_file(&target, &link).is_err() {
                let bytes = apks.access()?.bytes as i64;
                self.require_space(
                    Some(journal),
                    "access APK copy, install and normal restore",
                    &[bytes, bytes.max(apks.restore_bytes)],
                )?;
                fs::copy(access_apk, &link)?;
                fs::OpenOptions::new()
                    .read(true)
                    .open(&link)?
                    .sync_all()
                    .or_else(|error| {
                        // Windows syncs only a writable handle, and a copy keeps the read-only mark.
                        if cfg!(windows) { Ok(()) } else { Err(error) }
                    })?;
                protect(&link, "Cannot protect session access APK")?;
            }
        }
        durable_files::sync_directory(journal.directory())?;
        Ok(())
    }

    /// Schema-1 sessions only: the retention policy keeps a newer session's files.
    pub(super) fn release_if_resolved(&self, journal: &SessionJournal) {
        if journal.run_id().is_some() || !is_resolved(journal) {
            return;
        }
        // Never let cleanup or its message replace the run's own outcome.
        if let Ok(freed) = self.cleanup().release_session(journal.directory())
            && freed > 0
        {
            self.report(&format!(
                "Freed {} of temporary patch files",
                free_space_label(freed as i64)
            ));
        }
    }

    /// Non-fatal post-completion cleanup (`keep_newest = false`).
    ///
    /// Reuses the already-verified normal `ApkIdentity` and engine path in memory so no ~2.4 GB
    /// APK hashing or `engine()` probing occurs. Never deletes `<files_dir>/pristine/`,
    /// `recovery/`, or the current version's `apks/access.apk`, and never calls
    /// `release_replaced_game_apks()` (Shell's `installGame` already ran it after commit and Root
    /// never replaces APKs).
    pub(super) fn auto_cleanup_after_completion(
        &self,
        apks: &CoordinatorApks,
        engine: &Path,
    ) {
        let mut report = |line: &str| self.report(line);
        self.cleanup().release_resolved_sessions(false, &mut report);

        let installed = match &apks.installed {
            Some(installed) => installed.require_recovery().ok().map(|_| installed.clone()),
            None => self.recovery.expected(&apks.plan.recovery_id).ok(),
        };
        if let Some(installed) = installed {
            self.release_unneeded(&installed, None);
        }
        if let Some(engine_id) = engine.file_name().and_then(|name| name.to_str()) {
            self.cleanup().release_stale_engines(engine_id, &mut report);
        }
    }
}
