//! One worker request from dispatch to its saved record (port of `PatchWorkerService.kt`).
//!
//! Android keeps the foreground service and its notification. [`run_worker`] checks the request against
//! the saved Start, connects the provider that Start recorded, runs the action and saves every state in
//! `worker-state.json`, which [`super::AutomaticFlow`] and the screens read.

use std::{
    collections::VecDeque,
    path::Path,
    sync::{
        LazyLock, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, Thread},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use regex::Regex;
use serde_json::{Value, json};

use super::{
    automatic_flow::WorkerRequest,
    engine::{CoordinatorEngine, CoordinatorPlatform, Outcome, require},
    first_setup_coordinator::{FirstSetupCoordinator, FirstSetupHost},
    patch_coordinator::{CoordinatorHost, PatchCoordinator},
    preparation::{ApkPreparation, PreparationHost},
    route::read_worker_state,
    worker::{AndroidWorker, PackageMetadataProvider, WorkerError},
    worker_actions::{WorkerAction, WorkerActions},
    worker_status::WorkerStep,
};
use crate::android_stores::{
    ApkIdentity, FirstSetupJournal, FirstSetupRequestStore, Run, RunStore, SessionJournal,
    ShellProvider, StoreError, Target, durable_files, policy::is_valid_uuid,
};

const MAX_MESSAGES: usize = 40;
const SIGNAL_POLL: Duration = Duration::from_millis(50);
/// `stop_not_saved` in `resources/ui/strings.json`.
const STOP_NOT_SAVED: &str = "The patcher could not save the stop request. The patcher will stop \
     safely now.\n\nKeep the game closed. If the patcher continues when you open it again, tap Stop \
     safely.";

/// What can reach a running action from outside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerSignal {
    /// Stop safely, from the notification.
    Stop,
    /// The shell provider dropped the worker.
    WorkerLost,
    /// Android ended the foreground service.
    TimedOut,
}

pub struct WorkerHost<'a> {
    pub files_dir: &'a Path,
    pub worker: &'a dyn AndroidWorker,
    pub metadata: &'a dyn PackageMetadataProvider,
    pub platform: &'a dyn CoordinatorPlatform,
    pub engine: &'a dyn CoordinatorEngine,
    /// The S2 download that may be installed: [`super::s2_update::tencent_release`].
    pub s2_release: &'a ApkIdentity,
    /// The player's provider, for an action that belongs to no saved Start.
    pub provider: ShellProvider,
    /// Start the worker of a provider and wait until it answers.
    pub connect: &'a (dyn Fn(ShellProvider) -> Result<(), WorkerError> + Sync),
    /// The next signal, if any. Each one is returned once.
    pub signal: &'a (dyn Fn() -> Option<WorkerSignal> + Sync),
    pub report: &'a (dyn Fn(&str) + Sync),
}

/// Run `request` and return the record it saved last. Only a record that cannot be saved is an error.
pub fn run_worker(host: &WorkerHost<'_>, request: &WorkerRequest) -> Result<Value, StoreError> {
    let action = &request.action;
    let saved = (|| -> Outcome<_> {
        let runs = RunStore::new(host.files_dir)?;
        let target = host.platform.local_target()?;
        let run = saved_start(host.files_dir, &runs, &target, action)?;
        Ok((runs, target, run))
    })();
    let (runs, target, run) = match saved {
        Ok(saved) => saved,
        Err(error) => {
            // A Stop saved before this request arrived: nothing started, so it is a cancellation.
            let record = Record::new(host, request, None, false);
            return record.save(match stopped_before_work(host.files_dir, action) {
                Some(id) => json!({
                    "status": "cancelled", "action": action.name(), "run": id,
                    "error": "Stopped before work started",
                }),
                None => json!({
                    "status": "recovery_required", "launch_allowed": false,
                    "error": error.message(), "error_type": error.class(),
                }),
            });
        }
    };
    // Read once: this action keeps the provider its Start recorded.
    let provider = run.as_ref().map_or(host.provider, |run| run.provider);
    let run_id = run.as_ref().map(|run| run.id.as_str());
    let record = Record::new(host, request, run_id, provider == ShellProvider::Root);
    record.begin()?;
    let report = |line: &str| record.show(line);
    report("Preparing verified recovery material");
    let result = run_action(
        host, action, &runs, &target, provider, run_id, &record, &report,
    );
    record.save(result.unwrap_or_else(|error| {
        json!({
            "status": "error", "action": action.name(), "error": error.message(),
            "error_type": error.class(),
        })
    }))
}

