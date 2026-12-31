//! Orchestration for the owned Windows mobile workflow.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use serde_json::{Map, Value, json};

use crate::{
    adb_device::{AdbDevice, ProcessRunner, Runner, patch_error},
    apk_preparation::{
        NormalPreparation, RecoveryApks, apk_manifest, convert_installed_source,
        finish_setup_update, install_prepared, manifest_to_install, phone_refusal, prepare_access,
        prepare_normal, recover_first_setup, retire_preparation, verify_prepared,
    },
    device_transaction::{
        DeviceTransaction, FileTransport, Finalization, FinalizationApks, durable_copy,
        publish_retention, validate_journal,
    },
    device_transport::{RESERVE_BYTES, ShellTransport},
    game_data_pull::{PullHost, pull_game_data},
    patch_session::{
        ApkJournal, Env, Operation, OwnedRun, PACKAGE, RESOLVED, Resume, RunStore, SavedRun,
        SystemEnv, exact_root, resume_point, session_key,
    },
    pyos,
    run_artifacts::{RECEIPT_NAME, file_identity, identity_key, read_record, verify_receipt},
    scan::{PyError, PyErrorDetail},
    translation_payload::{BuildHost, FreshBuild, stage_and_apply},
    windows_checkpoints::{Checkpoints, PreparedApks, prune_sessions, publish_snapshot},
};

fn saved_result(owner: &OwnedRun, directory: &Path) -> Result<Value, PyError> {
    let state = |detail: &str| patch_error("error_run_state", &[("detail", detail)]);
    let root = Checkpoints::new(owner, directory)?
        .build_root()
        .ok_or_else(|| state("Missing saved result"))?;
    let relative = root
        .strip_prefix(directory)
        .map_err(|_| state("Build outside data session"))?;
    let summary = root.join("device_patch_summary.json");
    let binding = read_record(&directory.join("transaction-meta/result-binding.json"))?;
    if !binding
        .as_object()
        .is_some_and(|fields| fields.len() == 4 && fields.contains_key("receipt"))
        || binding["schema"] != 1
        || binding["root"] != relative.to_string_lossy().replace('\\', "/")
        || binding["summary"] != file_identity(&summary)?
    {
        return Err(state("Saved result differs from transaction"));
    }
    if !binding["receipt"].is_null() {
        let receipt = verify_receipt(&root, None, None, Some("staged"))?;
        if receipt["run_id"] != owner.run_id
            || binding["receipt"] != file_identity(&root.join(RECEIPT_NAME))?
        {
            return Err(state("Saved build receipt differs"));
        }
    }
    read_record(&summary)
}

pub enum RollbackOutcome {
    Reapplied,
    NeedsRestage { cycle: u64 },
}

/// Retire the rolled-back generation. If available, carry forward a verified
/// snapshot by copying its originals into a new owned generation.
pub fn restage_after_rollback(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
    producer: Option<&Value>,
    available_space: impl FnOnce(&Path) -> Option<u64>,
) -> Result<Option<PathBuf>, PyError> {
    let state = |detail: &str| patch_error("error_run_state", &[("detail", detail)]);
    let mut journal = ApkJournal::new(owner, false)?;
    let apks = journal.record["apks"].clone();
    let mut transport = ShellTransport {
        adb: &mut *adb,
        reserve_bytes: RESERVE_BYTES,
    };
    let (session, directory, cycle) = {
        let transaction = DeviceTransaction::new(
            owner,
            ShellTransport {
                adb: &mut *transport.adb,
                reserve_bytes: RESERVE_BYTES,
            },
        )?;
        let record = transaction
            .record
            .as_ref()
            .filter(|record| record["phase"] == "rolled_back")
            .ok_or_else(|| state("Restaging requires a completed rollback"))?;
        (
            transaction.session.clone(),
            exact_root(&transaction.directory)?,
            record["cycle"].as_u64().expect("validated cycle"),
        )
    };
    let new_snapshot = if producer.is_some() {
        let live = transport.inventory(&session)?;
        let checkpoint = Checkpoints::new(owner, &directory)?;
        checkpoint.verify_snapshot(&apks, &live)?;
        let saved = checkpoint.snapshot()?;
        let files = saved["files"].as_object().expect("validated snapshot");
        let needed = files
            .values()
            .fold(0u64, |sum, entry| {
                sum.saturating_add(entry["size"].as_u64().expect("validated size"))
            })
            .saturating_mul(3)
            .saturating_add(8 * 1024 * 1024 * 1024);
        let free = available_space(&owner.root).unwrap_or(0);
        if free < needed {
            return Err(patch_error(
                "error_work_dir_full",
                &[
                    ("path", &owner.root.to_string_lossy()),
                    ("free", &format!("{:.1}", free as f64 / 1024f64.powi(3))),
                ],
            ));
        }
        let parent = exact_root(&owner.root.join("sessions"))?;
        let token = SystemEnv.uuid4();
        let target = parent.join(&token);
        fs::create_dir(&target).map_err(|error| PyError::os(&error, &target))?;
        let recovery = target.join("recovery");
        fs::create_dir(&recovery).map_err(|error| PyError::os(&error, &recovery))?;
        for name in files.keys() {
            let path = recovery.join(name);
            let parent = path.parent().expect("snapshot file parent");
            fs::create_dir_all(parent).map_err(|error| PyError::os(&error, parent))?;
            durable_copy(&directory.join("recovery").join(name), &path)?;
        }
        crate::run_artifacts::verify_manifest(&recovery, &saved["files"], &[])?;
        for name in ["recovery-manifest.json", crate::game_data_pull::PULL_RECORD] {
            durable_copy(&directory.join(name), &target.join(name))?;
        }
        Some((token, target))
    } else {
        None
    };
    install_prepared(
        transport.adb,
        owner,
        &mut journal,
        "normal",
        &format!("restage_normal_{cycle}"),
        true,
    )?;
    let mut children = owner.record.as_ref().expect("owned run")["children"]
        .as_object()
        .expect("validated children")
        .clone();
    children.insert(format!("retired_{session}"), json!(session));
    for name in ["data_session", "snapshot_attempt", "build_attempt"] {
        children.remove(name);
    }
    if let Some((token, _)) = &new_snapshot {
        children.insert("data_session".into(), json!(token));
    }
    owner.update(&Map::from_iter([("children".into(), json!(children))]))?;
    if let Some((_, target)) = new_snapshot {
        publish_snapshot(owner, &target, &apks, producer)?;
        Ok(Some(target))
    } else {
        Ok(None)
    }
}

