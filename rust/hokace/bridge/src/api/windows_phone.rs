//! Dart-facing Windows phone USB workflow API and durable Stop/Close control registry.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, LazyLock, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

use flutter_rust_bridge::frb;
use hokace_core::{
    adb_device::{AdbDevice, ProcessRunner, patch_error},
    android_host::worker_status::WorkerStep,
    game_data_pull::PullHost,
    patch_session::{OwnedControl, OwnedRun},
    patcher_core::{
        self, PreparationHost, ProcessRequest, WorkflowHost, check_work_dir,
        discard_missing_runs, discover_pending_runs, free_space_bytes,
    },
    pyos,
    run_artifacts::{file_identity, identity_key, tree_manifest},
    scan::PyError,
    translation_payload::BuildHost,
};
use serde_json::{Value, json};

use super::types::{BridgeError, BridgeLanguage, BridgePromptKind, JobEvent};
use crate::frb_generated::StreamSink;

/// Summary of an unresolved or legacy saved run discovered in the Windows registry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingRunSummary {
    pub kind: String,
    pub root: String,
    pub plan: String,
    pub run_id: Option<String>,
    pub action: Option<String>,
    pub language: Option<String>,
    pub serial: Option<String>,
    pub lifecycle: Option<String>,
    pub record_json: String,
}

/// One phone or emulator that adb lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbPhone {
    pub serial: String,
    /// The model adb gives, or empty for a phone that does not say, such as one not yet authorized.
    pub model: String,
    /// In adb's own words, such as `device`, `unauthorized` or `offline`.
    pub state: String,
}

/// Result of a single non-blocking `adb devices` poll.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbPollResult {
    /// The phone's state in adb's own words, `"multiple"`, `"missing"`, or `None` if ADB could not run.
    pub status: Option<String>,
    /// For the log: why ADB could not run, the model of the phone, or the model and state of each of several.
    pub detail: String,
    /// Every phone adb lists.
    pub phones: Vec<UsbPhone>,
}

/// Inputs for running the Windows phone USB workflow (`run_process`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowsPhoneRequest {
    pub state_dir: String,
    pub adb_path: String,
    pub work_dir: String,
    pub resources_dir: String,
    pub language: BridgeLanguage,
    pub remove: bool,
    pub recovery_only: bool,
    pub explicit_retry: bool,
    /// Wait for this phone only. Without one, wait until adb lists exactly one phone.
    pub selected_serial: Option<String>,
    pub producer_json: Option<String>,
    pub free_space_override_bytes: Option<u64>,
    pub initial_stop_requested: bool,
}

struct JobControl {
    stop: AtomicBool,
    close: AtomicBool,
    owner: Mutex<Option<OwnedControl>>,
    prompt_response: Mutex<Option<(String, bool)>>,
    prompt_cvar: Condvar,
    prompt_seq: AtomicU64,
}

impl JobControl {
    fn new(initial_stop: bool) -> Self {
        Self {
            stop: AtomicBool::new(initial_stop),
            close: AtomicBool::new(false),
            owner: Mutex::new(None),
            prompt_response: Mutex::new(None),
            prompt_cvar: Condvar::new(),
            prompt_seq: AtomicU64::new(0),
        }
    }

    fn request_stop(&self) -> Result<bool, PyError> {
        self.stop.store(true, Ordering::SeqCst);
        self.prompt_cvar.notify_all();
        let guard = self.owner.lock().expect("control owner lock");
        if let Some(control) = guard.as_ref() {
            return control.apply(true, false);
        }
        Ok(false)
    }

    fn request_close(&self) -> Result<bool, PyError> {
        self.close.store(true, Ordering::SeqCst);
        self.prompt_cvar.notify_all();
        let guard = self.owner.lock().expect("control owner lock");
        if let Some(control) = guard.as_ref() {
            return control.apply(false, true);
        }
        Ok(false)
    }

