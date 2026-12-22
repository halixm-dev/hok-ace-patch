//! Serialize snapshot, build and apply, and recover whole file sets before the normal APK
//! (port of `PatchCoordinator.kt`).
//!
//! A saved Start owns one session whose checkpoints continue after an interruption. A published
//! snapshot and a staged build are reused after their bytes and the live layer are checked again. An
//! unfinished snapshot or build restarts only that stage. An unfinished apply rolls back from the
//! verified originals first, and a verified payload finishes forward without a rebuild. Recovery of
//! saved bytes and APKs does not need the engine.

mod completion;
mod metrics;
mod recovery;
mod redownload;
mod space;
mod stages;

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use serde_json::{Map, Value, json};

use self::metrics::RunMetrics;
use super::{
    apk_verifier::{provider_lost, verify_installed},
    engine::{CoordinatorEngine, CoordinatorError, CoordinatorPlatform, Outcome, require},
    game_transaction::{ChangedWrites, GameFileTransaction},
    preparation::release_replaced_game_apks,
    redownload_plans::{RedownloadPlans, RunApks},
    session_cleanup::SessionCleanup,
    storage_budget::{StorageBudgetError, require_available_with},
    worker::{AndroidWorker, PackageMetadataProvider},
    worker_status::{OTHER_PROVIDER, PROVIDER_LOST, ROOT_ACCESS_INSTALLED, WorkerStatus},
};
use crate::{
    android_stores::{
        ApkIdentity, EmergencyRestoreStore, FirstSetupJournal, GAME_PACKAGE, PatchPhase,
        PatchRequestStore, PreparedBinding, PristineDeltaStore, RecoveryStore,
        RedownloadConsentRecord, Run, RunStore, SessionJournal, ShellProvider, StoreError, Target,
        durable_files,
        policy::{safe_shared_path, validate_game_relative_path},
        receipts,
    },
    languages,
};

/// `waiting_reason` for a measured storage shortage.
const STORAGE_WAIT: &str = "storage";
const MAX_ESTIMATE_BYTES: i64 = 8 * 1024 * 1024 * 1024;

/// What a run reads and leaves installed.
///
/// The shell path installs `access` for the run and the saved normal APK after it. Under Root
/// (`installed` set) nothing is installed (ADR 0007). `restore_bytes` is the installer space the
/// normal restore needs, reserved beside every allocation; Root needs none. `source` is the game the
/// preparation read, the only other identity a continuation may find installed.
pub(super) struct CoordinatorApks {
    plan: RunApks,
    build_apk: PathBuf,
    access_apk: Option<PathBuf>,
    installed: Option<ApkIdentity>,
    restore_bytes: i64,
    source: Option<ApkIdentity>,
}

impl CoordinatorApks {
    fn access(&self) -> Outcome<&ApkIdentity> {
        self.plan
            .access
            .as_ref()
            .ok_or_else(|| CoordinatorError::Refused("This run has no access APK".to_owned()))
    }
}

/// Everything a coordinator works through.
pub struct CoordinatorHost<'a> {
    pub files_dir: PathBuf,
    pub runs: RunStore,
    pub worker: &'a dyn AndroidWorker,
    pub metadata: &'a dyn PackageMetadataProvider,
    pub platform: &'a dyn CoordinatorPlatform,
    pub engine: &'a dyn CoordinatorEngine,
    pub report: &'a (dyn Fn(&str) + Sync),
}

struct AppliedVerification {
    session: PathBuf,
    manifest: Value,
}

pub struct PatchCoordinator<'a> {
    files_dir: PathBuf,
    sessions: PathBuf,
    /// The pristine delta and the staged-hash record: outside `sessions/`, so no release takes them.
    pristine: PathBuf,
    runs: RunStore,
    requests: PatchRequestStore,
    recovery: RecoveryStore,
    worker: &'a dyn AndroidWorker,
    metadata: &'a dyn PackageMetadataProvider,
    platform: &'a dyn CoordinatorPlatform,
    engine: &'a dyn CoordinatorEngine,
    report: &'a (dyn Fn(&str) + Sync),
    target: Target,
    cancelled: AtomicBool,
    interruption: Mutex<Option<String>>,
    /// The session this call works in.
    active: Mutex<Option<PathBuf>>,
    /// The claimed saved Start this call continues; set only inside [`Self::dispatch`].
    authorized: Mutex<Option<String>>,
    /// A completion source stays needed while its owned output copy is being adopted.
    adopting: Mutex<HashSet<String>>,
    /// Single-dispatch applied-manifest verification proof produced by `finish_apply`.
    applied_verified: Mutex<Option<AppliedVerification>>,
}

