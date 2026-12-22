//! What the app does next, from Start to the last result (port of `AutomaticFlow.kt`).
//!
//! Only Start, Try again and Stop arm the flow: opening the app never starts game changes. Each call
//! returns one [`FlowStep`] for the app to carry out. The app keeps the words, the dialogs, the
//! provider's own setup and the timer that calls [`AutomaticFlow::advance`].

use std::path::PathBuf;

use serde_json::{Value, json};

pub use super::route::redownload_waits;
use super::{
    engine::{CoordinatorPlatform, Outcome, require},
    route::{
        self, RouteDecision, RouteRun, RouteSetup, RouteStep, allowed_while_stopping,
        read_worker_state,
    },
    worker_actions::WorkerAction,
};
use crate::android_stores::{
    EmergencyRestoreStatus, EmergencyRestoreStore, FirstSetupJournal, FirstSetupPhase,
    FirstSetupRequestStore, PatchRequestStore, PristineDeltaStore, Run, RunStore,
    SessionJournal, ShellProvider, StoreError, Target, durable_files,
};

const CHOICES_CHANGED: &str = "Stop or finish the saved action before changing choices";
const STORAGE_POLL_MS: u64 = 5_000;
const START_TIMEOUT_MS: u64 = 30_000;
const STOP_SAVE_ATTEMPTS: usize = 5;

/// Whether the provider can run a worker now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderState {
    Ready,
    /// Shizuku is not running. The app opens it, and the flow goes on once it runs.
    Starting,
    /// It cannot run now. A saved action waits for it; a new one ends.
    Unavailable,
}

impl ProviderState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Starting => "starting",
            Self::Unavailable => "unavailable",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "ready" => Some(Self::Ready),
            "starting" => Some(Self::Starting),
            "unavailable" => Some(Self::Unavailable),
            _ => None,
        }
    }
}

/// What the player chose before Start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choices {
    pub language: String,
    pub provider: ShellProvider,
}

/// Start `action` in the worker, and save `flow` in its record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerRequest {
    pub action: WorkerAction,
    pub flow: String,
}

impl WorkerRequest {
    /// Serializes as [`WorkerAction::to_json`] with its `flow` token, ready for
    /// `RustWorkerBridge.runWorker`.
    pub fn to_json(&self) -> Value {
        let mut value = self.action.to_json();
        value["flow"] = self.flow.clone().into();
        value
    }
}

/// Why the flow ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlowEnd {
    /// The saved result card says everything.
    Result,
    /// The action now waits for the player or for free space.
    Waiting,
    StoppedSafely,
    StopNotClosed,
    NothingLeftToRecover,
    /// The official game was never translated.
    NothingToRemove,
    /// Re-download and first setup continue only under their own consent.
    NeedsOwnConfirmation,
    /// More than one unfinished run: the player picks one.
    SeveralRuns,
    ProviderUnavailable,
    ProviderLost(Value),
    CouldNotStart,
    Interrupted,
    UnreadableProgress,
    Failed(Value),
}

impl FlowEnd {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Result => "result",
            Self::Waiting => "waiting",
            Self::StoppedSafely => "stopped_safely",
            Self::StopNotClosed => "stop_not_closed",
            Self::NothingLeftToRecover => "nothing_left_to_recover",
            Self::NothingToRemove => "nothing_to_remove",
            Self::NeedsOwnConfirmation => "needs_own_confirmation",
            Self::SeveralRuns => "several_runs",
            Self::ProviderUnavailable => "provider_unavailable",
            Self::ProviderLost(_) => "provider_lost",
            Self::CouldNotStart => "could_not_start",
            Self::Interrupted => "interrupted",
            Self::UnreadableProgress => "unreadable_progress",
            Self::Failed(_) => "failed",
        }
    }
}

/// The app's next step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlowStep {
    /// Nothing to do. Call again on the next tick.
    Wait,
    Start(WorkerRequest),
    /// Wait for the provider.
    AwaitProvider(ProviderState),
    /// Ask whether the fresh game finished its downloads.
    ConfirmSetupUpdate {
        setup: String,
    },
    /// Ask for the data-loss consent on this preparation.
    ConfirmFirstSetup {
        preparation: String,
        run: String,
    },
    End(FlowEnd),
}

impl FlowStep {
    /// Tagged JSON representation for Android / Flutter bridge callers.
    pub fn to_json(&self) -> Value {
        match self {
            Self::Wait => json!({"step": "wait"}),
            Self::Start(request) => json!({
                "step": "start",
                "request": request.to_json(),
            }),
            Self::AwaitProvider(state) => json!({
                "step": "await_provider",
                "provider_state": state.as_str(),
            }),
            Self::ConfirmSetupUpdate { setup } => json!({
                "step": "confirm_setup_update",
                "setup": setup,
            }),
            Self::ConfirmFirstSetup { preparation, run } => json!({
                "step": "confirm_first_setup",
                "preparation": preparation,
                "run": run,
            }),
            Self::End(end) => {
                let mut value = json!({
                    "step": "end",
                    "end": end.name(),
                });
                match end {
                    FlowEnd::ProviderLost(record) | FlowEnd::Failed(record) => {
                        value["record"] = record.clone();
                    }
                    _ => {}
                }
                value
            }
        }
    }
}

/// What the app sees at one moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    pub provider: ProviderState,
    /// Whether the worker service is at work in this process.
    pub worker_running: bool,
    /// A clock that does not go back while the phone is on.
    pub elapsed_ms: u64,
}

impl Moment {
    pub fn from_json(value: &Value) -> Option<Self> {
        Some(Self {
            provider: ProviderState::from_key(value["provider"].as_str()?)?,
            worker_running: value["worker_running"].as_bool()?,
            elapsed_ms: value["elapsed_ms"].as_u64()?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Awaiting {
    flow: String,
    since_ms: u64,
}

/// Owned, `Send + Sync` state of [`AutomaticFlow`] kept between bridge calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowState {
    choices: Choices,
    automatic: bool,
    removing: bool,
    stopping: bool,
    recovery_only: bool,
    waiting_for_provider: bool,
    waiting_for_downloads: bool,
    awaiting: Option<Awaiting>,
    next_storage_check_ms: u64,
}

impl Default for FlowState {
    fn default() -> Self {
        Self {
            choices: Choices {
                language: "en".to_owned(),
                provider: ShellProvider::Shizuku,
            },
            automatic: false,
            removing: false,
            stopping: false,
            recovery_only: false,
            waiting_for_provider: false,
            waiting_for_downloads: false,
            awaiting: None,
            next_storage_check_ms: 0,
        }
    }
}

pub struct AutomaticFlow<'a> {
    files_dir: PathBuf,
    runs: RunStore,
    platform: &'a dyn CoordinatorPlatform,
    target: Target,
    choices: Choices,
    automatic: bool,
    removing: bool,
    stopping: bool,
    recovery_only: bool,
    waiting_for_provider: bool,
    waiting_for_downloads: bool,
    awaiting: Option<Awaiting>,
    next_storage_check_ms: u64,
}

/// The saved class of a failed result. A provider loss is charged to the operation it cut short.
pub fn failure_class(result: &Value) -> &'static str {
    let error = result["error"].as_str().unwrap_or_default().to_lowercase();
    if error.contains("disconnected") {
        return "provider_lost";
    }
    match result["status"].as_str() {
        Some("running") => "interrupted",
        Some("recovery_required") => "recovery_required",
        Some("cancelled") => "cancelled",
        _ => "error",
    }
}

fn saved_id(result: &Value, key: &str) -> Outcome<String> {
    let id = result[key].as_str().unwrap_or_default();
    require(!id.is_empty(), "The saved progress is incomplete")?;
    Ok(id.to_owned())
}

impl<'a> AutomaticFlow<'a> {
    pub fn new(
        files_dir: PathBuf,
        runs: RunStore,
        platform: &'a dyn CoordinatorPlatform,
        choices: Choices,
    ) -> Outcome<Self> {
        Self::from_state(
            files_dir,
            runs,
            platform,
            FlowState {
                choices,
                ..FlowState::default()
            },
        )
    }

