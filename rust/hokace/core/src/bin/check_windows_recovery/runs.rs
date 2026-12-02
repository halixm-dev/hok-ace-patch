use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

use hokace_core::{
    game_data_pull::{LAYER, PULL_RECORD, previous_session},
    patch_session::{Operation, OwnedRun, Resume, RunStore, SavedRun, claim, resume_point},
    scan::PyError,
};
use serde_json::{Value, json};

use super::{SERIAL, store, target};

struct Fixture {
    base: PathBuf,
    work: PathBuf,
    other: PathBuf,
    store: Arc<RunStore>,
    target: Value,
}

impl Fixture {
    fn new(root: &Path, name: &str) -> Self {
        let base = root.join(name);
        let work = base.join("work");
        let other = base.join("other");
        fs::create_dir_all(&work).unwrap();
        fs::create_dir(&other).unwrap();
        Self {
            store: store(&base.join("state")),
            base,
            work,
            other,
            target: target(SERIAL),
        }
    }

    fn claim(&self, id: Option<&str>) -> OwnedRun {
        claim(&self.store, &self.work, &self.target, id).unwrap()
    }

    fn authorize(&self) -> OwnedRun {
        let mut owner = self.claim(None);
        owner.authorize("translate", "en").unwrap();
        owner
    }
}

fn require_session_error(error: PyError) {
    assert_eq!(error.class, "SessionError", "{error:?}");
}

fn fail_pull(owner: &mut OwnedRun, number: i64) {
    assert_eq!(owner.begin_attempt("pull", false, false).unwrap(), number);
    owner.record_failure("pull", "disconnect").unwrap();
}

fn operation(key: &str, safety: bool, destructive: bool) -> Operation {
    Operation {
        key: key.into(),
        safety,
        destructive,
    }
}

pub(super) fn check(root: &Path) {
    for (name, check) in [
        ("discovery", discovery as fn(Fixture)),
        ("stop-exhaustion", stop_exhaustion),
        ("registry-damage", registry_damage),
        ("retry-success", retry_success),
        ("retained-checkpoint", retained_checkpoint),
        ("destructive-budget", destructive_budget),
        ("rearm", rearm),
        ("observed", observed),
        ("pending-ownership", pending_ownership),
        ("legacy", legacy),
        ("process-locks", process_locks),
        ("wrong-device-session", wrong_device_session),
    ] {
        check(Fixture::new(root, name));
        println!("PASS {name}");
    }
    resume_routes();
    println!("PASS resume-routes (12 decisions and fall-through)");
}

fn discovery(fixture: Fixture) {
    let mut owner = fixture.claim(None);
    let saved = owner.authorize("first_setup", "en").unwrap();
    owner.close();
    let candidates = fixture.store.discover(Some(&fixture.other)).unwrap();
    let [candidate] = candidates.as_slice() else {
        panic!("{candidates:?}")
    };
    assert_eq!(candidate["record"], saved);
    assert_eq!(candidate["plan"], "reconcile_setup");
    assert_eq!(candidate["root"], saved["work_root"]);
}

fn stop_exhaustion(fixture: Fixture) {
    let mut owner = fixture.claim(None);
    owner.authorize("translate", "id").unwrap();
    fail_pull(&mut owner, 1);
    fail_pull(&mut owner, 2);
    owner.stop().unwrap();
    owner.close();
    let mut resumed = fixture.claim(Some(&owner.run_id));
    let saved = resumed.record.as_ref().unwrap();
    assert_eq!(saved["stop_requested"], true);
    assert_eq!(saved["retry"]["pull"]["exhausted"], true);
    require_session_error(resumed.begin_attempt("pull", false, false).unwrap_err());
    require_session_error(
        resumed
            .update(
                json!({"stop_requested": false, "continuation": true})
                    .as_object()
                    .unwrap(),
            )
            .unwrap_err(),
    );
}

fn registry_damage(fixture: Fixture) {
    fixture.authorize().close();
    let registry = &fixture.store.registry;
    let saved = fs::read(registry).unwrap();
    let reject =
        || require_session_error(fixture.store.discover(Some(&fixture.other)).unwrap_err());
    fs::write(registry, b"{\"schema\":").unwrap();
    reject();
    fs::write(registry, &saved).unwrap();
    let moved = fixture.base.join("unavailable-work");
    fs::rename(&fixture.work, &moved).unwrap();
    reject();
    fs::rename(&moved, &fixture.work).unwrap();
    let mut data: Value = serde_json::from_slice(&saved).unwrap();
    let first = data["roots"][0].clone();
    data["roots"].as_array_mut().unwrap().push(first);
    fs::write(registry, serde_json::to_vec(&data).unwrap()).unwrap();
    reject();
}

