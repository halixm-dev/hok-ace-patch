//! Offline replay of Windows control and recovery decisions using the production Rust worker.

#[path = "check_windows_controls/fixture.rs"]
mod fixture;
#[path = "windows_test_support/mod.rs"]
mod windows_test_support;

use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

use hokace_core::{
    adb_device::AdbDevice,
    apk_preparation::apk_manifest,
    axml,
    patch_session::{ApkJournal, Env, OwnedControl, OwnedRun, PACKAGE, RunStore, SystemEnv},
    patcher_core::{RunRequest, continue_run, finish_saved_install, run},
    run_artifacts::{read_record, tree_manifest},
    scan::{PyError, PyErrorDetail},
    translation_payload::apply_checkpoint,
    windows_checkpoints::{Checkpoints, PreparedApks},
};
use serde_json::{Value, json};

use fixture::{Control, Fixture, Host, Runner, SERIAL};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn key(error: &PyError) -> &str {
    match error.detail.as_deref() {
        Some(PyErrorDetail::PatchKey { key, .. }) => key,
        _ => error.message.split(':').next().unwrap_or_default(),
    }
}

fn request<'a>(store: &'a Arc<RunStore>, work: &'a Path, resources: &'a Path) -> RunRequest<'a> {
    RunRequest {
        store,
        work,
        resources,
        producer: None,
        language: "en",
        remove: false,
        recovery_only: true,
        explicit_retry: false,
    }
}

fn no_select(
    _: &mut AdbDevice<'_, Runner>,
    _: &Path,
) -> std::result::Result<(String, u32), PyError> {
    panic!("saved recovery attempted to select a phone")
}

fn intent(store: &Arc<RunStore>, work: &Path, target: &Value) -> Result<OwnedRun> {
    let mut owner = OwnedRun::new(store, work, target, None)?;
    owner.authorize("translate", "en")?;
    owner.update(json!({"lifecycle":"preparing"}).as_object().unwrap())?;
    Ok(owner)
}

struct IntentWriteGate {
    entered: mpsc::Sender<()>,
    release: mpsc::Receiver<()>,
}

#[derive(Default)]
struct FixtureEnv(Mutex<Option<IntentWriteGate>>);