/// Restore the original bytes, then reuse a build only if its current proof verifies.
pub fn rollback_saved_install(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
    producer: Option<&Value>,
) -> Result<RollbackOutcome, PyError> {
    let mut journal = ApkJournal::new(owner, false)?;
    verify_prepared(owner, &mut journal, "normal")?;
    verify_prepared(owner, &mut journal, "access")?;
    let normal = journal.record["apks"]["normal"].clone();
    let reserve_bytes = normal["size"]
        .as_u64()
        .expect("validated size")
        .saturating_add(RESERVE_BYTES);
    let session = owner.record.as_ref().expect("owned run")["children"]["data_session"]
        .as_str()
        .ok_or_else(|| {
            patch_error(
                "error_run_state",
                &[("detail", "Missing data session authority")],
            )
        })?;
    let directory = exact_root(&owner.root.join("sessions").join(session))?;
    let mut transport = ShellTransport {
        adb: &mut *adb,
        reserve_bytes,
    };
    let cycle = {
        let transaction = DeviceTransaction::new(
            owner,
            ShellTransport {
                adb: &mut *transport.adb,
                reserve_bytes,
            },
        )?;
        transaction.verify_material(false)?;
        transaction.record.as_ref().expect("verified journal")["cycle"]
            .as_u64()
            .expect("validated cycle")
    };
    RecoveryApks.ensure_access(owner, &mut transport, &format!("recovery_access_{cycle}"))?;
    journal.record = journal.load(owner)?;
    {
        let mut transaction = DeviceTransaction::new(
            owner,
            ShellTransport {
                adb: &mut *transport.adb,
                reserve_bytes,
            },
        )?;
        if transaction.record.as_ref().expect("verified journal")["phase"] != "rolled_back" {
            transaction.rollback()?;
        }
    }
    if owner.winding_down() {
        install_prepared(
            transport.adb,
            owner,
            &mut journal,
            "normal",
            &format!("cancel_normal_{cycle}"),
            true,
        )?;
        if transport.adb.installed_identity()?.as_ref() != Some(&normal) {
            owner.update(&Map::from_iter([("lifecycle".into(), json!("attention"))]))?;
            return Err(patch_error(
                "error_apk_identity",
                &[("detail", "Cannot prove stopped game consistency")],
            ));
        }
        owner.update(&Map::from_iter([(
            "lifecycle".into(),
            json!("normal_verified"),
        )]))?;
        owner.update(&Map::from_iter([("lifecycle".into(), json!("cancelled"))]))?;
        publish_retention(owner, &directory)?;
        return Err(patch_error("error_cancelled", &[]));
    }
    let build = (|| {
        let Some(producer) = producer else {
            return Ok(None);
        };
        let checkpoint = Checkpoints::new(owner, &directory)?;
        let identity = checkpoint.identity(&journal.record["apks"], producer, false)?;
        checkpoint.verify_build(&identity).map(Some)
    })();
    match build {
        Ok(Some(_)) => {
            for lifecycle in ["staged", "applying"] {
                owner.update(&Map::from_iter([("lifecycle".into(), json!(lifecycle))]))?;
            }
            DeviceTransaction::new(owner, transport)?.reapply()?;
            Ok(RollbackOutcome::Reapplied)
        }
        Ok(None) => Ok(RollbackOutcome::NeedsRestage { cycle }),
        Err(error)
            if error.class == "ArtifactError"
                || matches!(
                    error.detail.as_deref(),
                    Some(crate::scan::PyErrorDetail::Os { .. })
                ) =>
        {
            Ok(RollbackOutcome::NeedsRestage { cycle })
        }
        Err(error) => Err(error),
    }
}

/// Finish a saved file transaction using only retained evidence and the bound ADB client.
pub fn finish_saved_install(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
    mut persist_control: impl FnMut(&mut OwnedRun) -> Result<(), PyError>,
) -> Result<Value, PyError> {
    let mut journal = ApkJournal::new(owner, false)?;
    let normal_path = verify_prepared(owner, &mut journal, "normal")?;
    verify_prepared(owner, &mut journal, "access")?;
    let normal = journal.record["apks"]["normal"].clone();
    let access = &journal.record["apks"]["access"];
    let reserve_bytes = file_identity(&normal_path)?["size"]
        .as_u64()
        .expect("file identity size")
        .saturating_add(RESERVE_BYTES);
    let session = owner.record.as_ref().expect("owned run")["children"]["data_session"]
        .as_str()
        .ok_or_else(|| {
            patch_error(
                "error_run_state",
                &[("detail", "Missing data session authority")],
            )
        })?;
    let directory = exact_root(&owner.root.join("sessions").join(session))?;
    let result = saved_result(owner, &directory)?;
    let control = owner.control();
    {
        let mut transaction = DeviceTransaction::new(
            owner,
            ShellTransport {
                adb: &mut *adb,
                reserve_bytes,
            },
        )?;
        transaction.verify_material(false)?;
        if transaction.finish(access, &normal, &mut RecoveryApks)? == Finalization::Committed {
            let mut saver = None;
            return transaction.publish_completion(&result, |owner| {
                // The first drain follows proof hashing. Hold through the second drain,
                // receipt publication and terminal transition, as Python does.
                if let Some(control) = &control {
                    saver.get_or_insert_with(|| control.lock_saver());
                }
                persist_control(owner)
            });
        }
    }
    if adb.installed_identity()?.as_ref() != Some(&normal) {
        owner.update(&Map::from_iter([("lifecycle".into(), json!("attention"))]))?;
        return Err(patch_error(
            "error_apk_identity",
            &[("detail", "Cannot prove stopped game consistency")],
        ));
    }
    owner.update(&Map::from_iter([("lifecycle".into(), json!("cancelled"))]))?;
    publish_retention(owner, &directory)?;
    Err(patch_error("error_cancelled", &[]))
}

pub trait PreparationHost {
    fn check_work_dir(&mut self, directory: &Path) -> Result<(), PyError>;
    fn approve_conversion(&mut self, plan: &Value) -> Result<bool, PyError>;
    fn available_space(&mut self, directory: &Path) -> Option<u64>;
    fn wait_for_downloads(&mut self) -> Result<(), PyError>;
    fn log(&mut self, message: String);
    fn progress(&mut self, done: usize, total: usize) -> Result<(), PyError>;
}

pub trait WorkflowHost: PreparationHost + PullHost + BuildHost {
    fn persist_control(&mut self, owner: &mut OwnedRun) -> Result<(), PyError>;

    fn register_control(&mut self, _owner: &mut OwnedRun) -> Result<(), PyError> {
        Ok(())
    }