fn retry_success(fixture: Fixture) {
    let mut owner = fixture.authorize();
    fail_pull(&mut owner, 1);
    assert_eq!(owner.begin_attempt("pull", false, false).unwrap(), 2);
    owner.complete_attempt("pull", true).unwrap();
    owner.close();
    let mut resumed = fixture.claim(Some(&owner.run_id));
    assert_eq!(
        resumed.record.as_ref().unwrap()["retry"]["pull"]["attempts"],
        2
    );
    let candidates = fixture.store.discover(Some(&fixture.other)).unwrap();
    let [candidate] = candidates.as_slice() else {
        panic!("{candidates:?}")
    };
    assert_eq!(candidate["plan"], "prepare");
    require_session_error(resumed.begin_attempt("pull", false, false).unwrap_err());
}

fn retained_checkpoint(fixture: Fixture) {
    let mut owner = fixture.authorize();
    let snapshot = operation("snapshot_a", false, false);
    let error = owner
        .attempt::<()>(&snapshot, false, None, |_, number| {
            assert_eq!(number, 1);
            Err(PyError::new("OSError", "cut"))
        })
        .unwrap_err();
    assert_eq!(error.class, "OSError");
    let retry = &owner.record.as_ref().unwrap()["retry"]["snapshot_a"];
    assert_eq!(retry["attempts"], 1);
    assert_eq!(retry["failures"], 1);
    assert_eq!(retry["last_failure"], "OSError");
    assert_eq!(retry["completed"], false);
    owner
        .attempt(&snapshot, false, Some("unused"), |_, number| {
            assert_eq!(number, 2);
            Ok(())
        })
        .unwrap();
    assert_eq!(
        owner.record.as_ref().unwrap()["retry"]["snapshot_a"]["completed"],
        true
    );
    require_session_error(
        owner
            .attempt::<()>(&snapshot, true, None, |_, _| {
                panic!("third attempt dispatched")
            })
            .unwrap_err(),
    );
    owner.close();
    let resumed = fixture.claim(Some(&owner.run_id));
    assert_eq!(
        resumed.record.as_ref().unwrap()["retry"]["snapshot_a"]["last_failure"],
        "retained_checkpoint_invalid"
    );
}

fn destructive_budget(fixture: Fixture) {
    let mut owner = fixture.authorize();
    let error = owner
        .attempt::<()>(
            &operation("apk_x", true, false),
            false,
            Some("install_unconfirmed"),
            |_, _| Err(PyError::new("PatchError", "identity")),
        )
        .unwrap_err();
    assert_eq!(error.class, "PatchError");
    assert_eq!(
        owner.record.as_ref().unwrap()["retry"]["apk_x"]["last_failure"],
        "install_unconfirmed"
    );
    let uninstall = operation("uninstall_c", false, true);
    let error = owner
        .attempt::<()>(&uninstall, false, None, |_, _| {
            Err(PyError::new("RuntimeError", "ambiguous reply"))
        })
        .unwrap_err();
    assert_eq!(error.class, "RuntimeError");
    require_session_error(
        owner
            .attempt::<()>(&uninstall, false, None, |_, _| {
                panic!("destructive retry dispatched")
            })
            .unwrap_err(),
    );
}

fn rearm(fixture: Fixture) {
    let mut owner = fixture.authorize();
    for key in ["build_a", "uninstall_c"] {
        for _ in 0..2 {
            owner.begin_attempt(key, false, false).unwrap();
            owner.record_failure(key, "cut").unwrap();
        }
    }
    owner.stop().unwrap();
    assert_eq!(owner.rearm_idempotent().unwrap(), ["build_a"]);
    let record = owner.record.as_ref().unwrap();
    assert!(record["retry"].get("build_a").is_none());
    assert_eq!(record["retry"]["uninstall_c"]["exhausted"], true);
    assert_eq!(record["stop_requested"], true);
}

fn observed(fixture: Fixture) {
    let mut owner = fixture.authorize();
    owner.complete_observed("prepare_never").unwrap();
    assert!(
        owner.record.as_ref().unwrap()["retry"]
            .get("prepare_never")
            .is_none()
    );
    owner
        .begin_attempt("prepare_lost_reply", false, false)
        .unwrap();
    owner.complete_observed("prepare_lost_reply").unwrap();
    assert_eq!(
        owner.record.as_ref().unwrap()["retry"]["prepare_lost_reply"]["completed"],
        true
    );
}