    fn attach(&self, control: OwnedControl) {
        let mut guard = self.owner.lock().expect("control owner lock");
        *guard = Some(control);
    }

    fn flags(&self) -> (bool, bool) {
        (
            self.stop.load(Ordering::SeqCst),
            self.close.load(Ordering::SeqCst),
        )
    }

    fn next_prompt_id(&self) -> String {
        let seq = self.prompt_seq.fetch_add(1, Ordering::SeqCst) + 1;
        format!("prompt-{seq}")
    }

    fn respond_prompt(&self, prompt_id: String, approved: bool) {
        let mut guard = self.prompt_response.lock().expect("prompt response lock");
        *guard = Some((prompt_id, approved));
        self.prompt_cvar.notify_all();
    }

    fn wait_prompt(&self, prompt_id: &str) -> Result<bool, PyError> {
        let mut guard = self.prompt_response.lock().expect("prompt response lock");
        loop {
            let (stop, close) = self.flags();
            if stop {
                return Err(patch_error("error_cancelled", &[]));
            }
            if close {
                return Err(patch_error("error_close_preserved", &[]));
            }
            if let Some((id, _)) = guard.as_ref()
                && id == prompt_id
            {
                let (_, approved) = guard.take().expect("prompt response");
                return Ok(approved);
            }
            guard = self.prompt_cvar.wait(guard).expect("prompt condvar wait");
        }
    }
}

static CONTROL_REGISTRY: LazyLock<Mutex<HashMap<String, Arc<JobControl>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

struct RegistryGuard {
    job_id: String,
}

impl Drop for RegistryGuard {
    fn drop(&mut self) {
        if let Ok(mut map) = CONTROL_REGISTRY.lock() {
            map.remove(&self.job_id);
        }
    }
}

struct BridgeWorkflowHost {
    control: Arc<JobControl>,
    sink: StreamSink<JobEvent>,
    run_id: String,
    free_space_override_bytes: Option<u64>,
    apk_step_active: bool,
    /// The step line logged last: a step can start more than once.
    logged_step: &'static str,
}

impl BridgeWorkflowHost {
    fn log_line(&self, line: &str) {
        let _ = self.sink.add(JobEvent::Log {
            message: line.to_owned(),
        });
    }

    /// Name the step that starts, as the Android worker does in its log.
    fn log_step(&mut self, line: &'static str) {
        if self.logged_step != line {
            self.logged_step = line;
            self.log_line(line);
        }
    }

    fn check_boundary(&self) -> Result<(), PyError> {
        let (stop, close) = self.control.flags();
        if stop {
            return Err(patch_error("error_cancelled", &[]));
        }
        if close {
            return Err(patch_error("error_close_preserved", &[]));
        }
        Ok(())
    }
}

impl PreparationHost for BridgeWorkflowHost {
    fn check_work_dir(&mut self, directory: &Path) -> Result<(), PyError> {
        self.check_boundary()?;
        check_work_dir(directory, self.free_space_override_bytes)
    }

    fn approve_conversion(&mut self, plan: &Value) -> Result<bool, PyError> {
        self.check_boundary()?;
        let _ = self.sink.add(JobEvent::Phase {
            state: "waiting".to_owned(),
            next_action: "setup_consent".to_owned(),
            run_id: self.run_id.clone(),
        });
        let prompt_id = self.control.next_prompt_id();
        let _ = self.sink.add(JobEvent::Prompt {
            prompt_id: prompt_id.clone(),
            kind: BridgePromptKind::SetupConsent,
            plan_json: plan.to_string(),
        });
        self.control.wait_prompt(&prompt_id)
    }

    fn available_space(&mut self, directory: &Path) -> Option<u64> {
        self.free_space_override_bytes
            .or_else(|| free_space_bytes(directory))
    }