enum Stage {
    Waiting(Value),
    Complete,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The object a `json!({…})` literal built.
fn fields(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn invalidated(saved: &Value) -> u64 {
    saved["inputs_invalidated"].as_u64().unwrap_or(0)
}

/// Whether anything, a dangling link included, is at `path`.
fn present(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// Whether `path` itself is a directory or a file, and not a link to one.
fn is_plain(path: &Path, directory: bool) -> bool {
    path.symlink_metadata().is_ok_and(|found| {
        if directory {
            found.is_dir()
        } else {
            found.is_file()
        }
    })
}

fn is_resolved(journal: &SessionJournal) -> bool {
    journal.phase().is_terminal()
}

fn result_action(run: &Run) -> &str {
    if run.action == "translate" {
        "patch"
    } else {
        &run.action
    }
}

fn language_name(code: &str) -> &str {
    languages::get(code).map_or(code, |language| language.name)
}

impl<'a> PatchCoordinator<'a> {
    pub fn new(host: CoordinatorHost<'a>) -> Outcome<Self> {
        let CoordinatorHost {
            files_dir,
            runs,
            worker,
            metadata,
            platform,
            engine,
            report,
        } = host;
        Ok(Self {
            sessions: files_dir.join("sessions"),
            pristine: PristineDeltaStore::directory(&files_dir),
            requests: PatchRequestStore::new(files_dir.clone())?,
            recovery: RecoveryStore::new(&files_dir),
            target: platform.local_target()?,
            files_dir,
            runs,
            worker,
            metadata,
            platform,
            engine,
            report,
            cancelled: AtomicBool::new(false),
            interruption: Mutex::new(None),
            active: Mutex::new(None),
            authorized: Mutex::new(None),
            adopting: Mutex::new(HashSet::new()),
            applied_verified: Mutex::new(None),
        })
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    /// An unexpected loss (provider, timeout, process). Consistency is recovered; the saved action is
    /// not revoked.
    ///
    /// Kotlin wrote the journal here, from another thread. Only the running call writes it in Rust:
    /// that call stops at its next step and saves `recovery_required` itself, and
    /// [`Self::pending_recovery_result`] shows `reason` until then. A process that dies first leaves
    /// an unfinished journal, which the next open recovers.
    pub fn interrupted(&self, reason: &str) {
        locked(&self.interruption).get_or_insert_with(|| reason.to_owned());
        self.cancel();
    }

    pub fn pending_recovery_result(&self) -> Option<Value> {
        let directory = locked(&self.active).clone()?;
        let journal = SessionJournal::load(&directory).ok()?;
        let interruption = locked(&self.interruption).clone();
        if is_resolved(&journal)
            || (journal.phase() != PatchPhase::RecoveryRequired && interruption.is_none())
        {
            return None;
        }
        let saved = journal.snapshot();
        let error = saved["last_error"]
            .as_str()
            .map(str::to_owned)
            .or(interruption)
            .unwrap_or_else(|| "Game recovery is incomplete".to_owned());
        Some(json!({
            "status": "recovery_required", "session": journal.id(),
            "normal_verified": saved["normal_verified"] == true,
            "packages_dirty": journal.dirty_packages(), "launch_allowed": false, "error": error,
        }))
    }

    fn report(&self, line: &str) {
        (self.report)(line);
    }

    /// A completion proof is valid only for the dispatch that produced it. Clear any leftover
    /// proof before a new entry or a recovery so a failed finalization can never reuse stale bytes.
    pub(super) fn clear_applied_verification(&self) {
        *locked(&self.applied_verified) = None;
    }

    #[cfg(test)]
    pub(super) fn set_applied_verification_for_test(&self, session: PathBuf, manifest: Value) {
        *locked(&self.applied_verified) = Some(AppliedVerification { session, manifest });
    }

    #[cfg(test)]
    pub(super) fn has_applied_verification_for_test(&self) -> bool {
        locked(&self.applied_verified).is_some()
    }

    #[cfg(test)]
    pub(super) fn recover_locked_for_test(&self, journal: &mut SessionJournal) -> Outcome<()> {
        self.recover_locked(journal)
    }

    fn exclusive<T>(&self, action: impl FnOnce() -> Outcome<T>) -> Outcome<T> {
        self.runs.coordinator(|| Ok(action()))?
    }

    /// Between operations: a saved Stop or a lost worker ends the attempt before the next change.
    fn checkpoint(&self) -> Outcome<()> {
        let authorized = locked(&self.authorized).clone();
        let allowed = match authorized {
            Some(id) => self.runs.load(&id)?.may_continue(),
            None => true,
        };
        require(
            allowed && !self.cancelled.load(Ordering::SeqCst),
            "Patch cancelled; restoring verified originals",
        )?;
        require(self.worker.is_alive(), "Worker service disconnected")
    }

    fn cleanup(&self) -> SessionCleanup {
        SessionCleanup::new(
            self.files_dir.clone(),
            Some(self.runs.work_root().to_owned()),
            locked(&self.adopting).clone(),
        )
    }

    fn plans(&self) -> RedownloadPlans {
        RedownloadPlans::new(
            self.files_dir.clone(),
            self.pristine.clone(),
            Some(self.runs.work_root().to_owned()),
            self.platform.producer_identity(),
        )
    }

    fn reclaim(&self, journal: Option<&mut SessionJournal>) {
        let engine = self.platform.engine().ok();
        let engine_id = engine
            .as_deref()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str());
        self.cleanup()
            .reclaim_for_shortage(journal, engine_id, &mut |line| self.report(line));
        let shared = self
            .platform
            .share_duplicates(&mut |line| self.report(line));
        if shared.is_err() {
            self.report("Could not check the saved APKs for duplicates");
        }
    }

    /// Check free space for `allocations` together, reclaiming once before refusing.
    fn require_space(
        &self,
        journal: Option<&mut SessionJournal>,
        phase: &str,
        allocations: &[i64],
    ) -> Result<Value, StorageBudgetError> {
        require_available_with(
            || self.platform.usable_bytes(),
            phase,
            allocations,
            Some(|| self.reclaim(journal)),
        )
    }

    /// The home app holds every game APK an install replaced until it restarts. Never fails the
    /// caller.
    fn release_replaced_game_apks(&self) {
        release_replaced_game_apks(self.worker, self.report);
    }

    /// Every readable session in its own plain folder.
    fn saved_sessions(&self) -> Vec<SessionJournal> {
        fs::read_dir(&self.sessions)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| is_plain(path, true))
            .filter_map(|path| SessionJournal::load(&path).ok())
            .collect()
    }

    /// The latest completed run's build estimate, or 0. It lets the snapshot's own check reserve the
    /// build too; the build checks its actual estimate again before it starts.
    fn previous_build_estimate(&self) -> i64 {
        self.saved_sessions()
            .iter()
            .filter(|journal| journal.phase() == PatchPhase::Complete)
            .map(SessionJournal::snapshot)
            .filter(|saved| saved.get("build_storage_estimate").is_some())
            .max_by_key(|saved| saved["created_ms"].as_i64())
            .map(|saved| saved["build_storage_estimate"].clone())
            .filter(|estimate| estimate["schema"] == 2)
            .and_then(|estimate| estimate["additional_bytes"].as_i64())
            .filter(|bytes| (0..=MAX_ESTIMATE_BYTES).contains(bytes))
            .unwrap_or(0)
    }

    /// Schema-1 sessions only: make the newest completed one's pristine delta the patcher's own, then
    /// discard every schema-1 session delta. A failed promotion keeps them all for a later attempt.
    fn promote_legacy_session_delta(&self) {
        let completed: Vec<_> = self
            .saved_sessions()
            .into_iter()
            .filter(|journal| {
                journal.phase() == PatchPhase::Complete || journal.layer_unconfirmed()
            })
            .collect();
        let Some(newest) = completed
            .iter()
            .max_by_key(|journal| journal.snapshot()["created_ms"].as_i64())
        else {
            return;
        };
        let delta =
            |journal: &SessionJournal| journal.directory().join(PristineDeltaStore::SESSION_DELTA);
        if newest.run_id().is_none() && delta(newest).is_file() {
            match self.engine.keep_delta(newest.directory(), &self.pristine) {
                Ok(kept) => match kept["files"].as_i64().unwrap_or(0) {
                    files if files > 0 => self.report(&format!(
                        "Kept a pristine delta of {files} files for the next language switch"
                    )),
                    _ => self.report("The game files are untranslated; no pristine delta is kept"),
                },
                Err(error) => {
                    self.report(&format!(
                        "Could not keep the pristine delta ({}); \
                         switching languages will need the game's data cleared",
                        error.class
                    ));
                    return;
                }
            }
        }
        for journal in completed
            .iter()
            .filter(|journal| journal.run_id().is_none())
        {
            let _ = fs::remove_file(delta(journal));
        }
    }

    fn recovery_apk(&self, id: &str) -> Result<ApkIdentity, StoreError> {
        self.recovery
            .verify(id, |path| self.platform.read_apk(path))
    }

    fn verify_installed(&self, expected: &ApkIdentity) -> Outcome<()> {
        Ok(verify_installed(self.worker, self.metadata, expected)?)
    }

    /// Whether `expected` is the installed game app: true only on a completed match. A check the
    /// provider's loss cut short is no verdict either way, so it raises that loss.
    fn installed(&self, expected: &ApkIdentity) -> Outcome<bool> {
        match verify_installed(self.worker, self.metadata, expected) {
            Ok(()) => Ok(true),
            Err(error) if provider_lost(&error, self.worker.is_alive()) => {
                Err(CoordinatorError::Refused(PROVIDER_LOST.to_owned()))
            }
            Err(_) => Ok(false),
        }
    }

    pub fn verify_recovery_installed(&self, normal_id: &str) -> Outcome<()> {
        self.exclusive(|| self.verify_installed(&self.recovery_apk(normal_id)?))
    }

    /// Save an attempt of logical `name` before it starts; the budget never resets on reopen.
    fn operation(&self, journal: &SessionJournal, name: &str) -> Outcome<()> {
        if let Some(id) = journal.run_id() {
            self.runs.begin_attempt(id, &self.target, name)?;
        }
        Ok(())
    }

    fn safety_operation(&self, journal: &SessionJournal, name: &str) -> Outcome<()> {
        if let Some(id) = journal.run_id() {
            self.runs.begin_safety_attempt(id, &self.target, name)?;
        }
        Ok(())
    }

    fn read_hashes(&self, result: &Path) -> Outcome<Map<String, Value>> {
        let parsed = receipts::parse(&fs::read(result.join("staged-hashes.json"))?)?;
        for (name, hash) in parsed.as_object().into_iter().flatten() {
            validate_game_relative_path(&format!("packages/{name}"), true)?;
            require(hash.is_string(), "Invalid staged hash")?;
        }
        Ok(fields(parsed))
    }

    fn binding(run: &Run) -> Outcome<PreparedBinding> {
        let saved = run.preparation.as_ref().ok_or_else(|| {
            CoordinatorError::Refused("The saved action has no prepared game app".to_owned())
        })?;
        Ok(PreparedBinding::from_json(saved)?)
    }

    fn claim(&self, id: &str, action: &str, provider: ShellProvider) -> Outcome<Run> {
        let binding = Self::binding(&self.runs.load(id)?)?;
        Ok(self.requests.claim_run(
            provider,
            &binding,
            |id| self.platform.load_prepared(id),
            |id| self.platform.load_root(id),
            || self.runs.claim(id, &self.target, action, provider),
        )?)
    }

    /// Re-read the files a saved action was bound to.
    fn run_apks(&self, run: &Run) -> Outcome<CoordinatorApks> {
        let binding = Self::binding(run)?;
        if run.provider == ShellProvider::Root {
            let prepared = self
                .requests
                .load_root(run.provider, &binding, |id| self.platform.load_root(id))?;
            // Sharing identical saved APKs may have replaced the preparation's copy with a symlink to
            // the retained normal APK; read the link's verified, regular target.
            let build_apk = safe_shared_path(&self.files_dir, &prepared.apk())?;
            return Ok(CoordinatorApks {
                plan: RunApks {
                    recovery_id: prepared.installed.sha256.clone(),
                    root: true,
                    access: None,
                },
                build_apk,
                access_apk: None,
                installed: Some(prepared.installed),
                restore_bytes: 0,
                source: None,
            });
        }
        let prepared = self
            .requests
            .load(run.provider, &binding, |id| self.platform.load_prepared(id))?;
        let normal = self.recovery_apk(&prepared.normal.sha256)?;
        Ok(CoordinatorApks {
            build_apk: self.recovery.normal_path(&normal.sha256)?,
            access_apk: Some(prepared.access_file()),
            installed: None,
            restore_bytes: normal.bytes as i64,
            source: Some(prepared.source),
            plan: RunApks {
                recovery_id: normal.sha256,
                root: false,
                access: Some(prepared.access),
            },
        })
    }

    /// The one entry for a saved Start, fresh or continued.
    ///
    /// Under the shared lock it claims the run, then starts its session or continues the existing one
    /// from its checkpoints. A reconnect or reopen never starts a second coordinator, resets Stop,
    /// grants consent or resets attempt budgets.
    pub fn dispatch(&self, request: &str, action: &str, provider: ShellProvider) -> Outcome<Value> {
        self.exclusive(|| {
            self.clear_applied_verification();
            let run = self.claim(request, action, provider)?;
            *locked(&self.authorized) = Some(run.id.clone());
            let result = self.dispatch_claimed(&run);
            *locked(&self.authorized) = None;
            result
        })
    }

    fn dispatch_claimed(&self, run: &Run) -> Outcome<Value> {
        let child = self.sessions.join(&run.session_id);
        if present(&child) {
            let mut journal = SessionJournal::load(&child)?;
            require(
                journal.run_id() == Some(&run.id)
                    && journal.authorization_key() == Some(&run.authorization_key)
                    && journal.is_root() == (run.provider == ShellProvider::Root),
                "Cannot correlate Start and journal",
            )?;
            *locked(&self.active) = Some(child);
            return self.continue_existing(&mut journal, run);
        }
        require(
            matches!(run.action.as_str(), "translate" | "remove"),
            "Separate scoped destructive consent required",
        )?;
        self.runs.begin_attempt(&run.id, &self.target, "dispatch")?;
        self.require_no_pending_work()?;
        let apks = self.run_apks(run)?;
        if let Some(installed) = &apks.installed {
            require(
                installed.package == GAME_PACKAGE,
                "Unsupported game package",
            )?;
            require(!installed.debuggable, ROOT_ACCESS_INSTALLED)?;
        } else {
            self.require_matching_apks(&apks)?;
        }
        self.start_session(&apks, run)
    }

    fn require_no_pending_work(&self) -> Outcome<()> {
        EmergencyRestoreStore::new(self.files_dir.clone()).require_resolved()?;
        require(
            SessionJournal::pending(&self.sessions)?.is_empty(),
            "Recover the unfinished session before starting another patch",
        )?;
        require(
            FirstSetupJournal::pending(&self.files_dir)?.is_empty(),
            "Finish or recover first-time setup before starting a patch",
        )
    }

    /// Converted installs only: the source, the saved normal APK and the access APK are one version.
    fn require_matching_apks(&self, apks: &CoordinatorApks) -> Outcome<()> {
        let normal = self.recovery_apk(&apks.plan.recovery_id)?;
        let same_version = |other: &ApkIdentity| {
            other.version_code == normal.version_code && other.version_name == normal.version_name
        };
        if let Some(source) = &apks.source {
            source.require_recovery()?;
            require(
                same_version(source),
                "Prepared source and recovery versions do not match",
            )?;
        }
        let file = apks
            .access_apk
            .as_deref()
            .ok_or_else(|| CoordinatorError::Refused("This run has no access APK".to_owned()))?;
        let access = self.platform.read_apk(file)?;
        require(
            access == *apks.access()?
                && access.debuggable
                && access.certificate_sha256 == normal.certificate_sha256
                && same_version(&access),
            "Access and recovery APK identities do not match",
        )
    }

    fn start_session(&self, apks: &CoordinatorApks, run: &Run) -> Outcome<Value> {
        let engine = self.platform.engine()?;
        self.engine.preflight(&engine)?;
        let source = apks.installed.as_ref().or(apks.source.as_ref());
        let source = source.ok_or_else(|| {
            CoordinatorError::Refused("The prepared game app has no source".to_owned())
        })?;
        self.verify_installed(source)?;
        self.promote_legacy_session_delta();
        // Space the patch can reclaim goes before the first budget, so that budget is not short by it.
        self.cleanup()
            .release_resolved_sessions(true, &mut |line| self.report(line));
        if let Some(access_apk) = &apks.access_apk {
            let preparation = access_apk.parent().and_then(Path::parent);
            self.release_unneeded(source, preparation);
            self.release_replaced_game_apks();
            self.require_space(
                None,
                "APK install and normal restore",
                &[(apks.access()?.bytes as i64).max(apks.restore_bytes)],
            )?;
        }
        self.checkpoint()?;
        let engine_id = engine
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        durable_files::create_directories(&self.sessions)?;
        let mut journal = SessionJournal::create(
            &self.sessions,
            &apks.plan.recovery_id,
            engine_id,
            apks.installed.as_ref(),
            Some(&run.id),
            Some(&run.authorization_key),
        )?;
        *locked(&self.active) = Some(journal.directory().to_path_buf());
        if let Some(access_apk) = &apks.access_apk {
            self.link_session_access(&mut journal, access_apk, apks)?;
        }
        self.continue_locked(&mut journal, apks, run, run.action == "remove", None)
    }

    fn release_unneeded(&self, keep: &ApkIdentity, in_use: Option<&Path>) {
        let released = self
            .platform
            .release_unneeded(keep, in_use, &mut |line| self.report(line));
        if let Err(error) = released {
            self.report(&format!(
                "Could not remove unneeded saved APKs ({})",
                CoordinatorError::from(error).class()
            ));
        }
    }

    /// Continue a correlated session: finish safety first, then whole stages.
    fn continue_existing(&self, journal: &mut SessionJournal, run: &Run) -> Outcome<Value> {
        if journal.phase() == PatchPhase::Complete {
            let durable = self.runs.load(&run.id)?;
            if durable.lifecycle == "complete" && !durable.stop_requested {
                return self.completed_result(journal, run);
            }
            // Death between the journal's last write and the run's: the saved COMPLETE is no proof of
            // the live bytes after a restart.
            journal.recovery_required(
                "Completion publication was interrupted; auditing current game bytes",
            )?;
            self.recover_with_normal_fallback(journal)?;
            if journal.phase() == PatchPhase::Complete
                || (journal.phase() == PatchPhase::Cancelled
                    && self.runs.load(&run.id)?.stop_requested)
            {
                return self.completed_result(journal, run);
            }
        }
        let apks = self.run_apks(run)?;
        if journal.snapshot()["mutation_intent"]["operation"] == "install_access"
            && !journal.dirty_packages()
            && !journal.payload_verified()
        {
            // A lost reply proves neither outcome: read what is installed before the next step.
            let access = apks.access()?;
            let observed = if self.installed(access)? {
                Some(access.sha256.as_str())
            } else if self.installed(&self.recovery_apk(&apks.plan.recovery_id)?)? {
                Some(apks.plan.recovery_id.as_str())
            } else {
                None
            };
            journal.reconcile_install(observed)?;
            self.report("Checked the game app an interrupted install left installed");
        }
        // A saved normal or payload proof is not enough after a reopen: this always audits live bytes.
        if journal.dirty_packages()
            || journal.has_mutation_intent()
            || journal.has_recovery_normal_intent()
            || journal.has_pending_forced_redownload()
            || (journal.payload_verified() && !journal.layer_unconfirmed())
        {
            self.report("Restoring consistency before continuing the saved action");
            self.recover_with_normal_fallback(journal)?;
            if journal.phase() == PatchPhase::Complete {
                self.settle(journal);
                return self.completed_result(journal, run);
            }
        }
        if let Some(waiting) = self.waiting_step(journal, run, &apks)? {
            return Ok(waiting);
        }
        require(
            self.runs.load(&run.id)?.may_continue(),
            "The saved action was stopped",
        )?;
        // Whole stages restart from PREPARED; saved checkpoints are checked again, not reset.
        if journal.phase() != PatchPhase::Prepared || journal.layer_unconfirmed() {
            journal.resume_consistent()?;
        }
        self.report("Continuing the saved action from its verified checkpoints");
        self.continue_locked(journal, &apks, run, run.action == "remove", None)
    }

    /// Run the whole stages of a clean journal. Any failure rolls back what this call changed, then
    /// leaves the saved action as it was. A wait for the player is not a failure.
    fn continue_locked(
        &self,
        journal: &mut SessionJournal,
        apks: &CoordinatorApks,
        run: &Run,
        remove: bool,
        redownload: Option<&RedownloadConsentRecord>,
    ) -> Outcome<Value> {
        require(
            journal.run_id() == Some(&run.id)
                && !journal.dirty_packages()
                && !journal.has_mutation_intent(),
            "Session is not consistent",
        )?;
        let engine = self.platform.engine()?;
        self.engine.preflight(&engine)?;
        let mut metrics = RunMetrics::new(self.platform.usable_bytes());
        self.report(&if remove {
            "Removing the translation".to_owned()
        } else {
            format!("Language: {}", language_name(&run.language))
        });
        let mut transaction = GameFileTransaction::new(journal, self.worker);
        let attempt = self.run_stages(
            &mut transaction,
            apks,
            run,
            &engine,
            redownload,
            &mut metrics,
        );
        let passes = transaction.original_hash_passes();
        let (status, result) = match attempt {
            Ok(Stage::Waiting(result)) => {
                self.settle(journal);
                ("waiting", Ok(result))
            }
            Ok(Stage::Complete) => {
                self.settle(journal);
                let out = self.completed_result(journal, run);
                self.auto_cleanup_after_completion(apks, &engine);
                ("complete", out)
            }
            Err(error) => self.after_failure(journal, run, error),
        };
        metrics.finish(
            status,
            passes,
            self.platform.usable_bytes(),
            &journal.directory().join("resource-metrics.json"),
        );
        result
    }

    fn run_stages(
        &self,
        transaction: &mut GameFileTransaction<'_>,
        apks: &CoordinatorApks,
        run: &Run,
        engine: &Path,
        redownload: Option<&RedownloadConsentRecord>,
        metrics: &mut RunMetrics,
    ) -> Outcome<Stage> {
        self.checkpoint()?;
        self.worker.force_stop_game()?;
        let journal = transaction.journal_mut();
        self.open_access(journal, apks)?;
        let identity = self.snapshot_stage(journal, apks, engine, run)?;
        let manifest = journal.directory().join("snapshot").join("manifest.json");
        if journal.phase() == PatchPhase::SnapshotAccessInstalled {
            journal.outcome(PatchPhase::SnapshotReady, None)?;
        }
        self.checkpoint()?;
        if let Some(approved) = redownload {
            let waiting =
                self.redownload_stage(transaction, apks, engine, run, approved, &manifest)?;
            if let Some(waiting) = waiting {
                return Ok(Stage::Waiting(waiting));
            }
            self.checkpoint()?;
        }
        let journal = transaction.journal_mut();
        let reused = match &identity {
            Some(identity)
                if redownload.is_none() && journal.snapshot().get("build_attempt").is_none() =>
            {
                self.reuse_completion(journal, apks, engine, run, identity)?
            }
            _ => None,
        };
        match self.build_stage(journal, apks, engine, run, identity.as_ref(), reused) {
            Err(CoordinatorError::RedownloadApproved(consent)) => {
                // Same run, snapshot and access: delete, restore the normal APK, wait for the download.
                self.checkpoint()?;
                return match self.redownload_stage(
                    transaction,
                    apks,
                    engine,
                    run,
                    &consent,
                    &manifest,
                )? {
                    Some(waiting) => Ok(Stage::Waiting(waiting)),
                    None => Err(CoordinatorError::Refused(
                        "The damaged game files changed during their Re-download; tap Start again"
                            .to_owned(),
                    )),
                };
            }
            other => other?,
        }
        self.checkpoint()?;
        if let Some(waiting) = self.apply(transaction, apks, run, metrics)? {
            return Ok(Stage::Waiting(waiting));
        }
        let journal = transaction.journal_mut();
        // The verified payload is durable. From here the run only finishes forward.
        self.operation(journal, "final_install")?;
        self.restore_game_app(
            journal,
            apks,
            PatchPhase::Restoring,
            fields(json!({"final_normal_verified": true})),
        )?;
        self.finalize_and_complete(journal)?;
        Ok(Stage::Complete)
    }

    fn apply(
        &self,
        transaction: &mut GameFileTransaction<'_>,
        apks: &CoordinatorApks,
        run: &Run,
        metrics: &mut RunMetrics,
    ) -> Outcome<Option<Value>> {
        let result = transaction.journal_mut().result_root()?;
        let output = result.join("out");
        let hashes = self.read_hashes(&result)?;
        let sizes = hashes
            .keys()
            .map(|name| Ok((name.as_str(), fs::metadata(output.join(name))?.len() as i64)))
            .collect::<Outcome<Vec<_>>>()?;
        let verified = transaction.verify_originals()?;
        let originals = verified.files()?;
        let largest = largest_file(&originals).max(
            sizes
                .iter()
                .map(|(_, bytes)| *bytes)
                .max()
                .unwrap_or_default(),
        );
        let allocations = [apks.restore_bytes, largest];
        self.require_space(
            Some(transaction.journal_mut()),
            "file writes and normal restore",
            &allocations,
        )?;
        self.worker.force_stop_game()?;
        // Still the access APK from the snapshot. The layer is checked again before the first write.
        // Single live-layer validation runs inside plan_changed_writes before any write.
        let changed = match transaction.plan_changed_writes(&hashes, &verified)? {
            ChangedWrites::Ready(changed) => changed,
            ChangedWrites::Unmaterialized(targets) => {
                self.report(
                    "Target package is not in the selective snapshot; clearing it for game re-download",
                );
                let prepared = transaction.begin_forced_redownload(
                    &verified,
                    &targets,
                    "unmaterialized_target",
                )?;
                if let Some(digest) = prepared["manifest_sha256"].as_str() {
                    self.runs
                        .require_source_downloads(&run.id, &self.target, digest)?;
                }
                let marker = transaction.execute_forced_redownload(&verified)?;
                if let Some(digest) = marker["manifest_sha256"].as_str() {
                    self.runs
                        .require_source_downloads(&run.id, &self.target, digest)?;
                }
                let journal = transaction.journal_mut();
                self.restore_game_app(journal, apks, PatchPhase::Restoring, Map::new())?;
                journal.outcome(
                    PatchPhase::Cancelled,
                    Some(&fields(json!({"normal_verified": true}))),
                )?;
                self.report(
                    "Affected package files were cleared; open the game, finish all in-game downloads, then tap Start again",
                );
                return self.waiting_result(journal, run).map(Some);
            }
        };
        metrics.file_plan(&originals, &sizes, &changed);
        let journal = transaction.journal_mut();
        self.operation(journal, "apply")?;
        journal.outcome(PatchPhase::Applying, None)?;
        for name in &changed {
            self.checkpoint()?;
            self.require_space(
                Some(transaction.journal_mut()),
                "package write and normal restore",
                &allocations,
            )?;
            self.report(&format!("Applying package file {name}"));
            let file = output.join(name);
            let hash = hashes[name.as_str()].as_str().unwrap_or_default();
            transaction.write(&format!("packages/{name}"), &file, hash, false)?;
            metrics.file_written(
                fs::metadata(&file)?.len() as i64,
                self.platform.usable_bytes(),
            );
        }
        self.checkpoint()?;
        let expected = transaction.finish_apply(&hashes, Some(&verified))?;
        *locked(&self.applied_verified) = Some(AppliedVerification {
            session: transaction.journal_mut().directory().to_path_buf(),
            manifest: expected,
        });
        Ok(None)
    }

    /// Make the game consistent after `error`, then decide whether it is the call's result.
    fn after_failure(
        &self,
        journal: &mut SessionJournal,
        run: &Run,
        error: CoordinatorError,
    ) -> (&'static str, Outcome<Value>) {
        match self.recover_after_failure(journal, run, &error) {
            Ok(Some((status, result))) => (status, Ok(result)),
            Ok(None) => ("interrupted", Err(error)),
            Err(unsaved) => ("interrupted", Err(unsaved)),
        }
    }

    fn recover_after_failure(
        &self,
        journal: &mut SessionJournal,
        run: &Run,
        error: &CoordinatorError,
    ) -> Outcome<Option<(&'static str, Value)>> {
        if let CoordinatorError::Shortage(shortage) = error {
            journal.record(&fields(
                json!({"waiting_reason": STORAGE_WAIT, "storage_wait": shortage.json()}),
            ))?;
            self.runs
                .wait_for(&run.id, &self.target, Some(STORAGE_WAIT))?;
        }
        let failed_operation = self.runs.load(&run.id).map(|saved| saved.last_operation);
        let reason = error.message();
        journal.recovery_required(&reason)?;
        let recovered = match self.recover_locked(journal) {
            Ok(()) => true,
            Err(recovery) => {
                let recovery = recovery.message();
                journal.recovery_required(&format!("{reason}; recovery: {recovery}"))?;
                if self.restore_normal_after_failure(journal, &recovery)? {
                    self.close_if_nothing_to_recover(journal)?;
                }
                false
            }
        };
        if journal.phase() == PatchPhase::Complete {
            self.report(
                "Verified patch and normal APK recovered after interrupted final installation",
            );
            self.settle(journal);
            return Ok(Some(("complete", self.completed_result(journal, run)?)));
        }
        if recovered && let Ok(operation) = failed_operation {
            self.runs
                .restore_operation(&run.id, &self.target, operation.as_deref())?;
        }
        self.settle(journal);
        if journal.phase() != PatchPhase::Cancelled {
            return Ok(None);
        }
        // A Stop made consistent is its own result, not a failure; an interruption still fails.
        if journal.snapshot()["stopped"] == true {
            return Ok(Some(("interrupted", self.completed_result(journal, run)?)));
        }
        match error {
            CoordinatorError::Shortage(_) if recovered => {}
            CoordinatorError::WaitingForUser(message) if journal.waiting_reason().is_some() => {
                self.report(message);
            }
            _ => return Ok(None),
        }
        Ok(Some(("waiting", self.waiting_result(journal, run)?)))
    }

    fn completed_result(&self, journal: &SessionJournal, run: &Run) -> Outcome<Value> {
        let mut result = WorkerStatus::after_stop(journal.terminal_result()?, &journal.snapshot());
        result["action"] = result_action(run).into();
        result["run"] = run.id.as_str().into();
        Ok(result)
    }
}

fn largest_file(files: &Map<String, Value>) -> i64 {
    files
        .values()
        .filter_map(|entry| entry["bytes"].as_i64())
        .max()
        .unwrap_or(0)
}
