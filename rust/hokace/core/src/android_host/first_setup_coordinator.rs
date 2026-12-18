//! First setup: replace the official game app with the verified normal APK (port of
//! `FirstSetupCoordinator.kt` and `FirstSetupDeviceTransport.kt`).
//!
//! Removing the official app deletes its local data, so one run needs one verified, one-use consent.
//! Recovery only installs: it never repeats the removal or claims deleted data was restored.

use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use serde_json::{Value, json};

use super::{
    apk_verifier::verify_installed,
    engine::{CoordinatorPlatform, Outcome, require},
    storage_budget::require_available_with,
    worker::{AndroidWorker, PackageMetadataProvider},
};
use crate::android_stores::{
    ApkIdentity, EmergencyRestoreStore, FirstSetupJournal, FirstSetupPhase, FirstSetupRequestStore,
    GAME_SIGNER_CERTIFICATE_SHA256, PreparedPreparation, RecoveryStore, RunStore, SessionJournal,
    durable_files, policy::is_valid_uuid,
};

const MAX_REASON_CHARS: usize = 4096;
const CANCELLED: &str = "Setup cancelled before removal";

fn clipped(message: &str) -> String {
    message.chars().take(MAX_REASON_CHARS).collect()
}

fn finished(journal: &FirstSetupJournal) -> bool {
    matches!(
        journal.phase(),
        FirstSetupPhase::Ready | FirstSetupPhase::Cancelled
    )
}

/// Everything first setup works through.
pub struct FirstSetupHost<'a> {
    pub files_dir: PathBuf,
    pub runs: RunStore,
    pub worker: &'a dyn AndroidWorker,
    pub metadata: &'a dyn PackageMetadataProvider,
    pub platform: &'a dyn CoordinatorPlatform,
    pub report: &'a (dyn Fn(&str) + Sync),
}

pub struct FirstSetupCoordinator<'a> {
    host: FirstSetupHost<'a>,
    recovery: RecoveryStore,
    requests: FirstSetupRequestStore,
    cancelled: AtomicBool,
    interruption: Mutex<Option<String>>,
    active: Mutex<Option<PathBuf>>,
}