fn pending_ownership(fixture: Fixture) {
    let mut owner = fixture.authorize();
    let id = "00000000-0000-4000-8000-000000000001";
    owner
        .update(json!({"children":{"data_session":id}}).as_object().unwrap())
        .unwrap();
    owner.close();
    let pending = fixture.work.join("sessions").join(id);
    fs::create_dir(&pending).unwrap();
    fs::write(pending.join("delta.pending.bin"), b"owned").unwrap();
    let candidates = fixture.store.discover(Some(&fixture.other)).unwrap();
    let [candidate] = candidates.as_slice() else {
        panic!("{candidates:?}")
    };
    assert_eq!(candidate["pending_sessions"], json!([pending]));
    let foreign = pending.with_file_name("foreign");
    fs::create_dir(&foreign).unwrap();
    fs::write(foreign.join("delta.pending.bin"), b"unknown").unwrap();
    require_session_error(fixture.store.discover(Some(&fixture.other)).unwrap_err());
}

fn legacy(fixture: Fixture) {
    assert!(
        fixture
            .store
            .discover(Some(&fixture.work))
            .unwrap()
            .is_empty()
    );
    let sessions = fixture.work.join("sessions");
    let pending = sessions.join("old");
    fs::create_dir_all(&pending).unwrap();
    fs::write(pending.join("delta.pending.bin"), b"legacy").unwrap();
    let candidates = fixture.store.discover(Some(&fixture.work)).unwrap();
    let [candidate] = candidates.as_slice() else {
        panic!("{candidates:?}")
    };
    assert_eq!(candidate["kind"], "legacy_safety");
    assert!(!sessions.join("run-intent.json").exists());
}

fn process_locks(fixture: Fixture) {
    let mut owner = fixture.claim(None);
    for work in [&fixture.work, &fixture.other] {
        let child = Command::new(env::current_exe().unwrap())
            .arg("--lock-probe")
            .arg(&fixture.store.state_dir)
            .arg(work)
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{}",
            String::from_utf8_lossy(&child.stderr)
        );
    }
    owner.close();
    assert!(fixture.claim(None).holds_locks());
}

fn wrong_device_session(fixture: Fixture) {
    let sessions = fixture.work.join("sessions");
    let prior = sessions.join("prior");
    fs::create_dir_all(prior.join(LAYER)).unwrap();
    fs::write(
        prior.join(PULL_RECORD),
        json!({"target": target("phone-a")}).to_string(),
    )
    .unwrap();
    assert_eq!(
        previous_session(&sessions, &sessions.join("next"), &target("phone-b")).unwrap(),
        None
    );
    assert_eq!(
        previous_session(&sessions, &sessions.join("next"), &target("phone-a")).unwrap(),
        Some(prior)
    );
}

fn resume_routes() {
    use Resume::*;
    let ready = SavedRun {
        apk_session: true,
        normal_recorded: true,
        ..Default::default()
    };
    for (saved, expected) in [
        (
            SavedRun {
                apk_session: false,
                ..ready.clone()
            },
            FreshPreparation,
        ),
        (
            SavedRun {
                normal_recorded: false,
                ..ready.clone()
            },
            RestartPreparation,
        ),
        (
            SavedRun {
                source_unconverted: true,
                ..ready.clone()
            },
            ConvertSource,
        ),
        (
            SavedRun {
                setup_phase: Some("uninstall_intent".into()),
                ..ready.clone()
            },
            FinishSetup,
        ),
        (
            SavedRun {
                setup_phase: Some("ready".into()),
                access_unrecorded: true,
                ..ready.clone()
            },
            RestartPreparation,
        ),
        (ready.clone(), ResumeStages),
        (
            SavedRun {
                tx_phase: Some("applying".into()),
                ..ready.clone()
            },
            RollbackThenContinue,
        ),
        (
            SavedRun {
                tx_phase: Some("rolled_back".into()),
                ..ready.clone()
            },
            RollbackThenContinue,
        ),
        (
            SavedRun {
                tx_phase: Some("payload_verified".into()),
                ..ready.clone()
            },
            FinishInstall,
        ),
        (
            SavedRun {
                tx_phase: Some("payload_verified".into()),
                stop_requested: true,
                ..ready.clone()
            },
            RollbackThenContinue,
        ),
        (
            SavedRun {
                tx_phase: Some("finalizing".into()),
                stop_requested: true,
                ..ready.clone()
            },
            FinishInstall,
        ),
        (
            SavedRun {
                tx_phase: Some("finalized".into()),
                ..ready
            },
            FinishInstall,
        ),
    ] {
        let actual = resume_point(&saved);
        assert_eq!(actual, expected);
        assert_eq!(
            actual.falls_through(),
            matches!(expected, ConvertSource | FinishSetup)
        );
    }
}