#[allow(clippy::too_many_arguments)] // The parts of one request, each used once.
fn run_action(
    host: &WorkerHost<'_>,
    action: &WorkerAction,
    runs: &RunStore,
    target: &Target,
    provider: ShellProvider,
    run_id: Option<&str>,
    record: &Record<'_>,
    report: &(dyn Fn(&str) + Sync),
) -> Outcome<Value> {
    let files_dir = host.files_dir.to_path_buf();
    let patch = PatchCoordinator::new(CoordinatorHost {
        files_dir: files_dir.clone(),
        runs: runs.clone(),
        worker: host.worker,
        metadata: host.metadata,
        platform: host.platform,
        engine: host.engine,
        report,
    })?;
    let setup = FirstSetupCoordinator::new(FirstSetupHost {
        files_dir: files_dir.clone(),
        runs: runs.clone(),
        worker: host.worker,
        metadata: host.metadata,
        platform: host.platform,
        report,
    });
    let preparation = ApkPreparation::new(PreparationHost {
        files_dir,
        runs: runs.clone(),
        worker: host.worker,
        metadata: host.metadata,
        platform: host.platform,
        engine: host.engine,
        report,
    });
    let actions = WorkerActions {
        files_dir: host.files_dir,
        runs,
        target,
        provider,
        run_id,
        s2_release: host.s2_release,
        platform: host.platform,
        patch: &patch,
        setup: &setup,
        preparation: &preparation,
        report,
    };
    let apply = |signal| match signal {
        WorkerSignal::Stop => {
            if !record.stop() {
                return; // Saved already, and acting on it.
            }
            // Saved before it is acknowledged; a failed save still stops at the next safe boundary.
            let saved = run_id.is_none_or(|id| runs.stop(id, target).is_ok());
            patch.cancel();
            setup.cancel();
            preparation.cancel();
            record.show(if saved {
                "Stopping safely"
            } else {
                STOP_NOT_SAVED
            });
        }
        WorkerSignal::WorkerLost => {
            let lost = format!("{} disconnected", provider.label());
            patch.interrupted(&format!("{lost}; recovery required"));
            setup.interrupted(&format!("{lost}; game setup recovery required"));
            preparation.interrupted(&lost);
        }
        WorkerSignal::TimedOut => {
            patch.interrupted("Foreground processing timed out; inspect retained recovery journal");
            setup.interrupted(
                "Foreground processing timed out; inspect retained game setup journal",
            );
            preparation.cancel();
            record.time_out();
        }
    };
    let done = AtomicBool::new(false);
    Ok(thread::scope(|scope| {
        let watcher = scope.spawn(|| {
            while !done.load(Ordering::SeqCst) {
                match (host.signal)() {
                    Some(signal) => apply(signal),
                    None => thread::park_timeout(SIGNAL_POLL),
                }
            }
        });
        let _end = EndWatch {
            done: &done,
            watcher: watcher.thread().clone(),
        };
        match (host.connect)(provider) {
            Ok(()) => actions.run(action),
            Err(error) => actions.failure(action, &error.into()),
        }
    }))
}

/// Ends the watcher also when the action panics; the scope would wait for it forever otherwise.
struct EndWatch<'a> {
    done: &'a AtomicBool,
    watcher: Thread,
}

impl Drop for EndWatch<'_> {
    fn drop(&mut self) {
        self.done.store(true, Ordering::SeqCst);
        self.watcher.unpark();
    }
}

