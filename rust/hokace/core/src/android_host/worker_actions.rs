//! One worker request to its saved result (port of the action switch in `PatchWorkerService.kt`).
//!
//! [`super::worker_service`] checks the request, connects the provider and saves the record.

use serde_json::{Value, json};

use super::{
    engine::{CoordinatorError, CoordinatorPlatform, Outcome, require},
    first_setup_coordinator::FirstSetupCoordinator,
    patch_coordinator::PatchCoordinator,
    preparation::ApkPreparation,
    s2_update::S2Update,
    worker_status::SOURCE_DOWNLOADS,
};
use crate::android_stores::{
    ApkIdentity, EmergencyRestoreStatus, EmergencyRestoreStore, FirstSetupJournal,
    FirstSetupRequestStore, PatchRequestStore, Run, RunStore, SessionJournal, ShellProvider,
    StoreError, Target,
};

const STOPPED_UNEXPECTEDLY: &str = "The operation stopped unexpectedly. Keep the game closed, check the \
     provider, then retry verification or recovery.";

/// What the service was asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerAction {
    /// Prepare the game app for a saved Start and, unless first setup must ask, bind the prepared files
    /// to the run.
    Prepare {
        run: String,
    },
    /// Translate or Switch, for the saved Start `request`.
    Patch {
        request: String,
    },
    Remove {
        request: String,
    },
    Recover {
        session: String,
    },
    FirstSetup {
        request: String,
    },
    SetupRecover {
        setup: String,
    },
    SetupUpdate {
        setup: String,
        confirmed: bool,
    },
    /// Check the normal APK, and resolve the emergency restore `emergency` when there is one.
    Verify {
        normal: String,
        emergency: Option<String>,
    },
    FreeSpace {
        remove_saved_apks: bool,
    },
}

impl WorkerAction {
    /// The action's name in the saved worker record.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Prepare { .. } => "prepare",
            Self::Patch { .. } => "patch",
            Self::Remove { .. } => "remove",
            Self::Recover { .. } => "recover",
            Self::FirstSetup { .. } => "first_setup",
            Self::SetupRecover { .. } => "setup_recover",
            Self::SetupUpdate { .. } => "setup_update",
            Self::Verify { .. } => "verify",
            Self::FreeSpace { .. } => "free_space",
        }
    }

    /// Whether the action is new work, which a Stop in flight refuses. Recovery and checks go on.
    pub fn is_new_work(&self) -> bool {
        matches!(
            self,
            Self::Prepare { .. }
                | Self::Patch { .. }
                | Self::Remove { .. }
                | Self::FirstSetup { .. }
                | Self::SetupUpdate { .. }
        )
    }
}

impl WorkerAction {
    /// Read a request as [`Self::to_json`] writes it. `None` for anything else.
    pub fn from_json(value: &Value) -> Option<Self> {
        let text = |key: &str| value[key].as_str().map(str::to_owned);
        let flag = |key: &str| value[key].as_bool().unwrap_or(false);
        Some(match value["action"].as_str()? {
            "prepare" => Self::Prepare { run: text("run")? },
            "patch" => Self::Patch {
                request: text("request")?,
            },
            "remove" => Self::Remove {
                request: text("request")?,
            },
            "recover" => Self::Recover {
                session: text("session")?,
            },
            "first_setup" => Self::FirstSetup {
                request: text("request")?,
            },
            "setup_recover" => Self::SetupRecover {
                setup: text("setup")?,
            },
            "setup_update" => Self::SetupUpdate {
                setup: text("setup")?,
                confirmed: flag("confirmed"),
            },
            "verify" => Self::Verify {
                normal: text("normal")?,
                emergency: text("emergency"),
            },
            "free_space" => Self::FreeSpace {
                remove_saved_apks: flag("remove_saved_apks"),
            },
            _ => return None,
        })
    }

    /// The request with the same names as the Kotlin service's intent extras.
    pub fn to_json(&self) -> Value {
        let mut value = match self {
            Self::Prepare { run } => json!({"run": run}),
            Self::Patch { request } | Self::Remove { request } | Self::FirstSetup { request } => {
                json!({"request": request})
            }
            Self::Recover { session } => json!({"session": session}),
            Self::SetupRecover { setup } => json!({"setup": setup}),
            Self::SetupUpdate { setup, confirmed } => {
                json!({"setup": setup, "confirmed": confirmed})
            }
            Self::Verify { normal, emergency } => {
                json!({"normal": normal, "emergency": emergency})
            }
            Self::FreeSpace { remove_saved_apks } => {
                json!({"remove_saved_apks": remove_saved_apks})
            }
        };
        value["action"] = self.name().into();
        value
    }
}