    pub fn from_state(
        files_dir: PathBuf,
        runs: RunStore,
        platform: &'a dyn CoordinatorPlatform,
        state: FlowState,
    ) -> Outcome<Self> {
        Ok(Self {
            target: platform.local_target()?,
            files_dir,
            runs,
            platform,
            choices: state.choices,
            automatic: state.automatic,
            removing: state.removing,
            stopping: state.stopping,
            recovery_only: state.recovery_only,
            waiting_for_provider: state.waiting_for_provider,
            waiting_for_downloads: state.waiting_for_downloads,
            awaiting: state.awaiting,
            next_storage_check_ms: state.next_storage_check_ms,
        })
    }

    pub fn into_state(self) -> FlowState {
        FlowState {
            choices: self.choices,
            automatic: self.automatic,
            removing: self.removing,
            stopping: self.stopping,
            recovery_only: self.recovery_only,
            waiting_for_provider: self.waiting_for_provider,
            waiting_for_downloads: self.waiting_for_downloads,
            awaiting: self.awaiting,
            next_storage_check_ms: self.next_storage_check_ms,
        }
    }

    /// Whether the flow drives the app now.
    pub fn active(&self) -> bool {
        self.automatic
    }

    pub fn stopping(&self) -> bool {
        self.stopping
    }

    /// New choices for the next Start. A saved action keeps its own.
    pub fn choose(&mut self, choices: Choices) {
        self.choices = choices;
    }

    /// End the flow: the player cancelled a dialog, or the work is over.
    pub fn end(&mut self) {
        self.automatic = false;
        self.removing = false;
        self.stopping = false;
        self.recovery_only = false;
        self.waiting_for_provider = false;
        self.waiting_for_downloads = false;
        self.awaiting = None;
    }

    fn finish(&mut self, end: FlowEnd) -> FlowStep {
        self.end();
        FlowStep::End(end)
    }

    /// The terminal record of the awaiting worker once it stopped running.
    fn finished_awaiting(&self, worker_running: bool) -> Option<Value> {
        let awaiting = self.awaiting.as_ref()?;
        if worker_running {
            return None;
        }
        let result = read_worker_state(&self.files_dir).ok().flatten()?;
        route::finished(Some(&result), Some(&awaiting.flow), false).then_some(result)
    }

    fn saved_run(&self) -> Result<Option<Run>, StoreError> {
        let mut pending = self.runs.pending()?;
        Ok(if pending.len() == 1 {
            pending.pop()
        } else {
            None
        })
    }

    /// The saved action's own provider while one is open, otherwise the chosen one.
    fn provider(&self) -> Result<ShellProvider, StoreError> {
        let saved = self.saved_run()?;
        Ok(saved.map_or(self.choices.provider, |run| run.provider))
    }

    /// Start, Switch or Try again.
    pub fn start(&mut self, now: Moment) -> Outcome<FlowStep> {
        self.begin(now, true)
    }

    /// Remove the translation.
    pub fn remove(&mut self, now: Moment) -> Outcome<FlowStep> {
        if !self.automatic {
            self.removing = true;
        }
        self.begin(now, true)
    }

    /// Recovery's own button. It never turns into a fresh patch.
    pub fn recover(&mut self, now: Moment) -> Outcome<FlowStep> {
        if !self.automatic {
            self.recovery_only = true;
            if let Some(run) = self.saved_run()? {
                self.stopping = run.stop_requested;
                self.removing = run.action == "remove";
            }
        }
        self.begin(now, true)
    }

    /// `explicit` is a tap: it re-arms the saved action's automatic retries, never Stop or a consent.
    fn begin(&mut self, now: Moment, explicit: bool) -> Outcome<FlowStep> {
        if now.worker_running || self.awaiting.is_some() {
            return Ok(FlowStep::Wait);
        }
        let saved = self.saved_run()?;
        if explicit && let Some(run) = &saved {
            // A retry that cannot be re-armed still continues within its remaining budget.
            let _ = if run.may_continue() && !self.stopping {
                self.runs.rearm(&run.id, &self.target)
            } else {
                self.runs.rearm_safety(&run.id, &self.target)
            };
        }
        self.automatic = true;
        match now.provider {
            ProviderState::Ready => self.route(now),
            ProviderState::Starting => {
                self.waiting_for_provider = true;
                Ok(FlowStep::AwaitProvider(now.provider))
            }
            // The saved provider is never swapped for another: wait for it.
            ProviderState::Unavailable if saved.is_some() => Ok(self.wait_for_provider(now)),
            ProviderState::Unavailable => Ok(self.finish(FlowEnd::ProviderUnavailable)),
        }
    }

    /// Stop safely. It is saved first; the worker then stops at its next safe boundary. Without a
    /// worker the flow only restores consistency and closes the stopped record.
    ///
    /// The second value is whether the Stop was saved. The app cancels a running worker either way.
    pub fn stop(&mut self, now: Moment) -> Outcome<(FlowStep, bool)> {
        if self.stopping {
            if let Some(result) = self.finished_awaiting(now.worker_running) {
                self.awaiting = None;
                return Ok((self.continue_stop(result, now)?, true));
            }
            return Ok((FlowStep::Wait, true));
        }
        let run = self.saved_run()?;
        let saved = run.as_ref().is_none_or(|run| {
            (0..STOP_SAVE_ATTEMPTS).any(|_| self.runs.stop(&run.id, &self.target).is_ok())
        });
        if run.is_none() && !now.worker_running && self.awaiting.is_none() {
            return Ok((self.finish(FlowEnd::Result), saved));
        }
        self.waiting_for_provider = false;
        self.waiting_for_downloads = false;
        self.stopping = true;
        self.automatic = true;
        if now.worker_running {
            return Ok((FlowStep::Wait, saved));
        }
        if self.awaiting.is_some() {
            if let Some(result) = self.finished_awaiting(false) {
                self.awaiting = None;
                return Ok((self.continue_stop(result, now)?, saved));
            }
            return Ok((FlowStep::Wait, saved));
        }
        Ok((self.route(now)?, saved))
    }

    fn decide(&self) -> Result<(RouteDecision, Option<String>), StoreError> {
        let emergency = EmergencyRestoreStore::new(self.files_dir.clone())
            .snapshot()?
            .filter(|saved| saved.status == EmergencyRestoreStatus::VerificationPending);
        let patches: Vec<_> = SessionJournal::pending(&self.files_dir.join("sessions"))?
            .iter()
            .map(|journal| journal.id().to_owned())
            .collect();
        let setups: Vec<_> = FirstSetupJournal::pending(&self.files_dir)?
            .iter()
            .map(|journal| RouteSetup {
                id: journal.id().to_owned(),
                waiting_for_downloads: journal.phase() == FirstSetupPhase::WaitingForGameUpdate,
            })
            .collect();
        let runs: Vec<_> = self
            .runs
            .pending()?
            .into_iter()
            .map(|run| RouteRun {
                may_continue: run.may_continue(),
                redownload_waits: redownload_waits(&run),
                id: run.id,
                lifecycle: run.lifecycle,
                session_id: run.session_id,
            })
            .collect();
        let decision = route::choose(
            emergency.as_ref().map(|saved| saved.id.as_str()),
            &patches,
            &setups,
            &runs,
        );
        Ok((decision, emergency.map(|saved| saved.normal)))
    }