    fn wait_for_downloads(&mut self) -> Result<(), PyError> {
        self.check_boundary()?;
        let _ = self.sink.add(JobEvent::Phase {
            state: "waiting".to_owned(),
            next_action: "downloads_finished".to_owned(),
            run_id: self.run_id.clone(),
        });
        let prompt_id = self.control.next_prompt_id();
        let _ = self.sink.add(JobEvent::Prompt {
            prompt_id: prompt_id.clone(),
            kind: BridgePromptKind::DownloadsWait,
            plan_json: String::new(),
        });
        let _ = self.control.wait_prompt(&prompt_id)?;
        self.check_boundary()
    }

    fn log(&mut self, message: String) {
        self.log_line(&message);
    }

    fn progress(&mut self, done: usize, total: usize) -> Result<(), PyError> {
        if !self.apk_step_active {
            self.apk_step_active = true;
            self.log_step(WorkerStep::PREPARING_APKS);
            let _ = self.sink.add(JobEvent::Step {
                key: "apk".to_owned(),
                state: "active".to_owned(),
                detail: String::new(),
            });
        }
        let _ = self.sink.add(JobEvent::Progress {
            done: done as u64,
            total: total as u64,
        });
        if total > 0 && done >= total {
            self.apk_step_active = false;
            let _ = self.sink.add(JobEvent::Step {
                key: "apk".to_owned(),
                state: "done".to_owned(),
                detail: String::new(),
            });
        }
        self.check_boundary()
    }
}

impl PullHost for BridgeWorkflowHost {
    fn status(&mut self, detail: &str) {
        self.log_step("Reading the game data from the phone");
        let _ = self.sink.add(JobEvent::Step {
            key: "pull".to_owned(),
            state: "active".to_owned(),
            detail: detail.to_owned(),
        });
        let _ = self.sink.add(JobEvent::Status {
            status: detail.to_owned(),
        });
    }

    fn progress(&mut self, received: u64, rate: f64) {
        let _ = self.sink.add(JobEvent::PullProgress {
            bytes_done: received,
            bytes_per_second: rate,
        });
    }

    fn log(&mut self, line: &str) {
        self.log_line(line);
    }

    fn available_space(&mut self, session: &Path) -> Result<u64, PyError> {
        Ok(self
            .free_space_override_bytes
            .or_else(|| free_space_bytes(session))
            .unwrap_or(0))
    }

    fn done(&mut self, version: &str) {
        let _ = self.sink.add(JobEvent::Step {
            key: "pull".to_owned(),
            state: "done".to_owned(),
            detail: version.to_owned(),
        });
        let _ = self.sink.add(JobEvent::Status {
            status: format!("Pulled game data {version}"),
        });
    }
}

impl BuildHost for BridgeWorkflowHost {
    fn control_boundary(&mut self) -> Result<(), PyError> {
        self.check_boundary()
    }

    fn start(&mut self, detail: &str) {
        self.log_step(WorkerStep::BUILDING_TRANSLATION);
        let _ = self.sink.add(JobEvent::Step {
            key: "translate".to_owned(),
            state: "active".to_owned(),
            detail: detail.to_owned(),
        });
        let _ = self.sink.add(JobEvent::Status {
            status: detail.to_owned(),
        });
    }

    fn progress(&mut self, line: &str) -> Result<(), PyError> {
        self.log_line(line);
        self.check_boundary()
    }

    fn log(&mut self, line: &str) {
        self.log_line(line);
    }

    fn done(&mut self, detail: &str) {
        let _ = self.sink.add(JobEvent::Step {
            key: "translate".to_owned(),
            state: "done".to_owned(),
            detail: detail.to_owned(),
        });
        let _ = self.sink.add(JobEvent::Status {
            status: detail.to_owned(),
        });
    }

    fn apply_start(&mut self) {
        self.log_step("Applying package files");
        let _ = self.sink.add(JobEvent::Step {
            key: "install".to_owned(),
            state: "active".to_owned(),
            detail: String::new(),
        });
    }

    fn apply_done(&mut self) {
        let _ = self.sink.add(JobEvent::Step {
            key: "install".to_owned(),
            state: "done".to_owned(),
            detail: String::new(),
        });
    }
}