    fn event(&mut self, _state: &str, _next_action: &str, _run_id: &str) {}

    fn step(&mut self, _key: &str, _state: &str, _detail: &str) {}
}

pub struct RunRequest<'a> {
    pub store: &'a Arc<RunStore>,
    pub work: &'a Path,
    pub resources: &'a Path,
    pub producer: Option<&'a Value>,
    pub language: &'a str,
    pub remove: bool,
    pub recovery_only: bool,
    pub explicit_retry: bool,
}

/// Inputs for a Windows host using the packaged ADB process and on-disk run registry.
pub struct ProcessRequest<'a> {
    pub state: &'a Path,
    pub adb: &'a Path,
    pub work: &'a Path,
    pub resources: &'a Path,
    pub producer: Option<&'a Value>,
    pub language: &'a str,
    pub remove: bool,
    pub recovery_only: bool,
    pub explicit_retry: bool,
}

/// Minimum free space (8 GiB) required before starting a fresh mobile workflow run.
pub const MIN_FREE_BYTES: u64 = 8 * 1024 * 1024 * 1024;

/// Free bytes available on the drive holding `path` (or its nearest existing parent).
pub fn free_space_bytes(path: &Path) -> Option<u64> {
    #[cfg(windows)]
    {
        crate::pc_edition::windows_host::free_space_bytes(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

/// Ensure `path` is writable and has at least `MIN_FREE_BYTES` available.
pub fn check_work_dir(path: &Path, free_override: Option<u64>) -> Result<(), PyError> {
    let probe = path.join(".write-test");
    if let Err(error) = fs::create_dir_all(path)
        .and_then(|()| fs::write(&probe, b"ok"))
        .and_then(|()| fs::remove_file(&probe))
    {
        return Err(patch_error(
            "error_work_dir_unusable",
            &[
                ("path", &path.to_string_lossy()),
                ("error", &error.to_string()),
            ],
        ));
    }
    let free = free_override
        .or_else(|| free_space_bytes(path))
        .unwrap_or(0);
    if free < MIN_FREE_BYTES {
        return Err(patch_error(
            "error_work_dir_full",
            &[
                ("path", &path.to_string_lossy()),
                ("free", &format!("{:.1}", free as f64 / 1024f64.powi(3))),
            ],
        ));
    }
    Ok(())
}

/// Discover pending saved runs under `state` (and optionally `work`).
pub fn discover_pending_runs(
    state: &Path,
    work: Option<&Path>,
) -> Result<Vec<crate::patch_session::Candidate>, PyError> {
    RunStore::new(state, Arc::new(SystemEnv))?.discover(work)
}

/// Remove saved-run registry entries under `state` whose working folder no longer exists on disk.
pub fn discard_missing_runs(state: &Path) -> Result<Vec<String>, PyError> {
    RunStore::new(state, Arc::new(SystemEnv))?.discard_missing_runs()
}

/// Run the mobile workflow without a language runtime or an in-process ADB implementation.
///
/// The host handles operator prompts and progress. Share the run's control handle from
/// `WorkflowHost::register_control` to durably acknowledge Stop and Close from another thread.
/// The boundary callback polls that same host state during long ADB reads.
/// Phone selection is deferred until a fresh run actually needs it.
pub fn run_process(
    request: ProcessRequest<'_>,
    host: &mut impl WorkflowHost,
    boundary: &mut dyn FnMut() -> Result<(), PyError>,
    select_phone: impl FnOnce(&Path) -> Result<(String, u32), PyError>,
) -> Result<Value, PyError> {
    let store = Arc::new(RunStore::new(request.state, Arc::new(SystemEnv))?);
    let mut adb = AdbDevice::new(request.adb.to_owned(), ProcessRunner);
    adb.boundary = Some(boundary);
    run(
        &mut adb,
        RunRequest {
            store: &store,
            work: request.work,
            resources: request.resources,
            producer: request.producer,
            language: request.language,
            remove: request.remove,
            recovery_only: request.recovery_only,
            explicit_retry: request.explicit_retry,
        },
        host,
        |_, work| select_phone(work),
    )
}

/// Discover and claim pending work before asking the host to select a phone for a fresh run.
pub fn run<R: Runner>(
    adb: &mut AdbDevice<'_, R>,
    request: RunRequest<'_>,
    host: &mut impl WorkflowHost,
    select_phone: impl FnOnce(&mut AdbDevice<'_, R>, &Path) -> Result<(String, u32), PyError>,
) -> Result<Value, PyError> {
    let candidates = request.store.discover(Some(request.work))?;
    if let Some(candidate) = candidates.first() {
        let root = candidate["root"].as_str().expect("discovered root");
        if candidate["kind"] != "authorized" {
            return Err(patch_error("error_run_pending", &[("detail", root)]));
        }
        let saved = &candidate["record"];
        let target = &saved["target"];
        let run_id = saved["run_id"].as_str().expect("validated run ID");
        let mut owner = OwnedRun::new(request.store, Path::new(root), target, Some(run_id))?;
        let lifecycle = owner.record.as_ref().expect("claimed record")["lifecycle"]
            .as_str()
            .expect("validated lifecycle");
        if RESOLVED.contains(&lifecycle) {
            if request.recovery_only {
                return Ok(json!({"nothing_to_recover":true}));
            }
            return Err(patch_error("error_run_pending", &[("detail", root)]));
        }
        let serial = target["serial"].as_str().expect("validated serial");
        let user = target["android_user"]
            .as_u64()
            .and_then(|user| u32::try_from(user).ok())
            .ok_or_else(|| patch_error("error_run_target", &[("detail", serial)]))?;
        host.register_control(&mut owner)?;
        adb.bind(serial, Some(user))?;
        host.persist_control(&mut owner)?;
        if request.explicit_retry {
            owner.rearm_idempotent()?;
        }
        host.event("continuing", "reconcile", &owner.run_id);
        return continue_run(adb, &mut owner, request.resources, request.producer, host);
    }
    if request.recovery_only {
        return Ok(json!({"nothing_to_recover":true}));
    }
    let (serial, user) = select_phone(adb, request.work)?;
    adb.bind(&serial, Some(user))?;
    adb.assert_target()?;
    let target = json!({"serial": serial, "android_user":user, "package":PACKAGE});
    let mut owner = OwnedRun::new(request.store, request.work, &target, None)?;
    owner.authorize(
        if request.remove {
            "remove"
        } else {
            "translate"
        },
        request.language,
    )?;
    host.register_control(&mut owner)?;
    host.persist_control(&mut owner)?;
    owner.update(&Map::from_iter([("lifecycle".into(), json!("preparing"))]))?;
    continue_run(adb, &mut owner, request.resources, request.producer, host)
}

/// Continue an authorized run using the saved state and the current producer.
pub fn continue_run(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
    resources: &Path,
    producer: Option<&Value>,
    host: &mut impl WorkflowHost,
) -> Result<Value, PyError> {
    loop {
        host.persist_control(owner)?;
        if let Err(error) = wait_for_saved_device(adb, owner, host) {
            return match recover_failed_dispatch(adb, owner, host) {
                Ok(Some(result)) => Ok(result),
                Ok(None) => Err(error),
                Err(failure) => Err(failure),
            };
        }
        let retries = owner.record.as_ref().expect("owned run")["retry"]
            .as_object()
            .expect("validated retries");
        let progress = Value::Object(
            retries
                .iter()
                .filter(|(key, _)| !key.starts_with("control_reconcile_"))
                .map(|(key, entry)| {
                    (
                        key.clone(),
                        json!({"attempts":entry["attempts"], "completed":entry["completed"]}),
                    )
                })
                .collect(),
        );
        let guard = format!("control_reconcile_{}", identity_key(&progress)?);
        let prior = &retries.get(&guard);
        owner.dispatch_read_only =
            prior.is_some_and(|item| item["exhausted"] == true || item["completed"] == true);
        let started = !owner.dispatch_read_only;
        if started {
            owner.begin_attempt(&guard, false, true)?;
        }
        let result = match dispatch_run(adb, owner, resources, producer, host) {
            Ok(result) => Ok(result),
            Err(original) => match recover_failed_dispatch(adb, owner, host) {
                Ok(Some(result)) => Ok(result),
                Ok(None) => Err(original),
                // The refusals used up the attempts, so they are still what the player must fix.
                Err(failure)
                    if phone_refusal(&original)
                        && session_key(&failure) == Some("error_run_retry") =>
                {
                    Err(original)
                }
                Err(failure) => Err(failure),
            },
        };
        let failure = match result {
            Ok(result) => {
                if started {
                    owner.complete_attempt(&guard, true)?;
                }
                let record = owner.record.as_ref().expect("owned run");
                if record["lifecycle"] == "finalized"
                    && let Some(session) = record["children"]["data_session"].as_str()
                {
                    let keep = owner.root.join("sessions").join(session);
                    // A cache cleanup failure cannot undo a verified install.
                    let _ = prune_sessions(owner, &keep);
                }
                return Ok(result);
            }
            Err(error) => error,
        };
        let record = owner.record.as_ref().expect("owned run");
        if owner.winding_down()
            || RESOLVED.contains(&record["lifecycle"].as_str().unwrap_or_default())
            || matches!(
                failure.detail.as_deref(), Some(PyErrorDetail::PatchKey { key, .. })
                    if key == "error_close_preserved"
            )
        {
            return Err(failure);
        }
        let transient = failure.class == "TimeoutExpired"
            || matches!(
                failure.detail.as_deref(), Some(PyErrorDetail::PatchKey { key, .. })
                    if matches!(key.as_str(), "error_adb_failed" | "error_read_failed" | "error_install_failed" | "error_normal_recovery")
            );
        if started && record["retry"][&guard]["completed"] != true {
            owner.record_failure(
                &guard,
                if transient {
                    "transport_reconciliation"
                } else {
                    "dispatch_failed"
                },
            )?;
        }
        if !transient
            || !started
            || owner.record.as_ref().expect("owned run")["retry"][&guard]["exhausted"] == true
        {
            return Err(failure);
        }
        host.event("continuing", "reconcile", &owner.run_id);
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if host.control_boundary().is_err() {
                // Re-enter the owned dispatch so control is saved and recovery runs.
                break;
            }
        }
    }
}

fn wait_for_saved_device(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &OwnedRun,
    host: &mut impl WorkflowHost,
) -> Result<(), PyError> {
    let serial = owner.target["serial"].as_str().expect("validated serial");
    let mut polls = 10;
    let mut waited = false;
    loop {
        host.control_boundary()?;
        let devices = adb.run(&["devices".as_ref()], true)?;
        if devices.lines().skip(1).any(|line| {
            let mut columns = line.split_whitespace();
            columns.next() == Some(serial)
                && columns.next() == Some("device")
                && columns.next().is_none()
        }) {
            if waited {
                host.event("continuing", "reconcile", &owner.run_id);
            }
            return Ok(());
        }
        waited = true;
        host.event("waiting", "connect_saved_phone", &owner.run_id);
        for _ in 0..polls {
            std::thread::sleep(Duration::from_millis(100));
            host.control_boundary()?;
        }
        polls = (polls + 10).min(50);
    }
}

fn dispatch_run(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
    resources: &Path,
    producer: Option<&Value>,
    host: &mut impl WorkflowHost,
) -> Result<Value, PyError> {
    match continue_preparation(adb, owner, resources, producer, host)? {
        Resume::FinishInstall => {}
        Resume::RollbackThenContinue => {
            if let RollbackOutcome::NeedsRestage { .. } =
                rollback_saved_install(adb, owner, producer)?
            {
                restage_after_rollback(adb, owner, producer, |path| {
                    PreparationHost::available_space(host, path)
                })?;
                run_file_stages(adb, owner, resources, producer, host)?;
            }
        }
        Resume::ResumeStages => run_file_stages(adb, owner, resources, producer, host)?,
        step => return Err(patch_error("error_run_state", &[("detail", step.value())])),
    }
    host.persist_control(owner)?;
    host.step("restore", "active", "");
    let receipt = finish_saved_install(adb, owner, |owner| host.persist_control(owner))?;
    host.step("restore", "done", "");
    Ok(receipt)
}

fn recover_failed_dispatch(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
    host: &mut impl WorkflowHost,
) -> Result<Option<Value>, PyError> {
    let Some(record) = &owner.record else {
        return Ok(None);
    };
    if crate::patch_session::RESOLVED.contains(&record["lifecycle"].as_str().unwrap_or_default()) {
        if record["lifecycle"] == "cancelled" {
            host.event("cancelled", "idle", &owner.run_id);
        }
        return Ok(None);
    }
    // A live Stop or Close must interrupt dispatch but cannot interrupt safety repair.
    let boundary = adb.boundary.take();
    let result = repair_failed_dispatch(adb, owner, host);
    adb.boundary = boundary;
    if result.is_err()
        && owner
            .record
            .as_ref()
            .is_some_and(|record| record["lifecycle"] != "cancelled")
    {
        owner.update(&Map::from_iter([("lifecycle".into(), json!("attention"))]))?;
        host.event("attention", "restore_normal", &owner.run_id);
    }
    result
}

fn repair_failed_dispatch(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
    host: &mut impl WorkflowHost,
) -> Result<Option<Value>, PyError> {
    host.persist_control(owner)?;
    let record = owner.record.as_ref().expect("owned run");
    let stopped = owner.winding_down();
    let transaction = if let Some(session) = record["children"]["data_session"].as_str() {
        let path = owner
            .root
            .join("sessions")
            .join(session)
            .join("file-transaction.json");
        if pyos::exists(&path)? {
            exact_root(path.parent().expect("transaction parent"))?;
            let transaction = read_record(&path)?;
            validate_journal(&transaction, &owner.run_id, &owner.target, session)?;
            Some(transaction)
        } else {
            None
        }
    } else {
        None
    };
    let phase = transaction.as_ref().and_then(|tx| tx["phase"].as_str());
    if matches!(phase, Some("finalizing" | "finalized")) {
        return finish_saved_install(adb, owner, |owner| host.persist_control(owner)).map(Some);
    }
    let mut journal = if record["children"].get("apk_session").is_some() {
        Some(ApkJournal::new(owner, false)?)
    } else {
        None
    };
    let rollback = matches!(phase, Some("prepared" | "applying" | "rollback"))
        || stopped && phase == Some("payload_verified");
    if rollback {
        let tx = transaction.as_ref().expect("present transaction");
        let cycle = tx["cycle"].as_u64().expect("validated cycle");
        let operation = if stopped {
            "stop_repair".into()
        } else {
            format!("rollback_{cycle}")
        };
        let mut transport = ShellTransport {
            adb: &mut *adb,
            reserve_bytes: RESERVE_BYTES,
        };
        RecoveryApks.ensure_access(owner, &mut transport, &operation)?;
        DeviceTransaction::new(owner, transport)?.rollback()?;
    }
    if journal.is_some() || stopped {
        let mut observed = adb.installed_identity()?;
        if let Some(journal) = &mut journal {
            journal.record = journal.load(owner)?;
            if observed
                .as_ref()
                .is_some_and(|apk| journal.record["apks"].get("access") == Some(apk))
            {
                install_prepared(adb, owner, journal, "normal", "failure_cleanup", true)?;
                observed = adb.installed_identity()?;
            }
        }
        if stopped && (rollback || matches!(phase, None | Some("rolled_back"))) {
            let mut trusted = observed
                .as_ref()
                .is_some_and(|apk| apk["debuggable"] == false);
            if let Some(journal) = &journal {
                let saved = &journal.record;
                let retries = owner.record.as_ref().expect("owned run")["retry"]
                    .as_object()
                    .expect("validated retries");
                let pre_mutation = saved["installs"]
                    .as_object()
                    .expect("validated installs")
                    .is_empty()
                    && (saved["setup"].is_null() || saved["setup"]["phase"] == "prepared")
                    && !retries.iter().any(|(key, value)| {
                        key.starts_with("uninstall_") && value["attempts"].as_u64().unwrap_or(0) > 0
                    });
                let source = saved["apks"].get("source").cloned().or_else(|| {
                    let marker =
                        read_record(&journal.directory.join("preparation-source.json")).ok()?;
                    (marker["run_id"] == owner.run_id && marker["target"] == owner.target)
                        .then(|| marker["source"].clone())
                });
                trusted &= observed.as_ref() == saved["apks"].get("normal")
                    || pre_mutation && observed == source;
            }
            if !trusted {
                return Err(patch_error(
                    "error_apk_identity",
                    &[("detail", "Cannot prove stopped game consistency")],
                ));
            }
            for phase in ["normal_verified", "cancelled"] {
                owner.update(&Map::from_iter([("lifecycle".into(), json!(phase))]))?;
            }
            if let Some(journal) = journal {
                let record = owner.record.as_ref().expect("owned run");
                let directory = match record["children"]["data_session"].as_str() {
                    Some(session) => exact_root(&owner.root.join("sessions").join(session))?,
                    None => journal.directory,
                };
                publish_retention(owner, &directory)?;
            }
            host.event("cancelled", "idle", &owner.run_id);
            return Err(patch_error("error_cancelled", &[]));
        }
    }
    Ok(None)
}

fn run_file_stages(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
    resources: &Path,
    producer: Option<&Value>,
    host: &mut impl WorkflowHost,
) -> Result<(), PyError> {
    host.persist_control(owner)?;
    check_stop(owner)?;
    owner.update(&Map::from_iter([("lifecycle".into(), json!("preparing"))]))?;
    let mut journal = ApkJournal::new(owner, false)?;
    host.step("access", "active", "");
    crate::apk_preparation::ensure_access_for_work(
        adb,
        owner,
        &mut journal,
        resources,
        producer,
        &mut |done, total| PreparationHost::progress(host, done, total),
    )?;
    let apks = journal.record["apks"].clone();
    let mut transport = ShellTransport {
        adb: &mut *adb,
        reserve_bytes: RESERVE_BYTES,
    };
    host.step("access", "done", "");
    let child = owner.record.as_ref().expect("owned run")["children"]["data_session"]
        .as_str()
        .map(str::to_owned);
    let mut snapshot = None;
    if let Some(child) = child {
        let session = owner.root.join("sessions").join(&child);
        let live = transport.inventory(&child)?;
        match Checkpoints::new(owner, &session)
            .and_then(|checkpoint| checkpoint.verify_snapshot(&apks, &live))
        {
            Ok(_) => {
                let scope = identity_key(&json!({"live": live, "apks": apks}))?;
                owner.complete_observed(&format!("snapshot_{scope}"))?;
                let pull = read_record(&session.join(crate::game_data_pull::PULL_RECORD))?;
                let version = pull["data_version"].as_str().ok_or_else(|| {
                    patch_error(
                        "error_run_state",
                        &[("detail", "Missing saved game version")],
                    )
                })?;
                snapshot = Some((session, version.to_owned()));
            }
            Err(error)
                if error.class == "ArtifactError"
                    || matches!(
                        error.detail.as_deref(),
                        Some(crate::scan::PyErrorDetail::Os { .. })
                    ) =>
            {
                let mut children = owner.record.as_ref().expect("owned run")["children"]
                    .as_object()
                    .expect("validated children")
                    .clone();
                children.insert(format!("retired_{child}"), json!(child));
                for name in ["data_session", "snapshot_attempt", "build_attempt"] {
                    children.remove(name);
                }
                owner.update(&Map::from_iter([("children".into(), json!(children))]))?;
            }
            Err(error) => return Err(error),
        }
    }
    let (session, version) = match snapshot {
        Some(snapshot) => snapshot,
        None => {
            host.check_work_dir(&owner.root)?;
            let live = transport.inventory(&SystemEnv.uuid4())?;
            let scope = identity_key(&json!({"live":live, "apks":apks}))?;
            owner.attempt(
                &Operation {
                    key: format!("snapshot_{scope}"),
                    safety: false,
                    destructive: false,
                },
                true,
                None,
                |owner, _| pull_game_data(transport.adb, owner, Some((&apks, producer)), host),
            )?
        }
    };
    owner.update(&Map::from_iter([("lifecycle".into(), json!("snapshot"))]))?;
    host.persist_control(owner)?;
    check_stop(owner)?;
    let normal = verify_prepared(owner, &mut journal, "normal")?;
    transport.reserve_bytes =
        RESERVE_BYTES.saturating_add(apks["normal"]["size"].as_u64().expect("validated size"));
    let available_space = PullHost::available_space(host, &session)?;
    if let Some(producer) = producer {
        let checkpoint = Checkpoints::new(owner, &session)?;
        if checkpoint.build_root().is_none() {
            let identity = checkpoint.identity(&apks, producer, false)?;
            let child = session
                .file_name()
                .and_then(|name| name.to_str())
                .expect("owned session name");
            if transport.inventory(child)?["files"] != identity["game"]["files"] {
                return Err(patch_error("error_files_changed", &[]));
            }
            crate::windows_checkpoints::reuse_completed(
                owner,
                &session,
                &identity,
                &apks,
                available_space,
            )?;
            host.persist_control(owner)?;
            check_stop(owner)?;
        }
    }
    stage_and_apply(
        owner,
        transport,
        FreshBuild {
            session: &session,
            resources,
            normal_apk: &normal,
            apks: &apks,
            producer,
            info: json!({"data_version":version}),
            available_space,
        },
        host,
    )?;
    Ok(())
}

/// Read the earlier resume gates before inspecting evidence for file work.
pub fn saved_step(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
) -> Result<Resume, PyError> {
    let record = owner.record.as_ref().expect("owned run");
    let mut facts = SavedRun {
        apk_session: record["children"].get("apk_session").is_some(),
        stop_requested: owner.winding_down(),
        ..SavedRun::default()
    };
    if !facts.apk_session {
        return Ok(resume_point(&facts));
    }
    let mut journal = ApkJournal::new(owner, false)?;
    facts.normal_recorded = journal.record["apks"].get("normal").is_some();
    if !facts.normal_recorded {
        return Ok(resume_point(&facts));
    }
    verify_prepared(owner, &mut journal, "normal")?;
    let apks = &journal.record["apks"];
    facts.setup_phase = journal.record["setup"]["phase"].as_str().map(str::to_owned);
    facts.source_unconverted = facts.setup_phase.is_none()
        && apks.get("source").is_some()
        && apks["source"]["signers"] != apks["normal"]["signers"]
        && adb.installed_identity()?.as_ref() == apks.get("source");
    if facts.source_unconverted
        || facts
            .setup_phase
            .as_deref()
            .is_some_and(|phase| phase != "ready")
    {
        return Ok(resume_point(&facts));
    }
    if apks.get("access").is_some() {
        verify_prepared(owner, &mut journal, "access")?;
        let key = format!(
            "prepare_{}",
            identity_key(&journal.record["apks"]["source"])?
        );
        owner.complete_observed(&key)?;
    } else if pyos::exists(&journal.apk("access")?)? {
        facts.access_unrecorded = true;
        return Ok(resume_point(&facts));
    }
    let record = owner.record.as_ref().expect("owned run");
    if let Some(session) = record["children"]["data_session"].as_str() {
        let directory = owner.root.join("sessions").join(session);
        let path = directory.join("file-transaction.json");
        if pyos::exists(&path)? {
            exact_root(&directory)?;
            let transaction = read_record(&path)?;
            validate_journal(&transaction, &owner.run_id, &owner.target, session)?;
            facts.tx_phase = transaction["phase"].as_str().map(str::to_owned);
        }
    }
    Ok(resume_point(&facts))
}

/// Complete the APK stages for an owned run and return the file stage to dispatch.
pub fn continue_preparation(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
    bundle: &Path,
    producer: Option<&Value>,
    host: &mut impl PreparationHost,
) -> Result<Resume, PyError> {
    let mut taken = Vec::new();
    loop {
        let step = saved_step(adb, owner)?;
        if taken.contains(&step) {
            return Err(patch_error(
                "error_run_state",
                &[("detail", &format!("Resume step repeated: {}", step.value()))],
            ));
        }
        if !dispatch_preparation(step, adb, owner, bundle, producer, host)? {
            return Ok(step);
        }
        taken.push(step);
    }
}

/// Dispatch a preparation step chosen by the saved-run gate. File steps are
/// returned to the caller with no APK side effects.
pub fn dispatch_preparation(
    step: Resume,
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
    bundle: &Path,
    producer: Option<&Value>,
    host: &mut impl PreparationHost,
) -> Result<bool, PyError> {
    match step {
        Resume::FreshPreparation => {
            check_stop(owner)?;
            if owner.record.as_ref().expect("owned run")["lifecycle"] != "preparing" {
                owner.update(&Map::from_iter([("lifecycle".into(), json!("preparing"))]))?;
            }
            host.check_work_dir(&owner.root)?;
            prepare_apks(adb, owner, bundle, producer, None, host)?;
        }
        Resume::RestartPreparation => {
            let mut retired = retire_preparation(adb, owner)?;
            prepare_apks(adb, owner, bundle, producer, Some(&mut retired), host)?;
        }
        Resume::ConvertSource => {
            check_stop(owner)?;
            let mut journal = ApkJournal::new(owner, false)?;
            let proof = (|| {
                let manifest =
                    manifest_to_install(&apk_manifest(&journal.apk("source")?)?, &mut |message| {
                        host.log(message)
                    })?;
                PreparedApks {
                    owner,
                    journal: &mut journal,
                    producer,
                    bundle,
                }
                .verify("normal", &manifest)
            })();
            match proof {
                Ok(_) => convert_and_wait(adb, owner, &mut journal, host)?,
                Err(error)
                    if matches!(
                        error.class,
                        "ArtifactError" | "ValueError" | "UnicodeDecodeError"
                    ) || matches!(
                        error.detail.as_deref(),
                        Some(crate::scan::PyErrorDetail::Os { .. })
                    ) =>
                {
                    let mut retired = retire_preparation(adb, owner)?;
                    prepare_apks(adb, owner, bundle, producer, Some(&mut retired), host)?;
                }
                Err(error) => return Err(error),
            }
        }
        Resume::FinishSetup => resume_setup(adb, owner, host)?,
        _ => return Ok(false),
    }
    Ok(true)
}

pub fn prepare_apks(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
    bundle: &Path,
    producer: Option<&Value>,
    retired: Option<&mut ApkJournal>,
    host: &mut impl PreparationHost,
) -> Result<(), PyError> {
    let source = adb
        .installed_identity()?
        .filter(|apk| apk["debuggable"] == false)
        .ok_or_else(|| {
            patch_error(
                "error_apk_identity",
                &[("detail", "Fresh preparation requires the normal game")],
            )
        })?;
    let key = format!("prepare_{}", identity_key(&source)?);
    owner.attempt(
        &Operation {
            key,
            safety: false,
            destructive: false,
        },
        false,
        None,
        |owner, _| {
            let listing = adb.shell(&format!("pm path {PACKAGE}"), false)?;
            let mut paths = listing
                .lines()
                .filter_map(|line| line.strip_prefix("package:"))
                .map(str::trim);
            let remote = paths
                .next()
                .ok_or_else(|| patch_error("error_game_not_installed", &[]))?;
            if paths.next().is_some() {
                return Err(patch_error("error_split_apks", &[]));
            }
            let remove = owner.record.as_ref().expect("owned run")["action"] == "remove";
            let mut journal = ApkJournal::new(owner, true)?;
            let mut messages = Vec::new();
            let normal = prepare_normal(
                adb,
                &mut PreparedApks {
                    owner,
                    journal: &mut journal,
                    producer,
                    bundle,
                },
                NormalPreparation {
                    remote,
                    remove,
                    retired,
                },
                &mut |message| messages.push(message),
                &mut |done, total| host.progress(done, total),
            );
            for message in messages {
                host.log(message);
            }
            let (_, conversion) = normal?;
            if conversion {
                convert_and_wait(adb, owner, &mut journal, host)?;
            }
            prepare_access(
                &mut PreparedApks {
                    owner,
                    journal: &mut journal,
                    producer,
                    bundle,
                },
                &mut |done, total| host.progress(done, total),
            )?;
            Ok(())
        },
    )
}

fn convert_and_wait(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
    journal: &mut ApkJournal,
    host: &mut impl PreparationHost,
) -> Result<(), PyError> {
    {
        let host = std::cell::RefCell::new(&mut *host);
        convert_installed_source(
            adb,
            owner,
            journal,
            |plan| host.borrow_mut().approve_conversion(plan),
            |path| host.borrow_mut().available_space(path),
        )?;
    }
    complete_downloads(adb, owner, journal, host)
}

pub fn resume_setup(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
    host: &mut impl PreparationHost,
) -> Result<(), PyError> {
    let mut journal = ApkJournal::new(owner, false)?;
    if journal.record["setup"]["phase"] == "prepared" {
        check_stop(owner)?;
    }
    recover_first_setup(adb, owner, &mut journal, |path| host.available_space(path))?;
    complete_downloads(adb, owner, &mut journal, host)
}

fn complete_downloads(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
    journal: &mut ApkJournal,
    host: &mut impl PreparationHost,
) -> Result<(), PyError> {
    check_stop(owner)?;
    finish_setup_update(adb, owner, journal, || host.wait_for_downloads())
}

fn check_stop(owner: &OwnedRun) -> Result<(), PyError> {
    if owner.winding_down() {
        return Err(patch_error("error_cancelled", &[]));
    }
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::{adb_device::ProcessRunner, patch_session::RunStore};

    #[derive(Default)]
    struct NoWork {
        close: bool,
    }

    impl PreparationHost for NoWork {
        fn check_work_dir(&mut self, _: &Path) -> Result<(), PyError> {
            panic!("work folder check")
        }
        fn approve_conversion(&mut self, _: &Value) -> Result<bool, PyError> {
            panic!("conversion")
        }
        fn available_space(&mut self, _: &Path) -> Option<u64> {
            panic!("space")
        }
        fn wait_for_downloads(&mut self) -> Result<(), PyError> {
            panic!("downloads")
        }
        fn log(&mut self, _: String) {
            panic!("log")
        }
        fn progress(&mut self, _: usize, _: usize) -> Result<(), PyError> {
            panic!("progress")
        }
    }

    impl PullHost for NoWork {
        fn status(&mut self, _: &str) {
            panic!("pull")
        }
        fn progress(&mut self, _: u64, _: f64) {
            panic!("pull")
        }
        fn log(&mut self, _: &str) {
            panic!("pull")
        }
        fn available_space(&mut self, _: &Path) -> Result<u64, PyError> {
            panic!("space")
        }
        fn done(&mut self, _: &str) {
            panic!("pull")
        }
    }

    impl BuildHost for NoWork {
        fn control_boundary(&mut self) -> Result<(), PyError> {
            if self.close {
                return Err(patch_error("error_close_preserved", &[]));
            }
            Ok(())
        }
        fn start(&mut self, _: &str) {
            panic!("build")
        }
        fn progress(&mut self, _: &str) -> Result<(), PyError> {
            panic!("build")
        }
        fn log(&mut self, _: &str) {
            panic!("build")
        }
        fn done(&mut self, _: &str) {
            panic!("build")
        }
    }

    impl WorkflowHost for NoWork {
        fn persist_control(&mut self, owner: &mut OwnedRun) -> Result<(), PyError> {
            owner.apply_control(false, self.close)?;
            Ok(())
        }
    }

    #[test]
    fn saved_stop_with_missing_game_stays_pending_without_device_writes() {
        assert_pending_with_missing_game(true);
    }

    #[test]
    fn withdrawn_continuation_with_missing_game_stays_pending_without_device_writes() {
        assert_pending_with_missing_game(false);
    }

    fn assert_pending_with_missing_game(stop_requested: bool) {
        struct MissingGame;

        impl Runner for MissingGame {
            fn run(
                &mut self,
                _: &Path,
                args: &[std::ffi::OsString],
                _: std::time::Duration,
            ) -> Result<crate::adb_device::Output, PyError> {
                if args == ["devices"] {
                    return Ok(crate::adb_device::Output {
                        success: true,
                        stdout: b"List of devices attached\nfixture-phone\tdevice\n".to_vec(),
                        stderr: vec![],
                    });
                }
                assert_eq!(&args[..3], &["-s", "fixture-phone", "shell"]);
                let stdout = match args[3].to_str().unwrap() {
                    "am get-current-user" => b"0\n".to_vec(),
                    command if command == format!("pm list packages --user 0 {PACKAGE}") => vec![],
                    command => panic!("unexpected device command: {command}"),
                };
                Ok(crate::adb_device::Output {
                    success: true,
                    stdout,
                    stderr: vec![],
                })
            }
        }

        let root = std::env::temp_dir().join(format!("hokace-stop-{}", SystemEnv.uuid4()));
        fs::create_dir(&root).unwrap();
        let store = Arc::new(RunStore::new(&root.join("state"), Arc::new(SystemEnv)).unwrap());
        let target = json!({"serial":"fixture-phone", "android_user":0, "package":PACKAGE});
        let mut owner = OwnedRun::new(&store, &root, &target, None).unwrap();
        owner.authorize("remove", "en").unwrap();
        owner
            .update(&Map::from_iter([
                ("continuation".into(), json!(false)),
                ("stop_requested".into(), json!(stop_requested)),
            ]))
            .unwrap();
        drop(owner);

        let mut adb = AdbDevice::new(root.join("no-adb.exe"), MissingGame);
        let error = run(
            &mut adb,
            RunRequest {
                store: &store,
                work: &root,
                resources: &root,
                producer: None,
                language: "en",
                remove: false,
                recovery_only: true,
                explicit_retry: false,
            },
            &mut NoWork::default(),
            |_, _| panic!("saved recovery must use its saved phone"),
        )
        .unwrap_err();
        assert_eq!(
            error.message,
            patch_error(
                "error_apk_identity",
                &[("detail", "Cannot prove stopped game consistency")]
            )
            .message
        );
        let saved = store.load(&root).unwrap();
        assert_eq!(saved["lifecycle"], "attention");
        assert_eq!(saved["stop_requested"], stop_requested);
        assert_eq!(saved["continuation"], false);
        assert_eq!(saved["action"], "remove");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn live_close_preserves_saved_run_without_starting_a_retry() {
        let root = std::env::temp_dir().join(format!("hokace-close-{}", SystemEnv.uuid4()));
        fs::create_dir(&root).unwrap();
        let store = Arc::new(RunStore::new(&root.join("state"), Arc::new(SystemEnv)).unwrap());
        let target = json!({"serial":"fixture-phone", "android_user":0, "package":PACKAGE});
        let mut owner = OwnedRun::new(&store, &root, &target, None).unwrap();
        owner.authorize("remove", "en").unwrap();
        drop(owner);

        let mut adb = AdbDevice::new(root.join("no-adb.exe"), ProcessRunner);
        let error = run(
            &mut adb,
            RunRequest {
                store: &store,
                work: &root,
                resources: &root,
                producer: None,
                language: "en",
                remove: false,
                recovery_only: true,
                explicit_retry: false,
            },
            &mut NoWork { close: true },
            |_, _| panic!("saved recovery must use its saved phone"),
        )
        .unwrap_err();
        assert_eq!(error, patch_error("error_close_preserved", &[]));
        let saved = store.load(&root).unwrap();
        assert_eq!(saved["lifecycle"], "authorized");
        assert_eq!(saved["close_preserves_continuation"], true);
        assert_eq!(saved["continuation"], true);
        assert_eq!(saved["retry"], json!({}));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recovery_only_without_pending_work_never_selects_a_phone() {
        let root = std::env::temp_dir().join(format!("hokace-no-recovery-{}", SystemEnv.uuid4()));
        fs::create_dir(&root).unwrap();
        let result = run_process(
            ProcessRequest {
                state: &root.join("state"),
                adb: &root.join("no-adb.exe"),
                work: &root,
                resources: &root,
                producer: None,
                language: "en",
                remove: false,
                recovery_only: true,
                explicit_retry: false,
            },
            &mut NoWork::default(),
            &mut || panic!("recovery-only must not invoke ADB"),
            |_| panic!("recovery-only must not select a phone"),
        )
        .unwrap();
        assert_eq!(result, json!({"nothing_to_recover":true}));
        assert!(!root.join("sessions/run-intent.json").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn resume_checks_apk_evidence_before_transaction_or_adb() {
        let root = std::env::temp_dir().join(format!("hokace-resume-{}", SystemEnv.uuid4()));
        fs::create_dir(&root).unwrap();
        let store = Arc::new(RunStore::new(&root.join("state"), Arc::new(SystemEnv)).unwrap());
        let target = json!({"serial":"fixture-phone", "android_user":0, "package":PACKAGE});
        let mut owner = OwnedRun::new(&store, &root, &target, None).unwrap();
        owner.authorize("translate", "en").unwrap();
        let mut adb = AdbDevice::new(root.join("no-adb.exe"), ProcessRunner);
        assert_eq!(
            saved_step(&mut adb, &mut owner).unwrap(),
            Resume::FreshPreparation
        );

        let journal = ApkJournal::new(&mut owner, true).unwrap();
        let mut children = owner.record.as_ref().unwrap()["children"].clone();
        let session = SystemEnv.uuid4();
        children["data_session"] = json!(session);
        owner
            .update(&Map::from_iter([("children".into(), children)]))
            .unwrap();
        let directory = root.join("sessions").join(session);
        fs::create_dir(&directory).unwrap();
        fs::write(
            directory.join("file-transaction.json"),
            b"invalid transaction",
        )
        .unwrap();
        assert_eq!(
            saved_step(&mut adb, &mut owner).unwrap(),
            Resume::RestartPreparation
        );

        fs::write(journal.path, b"invalid APK journal").unwrap();
        assert_eq!(
            saved_step(&mut adb, &mut owner).unwrap_err().class,
            "SessionError"
        );
        drop(owner);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn check_work_dir_enforces_space_limit() {
        let root = std::env::temp_dir().join(format!("hokace-workdir-{}", SystemEnv.uuid4()));
        let low = check_work_dir(&root, Some(107_374_182)).unwrap_err();
        assert!(matches!(
            low.detail.as_deref(),
            Some(PyErrorDetail::PatchKey { key, values })
                if key == "error_work_dir_full"
                    && values.iter().any(|(k, v)| k == "free" && v == "0.1")
        ));
        check_work_dir(&root, Some(MIN_FREE_BYTES)).unwrap();
        assert!(!root.join(".write-test").exists());
        fs::remove_dir_all(root).unwrap();
    }
}