    /// Close the stopped record. Routing was only a snapshot, so safety and Stop are read again under
    /// the coordinator lock.
    fn resolve_stopped(&self, decision: &RouteDecision) -> Result<(), StoreError> {
        self.runs.coordinator(|| {
            if self.decide()?.0 != *decision {
                return Err(StoreError::Conflict(
                    "Stopped action now needs recovery attention".to_owned(),
                ));
            }
            let id = decision.id.as_deref().unwrap_or_default();
            self.runs.resolve(id, &self.target, false, true).map(drop)
        })
    }

    fn route(&mut self, now: Moment) -> Outcome<FlowStep> {
        if !self.automatic || self.awaiting.is_some() || now.worker_running {
            return Ok(FlowStep::Wait);
        }
        if now.provider == ProviderState::Starting {
            self.waiting_for_provider = true;
            return Ok(FlowStep::AwaitProvider(now.provider));
        }
        self.waiting_for_provider = false;
        let (decision, normal) = self.decide()?;
        // After Stop: safety recovery and closing the record only.
        if self.stopping && !allowed_while_stopping(decision.step) {
            return Ok(self.finish(FlowEnd::StoppedSafely));
        }
        let Some(id) = decision.id.clone() else {
            return match decision.step {
                RouteStep::Prepare if self.recovery_only => {
                    Ok(self.finish(FlowEnd::NothingLeftToRecover))
                }
                RouteStep::Prepare => self.prepare(None, now),
                _ => Ok(self.finish(FlowEnd::SeveralRuns)),
            };
        };
        match decision.step {
            RouteStep::Verify => self.launch(
                WorkerAction::Verify {
                    normal: normal.unwrap_or_default(),
                    emergency: Some(id),
                },
                now,
            ),
            RouteStep::RecoverPatch => self.launch(WorkerAction::Recover { session: id }, now),
            RouteStep::RecoverSetup => self.launch(WorkerAction::SetupRecover { setup: id }, now),
            RouteStep::WaitForDownloads => Ok(FlowStep::ConfirmSetupUpdate { setup: id }),
            RouteStep::Prepare => self.prepare(Some(&id), now),
            RouteStep::ContinueRun => {
                let run = self.runs.load(&id)?;
                match run.action.as_str() {
                    "translate" | "remove" if redownload_waits(&run) => {
                        Ok(self.finish(FlowEnd::Waiting))
                    }
                    "translate" => self.launch(WorkerAction::Patch { request: id }, now),
                    "remove" => self.launch(WorkerAction::Remove { request: id }, now),
                    _ => Ok(self.finish(FlowEnd::NeedsOwnConfirmation)),
                }
            }
            RouteStep::ResolveStopped => match self.resolve_stopped(&decision) {
                Err(_) => Ok(self.finish(FlowEnd::StopNotClosed)),
                Ok(()) if self.stopping => Ok(self.finish(FlowEnd::StoppedSafely)),
                Ok(()) => self.route(now),
            },
            RouteStep::Manual => Ok(self.finish(FlowEnd::SeveralRuns)),
        }
    }

    /// Prepare the one saved Start, or save this one first. A saved Start keeps its own choices.
    fn prepare(&mut self, saved: Option<&str>, now: Moment) -> Outcome<FlowStep> {
        let provider = self.provider()?;
        let action = if self.removing { "remove" } else { "translate" };
        let mut pending = self.runs.pending()?;
        require(
            pending.len() <= 1,
            "Multiple pending Start records need attention",
        )?;
        let run = match pending.pop() {
            Some(run) => run,
            None => self.runs.start(
                action,
                &self.choices.language,
                provider,
                &self.target,
                &self.target,
                !FirstSetupJournal::pending(&self.files_dir)?.is_empty(),
            )?,
        };
        let matches = match saved {
            Some(id) => run.id == id,
            None => run.action == action && run.language == self.choices.language,
        };
        require(
            matches && run.may_continue() && run.provider == provider,
            CHOICES_CHANGED,
        )?;
        self.removing = run.action == "remove";
        self.launch(WorkerAction::Prepare { run: run.id }, now)
    }

    /// Start `action` with a new flow token. A Stop in flight starts no new work.
    pub fn launch(&mut self, action: WorkerAction, now: Moment) -> Outcome<FlowStep> {
        if self.stopping && action.is_new_work() {
            return Ok(self.finish(FlowEnd::StoppedSafely));
        }
        let flow = durable_files::new_uuid_v4()?;
        self.automatic = true;
        self.awaiting = Some(Awaiting {
            flow: flow.clone(),
            since_ms: now.elapsed_ms,
        });
        Ok(FlowStep::Start(WorkerRequest { action, flow }))
    }

    /// The player accepted the data loss and will use Scan to login.
    pub fn confirm_first_setup(
        &mut self,
        preparation: &str,
        run: &str,
        now: Moment,
    ) -> Outcome<FlowStep> {
        let prepared = self.platform.load_prepared(preparation)?;
        let request = FirstSetupRequestStore::new(self.files_dir.clone()).confirm(
            &prepared,
            true,
            true,
            Some(run),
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
            |id| {
                let parent = self.runs.load(id)?;
                if parent.may_continue() && parent.action == "translate" {
                    return Ok(());
                }
                Err(StoreError::Conflict(CHOICES_CHANGED.to_owned()))
            },
        )?;
        self.launch(WorkerAction::FirstSetup { request }, now)
    }

    /// The player says the fresh game finished its downloads and is closed.
    pub fn confirm_setup_update(&mut self, setup: &str, now: Moment) -> Outcome<FlowStep> {
        let action = WorkerAction::SetupUpdate {
            setup: setup.to_owned(),
            confirmed: true,
        };
        self.launch(action, now)
    }

    /// The player opened the game from the setup question. The flow asks again when they return.
    pub fn opened_game_for_setup(&mut self) {
        self.waiting_for_downloads = self.automatic;
    }

    /// Continue a saved action once the space it was refused for is free.
    pub fn resume_storage_wait(&mut self, now: Moment) -> Outcome<FlowStep> {
        if now.elapsed_ms < self.next_storage_check_ms || self.automatic || now.worker_running {
            return Ok(FlowStep::Wait);
        }
        self.next_storage_check_ms = now.elapsed_ms + STORAGE_POLL_MS;
        let Some(run) = self.saved_run()?.filter(|run| {
            run.may_continue()
                && !run.retry_exhausted()
                && run.waiting.as_deref() == Some("storage")
        }) else {
            return Ok(FlowStep::Wait);
        };
        let Ok(Some(result)) = read_worker_state(&self.files_dir) else {
            return Ok(FlowStep::Wait);
        };
        let needed = result["storage_wait"]["required_bytes"]
            .as_i64()
            .unwrap_or(0);
        if result["run"] == run.id.as_str()
            && result["reason"] == "storage"
            && needed > 0
            && self.platform.usable_bytes() >= needed
        {
            return self.begin(now, false);
        }
        Ok(FlowStep::Wait)
    }