impl WorkflowHost for BridgeWorkflowHost {
    fn persist_control(&mut self, owner: &mut OwnedRun) -> Result<(), PyError> {
        let (stop, close) = self.control.flags();
        owner.apply_control(stop, close)?;
        Ok(())
    }

    fn register_control(&mut self, owner: &mut OwnedRun) -> Result<(), PyError> {
        self.run_id = owner.run_id.clone();
        let shared = owner.share_control()?;
        self.control.attach(shared);
        self.persist_control(owner)
    }

    fn event(&mut self, state: &str, next_action: &str, run_id: &str) {
        let _ = self.sink.add(JobEvent::Phase {
            state: state.to_owned(),
            next_action: next_action.to_owned(),
            run_id: run_id.to_owned(),
        });
    }

    fn step(&mut self, key: &str, state: &str, detail: &str) {
        let _ = self.sink.add(JobEvent::Step {
            key: key.to_owned(),
            state: state.to_owned(),
            detail: detail.to_owned(),
        });
    }
}

fn default_windows_producer(resources_dir: &Path) -> Option<Value> {
    let executable_path = std::env::current_exe().ok()?;
    let executable = file_identity(&executable_path).ok()?;
    let manifest = tree_manifest(resources_dir, &[]).ok()?;
    let files = manifest.as_object().map(|m| m.len()).unwrap_or(0);
    let manifest_key = identity_key(&manifest).ok()?;
    let bridge_dll = executable_path
        .parent()
        .map(|dir| dir.join("hokace_bridge.dll"))
        .filter(|path| path.is_file());
    let native_module = bridge_dll
        .as_deref()
        .and_then(|path| file_identity(path).ok())
        .unwrap_or_else(|| executable.clone());
    Some(json!({
        "schema": 1,
        "complete": true,
        "kind": "windows-frozen",
        "components": {
            "executable": executable,
            "bundle": {
                "manifest_key": manifest_key,
                "files": files,
            },
            "native": {
                "bridge": native_module,
            },
        },
    }))
}

/// The `serial<TAB>state` rows of `adb devices`. What adb says on stderr while it starts or replaces its
/// server is in the same output, and is not a phone.
fn parse_device_states(output: &str) -> Vec<(String, String)> {
    output
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(serial, state)| (serial.trim().to_owned(), state.trim().to_owned()))
        .collect()
}

/// The model of each phone in `adb devices -l`, by serial.
fn parse_device_models(output: &str) -> HashMap<String, String> {
    output
        .lines()
        .filter_map(|line| {
            let mut columns = line.split_whitespace();
            let serial = columns.next()?;
            let model = columns.find_map(|column| column.strip_prefix("model:"))?;
            Some((serial.to_owned(), model.replace('_', " ")))
        })
        .collect()
}