impl Env for FixtureEnv {
    fn uuid4(&self) -> String {
        let gate = self.0.lock().unwrap().take();
        if let Some(gate) = gate {
            gate.entered.send(()).unwrap();
            gate.release.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        SystemEnv.uuid4()
    }

    fn now(&self) -> String {
        SystemEnv.now()
    }
    fn pid(&self) -> u32 {
        SystemEnv.pid()
    }
}

fn race_retry(owner: &mut OwnedRun, saver: OwnedControl, env: &FixtureEnv) -> Result<()> {
    owner.begin_attempt("build_private", false, false)?;
    let (entered, pending) = mpsc::channel();
    let (release, resume) = mpsc::channel();
    *env.0.lock().unwrap() = Some(IntentWriteGate {
        entered,
        release: resume,
    });
    std::thread::scope(|threads| -> Result<()> {
        let worker = threads.spawn(|| owner.record_failure("build_private", "cut"));
        pending.recv_timeout(Duration::from_secs(5))?;
        let (started, saving) = mpsc::channel();
        let stop = threads.spawn(move || {
            started.send(()).unwrap();
            saver.apply(true, false)
        });
        saving.recv_timeout(Duration::from_secs(5))?;
        release.send(())?;
        worker.join().unwrap()?;
        assert!(stop.join().unwrap()?);
        Ok(())
    })?;
    // Refresh through the shared production intent before checking the worker view.
    owner.apply_control(false, false)?;
    let saved = owner.store.load(&owner.root)?;
    assert_eq!(saved["retry"]["build_private"]["failures"], 1);
    assert_eq!(saved["stop_requested"], true);
    assert_eq!(saved["continuation"], false);
    assert_eq!(owner.record.as_ref(), Some(&saved));
    Ok(())
}

fn local_cases(work: &Path, resources: &Path) -> Result<()> {
    let env = Arc::new(FixtureEnv::default());
    let target = json!({"serial":SERIAL,"android_user":0,"package":PACKAGE});
    for name in [
        "nothing",
        "resolved",
        "race",
        "preclaim",
        "close",
        "retry",
        "explicit",
        "discard_missing",
    ] {
        let case = work.join(name);
        fs::create_dir(&case)?;
        let store = Arc::new(RunStore::new(&case.join("state"), env.clone())?);
        let executable = case.join("no-adb.exe");
        let control = Control::default();
        let mut adb = AdbDevice::new(executable, Runner::local(name == "retry"));
        let mut host = Host::new(control.clone());
        match name {
            "nothing" => {
                assert_eq!(
                    run(
                        &mut adb,
                        request(&store, &case, resources),
                        &mut host,
                        no_select
                    )?,
                    json!({"nothing_to_recover":true})
                );
                assert!(store.discover(Some(&case))?.is_empty());
                println!("PASS test_nothing_saved_returns_without_preparation");
            }
            "resolved" => {
                let mut owner = intent(&store, &case, &target)?;
                assert_eq!(store.discover(Some(&case))?.len(), 1);
                for lifecycle in ["normal_verified", "cancelled"] {
                    owner.update(json!({"lifecycle":lifecycle}).as_object().unwrap())?;
                }
                drop(owner);
                assert_eq!(
                    run(
                        &mut adb,
                        request(&store, &case, resources),
                        &mut host,
                        no_select
                    )?,
                    json!({"nothing_to_recover":true})
                );
                assert_eq!(store.load(&case)?["lifecycle"], "cancelled");
                println!("PASS test_record_resolved_between_discovery_and_claim_is_not_resumed");
            }
            "race" => {
                let mut owner = intent(&store, &case, &target)?;
                let saver = owner.share_control()?;
                race_retry(&mut owner, saver, &env)?;
                println!("PASS test_stop_serializes_whole_retry_read_modify_write");
            }
            "preclaim" | "close" => {
                drop(intent(&store, &case, &target)?);
                let original = store.load(&case)?;
                control.queue(if name == "preclaim" { "stop" } else { "close" });
                host.halt_before_device = true;
                let failure = run(
                    &mut adb,
                    request(&store, &case, resources),
                    &mut host,
                    no_select,
                )
                .unwrap_err();
                assert_eq!(key(&failure), control.key().unwrap());
                let saved = store.load(&case)?;
                assert_eq!(
                    saved["revision"].as_u64(),
                    original["revision"].as_u64().map(|r| r + 1)
                );
                assert_eq!(saved["stop_requested"], name == "preclaim");
                assert_eq!(saved["continuation"], name != "preclaim");
                assert_eq!(saved["close_preserves_continuation"], name == "close");
                assert_eq!(host.preparations, 0);
                if name == "preclaim" {
                    println!("PASS test_preclaim_stop_is_persisted_before_dispatch");
                } else {
                    println!("PASS test_close_preserves_continuation_and_cannot_answer_readiness");
                }
            }
            "retry" => {
                let mut owner = intent(&store, &case, &target)?;
                owner.begin_attempt("build_private", false, false)?;
                adb.bind(SERIAL, Some(0))?;
                host.fail_preparation = true;
                assert_eq!(
                    key(
                        &continue_run(&mut adb, &mut owner, resources, None, &mut host)
                            .unwrap_err()
                    ),
                    "error_read_failed"
                );
                assert_eq!(host.preparations, 2);
                let saved = store.load(&case)?;
                let retries = saved["retry"].as_object().unwrap();
                let guards: Vec<_> = retries
                    .iter()
                    .filter(|(name, _)| name.starts_with("control_reconcile_"))
                    .collect();
                assert_eq!(guards.len(), 1);
                assert_eq!(guards[0].1["attempts"], 2);
                assert_eq!(guards[0].1["exhausted"], true);
                assert_eq!(retries["build_private"]["attempts"], 1);
                let run_id = owner.run_id.clone();
                drop(owner);
                let mut owner = OwnedRun::new(&store, &case, &target, Some(&run_id))?;
                assert_eq!(
                    key(
                        &continue_run(&mut adb, &mut owner, resources, None, &mut host)
                            .unwrap_err()
                    ),
                    "error_read_failed"
                );
                assert_eq!(host.preparations, 3);
                assert_eq!(store.load(&case)?["retry"], saved["retry"]);
                assert!(owner.begin_attempt("fresh_mutation", false, false).is_err());
                println!(
                    "PASS test_unrelated_pending_attempt_cannot_authorize_infinite_read_retry"
                );
            }
            "explicit" => {
                let mut owner = intent(&store, &case, &target)?;
                for _ in 0..2 {
                    owner.begin_attempt("control_reconcile_private", false, true)?;
                }
                owner.stop()?;
                drop(owner);
                host.audit_rearm = true;
                assert_eq!(
                    key(&run(
                        &mut adb,
                        RunRequest {
                            explicit_retry: true,
                            ..request(&store, &case, resources)
                        },
                        &mut host,
                        no_select
                    )
                    .unwrap_err()),
                    "fixture_rearmed"
                );
                assert_eq!(store.load(&case)?["stop_requested"], true);
                println!("PASS test_explicit_retry_rearms_guards_without_revoking_stop");
            }
            "discard_missing" => {
                let work_a = case.join("work-a");
                let missing = case.join("missing-work");
                fs::create_dir(&work_a)?;
                fs::create_dir(&missing)?;
                let owner = intent(&store, &work_a, &target)?;
                // intent() already authorized this run.
                drop(owner);
                let other_target =
                    json!({"serial": "PHONE-2", "android_user": 0, "package": PACKAGE});
                let other = intent(&store, &missing, &other_target)?;
                // intent() already authorized this run.
                drop(other);
                let work_a_root = hokace_core::patch_session::exact_root(&work_a)?
                    .to_string_lossy()
                    .into_owned();
                let missing_root = hokace_core::patch_session::exact_root(&missing)?
                    .to_string_lossy()
                    .into_owned();
                fs::remove_dir_all(&missing)?;
                assert_eq!(
                    key(&store.discover(Some(&work_a)).unwrap_err()),
                    "error_run_missing"
                );
                assert_eq!(store.discard_missing_runs()?, vec![missing_root]);
                let pending = store.discover(Some(&work_a))?;
                assert_eq!(pending.len(), 1);
                assert_eq!(pending[0]["root"], work_a_root);
                println!("PASS test_discard_missing_runs_keeps_existing_roots_and_unblocks_discover");
            }
            _ => unreachable!(),
        }
    }
    Ok(())
}

const RECOVERY_CASES: [&str; 5] = [
    "stop_in_build",
    "close_in_build",
    "close_after_rename",
    "stop_after_finalize",
    "stop_on_normal",
];

fn recovery_with_fixture(
    case: &str,
    fixture: std::rc::Rc<std::cell::RefCell<Fixture>>,
    facts: Value,
    resources: &Path,
) -> Result<()> {
    let _ = &facts;
    let path = |name: &str| PathBuf::from(facts[name].as_str().unwrap());
    let (work, session, phone) = (path("work"), path("session"), path("phone"));
    let store = Arc::new(RunStore::new(&path("state"), Arc::new(SystemEnv))?);
    // The Python fixture pins this pair without a receipt. Rust requires a receipt
    // to reuse Access during file work. Publish it through the normal verifier.
    {
        let mut owner = OwnedRun::new(&store, &work, &facts["target"], facts["run_id"].as_str())?;
        let mut journal = ApkJournal::new(&mut owner, false)?;
        let manifest = axml::patch(&apk_manifest(&journal.apk("normal")?)?, true)
            .map_err(|error| format!("Patch fixture manifest: {error:?}"))?;
        PreparedApks {
            owner: &owner,
            journal: &mut journal,
            producer: Some(&facts["producer"]),
            bundle: resources,
        }
        .publish("access", &manifest)?;
    }
    let baseline = tree_manifest(&phone, &[])?;
    let control = Control::default();
    let mut host = Host::new(control.clone());
    if case == "stop_in_build" || case == "close_in_build" {
        host.on_build = Some(if case == "stop_in_build" {
            "stop"
        } else {
            "close"
        });
    }
    let mut adb = AdbDevice::new(
        work.join("no-adb.exe"),
        Runner::fake(fixture.clone(), control.clone()),
    );
    let outcome = if case == "stop_after_finalize" {
        let mut owner = OwnedRun::new(&store, &work, &facts["target"], facts["run_id"].as_str())?;
        owner.share_control()?;
        adb.bind(SERIAL, Some(0))?;
        owner.update(json!({"lifecycle":"applying"}).as_object().unwrap())?;
        let root = Checkpoints::new(&owner, &session)?.build_root().unwrap();
        apply_checkpoint(
            &mut owner,
            fixture::transport(&mut adb),
            &session,
            &root,
            &work.join("pristine"),
            false,
            json!({"data_version":"synthetic"}),
        )?;
        finish_saved_install(&mut adb, &mut owner, |owner| {
            assert_eq!(
                read_record(&session.join("file-transaction.json"))?["phase"],
                "finalized"
            );
            control.queue("stop");
            owner.apply_control(true, false)?;
            Ok(())
        })
    } else {
        let mut boundary = || control.boundary();
        adb.boundary = Some(&mut boundary);
        run(
            &mut adb,
            RunRequest {
                producer: Some(&facts["producer"]),
                ..request(&store, &work, resources)
            },
            &mut host,
            no_select,
        )
    };
    let saved = store.load(&work)?;
    let audit = fixture.borrow_mut().request(json!({"op":"audit"}))?;
    assert_eq!(audit["debuggable"], false, "{case}: {outcome:?}");
    assert_eq!(audit["tars"], json!([]));
    let tx = session.join("file-transaction.json");
    let receipt = session.join("completion-receipt.json");
    if case.starts_with("stop") {
        assert_eq!(saved["lifecycle"], "cancelled", "{case}: {outcome:?}");
        assert_eq!(saved["stop_requested"], true);
        assert_eq!(saved["continuation"], false);
    } else {
        assert_eq!(saved["continuation"], true);
        assert_eq!(saved["stop_requested"], false);
        assert_eq!(saved["close_preserves_continuation"], true);
    }
    match case {
        "close_in_build" | "stop_in_build" => {
            assert_eq!(host.builds, 1);
            assert_eq!(key(&outcome.unwrap_err()), control.key().unwrap());
            assert!(session.join("recovery-manifest.json").is_file());
            assert!(!receipt.exists());
            if case == "close_in_build" {
                println!("PASS test_close_during_build_preserves_authorization_and_normal");
            } else {
                let owner =
                    OwnedRun::new(&store, &work, &facts["target"], facts["run_id"].as_str())?;
                assert!(owner.winding_down());
                println!("PASS test_stop_during_build_preserves_snapshot_and_stays_cancelled");
            }
        }
        "close_after_rename" => {
            assert_eq!(key(&outcome.unwrap_err()), "error_close_preserved");
            assert_eq!(audit["cut_seen"], true);
            assert_eq!(tree_manifest(&phone, &[])?, baseline);
            assert_eq!(read_record(&tx)?["phase"], "rolled_back");
            assert!(!receipt.exists());
            println!("PASS test_close_between_file_commits_rolls_back_before_exit");
        }
        "stop_after_finalize" => {
            assert_eq!(outcome?["outcome"], "stopped_consistent");
            assert_eq!(read_record(&tx)?["phase"], "finalized");
            assert_eq!(read_record(&receipt)?["outcome"], "stopped_consistent");
            assert_ne!(tree_manifest(&phone, &[])?, baseline);
            println!("PASS test_stop_queued_at_finalize_return_publishes_cancelled_without_saver");
        }
        "stop_on_normal" => {
            assert_eq!(key(&outcome.unwrap_err()), "error_cancelled");
            assert_eq!(audit["cut_seen"], true);
            assert_eq!(read_record(&tx)?["phase"], "rolled_back");
            assert_eq!(tree_manifest(&phone, &[])?, baseline);
            assert!(!receipt.exists());
            println!("PASS test_stop_during_normal_install_cannot_become_open_game");
        }
        _ => unreachable!(),
    }
    Ok(())
}

fn self_check() -> Result<()> {
    let temp = windows_test_support::resolved_temp_dir("windows-controls-self-check");
    let resources = Path::new("resources");
    local_cases(temp.path(), resources)?;
    for case in RECOVERY_CASES {
        let (fixture, facts) = Fixture::in_process(case, resources)?;
        recovery_with_fixture(case, fixture, facts, resources)
            .map_err(|error| format!("{case}: {error}"))?;
    }
    println!("PASS check_windows_controls --self-check");
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<PathBuf> = env::args_os().skip(1).map(PathBuf::from).collect();
    if let [mode] = args.as_slice() {
        if mode == Path::new("--self-check") {
            return self_check();
        }
    }
    let [python, harness, work, resources] = args.as_slice() else {
        return Err(
            "Usage: check_windows_controls <python> <parity-harness> <fresh-work> <resources>"
                .into(),
        );
    };
    local_cases(work, resources)?;
    for case in [
        "stop_in_build",
        "close_in_build",
        "close_after_rename",
        "stop_after_finalize",
        "stop_on_normal",
    ] {
        let (fixture, facts) = Fixture::start(python, harness, case)?;
        recovery_with_fixture(case, fixture, facts, resources)
            .map_err(|error| format!("{case}: {error}"))?;
    }
    Ok(())
}