/// The saved Start `action` belongs to (`dispatchRun`). A request that does not match its record
/// refuses before anything is connected.
fn saved_start(
    files_dir: &Path,
    runs: &RunStore,
    target: &Target,
    action: &WorkerAction,
) -> Outcome<Option<Run>> {
    let load = |id: &str| -> Outcome<Run> {
        let run = runs.load(id)?;
        RunStore::require_target(&run, target)?;
        Ok(run)
    };
    let folder = |root: &str, id: &str| -> Outcome<std::path::PathBuf> {
        require(is_valid_uuid(id), "Invalid session")?;
        Ok(files_dir.join(root).join(id))
    };
    match action {
        WorkerAction::Recover { session } => {
            let journal = SessionJournal::load(&folder("sessions", session)?)?;
            // A journal without a Start permits safety recovery only.
            let Some(id) = journal.run_id() else {
                return Ok(None);
            };
            let run = load(id)?;
            require(
                run.session_id == *session
                    && journal.authorization_key() == Some(run.authorization_key.as_str()),
                "Recovery journal has no correlated Start",
            )?;
            // Stop revokes the action, never its safety recovery.
            Ok(Some(run))
        }
        WorkerAction::FirstSetup { request } => {
            // Setup erases data, so it needs its own consent and a Start that may still continue.
            let requests = FirstSetupRequestStore::new(files_dir.to_path_buf());
            let Some(parent) = requests.parent(request)? else {
                return Ok(None);
            };
            let run = load(&parent)?;
            require(
                run.action == "translate"
                    && run.may_continue()
                    && run.provider != ShellProvider::Root,
                "Setup consent differs from the saved Start",
            )?;
            Ok(Some(run))
        }
        WorkerAction::SetupRecover { setup } | WorkerAction::SetupUpdate { setup, .. } => {
            let journal = FirstSetupJournal::load(&folder("first-setups", setup)?)?;
            journal.parent_run().map(load).transpose()
        }
        WorkerAction::Prepare { run: id }
        | WorkerAction::Patch { request: id }
        | WorkerAction::Remove { request: id } => {
            let run = load(id)?;
            let matches = match action {
                WorkerAction::Patch { .. } => run.action == "translate",
                WorkerAction::Remove { .. } => run.action == "remove",
                _ => true,
            };
            require(
                matches && run.may_continue(),
                "Dispatch differs from saved Start",
            )?;
            Ok(Some(run))
        }
        WorkerAction::Verify { .. } | WorkerAction::FreeSpace { .. } => Ok(None),
    }
}

/// The id of the readable saved Start `action` names, when it is stopped.
fn stopped_before_work(files_dir: &Path, action: &WorkerAction) -> Option<String> {
    let id = match action {
        WorkerAction::FirstSetup { request } => {
            FirstSetupRequestStore::new(files_dir.to_path_buf())
                .parent(request)
                .ok()??
        }
        WorkerAction::Prepare { run: id }
        | WorkerAction::Patch { request: id }
        | WorkerAction::Remove { request: id } => id.clone(),
        _ => return None,
    };
    let run = RunStore::new(files_dir).ok()?.load(&id).ok()?;
    run.stop_requested.then_some(id)
}

/// The readable head of a raw error, without the stack frames that would bury it.
pub fn error_summary(raw: &str) -> String {
    const MAX_LINES: usize = 8;
    const MAX_CHARS: usize = 1000;
    static NOISE: LazyLock<Regex> = LazyLock::new(|| {
        // Stack frames, and the caller list Android appends to a SecurityException.
        Regex::new(
            r"^\s*(at [^ ]+\(.*\)|\.\.\. [0-9]+ more|[\w.$<>-]+:[0-9]+( [\w.$<>-]+:[0-9]+)*)\s*$",
        )
        .expect("a fixed pattern")
    });
    let short = |text: &str| text.chars().take(MAX_CHARS).collect::<String>();
    let lines: Vec<_> = raw
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty() && !NOISE.is_match(line))
        .collect();
    if lines.is_empty() {
        return short(raw.trim());
    }
    let kept = lines[..lines.len().min(MAX_LINES)].join("\n");
    if lines.len() > MAX_LINES || kept.chars().count() > MAX_CHARS {
        return format!("{}\n…", short(&kept).trim_end());
    }
    kept
}

struct RecordState {
    /// The action the steps belong to: damaged files turn a patch into a Re-download.
    action: String,
    step: Option<&'static str>,
    messages: VecDeque<String>,
    stopping: bool,
    /// Android ended the service: only a recovery or a cancellation may still replace the record.
    retiring: bool,
    /// The record on disk.
    saved: Value,
}

/// `worker-state.json` of one request.
struct Record<'a> {
    host: &'a WorkerHost<'a>,
    flow: &'a str,
    name: &'static str,
    run: Option<&'a str>,
    paused_run: Option<String>,
    root: bool,
    started: Instant,
    /// Milliseconds the run worked before this request, without its waits for the player.
    worked_ms: u64,
    state: Mutex<RecordState>,
}