fn wait_for_device(
    adb_path: &Path,
    selected_serial: Option<&str>,
    control: &JobControl,
    sink: &StreamSink<JobEvent>,
) -> Result<(String, u32), PyError> {
    let _ = sink.add(JobEvent::Step {
        key: "device".to_owned(),
        state: "active".to_owned(),
        detail: "waiting for USB connection".to_owned(),
    });
    let mut adb = AdbDevice::new(adb_path.to_path_buf(), ProcessRunner);
    let _ = adb.run(&["start-server".as_ref()], false);
    let mut hinted = HashSet::new();

    loop {
        let (stop, close) = control.flags();
        if stop {
            return Err(patch_error("error_cancelled", &[]));
        }
        if close {
            return Err(patch_error("error_close_preserved", &[]));
        }

        let output = adb.run(&["devices".as_ref()], true)?;
        let mut rows = parse_device_states(&output);
        if let Some(selected) = selected_serial {
            rows.retain(|(serial, _)| serial == selected);
        }
        if rows.len() == 1 && rows[0].1 == "device" {
            let serial = rows[0].0.clone();
            adb.bind(&serial, None)?;
            let user = adb.assert_target()?;
            let brand = adb
                .shell("getprop ro.product.brand", false)
                .unwrap_or_default();
            let model = adb
                .shell("getprop ro.product.model", false)
                .unwrap_or_default();
            let release = adb
                .shell("getprop ro.build.version.release", false)
                .unwrap_or_default();
            let name = format!("{} {}", brand.trim(), model.trim())
                .trim()
                .to_owned();
            let release = release.trim().to_owned();
            let _ = sink.add(JobEvent::Device {
                status: "device".to_owned(),
                name: name.clone(),
                release: release.clone(),
                connected: true,
            });
            let _ = sink.add(JobEvent::Log {
                message: format!("Phone detected: {name} (Android {release})"),
            });
            let _ = sink.add(JobEvent::Step {
                key: "device".to_owned(),
                state: "done".to_owned(),
                detail: name,
            });
            return Ok((serial, user));
        }

        let status = if rows.len() > 1 {
            "multiple"
        } else if rows.iter().any(|(_, s)| s == "unauthorized") {
            "unauthorized"
        } else {
            "missing"
        };
        if hinted.insert(status.to_owned()) {
            let states: Vec<&str> = rows.iter().map(|(_, s)| s.as_str()).collect();
            let _ = sink.add(JobEvent::Log {
                message: if states.is_empty() {
                    "Waiting for one authorised phone; adb reports no device".to_owned()
                } else {
                    format!("Waiting for one authorised phone; adb reports {states:?}")
                },
            });
            let _ = sink.add(JobEvent::Device {
                status: status.to_owned(),
                name: String::new(),
                release: String::new(),
                connected: false,
            });
        }

        for _ in 0..20 {
            thread::sleep(Duration::from_millis(100));
            let (stop, close) = control.flags();
            if stop {
                return Err(patch_error("error_cancelled", &[]));
            }
            if close {
                return Err(patch_error("error_close_preserved", &[]));
            }
        }
    }
}

/// Poll `adb devices` once.
pub fn windows_poll_usb_status(
    work_dir: String,
    resources_dir: String,
    adb_path_override: Option<String>,
) -> UsbPollResult {
    let adb = match adb_path_override
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        Some(path) => Ok(AdbDevice::new(PathBuf::from(path), ProcessRunner)),
        None => AdbDevice::from_bundle(Path::new(&work_dir), Path::new(&resources_dir)),
    };
    let mut adb = match adb {
        Ok(adb) => adb,
        Err(error) => return poll_result(Err(error), String::new),
    };
    let output = adb.run(&["devices".as_ref()], true);
    poll_result(output, || {
        adb.run(&["devices".as_ref(), "-l".as_ref()], true)
            .unwrap_or_default()
    })
}

fn poll_result(
    output: Result<String, PyError>,
    long_output: impl FnOnce() -> String,
) -> UsbPollResult {
    let rows = match output {
        Ok(output) => parse_device_states(&output),
        Err(error) => {
            return UsbPollResult {
                status: None,
                detail: error.message,
                phones: Vec::new(),
            };
        }
    };
    let mut models = if rows.is_empty() {
        HashMap::new()
    } else {
        parse_device_models(&long_output())
    };
    let phones: Vec<_> = rows
        .into_iter()
        .map(|(serial, state)| UsbPhone {
            model: models.remove(&serial).unwrap_or_default(),
            serial,
            state,
        })
        .collect();
    let (status, detail) = match phones.as_slice() {
        [] => ("missing".to_owned(), String::new()),
        [phone] => (phone.state.clone(), phone.model.clone()),
        _ => {
            let each: Vec<_> = phones
                .iter()
                .map(|phone| format!("{} {}", phone.model, phone.state).trim().to_owned())
                .collect();
            ("multiple".to_owned(), each.join(", "))
        }
    };
    UsbPollResult {
        status: Some(status),
        detail,
        phones,
    }
}