    /// One tick: read the worker's saved record and go on from it.
    pub fn advance(&mut self, now: Moment) -> Outcome<FlowStep> {
        if !self.automatic || (self.awaiting.is_some() && now.worker_running) {
            return Ok(FlowStep::Wait);
        }
        let Ok(result) = read_worker_state(&self.files_dir) else {
            return Ok(self.finish(FlowEnd::UnreadableProgress));
        };
        let Some(awaiting) = &self.awaiting else {
            return self.resume(now);
        };
        let flow = awaiting.flow.as_str();
        let own = result.as_ref().filter(|result| result["flow"] == flow);
        if route::finished(result.as_ref(), Some(flow), now.worker_running)
            && let Some(result) = own.cloned()
        {
            self.awaiting = None;
            return if self.stopping {
                self.continue_stop(result, now)
            } else {
                self.follow(&result, now)
            };
        }
        let Some(result) = own.cloned() else {
            let started = now.elapsed_ms >= awaiting.since_ms
                && now.elapsed_ms - awaiting.since_ms <= START_TIMEOUT_MS;
            return Ok(if started {
                FlowStep::Wait
            } else {
                self.finish(FlowEnd::CouldNotStart)
            });
        };
        if result["status"] != "running" {
            return Ok(FlowStep::Wait);
        }
        // The worker ended without a result: the process died.
        self.awaiting = None;
        if self.stopping {
            return self.route(now);
        }
        match self.retry(&result, now)? {
            Some(step) => Ok(step),
            None => Ok(self.finish(FlowEnd::Interrupted)),
        }
    }

    /// A tick with no worker to wait for.
    fn resume(&mut self, now: Moment) -> Outcome<FlowStep> {
        let ready = now.provider == ProviderState::Ready;
        if self.waiting_for_provider {
            if !ready {
                return Ok(FlowStep::Wait);
            }
            self.save_waiting(None);
            return self.route(now);
        }
        // A Stop sent to a worker this flow did not start: finish its safety recovery.
        if self.stopping || std::mem::take(&mut self.waiting_for_downloads) {
            return self.route(now);
        }
        Ok(FlowStep::Wait)
    }

    /// What follows a finished worker action.
    fn follow(&mut self, result: &Value, now: Moment) -> Outcome<FlowStep> {
        match result["status"].as_str().unwrap_or_default() {
            "prepared" => self.follow_preparation(result, now),
            "verified" | "recovered" | "setup_ready" | "setup_waiting" => self.route(now),
            // The official app is still installed and this consent is used up: ask again.
            "setup_cancelled" => self.ask_first_setup_again(result),
            "recovered_unconfirmed" | "complete" | "stopped_consistent" | "space_freed" => {
                Ok(self.finish(FlowEnd::Result))
            }
            "waiting" => Ok(self.finish(FlowEnd::Waiting)),
            status => {
                if let Some(step) = self.retry(result, now)? {
                    return Ok(step);
                }
                let lost = status == "cancelled" && failure_class(result) == "provider_lost";
                Ok(self.finish(if lost {
                    FlowEnd::ProviderLost(result.clone())
                } else {
                    FlowEnd::Failed(result.clone())
                }))
            }
        }
    }

    /// Start saved the action before its preparation, so the prepared files are bound to it and the
    /// work goes on. Only first setup's data-loss consent still asks.
    fn follow_preparation(&mut self, result: &Value, now: Moment) -> Outcome<FlowStep> {
        let run = saved_id(result, "run")?;
        let preparation = saved_id(result, "preparation")?;
        let provider = self.runs.load(&run)?.provider;
        let requests = PatchRequestStore::new(self.files_dir.clone())?;
        let binding =
            if result["root"] == true {
                // Root installs no APK: no first setup, and the binding covers only the saved copy.
                let prepared = self.platform.load_root(&preparation)?;
                Some(requests.authorize_root_binding(provider, &prepared, |id| {
                    self.platform.load_root(id)
                })?)
            } else {
                let prepared = self.platform.load_prepared(&preparation)?;
                if prepared.requires_signature_conversion() {
                    return Ok(if self.removing {
                        self.finish(FlowEnd::NothingToRemove)
                    } else {
                        FlowStep::ConfirmFirstSetup { preparation, run }
                    });
                }
                // Setup already asked whether the downloads finished, and bound its own Start.
                if !self.removing && FirstSetupJournal::ready_for(&self.files_dir, &run)? {
                    None
                } else {
                    Some(requests.authorize_binding(provider, &prepared, |id| {
                        self.platform.load_prepared(id)
                    })?)
                }
            };
        if let Some(binding) = binding {
            self.runs
                .coordinator(|| self.runs.bind(&run, &self.target, binding.to_json()))?;
        }
        let action = if self.removing {
            WorkerAction::Remove { request: run }
        } else {
            WorkerAction::Patch { request: run }
        };
        self.launch(action, now)
    }

    fn ask_first_setup_again(&mut self, result: &Value) -> Outcome<FlowStep> {
        let preparation = result["preparation"].as_str().unwrap_or_default();
        let run = self
            .saved_run()?
            .filter(|run| run.may_continue() && run.action == "translate");
        let Some(run) = run.filter(|_| !preparation.is_empty()) else {
            return Ok(self.finish(FlowEnd::Result));
        };
        require(
            self.platform
                .load_prepared(preparation)?
                .requires_signature_conversion(),
            "This game is already converted; use the patch update checkpoint",
        )?;
        Ok(FlowStep::ConfirmFirstSetup {
            preparation: preparation.to_owned(),
            run: run.id,
        })
    }

    /// A Stop flow's worker ended. The saved Stop stays after a failure, so the next open finishes
    /// the recovery and the action never continues.
    fn continue_stop(&mut self, result: Value, now: Moment) -> Outcome<FlowStep> {
        match result["status"].as_str() {
            Some("error" | "recovery_required") => Ok(self.finish(FlowEnd::Failed(result))),
            // The action finished before the Stop reached a boundary.
            Some("complete" | "recovered_unconfirmed" | "space_freed") => {
                Ok(self.finish(FlowEnd::Result))
            }
            _ => self.route(now),
        }
    }

    /// The one saved automatic retry of the operation that failed, or `None` when it is spent, the
    /// action is stopped, or the failure waits for free space.
    fn retry(&mut self, result: &Value, now: Moment) -> Outcome<Option<FlowStep>> {
        let id = result["run"].as_str().unwrap_or_default();
        if result["reason"] == "storage" || id.is_empty() {
            return Ok(None);
        }
        let allowed = self.runs.load(id).is_ok_and(|run| run.may_continue())
            && self
                .runs
                .record_failure(id, &self.target, failure_class(result))
                .unwrap_or(false);
        if !allowed {
            return Ok(None);
        }
        Ok(Some(match now.provider {
            ProviderState::Ready => self.route(now)?,
            ProviderState::Starting => {
                self.waiting_for_provider = true;
                FlowStep::AwaitProvider(now.provider)
            }
            ProviderState::Unavailable => self.wait_for_provider(now),
        }))
    }

    /// Wait for the saved provider while the app is open. Waiting is never an attempt.
    fn wait_for_provider(&mut self, now: Moment) -> FlowStep {
        self.waiting_for_provider = true;
        self.save_waiting(Some("provider"));
        FlowStep::AwaitProvider(now.provider)
    }