/// The coordinators and stores one worker connection runs its action through.
pub struct WorkerActions<'a> {
    pub files_dir: &'a std::path::Path,
    pub runs: &'a RunStore,
    pub target: &'a Target,
    pub provider: ShellProvider,
    /// The saved Start the action belongs to.
    pub run_id: Option<&'a str>,
    pub s2_release: &'a ApkIdentity,
    pub platform: &'a dyn CoordinatorPlatform,
    pub patch: &'a PatchCoordinator<'a>,
    pub setup: &'a FirstSetupCoordinator<'a>,
    pub preparation: &'a ApkPreparation<'a>,
    pub report: &'a (dyn Fn(&str) + Sync),
}

impl WorkerActions<'_> {
    /// Run `action` and return the record the service saves. A failure is a record too.
    pub fn run(&self, action: &WorkerAction) -> Value {
        self.execute(action)
            .unwrap_or_else(|error| self.failure(action, &error))
    }

    /// Prepare the game app for the saved Start `id`, with the coordinator lock held.
    fn prepare(&self, id: &str) -> Outcome<Value> {
        let run = self.runs.load(id)?;
        RunStore::require_target(&run, self.target)?;
        require(
            run.may_continue() && run.provider == self.provider,
            "Preparation authorization is stopped",
        )?;
        let proceed = || {
            require(
                !self.preparation.is_cancelled() && self.runs.load(id)?.may_continue(),
                "Preparation cancelled",
            )
        };
        let root = self.provider == ShellProvider::Root;
        let s2 = S2Update::new(self.preparation, self.s2_release, self.target);
        if !root && s2.wait_for_downloads(&run, &proceed)? {
            return Ok(json!({
                "status": "waiting", "action": "prepare", "reason": SOURCE_DOWNLOADS,
            }));
        }
        self.runs.begin_attempt(id, self.target, "preparation")?;
        let requests = PatchRequestStore::new(self.files_dir.to_path_buf())?;
        // A Stop during the last step must read as a cancellation, not as a refused binding.
        let (preparation, normal, binding) = if root {
            let prepared = self.preparation.prepare_root(&proceed)?;
            proceed()?;
            let load = |id: &str| self.platform.load_root(id);
            let binding = requests.authorize_root_binding(self.provider, &prepared, load)?;
            let name = prepared.directory.file_name().unwrap_or_default();
            let name = name.to_string_lossy().into_owned();
            (name, prepared.installed.sha256, Some(binding))
        } else {
            let prepared = self.preparation.prepare(&proceed)?;
            proceed()?;
            let binding = if prepared.requires_signature_conversion() {
                None
            } else {
                let load = |id: &str| self.platform.load_prepared(id);
                Some(requests.authorize_binding(self.provider, &prepared, load)?)
            };
            (prepared.id, prepared.normal.sha256, binding)
        };
        let conversion = binding.is_none();
        if let Some(binding) = binding {
            self.runs.bind(id, self.target, binding.to_json())?;
        }
        Ok(json!({
            "status": "prepared", "action": "prepare", "preparation": preparation, "root": root,
            "normal": normal, "requires_signature_conversion": conversion,
        }))
    }

    fn execute(&self, action: &WorkerAction) -> Outcome<Value> {
        match action {
            WorkerAction::Prepare { run } => self.runs.coordinator(|| Ok(self.prepare(run)))?,
            WorkerAction::Patch { request } => {
                self.patch.dispatch(request, "translate", self.provider)
            }
            WorkerAction::Remove { request } => {
                self.patch.dispatch(request, "remove", self.provider)
            }
            WorkerAction::Recover { session } => self
                .patch
                .recover(session, self.provider == ShellProvider::Root),
            WorkerAction::FirstSetup { request } => {
                let requests = FirstSetupRequestStore::new(self.files_dir.to_path_buf());
                let parent = requests.parent(request)?;
                require(
                    parent.as_deref() == self.run_id,
                    "Setup consent differs from the saved Start",
                )?;
                if let Some(parent) = &parent {
                    // The setup is its parent's logical operation, saved before it starts.
                    self.runs
                        .begin_attempt(parent, self.target, "first_setup")?;
                }
                let prepared = requests.claim(
                    request,
                    |files_dir| {
                        if SessionJournal::pending(&files_dir.join("sessions"))?.is_empty()
                            && FirstSetupJournal::pending(files_dir)?.is_empty()
                        {
                            return Ok(());
                        }
                        Err(StoreError::Conflict(
                            "Recover unfinished work before first setup".to_owned(),
                        ))
                    },
                    |id| self.platform.load_prepared(id),
                )?;
                let engine = self.platform.engine()?;
                let engine_id = engine.file_name().unwrap_or_default().to_string_lossy();
                self.setup
                    .run(&prepared, &engine_id, request, parent.as_deref())
            }
            WorkerAction::SetupRecover { setup } => self.setup.recover(setup),
            WorkerAction::SetupUpdate { setup, confirmed } => {
                self.setup.finish_update(setup, *confirmed)
            }
            WorkerAction::Verify { normal, emergency } => {
                (self.report)("Checking the installed normal game app");
                match emergency {
                    None => self.patch.verify_recovery_installed(normal)?,
                    Some(id) => {
                        EmergencyRestoreStore::new(self.files_dir.to_path_buf()).verify(
                            id,
                            normal,
                            |normal| {
                                self.patch
                                    .verify_recovery_installed(normal)
                                    .map_err(|error| StoreError::Conflict(error.message()))
                            },
                        )?;
                    }
                }
                Ok(json!({"status": "verified", "action": "verify"}))
            }
            WorkerAction::FreeSpace { remove_saved_apks } => self
                .patch
                .free_space_for(*remove_saved_apks, self.provider == ShellProvider::Root),
        }
    }

    /// The saved failure: unfinished game changes come first, then a measured storage wait.
    pub(super) fn failure(&self, action: &WorkerAction, error: &CoordinatorError) -> Value {
        let pending = self
            .setup
            .pending_recovery_result()
            .or_else(|| self.patch.pending_recovery_result());
        let unfinished = pending.is_some();
        // A cancelled preparation changed nothing. A lost provider is then the cause worth showing.
        let cancelled =
            matches!(action, WorkerAction::Prepare { .. }) && self.preparation.is_cancelled();
        let lost = self.preparation.lost().filter(|_| cancelled);
        let message = match lost.unwrap_or_else(|| error.message()) {
            message if message.trim().is_empty() => STOPPED_UNEXPECTEDLY.to_owned(),
            message => message,
        };
        let mut result = pending.unwrap_or_else(|| {
            json!({
                "status": if cancelled { "cancelled" } else { "error" },
                "action": action.name(), "error": message, "error_type": error.class(),
            })
        });
        if let (CoordinatorError::Shortage(shortage), Some(id)) = (error, self.run_id)
            && self.runs.load(id).as_ref().is_ok_and(Run::may_continue)
            && self.runs.wait_for(id, self.target, Some("storage")).is_ok()
        {
            let unresolved = unfinished || self.unresolved().unwrap_or(true);
            for (key, value) in shortage
                .result(unresolved)
                .as_object()
                .into_iter()
                .flatten()
            {
                result[key] = value.clone();
            }
            if cancelled {
                result["status"] = "cancelled".into();
            }
        }
        result
    }

    fn unresolved(&self) -> Outcome<bool> {
        let emergency = EmergencyRestoreStore::new(self.files_dir.to_path_buf()).snapshot()?;
        Ok(
            !SessionJournal::pending(&self.files_dir.join("sessions"))?.is_empty()
                || !FirstSetupJournal::pending(self.files_dir)?.is_empty()
                || emergency.is_some_and(|saved| {
                    saved.status == EmergencyRestoreStatus::VerificationPending
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_request_survives_its_json() {
        let id = || "680cc2db-e27e-4de1-9bda-41ff744147f0".to_owned();
        for action in [
            WorkerAction::Prepare { run: id() },
            WorkerAction::Patch { request: id() },
            WorkerAction::Remove { request: id() },
            WorkerAction::Recover { session: id() },
            WorkerAction::FirstSetup { request: id() },
            WorkerAction::SetupRecover { setup: id() },
            WorkerAction::SetupUpdate {
                setup: id(),
                confirmed: true,
            },
            WorkerAction::Verify {
                normal: "a".repeat(64),
                emergency: None,
            },
            WorkerAction::FreeSpace {
                remove_saved_apks: true,
            },
        ] {
            assert_eq!(WorkerAction::from_json(&action.to_json()), Some(action));
        }
        assert_eq!(WorkerAction::from_json(&json!({"action": "patch"})), None);
        assert_eq!(WorkerAction::from_json(&json!({"action": "erase"})), None);
    }
}