/// Compute lowercase hex SHA-256 of a local file.
#[frb(sync)]
pub fn windows_sha256_file(path: String) -> Result<String, BridgeError> {
    pyos::sha256_file(Path::new(&path)).map_err(|e| BridgeError::from_py_error(&e))
}

/// Discover pending saved runs under `state_dir` (and optionally `work_dir`).
pub fn windows_discover_pending_runs(
    state_dir: String,
    work_dir: Option<String>,
) -> Result<Vec<PendingRunSummary>, BridgeError> {
    let work_path = work_dir.as_deref().filter(|s| !s.is_empty()).map(Path::new);
    let candidates = discover_pending_runs(Path::new(&state_dir), work_path)
        .map_err(|e| BridgeError::from_py_error(&e))?;

    Ok(candidates
        .into_iter()
        .map(|candidate| {
            let value = Value::Object(candidate);
            let record = &value["record"];
            PendingRunSummary {
                kind: value["kind"].as_str().unwrap_or_default().to_owned(),
                root: value["root"].as_str().unwrap_or_default().to_owned(),
                plan: value["plan"].as_str().unwrap_or_default().to_owned(),
                run_id: record["run_id"].as_str().map(str::to_owned),
                action: record["action"].as_str().map(str::to_owned),
                language: record["language"].as_str().map(str::to_owned),
                serial: record["target"]["serial"].as_str().map(str::to_owned),
                lifecycle: record["lifecycle"].as_str().map(str::to_owned),
                record_json: value.to_string(),
            }
        })
        .collect())
}

/// Remove indexed unfinished runs whose working folder no longer exists on disk.
pub fn windows_discard_missing_runs(state_dir: String) -> Result<Vec<String>, BridgeError> {
    discard_missing_runs(Path::new(&state_dir)).map_err(|e| BridgeError::from_py_error(&e))
}

/// Durably request Stop on a running Windows phone workflow (`job_id`).
///
/// Returns `true` if a saved run control record was durably updated, `false` otherwise.
pub fn windows_request_stop(job_id: String) -> Result<bool, BridgeError> {
    let control = CONTROL_REGISTRY
        .lock()
        .expect("control registry lock")
        .get(&job_id)
        .cloned();
    match control {
        Some(ctrl) => ctrl
            .request_stop()
            .map_err(|e| BridgeError::from_py_error(&e)),
        None => Ok(false),
    }
}

/// Durably request Close on a running Windows phone workflow (`job_id`).
///
/// Returns `true` if a saved run control record was durably updated, `false` otherwise.
pub fn windows_request_close(job_id: String) -> Result<bool, BridgeError> {
    let control = CONTROL_REGISTRY
        .lock()
        .expect("control registry lock")
        .get(&job_id)
        .cloned();
    match control {
        Some(ctrl) => ctrl
            .request_close()
            .map_err(|e| BridgeError::from_py_error(&e)),
        None => Ok(false),
    }
}

/// Answer an active operator prompt (`SetupConsent` or `DownloadsWait`) on `job_id`.
pub fn windows_respond_prompt(
    job_id: String,
    prompt_id: String,
    approved: bool,
) -> Result<bool, BridgeError> {
    let control = CONTROL_REGISTRY
        .lock()
        .expect("control registry lock")
        .get(&job_id)
        .cloned();
    match control {
        Some(ctrl) => {
            ctrl.respond_prompt(prompt_id, approved);
            Ok(true)
        }
        None => Ok(false),
    }
}