impl<'a> Record<'a> {
    fn new(
        host: &'a WorkerHost<'a>,
        request: &'a WorkerRequest,
        run: Option<&'a str>,
        root: bool,
    ) -> Self {
        let name = request.action.name();
        let saved = read_worker_state(host.files_dir).ok().flatten();
        // A stopped run no longer waits, but its record stays until the next action replaces it.
        let waits = |id: &&str| {
            RunStore::new(host.files_dir)
                .and_then(|runs| runs.load(id))
                .is_ok_and(|run| run.may_continue())
        };
        let paused_run = WorkerStep::paused_run(name, saved.as_ref())
            .filter(waits)
            .map(str::to_owned);
        let (messages, worked_ms) =
            WorkerStep::carried(name, run.or(paused_run.as_deref()), saved.as_ref());
        Self {
            host,
            flow: &request.flow,
            name,
            run,
            paused_run,
            root,
            started: Instant::now(),
            worked_ms,
            state: Mutex::new(RecordState {
                action: name.to_owned(),
                step: None,
                messages: messages.into(),
                stopping: false,
                retiring: false,
                saved: Value::Null,
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, RecordState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Replace the earlier record before any work, so it cannot pass for this action's.
    fn begin(&self) -> Result<(), StoreError> {
        self.save(json!({"status": "running", "action": self.name}))
            .map(drop)
    }

    /// Note that Stop was asked. `false` when it was before.
    fn stop(&self) -> bool {
        !std::mem::replace(&mut self.state().stopping, true)
    }

    fn time_out(&self) {
        if std::mem::replace(&mut self.state().retiring, true) {
            return;
        }
        let status = if self.name == "prepare" {
            "cancelled"
        } else {
            "recovery_required"
        };
        // The action still ends at its next boundary. A recovery or cancellation then replaces this.
        let _ = self.save(json!({
            "status": status, "action": self.name, "error": "Foreground timeout",
        }));
    }

    /// Save one progress line. A line that cannot be saved does not stop the action.
    fn show(&self, line: &str) {
        (self.host.report)(line);
        let mut state = self.state();
        if state.retiring {
            return;
        }
        if line == WorkerStep::DAMAGED_FILES_FOUND {
            state.action = "redownload".to_owned();
        }
        state.step = WorkerStep::next(&state.action, state.step, line, self.root);
        let mut value = json!({"status": "running", "action": state.action, "progress": line});
        if let Some(step) = state.step {
            value["step"] = step.into();
            value["steps"] = WorkerStep::KEYS.len().into();
        }
        if state.stopping {
            value["stopping"] = true.into();
        }
        let _ = self.write(&mut state, value);
    }

    fn save(&self, value: Value) -> Result<Value, StoreError> {
        self.write(&mut self.state(), value)
    }

    fn write(&self, state: &mut RecordState, mut value: Value) -> Result<Value, StoreError> {
        let status = value["status"].as_str().unwrap_or_default();
        if state.retiring && !matches!(status, "recovery_required" | "cancelled") {
            return Ok(state.saved.clone());
        }
        let text = |key: &str| value[key].as_str().filter(|text| !text.trim().is_empty());
        if let Some(message) = text("progress").or_else(|| text("error")) {
            let message = error_summary(message);
            let last = state.messages.back();
            let repeated = last
                .and_then(|last| last.split_once("  "))
                .is_some_and(|(_, last)| last == message);
            if status != "running" || !repeated {
                let time = self.host.platform.local_time().unwrap_or_default();
                let time = time.split_once('T').map_or("", |(_, time)| time);
                state.messages.push_back(format!("{time}  {message}"));
            }
            while state.messages.len() > MAX_MESSAGES {
                state.messages.pop_front();
            }
        }
        if let Some(run) = self.run {
            value["run"] = run.into();
        }
        if let Some(run) = &self.paused_run {
            value["paused_run"] = run.as_str().into();
        }
        value["messages"] = state.messages.iter().cloned().collect();
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        value["updated_ms"] = now
            .map_or(0, |now| u64::try_from(now.as_millis()).unwrap_or(u64::MAX))
            .into();
        let worked = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        value["worked_ms"] = self.worked_ms.saturating_add(worked).into();
        value["flow"] = self.flow.into();
        durable_files::write_atomic(
            &self.host.files_dir.join("worker-state.json"),
            value.to_string().as_bytes(),
        )?;
        state.saved = value.clone();
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_keeps_its_cause_and_drops_the_stack() {
        let raw = "java.lang.IllegalStateException: Wrong package\n\tat a.b.C.m(C.java:12)\n\
                   Caused by: refused\n\t... 3 more\n a.b.C.m:14469 a.b.D.n:4953";
        assert_eq!(
            error_summary(raw),
            "java.lang.IllegalStateException: Wrong package\nCaused by: refused"
        );
        assert_eq!(
            error_summary("  at a.b.C.m(C.java:12)"),
            "at a.b.C.m(C.java:12)"
        );
        let long = error_summary(&"line\n".repeat(20));
        assert_eq!(long.lines().count(), 9);
        assert!(long.ends_with('…'));
    }
}