    fn save_waiting(&self, reason: Option<&str>) {
        if let Ok(Some(run)) = self.saved_run()
            && run.may_continue()
            && run.waiting.as_deref() != reason
        {
            // The reason only labels the card: a failed save changes no decision.
            let _ = self.runs.wait_for(&run.id, &self.target, reason);
        }
    }
}

/// Execute one JSON command against [`FlowState`], updating `state` in place and returning the JSON
/// response for Android / Flutter bridge callers.
pub fn dispatch_flow(
    files_dir: PathBuf,
    platform: &dyn CoordinatorPlatform,
    state: &mut FlowState,
    command: &str,
) -> Result<Value, String> {
    let invalid = || "Invalid flow command".to_owned();
    let value: Value = serde_json::from_str(command).map_err(|_| invalid())?;
    let op = value["op"].as_str().ok_or_else(invalid)?;
    let status_json = |choices: &Choices, active: bool, stopping: bool| {
        json!({
            "active": active,
            "stopping": stopping,
            "language": choices.language,
            "provider": choices.provider.key(),
        })
    };
    if op == "reset" {
        *state = FlowState::default();
        return Ok(status_json(&state.choices, false, false));
    }
    if op == "parse_update" {
        let installed = value["installed"]
            .as_str()
            .filter(|text| !text.is_empty())
            .ok_or_else(invalid)?;
        let body = value["body"].as_str().ok_or_else(invalid)?;
        let parsed = super::update_checker::parse(installed, body);
        let outcome = super::update_checker::outcome_code(&parsed);
        return Ok(json!({
            "available": parsed.apk.is_some(),
            "outcome": outcome,
            "message": parsed.message,
            "changelog": parsed.changelog,
            "latest_version": parsed.apk.as_ref().map(|a| a.version.as_str()),
            "download_url": parsed.apk.as_ref().map(|a| a.download_url.as_str()),
            "bytes": parsed.apk.as_ref().map(|a| a.bytes),
            "sha256": parsed.apk.as_ref().and_then(|a| a.sha256.as_deref()),
        }));
    }
    let runs = RunStore::new(&files_dir).map_err(|error| error.to_string())?;
    let mut flow = AutomaticFlow::from_state(files_dir, runs, platform, state.clone())
        .map_err(|error| error.to_string())?;
    let moment = || Moment::from_json(&value["moment"]).ok_or_else(invalid);
    let text = |key: &str| {
        value[key]
            .as_str()
            .filter(|text| !text.is_empty())
            .ok_or_else(invalid)
    };
    let response = match op {
        "status" => status_json(&flow.choices, flow.active(), flow.stopping()),
        "reopen" => {
            let evaluation =
                route::evaluate_saved_state(&flow.files_dir, None).map_err(|e| e.to_string())?;
            let is_root = flow.choices.provider == ShellProvider::Root;
            let recovery = route::RecoveryMaterial::read(&flow.files_dir, is_root)
                .map_err(|e| e.to_string())?;
            let recovery_apk_id = route::latest_recovery_apk_id(&flow.files_dir, is_root)
                .map_err(|e| e.to_string())?;
            let saved_run = flow.saved_run().map_err(|e| e.to_string())?.map(|run| {
                json!({
                    "id": run.id,
                    "action": run.action,
                    "lifecycle": run.lifecycle,
                    "source_downloads": run.source_downloads,
                    "redownloaded_packages": run.redownloaded_packages,
                    "redownload": run.redownload.as_ref().map(|rd| json!({
                        "plan_id": rd.plan_id,
                        "plan_sha256": rd.plan_sha256,
                        "files": rd.files,
                        "packages": rd.packages,
                        "bytes": rd.bytes,
                        "state": rd.state.as_str(),
                        "needs_answer": rd.needs_answer(),
                    })),
                })
            });
            let worker_state = read_worker_state(&flow.files_dir).ok().flatten();
            json!({
                "active": flow.active(),
                "stopping": flow.stopping(),
                "language": flow.choices.language,
                "provider": flow.choices.provider.key(),
                "launch": evaluation.launch.as_str(),
                "decision": {
                    "step": evaluation.decision.step.as_str(),
                    "id": evaluation.decision.id,
                },
                "pending_work": evaluation.pending_work,
                "wait": evaluation.wait.map(|w| w.as_str()),
                "pristine_delta_held": PristineDeltaStore::held(&flow.files_dir),
                "recovery_material": {
                    "patch": recovery.patch,
                    "setup": recovery.setup,
                    "saved_apk": recovery.saved_apk,
                    "saved_bytes": recovery.saved_bytes,
                    "prepare_bytes": recovery.prepare_bytes,
                    "any": recovery.any(),
                },
                "recovery_apk_id": recovery_apk_id,
                "saved_run": saved_run,
                "worker_state": worker_state,
            })
        }
        "choose" => {
            let language = text("language")?.to_owned();
            let provider_key = text("provider")?;
            let provider = ShellProvider::ALL
                .into_iter()
                .find(|choice| choice.key() == provider_key)
                .ok_or_else(invalid)?;
            flow.choose(Choices { language, provider });
            status_json(&flow.choices, flow.active(), flow.stopping())
        }
        "end" => {
            flow.end();
            status_json(&flow.choices, flow.active(), flow.stopping())
        }
        "opened_game_for_setup" => {
            flow.opened_game_for_setup();
            status_json(&flow.choices, flow.active(), flow.stopping())
        }
        "start" => flow
            .start(moment()?)
            .map_err(|error| error.to_string())?
            .to_json(),
        "remove" => flow
            .remove(moment()?)
            .map_err(|error| error.to_string())?
            .to_json(),
        "recover" => flow
            .recover(moment()?)
            .map_err(|error| error.to_string())?
            .to_json(),
        "advance" => flow
            .advance(moment()?)
            .map_err(|error| error.to_string())?
            .to_json(),
        "resume_storage_wait" => flow
            .resume_storage_wait(moment()?)
            .map_err(|error| error.to_string())?
            .to_json(),
        "stop" => {
            let (step, saved) = flow.stop(moment()?).map_err(|error| error.to_string())?;
            let mut out = step.to_json();
            out["stop_saved"] = saved.into();
            out
        }
        "confirm_first_setup" => flow
            .confirm_first_setup(text("preparation")?, text("run")?, moment()?)
            .map_err(|error| error.to_string())?
            .to_json(),
        "confirm_setup_update" => flow
            .confirm_setup_update(text("setup")?, moment()?)
            .map_err(|error| error.to_string())?
            .to_json(),
        "approve_redownload" => {
            flow.runs
                .approve_redownload(text("run")?, &flow.target, text("plan_sha256")?)
                .map_err(|error| error.to_string())?;
            status_json(&flow.choices, flow.active(), flow.stopping())
        }
        "decline_redownload" => {
            flow.runs
                .decline_redownload(text("run")?, &flow.target, text("plan_sha256")?)
                .map_err(|error| error.to_string())?;
            status_json(&flow.choices, flow.active(), flow.stopping())
        }
        "confirm_redownload_downloads" => {
            flow.runs
                .confirm_redownload_downloads(text("run")?, &flow.target)
                .map_err(|error| error.to_string())?;
            status_json(&flow.choices, flow.active(), flow.stopping())
        }
        "confirm_source_downloads" => {
            flow.runs
                .confirm_source_downloads(text("run")?, &flow.target)
                .map_err(|error| error.to_string())?;
            status_json(&flow.choices, flow.active(), flow.stopping())
        }
        "launch" => {
            let action = WorkerAction::from_json(&value["action"]).ok_or_else(invalid)?;
            flow.launch(action, moment()?)
                .map_err(|error| error.to_string())?
                .to_json()
        }
        _ => return Err(invalid()),
    };
    *state = flow.into_state();
    Ok(response)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::android_stores::{
        ApkIdentity, GAME_PACKAGE, PreparedPreparation, RedownloadState, RootPrepared,
        boundary_fixtures::temp_dir,
    };

    struct StubPlatform;

    impl CoordinatorPlatform for StubPlatform {
        fn engine(&self) -> Result<PathBuf, StoreError> {
            Err(StoreError::NotFound("unused".to_owned()))
        }

        fn producer_identity(&self) -> Option<Value> {
            None
        }

        fn local_target(&self) -> Result<Target, StoreError> {
            Ok(Target {
                device: "probe-device".to_owned(),
                android_user: 0,
                package: GAME_PACKAGE.to_owned(),
            })
        }

        fn read_apk(&self, _path: &Path) -> Result<ApkIdentity, StoreError> {
            Err(StoreError::NotFound("unused".to_owned()))
        }

        fn usable_bytes(&self) -> i64 {
            1_000_000_000
        }

        fn local_time(&self) -> Result<String, StoreError> {
            Ok("2026-12-16T22:00:00".to_owned())
        }

        fn load_prepared(&self, _id: &str) -> Result<PreparedPreparation, StoreError> {
            Err(StoreError::NotFound("unused".to_owned()))
        }

        fn load_root(&self, _id: &str) -> Result<RootPrepared, StoreError> {
            Err(StoreError::NotFound("unused".to_owned()))
        }

        fn release_unneeded(
            &self,
            _keep: &ApkIdentity,
            _in_use: Option<&Path>,
            _report: &mut dyn FnMut(&str),
        ) -> Result<(), StoreError> {
            Ok(())
        }

        fn remove_saved(
            &self,
            _installed: &ApkIdentity,
            _report: &mut dyn FnMut(&str),
        ) -> Result<bool, StoreError> {
            Ok(true)
        }

        fn share_duplicates(&self, _report: &mut dyn FnMut(&str)) -> Result<(), StoreError> {
            Ok(())
        }
    }

    #[test]
    fn flow_dispatch_round_trips_choose_start_stop_and_reset() {
        let files = temp_dir("flow-dispatch");
        let platform = StubPlatform;
        let mut state = FlowState::default();

        let status = dispatch_flow(files.clone(), &platform, &mut state, r#"{"op":"status"}"#)
            .expect("status");
        assert_eq!(status["active"], false);
        assert_eq!(status["stopping"], false);
        assert_eq!(status["language"], "en");
        assert_eq!(status["provider"], "shizuku");

        let chosen = dispatch_flow(
            files.clone(),
            &platform,
            &mut state,
            r#"{"op":"choose","language":"id","provider":"root"}"#,
        )
        .expect("choose");
        assert_eq!(chosen["language"], "id");
        assert_eq!(chosen["provider"], "root");

        let started = dispatch_flow(
            files.clone(),
            &platform,
            &mut state,
            r#"{"op":"start","moment":{"provider":"ready","worker_running":false,"elapsed_ms":100}}"#,
        )
        .expect("start");
        assert_eq!(started["step"], "start");
        assert_eq!(started["request"]["action"], "prepare");
        assert!(started["request"]["run"].as_str().is_some_and(|s| !s.is_empty()));
        assert!(started["request"]["flow"].as_str().is_some_and(|s| !s.is_empty()));
        // The serialized request must parse back through WorkerAction::from_json.
        assert!(WorkerAction::from_json(&started["request"]).is_some());

        let stopped = dispatch_flow(
            files.clone(),
            &platform,
            &mut state,
            r#"{"op":"stop","moment":{"provider":"ready","worker_running":true,"elapsed_ms":200}}"#,
        )
        .expect("stop");
        assert_eq!(stopped["step"], "wait");
        assert_eq!(stopped["stop_saved"], true);

        let after_stop = dispatch_flow(files.clone(), &platform, &mut state, r#"{"op":"status"}"#)
            .expect("status after stop");
        assert_eq!(after_stop["active"], true);
        assert_eq!(after_stop["stopping"], true);

        let reset = dispatch_flow(files, &platform, &mut state, r#"{"op":"reset"}"#)
            .expect("reset");
        assert_eq!(reset["active"], false);
        assert_eq!(reset["stopping"], false);
        assert_eq!(reset["language"], "en");
        assert_eq!(reset["provider"], "shizuku");
    }

    #[test]
    fn flow_dispatch_rejects_invalid_commands_without_mutating_state() {
        let files = temp_dir("flow-invalid");
        let platform = StubPlatform;
        let mut state = FlowState::default();
        let before = state.clone();

        assert!(dispatch_flow(files.clone(), &platform, &mut state, "not-json").is_err());
        assert!(dispatch_flow(files.clone(), &platform, &mut state, r#"{"op":"unknown"}"#).is_err());
        assert!(
            dispatch_flow(
                files.clone(),
                &platform,
                &mut state,
                r#"{"op":"choose","language":"","provider":"shizuku"}"#,
            )
            .is_err()
        );
        assert!(dispatch_flow(files, &platform, &mut state, r#"{"op":"start"}"#).is_err());
        assert_eq!(state, before);
    }

    #[test]
    fn flow_step_json_covers_all_variants() {
        assert_eq!(FlowStep::Wait.to_json(), json!({"step": "wait"}));
        assert_eq!(
            FlowStep::AwaitProvider(ProviderState::Starting).to_json(),
            json!({"step": "await_provider", "provider_state": "starting"})
        );
        assert_eq!(
            FlowStep::ConfirmSetupUpdate {
                setup: "s1".to_owned(),
            }
            .to_json(),
            json!({"step": "confirm_setup_update", "setup": "s1"})
        );
        assert_eq!(
            FlowStep::ConfirmFirstSetup {
                preparation: "p1".to_owned(),
                run: "r1".to_owned(),
            }
            .to_json(),
            json!({"step": "confirm_first_setup", "preparation": "p1", "run": "r1"})
        );
        assert_eq!(
            FlowStep::End(FlowEnd::StoppedSafely).to_json(),
            json!({"step": "end", "end": "stopped_safely"})
        );
        assert_eq!(
            FlowStep::End(FlowEnd::Failed(json!({"status": "error"}))).to_json(),
            json!({"step": "end", "end": "failed", "record": {"status": "error"}})
        );
    }

    #[test]
    fn flow_dispatch_reopen_reports_saved_state_and_recovery_material() {
        let files = temp_dir("flow-reopen");
        let platform = StubPlatform;
        let mut state = FlowState::default();

        let reopened =
            dispatch_flow(files.clone(), &platform, &mut state, r#"{"op":"reopen"}"#)
                .expect("reopen");
        assert_eq!(reopened["active"], false);
        assert_eq!(reopened["stopping"], false);
        assert_eq!(reopened["launch"], "NONE");
        assert_eq!(reopened["decision"]["step"], "PREPARE");
        assert_eq!(reopened["decision"]["id"], Value::Null);
        assert_eq!(reopened["pending_work"], false);
        assert_eq!(reopened["wait"], Value::Null);
        assert_eq!(reopened["pristine_delta_held"], false);
        assert_eq!(reopened["recovery_material"]["any"], false);
        assert_eq!(reopened["worker_state"], Value::Null);

        let delta = files.join("pristine").join("delta.bin");
        std::fs::create_dir_all(delta.parent().expect("pristine dir")).expect("create pristine");
        std::fs::write(&delta, b"delta").expect("write delta");
        let held = dispatch_flow(files.clone(), &platform, &mut state, r#"{"op":"reopen"}"#)
            .expect("reopen held");
        assert_eq!(held["pristine_delta_held"], true);
        std::fs::remove_file(&delta).expect("remove delta");
        let cleared = dispatch_flow(files.clone(), &platform, &mut state, r#"{"op":"reopen"}"#)
            .expect("reopen cleared");
        assert_eq!(cleared["pristine_delta_held"], false);

        let _ = dispatch_flow(
            files.clone(),
            &platform,
            &mut state,
            r#"{"op":"start","moment":{"provider":"ready","worker_running":false,"elapsed_ms":100}}"#,
        )
        .expect("start");
        let after_start =
            dispatch_flow(files.clone(), &platform, &mut state, r#"{"op":"reopen"}"#)
                .expect("reopen 2");
        assert_eq!(after_start["active"], true);
        // A freshly authorized run has not written a session/setup/emergency journal yet.
        assert_eq!(after_start["pending_work"], false);
        assert_eq!(after_start["launch"], "NONE");
        assert_eq!(after_start["decision"]["step"], "PREPARE");
        assert!(after_start["decision"]["id"].as_str().is_some());

        let _ = dispatch_flow(
            files.clone(),
            &platform,
            &mut state,
            r#"{"op":"stop","moment":{"provider":"ready","worker_running":true,"elapsed_ms":200}}"#,
        )
        .expect("stop");
        let after_stop =
            dispatch_flow(files, &platform, &mut state, r#"{"op":"reopen"}"#).expect("reopen 3");
        assert_eq!(after_stop["stopping"], true);
        assert_eq!(after_stop["launch"], "STOP");
        assert_eq!(after_stop["decision"]["step"], "RESOLVE_STOPPED");
        assert_eq!(after_stop["decision"]["id"], after_start["decision"]["id"]);
    }

    #[test]
    fn flow_dispatch_parse_update_and_reopen_recovery_apk_id() {
        let files = temp_dir("flow-update-recovery");
        let platform = StubPlatform;
        let mut state = FlowState::default();

        // Parse newer Android release via Rust update_checker rules.
        let body = r###"{"tag_name":"android-v2.2.0.0","draft":false,"prerelease":false,"body":"## Fixes\n- Fast","assets":[{"name":"hok-ace-patch.apk","state":"uploaded","size":1024,"browser_download_url":"https://github.com/halixm-dev/hok-ace-patch/releases/download/android-v2.2.0.0/hok-ace-patch.apk"}]}"###;
        let newer = dispatch_flow(
            files.clone(),
            &platform,
            &mut state,
            &json!({"op": "parse_update", "installed": "2.1.4.1", "body": body}).to_string(),
        )
        .expect("parse newer");
        assert_eq!(newer["available"], true);
        assert_eq!(newer["outcome"], "available");
        assert_eq!(newer["latest_version"], "2.2.0.0");
        assert!(newer["changelog"].as_str().unwrap().contains("• Fast"));

        let same = dispatch_flow(
            files.clone(),
            &platform,
            &mut state,
            &json!({"op": "parse_update", "installed": "2.2.0.0", "body": body}).to_string(),
        )
        .expect("parse same");
        assert_eq!(same["available"], false);
        assert_eq!(same["outcome"], "up_to_date");

        // Retained 64-hex recovery APK is surfaced in reopen for non-root and omitted for root.
        let sha = "a".repeat(64);
        let recovery_dir = files.join("recovery").join(&sha);
        std::fs::create_dir_all(&recovery_dir).expect("mkdir recovery");
        std::fs::write(recovery_dir.join("normal.apk"), b"apk").expect("write normal.apk");

        let reopened =
            dispatch_flow(files.clone(), &platform, &mut state, r#"{"op":"reopen"}"#)
                .expect("reopen shizuku");
        let expected_prepare =
            super::super::storage_budget::required(&[3, 3, 3, 3]).expect("required budget");
        assert_eq!(reopened["recovery_material"]["saved_apk"], true);
        assert_eq!(reopened["recovery_material"]["saved_bytes"], 3);
        assert_eq!(reopened["recovery_material"]["prepare_bytes"], expected_prepare);
        assert_eq!(reopened["recovery_apk_id"], sha);

        let _ = dispatch_flow(
            files.clone(),
            &platform,
            &mut state,
            r#"{"op":"choose","language":"en","provider":"root"}"#,
        )
        .expect("choose root");
        let reopened_root =
            dispatch_flow(files, &platform, &mut state, r#"{"op":"reopen"}"#)
                .expect("reopen root");
        assert_eq!(reopened_root["recovery_material"]["saved_apk"], false);
        assert_eq!(reopened_root["recovery_material"]["saved_bytes"], 3);
        assert_eq!(
            reopened_root["recovery_material"]["prepare_bytes"],
            expected_prepare
        );
        assert_eq!(reopened_root["recovery_apk_id"], Value::Null);
    }

    #[test]
    fn flow_dispatch_recovers_pending_patch_while_run_waits_on_redownload() {
        let sha = "d".repeat(64);
        let engine_sha = "e".repeat(64);
        let plan_sha = "f".repeat(64);
        let plan_id = "11111111-1111-4111-8111-111111111111";
        let binding = json!({
            "id": "22222222-2222-4222-8222-222222222222",
            "receipt_sha256": sha,
            "root": false,
            "source": {"bytes": 1, "sha256": sha, "package": GAME_PACKAGE, "version_code": 1, "version_name": "1.0", "certificate_sha256": sha, "debuggable": false},
            "normal": {"bytes": 1, "sha256": sha, "package": GAME_PACKAGE, "version_code": 1, "version_name": "1.0", "certificate_sha256": sha, "debuggable": false},
            "access": {"bytes": 1, "sha256": sha, "package": GAME_PACKAGE, "version_code": 1, "version_name": "1.0", "certificate_sha256": sha, "debuggable": true}
        });

        // Case 1: RedownloadState::Deleted with a pending SessionJournal.
        {
            let files = temp_dir("flow-recover-redownload-deleted");
            let platform = StubPlatform;
            let mut state = FlowState::default();
            let runs = RunStore::new(&files).expect("run store");
            let target = platform.local_target().expect("target");
            let run = runs
                .start("translate", "en", ShellProvider::Shizuku, &target, &target, false)
                .expect("start run");
            runs.coordinator(|| {
                runs.bind(&run.id, &target, binding.clone())?;
                runs.claim(&run.id, &target, "translate", ShellProvider::Shizuku)?;
                runs.propose_redownload(
                    &run.id,
                    &target,
                    plan_id,
                    &plan_sha,
                    2,
                    vec!["15".to_owned()],
                    4096,
                    false,
                )?;
                runs.approve_redownload(&run.id, &target, &plan_sha)?;
                runs.redownload_progress(&run.id, &target, &plan_sha, RedownloadState::Deleting)?;
                runs.redownload_progress(&run.id, &target, &plan_sha, RedownloadState::Deleted)?;
                Ok(())
            })
            .expect("seed deleted redownload");
            let sessions_dir = files.join("sessions");
            std::fs::create_dir_all(&sessions_dir).expect("mkdir sessions");
            let journal = SessionJournal::create(
                &sessions_dir,
                &sha,
                &engine_sha,
                None,
                Some(&run.id),
                Some(&run.authorization_key),
            )
            .expect("create pending session");
            assert_eq!(journal.id(), run.session_id);

            let reopened = dispatch_flow(files.clone(), &platform, &mut state, r#"{"op":"reopen"}"#)
                .expect("reopen");
            assert_eq!(reopened["decision"]["step"], "RECOVER_PATCH");
            assert_eq!(reopened["decision"]["id"], run.session_id);
            assert_eq!(reopened["pending_work"], true);
            assert_eq!(reopened["wait"], Value::Null);

            let recovered = dispatch_flow(
                files,
                &platform,
                &mut state,
                r#"{"op":"recover","moment":{"provider":"ready","worker_running":false,"elapsed_ms":100}}"#,
            )
            .expect("recover");
            assert_eq!(recovered["step"], "start");
            assert_eq!(recovered["request"]["action"], "recover");
            assert_eq!(recovered["request"]["session"], run.session_id);
        }

        // Case 2: source_downloads == "required" with a pending SessionJournal.
        {
            let files = temp_dir("flow-recover-source-downloads");
            let platform = StubPlatform;
            let mut state = FlowState::default();
            let runs = RunStore::new(&files).expect("run store");
            let target = platform.local_target().expect("target");
            let run = runs
                .start("translate", "en", ShellProvider::Shizuku, &target, &target, false)
                .expect("start run");
            runs.coordinator(|| {
                runs.bind(&run.id, &target, binding)?;
                runs.claim(&run.id, &target, "translate", ShellProvider::Shizuku)?;
                runs.require_source_downloads(&run.id, &target, &sha)?;
                Ok(())
            })
            .expect("seed source downloads");
            let sessions_dir = files.join("sessions");
            std::fs::create_dir_all(&sessions_dir).expect("mkdir sessions");
            let journal = SessionJournal::create(
                &sessions_dir,
                &sha,
                &engine_sha,
                None,
                Some(&run.id),
                Some(&run.authorization_key),
            )
            .expect("create pending session");
            assert_eq!(journal.id(), run.session_id);

            let reopened = dispatch_flow(files.clone(), &platform, &mut state, r#"{"op":"reopen"}"#)
                .expect("reopen");
            assert_eq!(reopened["decision"]["step"], "RECOVER_PATCH");
            assert_eq!(reopened["decision"]["id"], run.session_id);
            assert_eq!(reopened["pending_work"], true);
            assert_eq!(reopened["wait"], Value::Null);

            let recovered = dispatch_flow(
                files,
                &platform,
                &mut state,
                r#"{"op":"recover","moment":{"provider":"ready","worker_running":false,"elapsed_ms":100}}"#,
            )
            .expect("recover");
            assert_eq!(recovered["step"], "start");
            assert_eq!(recovered["request"]["action"], "recover");
            assert_eq!(recovered["request"]["session"], run.session_id);
        }
    }

    #[test]
    fn recover_resolves_stopped_run_as_stopped_safely() {
        let files = temp_dir("flow-recover-stopped-run");
        let platform = StubPlatform;
        let mut state = FlowState::default();
        let runs = RunStore::new(&files).expect("run store");
        let target = platform.local_target().expect("target");
        let run = runs
            .start("translate", "en", ShellProvider::Shizuku, &target, &target, false)
            .expect("start run");
        runs.stop(&run.id, &target).expect("stop run");

        let recovered = dispatch_flow(
            files,
            &platform,
            &mut state,
            r#"{"op":"recover","moment":{"provider":"ready","worker_running":false,"elapsed_ms":100}}"#,
        )
        .expect("recover stopped run");
        assert_eq!(recovered["step"], "end");
        assert_eq!(recovered["end"], "stopped_safely");
    }

    #[test]
    fn flow_dispatch_records_source_downloads_and_redownload_consent() {
        let files = temp_dir("flow-redownload-ops");
        let platform = StubPlatform;
        let mut state = FlowState::default();
        let runs = RunStore::new(&files).expect("run store");
        let target = platform.local_target().expect("target");
        let run = runs
            .start("translate", "en", ShellProvider::Shizuku, &target, &target, false)
            .expect("start run");
        let sha = "b".repeat(64);
        let plan_sha = "c".repeat(64);
        runs.coordinator(|| {
            runs.require_source_downloads(&run.id, &target, &sha)?;
            Ok(())
        })
        .expect("require source downloads");

        let before = dispatch_flow(files.clone(), &platform, &mut state, r#"{"op":"reopen"}"#)
            .expect("reopen before");
        assert_eq!(before["wait"], "SOURCE_DOWNLOADS");
        assert_eq!(before["saved_run"]["id"], run.id);
        assert_eq!(before["saved_run"]["source_downloads"], "required");

        let _ = dispatch_flow(
            files.clone(),
            &platform,
            &mut state,
            &json!({"op": "confirm_source_downloads", "run": run.id}).to_string(),
        )
        .expect("confirm source downloads");
        let after_sd = dispatch_flow(files.clone(), &platform, &mut state, r#"{"op":"reopen"}"#)
            .expect("reopen after sd");
        assert_eq!(after_sd["wait"], Value::Null);
        assert_eq!(after_sd["saved_run"]["source_downloads"], "confirmed");

        // Propose a re-download plan (with loop guard bypassed via 2 prior delete attempts so it awaits consent),
        // then decline and approve through dispatch_flow.
        let plan_id = "11111111-1111-4111-8111-111111111111";
        let binding = json!({
            "id": "22222222-2222-4222-8222-222222222222",
            "receipt_sha256": sha,
            "root": false,
            "source": {"bytes": 1, "sha256": sha, "package": GAME_PACKAGE, "version_code": 1, "version_name": "1.0", "certificate_sha256": sha, "debuggable": false},
            "normal": {"bytes": 1, "sha256": sha, "package": GAME_PACKAGE, "version_code": 1, "version_name": "1.0", "certificate_sha256": sha, "debuggable": false},
            "access": {"bytes": 1, "sha256": sha, "package": GAME_PACKAGE, "version_code": 1, "version_name": "1.0", "certificate_sha256": sha, "debuggable": true}
        });
        runs.coordinator(|| {
            runs.bind(&run.id, &target, binding)?;
            runs.claim(&run.id, &target, "translate", ShellProvider::Shizuku)?;
            runs.propose_redownload(
                &run.id,
                &target,
                plan_id,
                &plan_sha,
                2,
                vec!["15".to_owned()],
                4096,
                false,
            )?;
            Ok(())
        })
        .expect("propose redownload");

        let waiting = dispatch_flow(files.clone(), &platform, &mut state, r#"{"op":"reopen"}"#)
            .expect("reopen awaiting consent");
        assert_eq!(waiting["wait"], "REDOWNLOAD_ANSWER");
        assert_eq!(waiting["saved_run"]["redownload"]["plan_sha256"], plan_sha);
        assert_eq!(waiting["saved_run"]["redownload"]["needs_answer"], true);
        assert_eq!(waiting["saved_run"]["redownloaded_packages"], json!([]));

        let _ = dispatch_flow(
            files.clone(),
            &platform,
            &mut state,
            &json!({"op": "decline_redownload", "run": run.id, "plan_sha256": plan_sha}).to_string(),
        )
        .expect("decline redownload");
        assert_eq!(
            runs.load(&run.id).unwrap().redownload.unwrap().state,
            RedownloadState::Declined
        );

        let _ = dispatch_flow(
            files.clone(),
            &platform,
            &mut state,
            &json!({"op": "approve_redownload", "run": run.id, "plan_sha256": plan_sha}).to_string(),
        )
        .expect("approve redownload");
        assert_eq!(
            runs.load(&run.id).unwrap().redownload.unwrap().state,
            RedownloadState::Approved
        );

        runs.coordinator(|| {
            runs.redownload_progress(&run.id, &target, &plan_sha, RedownloadState::Deleting)?;
            runs.redownload_progress(&run.id, &target, &plan_sha, RedownloadState::Deleted)?;
            Ok(())
        })
        .expect("mark deleted");
        let deleted = dispatch_flow(files.clone(), &platform, &mut state, r#"{"op":"reopen"}"#)
            .expect("reopen deleted");
        assert_eq!(deleted["wait"], "REDOWNLOAD_DOWNLOAD");
        assert_eq!(
            deleted["saved_run"]["redownloaded_packages"],
            json!(["15"])
        );
        let _ = dispatch_flow(
            files,
            &platform,
            &mut state,
            &json!({"op": "confirm_redownload_downloads", "run": run.id}).to_string(),
        )
        .expect("confirm redownload downloads");
        assert_eq!(
            runs.load(&run.id).unwrap().redownload.unwrap().state,
            RedownloadState::DownloadsConfirmed
        );
    }
}