/// Run the Windows phone USB workflow directly in Rust (`hokace_core::patcher_core::run_process`).
pub fn windows_run_phone_workflow(
    job_id: String,
    request: WindowsPhoneRequest,
    sink: StreamSink<JobEvent>,
) {
    let control = Arc::new(JobControl::new(request.initial_stop_requested));
    {
        let mut map = CONTROL_REGISTRY.lock().expect("control registry lock");
        if map.contains_key(&job_id) {
            let _ = sink.add(JobEvent::Failed {
                error: BridgeError {
                    code: "session_state".to_owned(),
                    keys: vec!["error_run_busy".to_owned()],
                    values: Vec::new(),
                    detail: format!("Job {job_id} is already running"),
                },
            });
            return;
        }
        map.insert(job_id.clone(), Arc::clone(&control));
    }
    let _guard = RegistryGuard {
        job_id: job_id.clone(),
    };

    let state_path = Path::new(&request.state_dir);
    let work_path = Path::new(&request.work_dir);
    let resources_path = Path::new(&request.resources_dir);

    let adb_path = if !request.adb_path.trim().is_empty() {
        PathBuf::from(&request.adb_path)
    } else {
        let should_stage_adb = if request.recovery_only {
            match discover_pending_runs(state_path, Some(work_path)) {
                Ok(candidates) => !candidates.is_empty(),
                Err(error) => {
                    let _ = sink.add(JobEvent::Failed {
                        error: BridgeError::from_py_error(&error),
                    });
                    return;
                }
            }
        } else {
            true
        };
        if should_stage_adb {
            match AdbDevice::from_bundle(work_path, resources_path) {
                Ok(_) => work_path.join("adb").join("adb.exe"),
                Err(error) => {
                    let _ = sink.add(JobEvent::Failed {
                        error: BridgeError::from_py_error(&error),
                    });
                    return;
                }
            }
        } else {
            work_path.join("adb").join("adb.exe")
        }
    };

    let parsed_producer = match request
        .producer_json
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => match serde_json::from_str::<Value>(raw) {
            Ok(value) => Some(value),
            Err(error) => {
                let _ = sink.add(JobEvent::Failed {
                    error: BridgeError {
                        code: "invalid_input".to_owned(),
                        keys: Vec::new(),
                        values: Vec::new(),
                        detail: error.to_string(),
                    },
                });
                return;
            }
        },
        None => default_windows_producer(resources_path),
    };

    let mut host = BridgeWorkflowHost {
        control: Arc::clone(&control),
        sink: sink.clone(),
        run_id: String::new(),
        free_space_override_bytes: request.free_space_override_bytes,
        apk_step_active: false,
        logged_step: "",
    };
    let boundary_control = Arc::clone(&control);
    let mut boundary = move || -> Result<(), PyError> {
        let (stop, close) = boundary_control.flags();
        if stop {
            return Err(patch_error("error_cancelled", &[]));
        }
        if close {
            return Err(patch_error("error_close_preserved", &[]));
        }
        Ok(())
    };

    let selected_serial = request.selected_serial.clone();
    let free_override = request.free_space_override_bytes;
    let language = request.language;
    let remove = request.remove;
    let select_adb_path = adb_path.clone();
    let select_control = Arc::clone(&control);
    let select_sink = sink.clone();

    let outcome = patcher_core::run_process(
        ProcessRequest {
            state: state_path,
            adb: &adb_path,
            work: work_path,
            resources: resources_path,
            producer: parsed_producer.as_ref(),
            language: language.as_code(),
            remove,
            recovery_only: request.recovery_only,
            explicit_retry: request.explicit_retry,
        },
        &mut host,
        &mut boundary,
        |work| {
            check_work_dir(work, free_override)?;
            let _ = select_sink.add(JobEvent::Log {
                message: format!("Working folder: {}", work.display()),
            });
            if !remove {
                let _ = select_sink.add(JobEvent::Log {
                    message: match language {
                        BridgeLanguage::En => "Language: English".to_owned(),
                        BridgeLanguage::Id => "Language: Bahasa Indonesia".to_owned(),
                    },
                });
            }
            wait_for_device(
                &select_adb_path,
                selected_serial.as_deref(),
                &select_control,
                &select_sink,
            )
        },
    );

    match outcome {
        Ok(receipt) => {
            let run_id = receipt
                .get("run_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            if receipt.get("nothing_to_recover") == Some(&Value::Bool(true)) {
                let _ = sink.add(JobEvent::Phase {
                    state: "nothing_to_recover".to_owned(),
                    next_action: "none".to_owned(),
                    run_id: String::new(),
                });
                let _ = sink.add(JobEvent::Completed {
                    report_json: receipt.to_string(),
                });
            } else if receipt.get("outcome").and_then(Value::as_str) == Some("stopped_consistent") {
                let _ = sink.add(JobEvent::Phase {
                    state: "cancelled".to_owned(),
                    next_action: "idle".to_owned(),
                    run_id,
                });
                let _ = sink.add(JobEvent::Failed {
                    error: BridgeError::from_py_error(&patch_error("error_cancelled", &[])),
                });
            } else {
                let _ = sink.add(JobEvent::Phase {
                    state: "verified_complete".to_owned(),
                    next_action: "open_game".to_owned(),
                    run_id,
                });
                let report = receipt.get("result").unwrap_or(&receipt);
                let _ = sink.add(JobEvent::Completed {
                    report_json: report.to_string(),
                });
            }
        }
        Err(error) => {
            let _ = sink.add(JobEvent::Failed {
                error: BridgeError::from_py_error(&error),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn poll(output: &str) -> (Option<String>, String) {
        let result = poll_result(Ok(output.to_owned()), String::new);
        (result.status, result.detail)
    }

    #[test]
    fn a_starting_adb_server_is_not_a_phone() {
        let starting = "* daemon not running; starting now at tcp:5037\n\
                        * daemon started successfully";
        assert_eq!(
            poll(&format!("List of devices attached\n\n{starting}")),
            (Some("missing".to_owned()), String::new())
        );
        assert_eq!(
            poll(&format!(
                "List of devices attached\nFAKE1\tdevice\n\n{starting}"
            )),
            (Some("device".to_owned()), String::new())
        );
    }

    #[test]
    fn a_poll_says_what_adb_sees_without_serial_numbers() {
        for state in ["device", "unauthorized", "offline"] {
            assert_eq!(
                poll(&format!("List of devices attached\nFAKE1\t{state}")),
                (Some(state.to_owned()), String::new())
            );
        }
        assert_eq!(
            poll("List of devices attached\nFAKE1\tdevice\nemulator-5554\toffline"),
            (Some("multiple".to_owned()), "device, offline".to_owned())
        );
    }

    #[test]
    fn several_phones_can_be_told_apart() {
        let long = "List of devices attached\n\
                    FAKE1                  device product:e3q model:SM_S928B device:e3q transport_id:1\n\
                    FAKE2                  unauthorized transport_id:2";
        let result = poll_result(
            Ok("List of devices attached\nFAKE1\tdevice\nFAKE2\tunauthorized".to_owned()),
            || long.to_owned(),
        );
        assert_eq!(result.detail, "SM S928B device, unauthorized");
        let phone = |serial: &str, model: &str, state: &str| UsbPhone {
            serial: serial.to_owned(),
            model: model.to_owned(),
            state: state.to_owned(),
        };
        assert_eq!(
            result.phones,
            [
                phone("FAKE1", "SM S928B", "device"),
                phone("FAKE2", "", "unauthorized"),
            ]
        );
    }

    #[test]
    fn a_connected_phone_gives_its_model_to_the_log() {
        let result = poll_result(
            Ok("List of devices attached\nFAKE1\tdevice".to_owned()),
            || "FAKE1  device product:e3q model:SM_S928B device:e3q transport_id:1".to_owned(),
        );
        assert_eq!(result.status.as_deref(), Some("device"));
        assert_eq!(result.detail, "SM S928B");
    }

    #[test]
    fn a_poll_says_why_adb_could_not_run() {
        let missing = std::env::temp_dir()
            .join("hokace-no-such-folder")
            .join("adb.exe");
        let result = windows_poll_usb_status(
            String::new(),
            String::new(),
            Some(missing.display().to_string()),
        );
        assert_eq!(result.status, None);
        assert!(!result.detail.is_empty());
    }
}
