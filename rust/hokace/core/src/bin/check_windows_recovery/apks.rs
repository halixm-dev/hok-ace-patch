use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use hokace_core::{
    adb_device::{AdbDevice, Output, Runner, patch_error},
    apk_preparation::{install_prepared, verify_prepared},
    apk_tools,
    patch_session::{ApkJournal, Env, OwnedRun, PACKAGE, SystemEnv, claim},
    patcher_core::{PreparationHost, prepare_apks, resume_setup},
    run_artifacts::identity_key,
    scan::PyError,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{SERIAL, patch_key, store, target};

const REMOTE: &str = "/data/app/fixture/base.apk";
const FINAL_KEY: &str = "apk_final_normal";

#[derive(Default)]
enum Fault {
    #[default]
    None,
    FailInstall,
    LostInstallReply,
    IncompletePull,
    ChangeAfterPull,
    WrongInstall(Vec<u8>),
    Refused(&'static str),
}

#[derive(Default)]
struct Phone {
    installed: Option<Vec<u8>>,
    fault: Fault,
    installs: usize,
    uninstalls: usize,
    user: u32,
}

impl Runner for Phone {
    fn run(&mut self, _: &Path, args: &[OsString], _: Duration) -> Result<Output, PyError> {
        let args: Vec<_> = args.iter().map(|arg| arg.to_str().unwrap()).collect();
        assert_eq!(&args[..2], &["-s", SERIAL]);
        let mut success = true;
        let stdout = match &args[2..] {
            ["shell", "am get-current-user"] => self.user.to_string(),
            ["shell", cmd] if *cmd == format!("pm list packages --user 0 {PACKAGE}") => self
                .installed
                .as_ref()
                .map_or(String::new(), |_| format!("package:{PACKAGE}")),
            ["shell", cmd] if *cmd == format!("pm path {PACKAGE}") => self
                .installed
                .as_ref()
                .map_or(String::new(), |_| format!("package:{REMOTE}")),
            ["shell", cmd] if *cmd == format!("sha256sum '{REMOTE}'") => {
                let hash: String = Sha256::digest(self.installed.as_ref().unwrap())
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect();
                format!("{hash}  {REMOTE}")
            }
            ["pull", REMOTE, path] => {
                let installed = self.installed.as_mut().unwrap();
                if matches!(self.fault, Fault::IncompletePull) {
                    fs::write(path, &installed[..16]).unwrap();
                } else {
                    fs::write(path, &*installed).unwrap();
                }
                if matches!(self.fault, Fault::ChangeAfterPull) {
                    installed.extend_from_slice(b"changed");
                }
                String::new()
            }
            ["install", "-r", path] => {
                self.installs += 1;
                match &self.fault {
                    Fault::FailInstall | Fault::Refused(_) => success = false,
                    Fault::WrongInstall(bytes) => self.installed = Some(bytes.clone()),
                    fault => {
                        self.installed = Some(fs::read(path).unwrap());
                        success = !matches!(fault, Fault::LostInstallReply);
                    }
                }
                match self.fault {
                    Fault::Refused(reply) => reply,
                    _ if success => "Success",
                    _ => "Fixture install reply lost",
                }
                .into()
            }
            ["uninstall", PACKAGE] => {
                assert!(self.installed.take().is_some());
                self.uninstalls += 1;
                "Success".into()
            }
            ["shell", cmd] if *cmd == format!("am force-stop {PACKAGE}") => String::new(),
            _ => panic!("unexpected fixture command: {args:?}"),
        };
        Ok(Output {
            success,
            stdout: stdout.into_bytes(),
            stderr: Vec::new(),
        })
    }
}

struct Fixture {
    inputs: PathBuf,
    owner: OwnedRun,
    adb: AdbDevice<'static, Phone>,
}

impl Fixture {
    fn new(root: &Path, inputs: &Path, name: &str) -> Self {
        let base = root.join(name);
        let work = base.join("work");
        fs::create_dir_all(&work).unwrap();
        let store = store(&base.join("state"));
        let mut owner = claim(&store, &work, &target(SERIAL), None).unwrap();
        owner.authorize("translate", "en").unwrap();
        owner
            .update(json!({"lifecycle": "preparing"}).as_object().unwrap())
            .unwrap();
        let mut adb = AdbDevice::new(base.join("unused-fake-adb.exe"), Phone::default());
        adb.bind(SERIAL, Some(0)).unwrap();
        Self {
            inputs: inputs.to_owned(),
            owner,
            adb,
        }
    }

    fn input(&self, name: &str) -> Vec<u8> {
        fs::read(self.inputs.join(format!("{name}.apk"))).unwrap()
    }

    fn journal(&mut self, setup: bool) -> ApkJournal {
        let mut journal = ApkJournal::new(&mut self.owner, true).unwrap();
        let mut apks = json!({});
        for role in ["source", "normal", "access"] {
            let path = journal.apk(role).unwrap();
            fs::write(&path, self.input(role)).unwrap();
            apks[role] = apk_tools::apk_identity(&path).unwrap();
        }
        journal
            .update(&self.owner, json!({"apks": apks}).as_object().unwrap())
            .unwrap();
        if setup {
            let consent = "00000000-0000-4000-8000-000000000042";
            let plan = json!({"source": apks["source"], "normal": apks["normal"],
                              "consequence": "delete_local_game_data_scan_login"});
            let mut approval = plan.clone();
            approval["id"] = json!(consent);
            approval["approved_at"] = json!(SystemEnv.now());
            approval["plan_digest"] = json!(identity_key(&plan).unwrap());
            approval["consumed"] = json!("uninstall_intent");
            self.owner
                .update(
                    json!({"consents": {consent: approval}})
                        .as_object()
                        .unwrap(),
                )
                .unwrap();
            self.owner
                .begin_attempt(&format!("uninstall_{consent}"), true, false)
                .unwrap();
            let mut setup = plan;
            setup["consent"] = json!(consent);
            setup["phase"] = json!("uninstall_intent");
            journal
                .update(&self.owner, json!({"setup": setup}).as_object().unwrap())
                .unwrap();
        }
        self.adb.runner.installed = Some(self.input("access"));
        journal
    }

    fn install_normal(&mut self, journal: &mut ApkJournal) -> Result<(), PyError> {
        install_prepared(
            &mut self.adb,
            &mut self.owner,
            journal,
            "normal",
            "final_normal",
            true,
        )
    }

    fn verified(&self, journal: &ApkJournal) {
        assert_eq!(
            self.adb.runner.installed.as_deref(),
            Some(self.input("normal").as_slice())
        );
        assert_eq!(self.adb.runner.installs, 1);
        assert_eq!(
            self.owner.store.load(&self.owner.root).unwrap()["retry"][FINAL_KEY]["completed"],
            true
        );
        assert_eq!(
            journal.load(&self.owner).unwrap()["installs"][FINAL_KEY]["outcome"],
            "verified"
        );
    }
}

struct Host {
    wait: bool,
}

impl PreparationHost for Host {
    fn check_work_dir(&mut self, _: &Path) -> Result<(), PyError> {
        panic!("saved setup recovery asked for fresh build space")
    }
    fn approve_conversion(&mut self, _: &Value) -> Result<bool, PyError> {
        assert!(self.wait, "saved setup recovery asked for new approval");
        Ok(true)
    }
    fn available_space(&mut self, _: &Path) -> Option<u64> {
        Some(128 * 1024 * 1024)
    }
    fn wait_for_downloads(&mut self) -> Result<(), PyError> {
        if self.wait {
            Ok(())
        } else {
            Err(patch_error("error_setup_update", &[]))
        }
    }
    fn log(&mut self, _: String) {}
    fn progress(&mut self, _: usize, _: usize) -> Result<(), PyError> {
        Ok(())
    }
}

pub(super) fn check(root: &Path, inputs: &Path, bundle: &Path) {
    for (name, check) in [
        ("bound-adb", bound_adb as fn(Fixture)),
        ("failed-normal", failed_normal),
        ("phone-refusal", phone_refusal),
        ("missing-game", missing_game),
        ("lost-install-reply", lost_reply),
        ("incomplete-pull", incomplete_pull),
        ("changed-during-pull", changed_during_pull),
        ("foreign-and-tampered", foreign_and_tampered),
        ("source-remains", source_remains),
        ("loose-normal", loose_normal),
        ("false-success", false_success),
    ] {
        check(Fixture::new(root, inputs, name));
        println!("PASS {name}");
    }
    for (name, official) in [("normal", false), ("source", true)] {
        let mut fixture = Fixture::new(root, inputs, &format!("fresh-{name}"));
        fixture.adb.runner.installed = Some(fixture.input(name));
        prepare_apks(
            &mut fixture.adb,
            &mut fixture.owner,
            bundle,
            None,
            None,
            &mut Host { wait: true },
        )
        .unwrap();
        let mut journal = ApkJournal::new(&mut fixture.owner, false).unwrap();
        let normal = verify_prepared(&fixture.owner, &mut journal, "normal").unwrap();
        let access = verify_prepared(&fixture.owner, &mut journal, "access").unwrap();
        assert_eq!(
            apk_tools::apk_identity(&normal).unwrap()["debuggable"],
            false
        );
        assert_eq!(
            apk_tools::apk_identity(&access).unwrap()["debuggable"],
            true
        );
        assert_eq!(fixture.adb.runner.uninstalls, usize::from(official));
        assert_eq!(!journal.record["setup"].is_null(), official);
    }
    println!("PASS fresh-preparation (official and patcher-signed sources)");
}

fn bound_adb(mut case: Fixture) {
    for args in [
        vec!["shell", "id"],
        vec!["pull", "source", "dest"],
        vec!["push", "source", "dest"],
        vec!["install", "normal.apk"],
        vec!["uninstall", PACKAGE],
        vec!["reconnect"],
        vec!["exec-out", "identity"],
    ] {
        let args: Vec<_> = args.iter().map(|arg| arg.as_ref()).collect();
        assert_eq!(&case.adb.arguments(&args).unwrap()[..2], &["-s", SERIAL]);
    }
    patch_key(
        case.adb.bind("another-phone", Some(0)).unwrap_err(),
        "error_run_target",
    );
    for name in ["-s", "-d", "-e", "-t", "--one-device", "-H", "-P"] {
        patch_key(
            case.adb
                .arguments(&[name.as_ref(), "other".as_ref()])
                .unwrap_err(),
            "error_run_target",
        );
    }
    case.adb.runner.user = 10;
    patch_key(case.adb.assert_target().unwrap_err(), "error_run_target");
}

fn failed_normal(mut case: Fixture) {
    let mut journal = case.journal(false);
    case.adb.runner.fault = Fault::FailInstall;
    patch_key(
        case.install_normal(&mut journal).unwrap_err(),
        "error_normal_recovery",
    );
    assert_eq!(
        case.adb.runner.installed.as_deref(),
        Some(case.input("access").as_slice())
    );
    assert_eq!(case.adb.runner.installs, 1);
    assert_eq!(
        case.owner.store.load(&case.owner.root).unwrap()["lifecycle"],
        "attention"
    );
    assert_eq!(
        journal.load(&case.owner).unwrap()["installs"][FINAL_KEY]["outcome"],
        "attention"
    );
}

/// Either APK: the player must read why the phone refused, not a general APK error.
fn phone_refusal(mut case: Fixture) {
    let mut journal = case.journal(false);
    for (role, installed, operation) in [
        ("access", "normal", "access_fixture"),
        ("normal", "access", "final_normal"),
    ] {
        case.adb.runner.installed = Some(case.input(installed));
        for (reply, key) in [
            (
                "Failure [INSTALL_FAILED_USER_RESTRICTED: Install canceled by user]",
                "error_install_blocked",
            ),
            (
                "Failure [INSTALL_FAILED_VERIFICATION_FAILURE]",
                "error_play_protect_blocked",
            ),
        ] {
            case.adb.runner.fault = Fault::Refused(reply);
            patch_key(
                install_prepared(
                    &mut case.adb,
                    &mut case.owner,
                    &mut journal,
                    role,
                    operation,
                    true,
                )
                .unwrap_err(),
                key,
            );
            assert_eq!(
                journal.load(&case.owner).unwrap()["installs"][format!("apk_{operation}")]["outcome"],
                "attention"
            );
        }
        assert_eq!(
            case.adb.runner.installed.as_deref(),
            Some(case.input(installed).as_slice())
        );
    }
    assert_eq!(case.adb.runner.installs, 4);
}

fn missing_game(mut case: Fixture) {
    let journal = case.journal(true);
    case.adb.runner.installed = None;
    case.owner.close();
    case.owner = claim(
        &case.owner.store,
        &case.owner.root,
        &case.owner.target,
        Some(&case.owner.run_id),
    )
    .unwrap();
    patch_key(
        resume_setup(&mut case.adb, &mut case.owner, &mut Host { wait: false }).unwrap_err(),
        "error_setup_update",
    );
    assert_eq!(
        case.adb.runner.installed.as_deref(),
        Some(case.input("normal").as_slice())
    );
    assert_eq!(case.adb.runner.uninstalls, 0);
    assert_eq!(case.adb.runner.installs, 1);
    assert_eq!(
        journal.load(&case.owner).unwrap()["setup"]["phase"],
        "waiting_update"
    );
}

fn lost_reply(mut case: Fixture) {
    let mut journal = case.journal(false);
    case.adb.runner.fault = Fault::LostInstallReply;
    case.install_normal(&mut journal).unwrap();
    case.verified(&journal);
}

fn incomplete_pull(mut case: Fixture) {
    let mut journal = case.journal(false);
    case.adb.runner.fault = Fault::IncompletePull;
    patch_key(
        case.install_normal(&mut journal).unwrap_err(),
        "error_read_failed",
    );
    assert_eq!(case.adb.runner.installs, 0);
    case.adb.runner.fault = Fault::None;
    case.install_normal(&mut journal).unwrap();
    case.verified(&journal);
}

fn changed_during_pull(mut case: Fixture) {
    let mut journal = case.journal(false);
    case.adb.runner.fault = Fault::ChangeAfterPull;
    patch_key(
        case.install_normal(&mut journal).unwrap_err(),
        "error_apk_identity",
    );
    assert_eq!(case.adb.runner.installs, 0);
}

fn foreign_and_tampered(mut case: Fixture) {
    let mut journal = case.journal(true);
    case.adb.runner.installed = Some(case.input("foreign"));
    patch_key(
        resume_setup(&mut case.adb, &mut case.owner, &mut Host { wait: false }).unwrap_err(),
        "error_apk_identity",
    );
    assert_eq!(
        (case.adb.runner.installs, case.adb.runner.uninstalls),
        (0, 0)
    );
    fs::write(journal.apk("normal").unwrap(), case.input("access")).unwrap();
    patch_key(
        verify_prepared(&case.owner, &mut journal, "normal").unwrap_err(),
        "error_apk_identity",
    );
}

fn source_remains(mut case: Fixture) {
    case.journal(true);
    case.adb.runner.installed = Some(case.input("source"));
    patch_key(
        resume_setup(&mut case.adb, &mut case.owner, &mut Host { wait: false }).unwrap_err(),
        "error_setup_consent",
    );
    assert_eq!(case.adb.runner.uninstalls, 0);
}

fn loose_normal(mut case: Fixture) {
    fs::write(case.owner.root.join("normal.apk"), case.input("normal")).unwrap();
    case.owner.close();
    let mut unowned = claim(
        &case.owner.store,
        &case.owner.root,
        &case.owner.target,
        Some(&case.owner.run_id),
    )
    .unwrap();
    assert!(
        ApkJournal::new(&mut unowned, false).is_err(),
        "loose file became an owned recovery APK"
    );
    assert_eq!(case.adb.runner.installs, 0);
}

fn false_success(mut case: Fixture) {
    let journal = case.journal(false);
    let normal = journal.apk("normal").unwrap();
    case.adb.install(&normal).unwrap();
    assert_eq!(
        case.adb.installed_identity().unwrap(),
        Some(journal.record["apks"]["normal"].clone())
    );
    let mut damaged = case.input("normal");
    damaged.extend_from_slice(b"tampered");
    for bytes in [case.input("access"), case.input("source"), damaged] {
        case.adb.runner.fault = Fault::WrongInstall(bytes);
        assert_eq!(case.adb.install(&normal).unwrap_err().class, "PatchError");
    }
    assert_eq!(case.adb.runner.installs, 4);
}