impl<'a> FirstSetupCoordinator<'a> {
    pub fn new(host: FirstSetupHost<'a>) -> Self {
        Self {
            recovery: RecoveryStore::new(&host.files_dir),
            requests: FirstSetupRequestStore::new(host.files_dir.clone()),
            host,
            cancelled: AtomicBool::new(false),
            interruption: Mutex::new(None),
            active: Mutex::new(None),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    /// The provider was lost. As in `PatchCoordinator::interrupted`, only the running call writes the
    /// journal.
    pub fn interrupted(&self, reason: &str) {
        self.interruption
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert_with(|| reason.to_owned());
        self.cancel();
    }

    pub fn pending_recovery_result(&self) -> Option<Value> {
        let active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        let journal = FirstSetupJournal::load(active.as_deref()?).ok()?;
        if finished(&journal) {
            return None;
        }
        let interruption = self
            .interruption
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let error = journal.snapshot()["last_error"]
            .as_str()
            .map(str::to_owned)
            .or(interruption)
            .unwrap_or_else(|| "Recover or finish game setup".to_owned());
        Some(json!({
            "status": "recovery_required", "action": "first_setup", "setup": journal.id(),
            "translation_started": false, "error": error,
        }))
    }

    fn report(&self, line: &str) {
        (self.host.report)(line);
    }

    fn track(&self, journal: &FirstSetupJournal) {
        *self.active.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(journal.directory().to_path_buf());
    }

    fn exclusive<T>(&self, action: impl FnOnce() -> Outcome<T>) -> Outcome<T> {
        self.host.runs.coordinator(|| {
            let sessions = self.host.files_dir.join("sessions");
            let pending = SessionJournal::pending(&sessions)?;
            Ok(require(
                pending.is_empty(),
                "Recover the interrupted translation before first setup",
            )
            .and_then(|()| action()))
        })?
    }

    fn not_cancelled(&self, message: &str) -> Outcome<()> {
        require(!self.cancelled.load(Ordering::SeqCst), message)
    }

    /// Before the removal intent, a Stop on the parent run or a cancel ends setup with nothing removed.
    fn proceed(&self, parent: Option<&str>) -> Outcome<()> {
        self.not_cancelled(CANCELLED)?;
        if let Some(id) = parent {
            require(self.host.runs.load(id)?.may_continue(), CANCELLED)?;
        }
        Ok(())
    }

    fn recovery_file(&self, expected: &ApkIdentity) -> Outcome<PathBuf> {
        expected.require_recovery()?;
        let saved = self
            .recovery
            .verify(&expected.sha256, |path| self.host.platform.read_apk(path))?;
        require(saved == *expected, "First setup recovery identity changed")?;
        Ok(self.recovery.normal_path(&expected.sha256)?)
    }

    fn require_space(&self, phase: &str, bytes: u64) -> Outcome<()> {
        require_available_with(
            || self.host.platform.usable_bytes(),
            phase,
            &[bytes as i64],
            None::<fn()>,
        )?;
        Ok(())
    }

    fn verify_installed(&self, expected: &ApkIdentity) -> Outcome<()> {
        verify_installed(self.host.worker, self.host.metadata, expected)?;
        if !expected.debuggable && expected.certificate_sha256 != GAME_SIGNER_CERTIFICATE_SHA256 {
            self.host
                .worker
                .validate_first_setup_source(&expected.sha256)?;
        }
        Ok(())
    }

    fn uninstall(&self, source: &ApkIdentity) -> Outcome<()> {
        require(
            !source.debuggable && source.certificate_sha256 != GAME_SIGNER_CERTIFICATE_SHA256,
            "Only an unconverted normal game can enter first setup",
        )?;
        self.verify_installed(source)?;
        self.host
            .worker
            .remove_game_for_first_setup(&source.sha256)?;
        Ok(())
    }

    /// Remove the official app and install the verified normal one.
    ///
    /// `request` is the one-use data-loss consent; `parent` the saved Translate it was given under.
    /// Once the old app is being removed, Stop waits for the verified normal install.
    pub fn run(
        &self,
        prepared: &PreparedPreparation,
        engine_id: &str,
        request: &str,
        parent: Option<&str>,
    ) -> Outcome<Value> {
        self.exclusive(|| {
            let files_dir = &self.host.files_dir;
            EmergencyRestoreStore::new(files_dir.clone()).require_resolved()?;
            require(
                self.requests.parent(request)?.as_deref() == parent,
                "Setup consent differs from the saved Start",
            )?;
            self.proceed(parent)?;
            require(
                FirstSetupJournal::pending(files_dir)?.is_empty(),
                "Recover the unfinished first setup",
            )?;
            let normal_file = self.recovery_file(&prepared.normal)?;
            self.require_space("First setup installer", prepared.normal.bytes)?;
            self.verify_installed(&prepared.source)?;
            self.proceed(parent)?;
            self.requests.begin(request, prepared)?;
            let parent_folder = files_dir.join("first-setups");
            durable_files::create_directories(&parent_folder)?;
            let mut journal = FirstSetupJournal::create(
                &parent_folder,
                &prepared.id,
                &prepared.source,
                &prepared.normal,
                &prepared.access,
                engine_id,
                true,
                Some(request),
                parent,
            )?;
            self.track(&journal);
            let Err(error) = self.replace(&mut journal, &normal_file, parent) else {
                return Ok(journal.result()?);
            };
            let message = error.message();
            let _ = journal.interrupted(&message);
            // Reload the saved intent: a failed journal write must not authorize a new change.
            let recovered = FirstSetupJournal::load(journal.directory())
                .map_err(Into::into)
                .and_then(|mut saved| {
                    self.report("Checking and restoring the game app after a setup error");
                    self.recover_journal(&mut saved)
                });
            match recovered {
                Ok(mut result) => {
                    result["automatic_recovery"] = true.into();
                    result["warning"] = clipped(&message).into();
                    Ok(result)
                }
                Err(recovery) => {
                    if let Ok(mut saved) = FirstSetupJournal::load(journal.directory()) {
                        let _ = saved.interrupted(&clipped(&format!(
                            "{message}; recovery stopped: {recovery}"
                        )));
                    }
                    Err(error)
                }
            }
        })
    }

    fn replace(
        &self,
        journal: &mut FirstSetupJournal,
        normal_file: &Path,
        parent: Option<&str>,
    ) -> Outcome<()> {
        self.host.worker.force_stop_game()?;
        self.proceed(parent)?;
        journal.before_uninstall()?;
        self.report("Removing the old game app and its local data");
        self.uninstall(&journal.source())?;
        require(
            self.host.worker.first_setup_game_absent()?,
            "Old game app remains installed; normal install refused",
        )?;
        self.install(journal, normal_file)
    }

    fn install(&self, journal: &mut FirstSetupJournal, normal_file: &Path) -> Outcome<()> {
        let normal = journal.normal();
        journal.before_install()?;
        self.report("Installing the verified normal game app");
        normal.require_recovery()?;
        require(
            self.host.platform.read_apk(normal_file)? == normal,
            "First setup recovery APK changed before installation",
        )?;
        self.host
            .worker
            .install_first_setup_game(normal_file, normal.bytes)?;
        self.verify_installed(&normal)?;
        journal.normal_installed(&normal)?;
        // The official app is gone. Its saved copy would only crowd out the game's downloads.
        let _ = self
            .host
            .platform
            .release_unneeded(&normal, None, &mut |line| self.report(line));
        self.report("Open the game, finish its downloads, then close it before translation");
        Ok(())
    }

    fn load(&self, id: &str) -> Outcome<FirstSetupJournal> {
        require(is_valid_uuid(id), "Invalid setup")?;
        let journal = FirstSetupJournal::load(&self.host.files_dir.join("first-setups").join(id))?;
        self.track(&journal);
        Ok(journal)
    }

    /// Recover the installation only, even after a saved Stop. An original still present after an
    /// uncertain removal cancels this attempt; another setup needs fresh consent.
    pub fn recover(&self, id: &str) -> Outcome<Value> {
        self.exclusive(|| {
            let mut journal = self.load(id)?;
            require(!finished(&journal), "First setup is already finished")?;
            let result = self.recover_journal(&mut journal);
            if let Err(error) = &result {
                let _ = journal.interrupted(&error.message());
            }
            result
        })
    }

    fn recover_journal(&self, journal: &mut FirstSetupJournal) -> Outcome<Value> {
        let normal = journal.normal();
        let normal_file = self.recovery_file(&normal)?;
        if self.host.worker.first_setup_game_absent()? {
            require(
                matches!(
                    journal.phase(),
                    FirstSetupPhase::UninstallIntent | FirstSetupPhase::InstallIntent
                ),
                "Missing game app has no matching first setup install intent",
            )?;
            self.require_space("First setup recovery installer", normal.bytes)?;
            self.install(journal, &normal_file)?;
            return Ok(journal.result()?);
        }
        // A lost reply may mean the normal install already landed. Another app is never removed here.
        let source = journal.source();
        if matches!(
            journal.phase(),
            FirstSetupPhase::Prepared | FirstSetupPhase::UninstallIntent
        ) && self.verify_installed(&source).is_ok()
        {
            journal.cancel_with_original(&source)?;
            return Ok(journal.result()?);
        }
        self.verify_installed(&normal)?;
        require(
            journal.phase() != FirstSetupPhase::Prepared,
            "First setup has no uninstall intent",
        )?;
        journal.normal_installed(&normal)?;
        Ok(journal.result()?)
    }

    /// The player finished the fresh game's downloads and closed it.
    pub fn finish_update(&self, id: &str, confirmed: bool) -> Outcome<Value> {
        const CANCELLED: &str = "Setup confirmation cancelled";
        self.exclusive(|| {
            require(
                confirmed,
                "Finish every in-game update and close the game first",
            )?;
            self.not_cancelled(CANCELLED)?;
            let mut journal = self.load(id)?;
            require(
                journal.phase() == FirstSetupPhase::WaitingForGameUpdate,
                "First setup is not waiting for the game's update",
            )?;
            let normal = journal.normal();
            self.recovery_file(&normal)?;
            self.verify_installed(&normal)?;
            self.not_cancelled(CANCELLED)?;
            self.host.worker.force_stop_game()?;
            journal.update_finished(true, &normal)?;
            Ok(journal.result()?)
        })
    }
}
