//! Offline Windows APK signing, reuse, and recovery checks.
//!
//! Run standalone with `--self-check`, or via `rust/harness/windows_signing_parity.py`.

#[path = "windows_test_support/mod.rs"]
mod windows_test_support;

use std::{
    collections::HashMap,
    ffi::OsString,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use hokace_core::{
    adb_device::{AdbDevice, Output, Runner},
    apk_preparation::{
        NormalPreparation, apk_manifest, build_signed, convert_installed_source,
        ensure_access_for_work, finish_setup_update, install_prepared, manifest_to_install,
        prepare_access, prepare_normal, retire_preparation, verify_prepared,
    },
    apk_tools,
    patch_session::{ApkJournal, OwnedRun, PACKAGE, RunStore, SystemEnv, claim},
    patcher_core::{PreparationHost, continue_preparation},
    run_artifacts::{identity_key, read_record},
    scan::{PyError, PyErrorDetail},
    windows_checkpoints::{PreparedApks, prepared_apk_content},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const SERIAL: &str = "fixture-phone";
const REMOTE: &str = "/data/app/fixture/base.apk";

#[derive(Default)]
struct Phone {
    apk: Option<Vec<u8>>,
    installs: usize,
    uninstalls: usize,
    source_pulls: usize,
}

impl Runner for Phone {
    fn run(&mut self, _: &Path, args: &[OsString], _: Duration) -> Result<Output, PyError> {
        let args: Vec<_> = args.iter().map(|arg| arg.to_str().unwrap()).collect();
        assert_eq!(&args[..2], &["-s", SERIAL]);
        let response = match &args[2..] {
            ["shell", "am get-current-user"] => "0".into(),
            ["shell", cmd] if *cmd == format!("pm list packages --user 0 {PACKAGE}") => self
                .apk
                .as_ref()
                .map_or(String::new(), |_| format!("package:{PACKAGE}")),
            ["shell", cmd] if *cmd == format!("pm path {PACKAGE}") => self
                .apk
                .as_ref()
                .map_or(String::new(), |_| format!("package:{REMOTE}")),
            ["shell", cmd] if *cmd == format!("sha256sum '{REMOTE}'") => {
                let digest: String = Sha256::digest(self.apk.as_ref().unwrap())
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect();
                format!("{digest}  {REMOTE}")
            }
            ["pull", REMOTE, target] => {
                self.source_pulls += usize::from(Path::new(target).ends_with("source.apk"));
                fs::write(target, self.apk.as_ref().unwrap()).unwrap();
                String::new()
            }
            ["uninstall", PACKAGE] => {
                self.uninstalls += 1;
                assert!(self.apk.take().is_some());
                "Success".into()
            }
            ["install", "-r", source] => {
                self.installs += 1;
                self.apk = Some(fs::read(source).unwrap());
                "Success".into()
            }
            ["shell", cmd] if *cmd == format!("am force-stop {PACKAGE}") => String::new(),
            _ => panic!("unexpected fixture command: {args:?}"),
        };
        Ok(Output {
            success: true,
            stdout: response.into_bytes(),
            stderr: Vec::new(),
        })
    }
}

#[derive(Default)]
struct Ui {
    approvals: Vec<Value>,
    logs: Vec<String>,
    rewrites: usize,
}

impl PreparationHost for Ui {
    fn check_work_dir(&mut self, _: &Path) -> Result<(), PyError> {
        Ok(())
    }
    fn approve_conversion(&mut self, plan: &Value) -> Result<bool, PyError> {
        self.approvals.push(plan.clone());
        Ok(true)
    }
    fn available_space(&mut self, _: &Path) -> Option<u64> {
        Some(u64::MAX)
    }
    fn wait_for_downloads(&mut self) -> Result<(), PyError> {
        Ok(())
    }
    fn log(&mut self, message: String) {
        self.logs.push(message);
    }
    fn progress(&mut self, done: usize, total: usize) -> Result<(), PyError> {
        self.rewrites += usize::from(done == total);
        Ok(())
    }
}

struct Case<'a> {
    root: PathBuf,
    inputs: &'a Path,
    bundle: &'a Path,
    producer: Option<Value>,
    owner: OwnedRun,
    adb: AdbDevice<'static, Phone>,
    ui: Ui,
}

impl<'a> Case<'a> {
    fn new(root: PathBuf, inputs: &'a Path, bundle: &'a Path, producer: &Value) -> Self {
        fs::create_dir(&root).unwrap();
        let work = root.join("work");
        fs::create_dir(&work).unwrap();
        let store = Arc::new(RunStore::new(&root.join("state"), Arc::new(SystemEnv)).unwrap());
        let target = json!({"serial": SERIAL, "android_user": 0, "package": PACKAGE});
        let mut owner = claim(&store, &work, &target, None).unwrap();
        owner.authorize("translate", "en").unwrap();
        owner
            .update(json!({"lifecycle": "preparing"}).as_object().unwrap())
            .unwrap();
        let mut adb = AdbDevice::new(root.join("unused-fake-adb.exe"), Phone::default());
        adb.bind(SERIAL, Some(0)).unwrap();
        Self {
            root,
            inputs,
            bundle,
            producer: Some(producer.clone()),
            owner,
            adb,
            ui: Ui::default(),
        }
    }

    fn source(&mut self, name: &str) {
        self.adb.runner.apk = Some(fs::read(self.inputs.join(format!("{name}.apk"))).unwrap());
    }

    fn reopen(&mut self) {
        self.owner.close();
        self.owner = claim(
            &self.owner.store,
            &self.owner.root,
            &self.owner.target,
            Some(&self.owner.run_id),
        )
        .unwrap();
    }

    fn journal(&mut self) -> ApkJournal {
        ApkJournal::new(&mut self.owner, false).unwrap()
    }

    fn normal(
        &mut self,
        journal: &mut ApkJournal,
        retired: Option<&mut ApkJournal>,
    ) -> Result<bool, PyError> {
        let mut logs = Vec::new();
        let result = prepare_normal(
            &mut self.adb,
            &mut PreparedApks {
                owner: &self.owner,
                journal,
                producer: self.producer.as_ref(),
                bundle: self.bundle,
            },
            NormalPreparation {
                remote: REMOTE,
                remove: false,
                retired,
            },
            &mut |message| logs.push(message),
            &mut |done, total| self.ui.progress(done, total),
        );
        self.ui.logs.extend(logs);
        result.map(|(_, convert)| convert)
    }

    fn prepare(&mut self, consent: bool) -> Result<(), PyError> {
        let mut journal = ApkJournal::new(&mut self.owner, true)?;
        if self.normal(&mut journal, None)? {
            let journal_path = journal.path.clone();
            let normal = journal.apk("normal")?;
            convert_installed_source(
                &mut self.adb,
                &mut self.owner,
                &mut journal,
                |plan| {
                    let pinned = read_record(&journal_path).unwrap();
                    assert!(pinned["setup"].is_null());
                    assert_eq!(pinned["apks"]["source"], plan["source"]);
                    assert_eq!(pinned["apks"]["normal"], plan["normal"]);
                    assert_eq!(apk_tools::apk_identity(&normal).unwrap(), plan["normal"]);
                    self.ui.approvals.push(plan.clone());
                    Ok(consent)
                },
                |_| Some(u64::MAX),
            )?;
            finish_setup_update(&mut self.adb, &mut self.owner, &mut journal, || Ok(()))?;
        }
        Ok(())
    }

    fn proofs<'b>(&'b self, journal: &'b mut ApkJournal) -> PreparedApks<'b> {
        PreparedApks {
            owner: &self.owner,
            journal,
            producer: self.producer.as_ref(),
            bundle: self.bundle,
        }
    }

    fn access(&mut self) -> PathBuf {
        let mut journal = self.journal();
        prepare_access(
            &mut PreparedApks {
                owner: &self.owner,
                journal: &mut journal,
                producer: self.producer.as_ref(),
                bundle: self.bundle,
            },
            &mut |done, total| self.ui.progress(done, total),
        )
        .unwrap()
    }

    fn resume(&mut self) -> Result<(), PyError> {
        continue_preparation(
            &mut self.adb,
            &mut self.owner,
            self.bundle,
            self.producer.as_ref(),
            &mut self.ui,
        )
        .map(|_| ())
    }

    fn restart(&mut self, old: &mut ApkJournal) {
        let mut retired = retire_preparation(&mut self.adb, &mut self.owner).unwrap();
        assert_eq!(retired.directory, old.directory);
        let mut new = ApkJournal::new(&mut self.owner, true).unwrap();
        assert!(!self.normal(&mut new, Some(&mut retired)).unwrap());
        assert_ne!(new.directory, old.directory);
        for role in ["source", "normal"] {
            assert_eq!(
                fs::read(new.apk(role).unwrap()).unwrap(),
                fs::read(old.apk(role).unwrap()).unwrap()
            );
        }
        self.verify_normal();
    }

    fn verify_normal(&mut self) {
        let mut journal = self.journal();
        let manifest = normal_manifest(&journal);
        self.proofs(&mut journal)
            .verify("normal", &manifest)
            .unwrap();
    }

    fn sign(&self, source: &Path, target: &Path) -> Result<(), PyError> {
        build_signed(
            source,
            target,
            apk_manifest(source).unwrap(),
            &fs::read(self.bundle.join("key/key.pk8")).unwrap(),
            &fs::read(self.bundle.join("key/cert.der")).unwrap(),
            &mut |_, _| panic!("refused output must not be rewritten"),
        )
    }

    fn report(&mut self) -> Value {
        let children = &self.owner.record.as_ref().unwrap()["children"];
        let record = if children.get("apk_session").is_some() {
            self.journal().record
        } else {
            Value::Null
        };
        json!({
            "installs": self.adb.runner.installs,
            "uninstalls": self.adb.runner.uninstalls,
            "rewrites": self.ui.rewrites,
            "apks": record.get("apks").cloned().unwrap_or_else(|| json!({})),
            "setup_phase": record["setup"]["phase"],
            "installed": self.adb.installed_identity().unwrap(),
        })
    }
}

fn normal_manifest(journal: &ApkJournal) -> Vec<u8> {
    manifest_to_install(
        &apk_manifest(&journal.apk("source").unwrap()).unwrap(),
        &mut |_| {},
    )
    .unwrap()
}

fn receipt(journal: &ApkJournal) -> PathBuf {
    journal.directory.join("normal-preparation-receipt.json")
}

fn refused<T: std::fmt::Debug>(result: Result<T, PyError>, class: &str) {
    assert_eq!(result.unwrap_err().class, class);
}

fn cancelled(result: Result<(), PyError>) {
    let error = result.unwrap_err();
    assert!(
        matches!(error.detail.as_deref(), Some(PyErrorDetail::PatchKey { key, .. }) if key == "error_cancelled"),
        "{error:?}"
    );
}

fn official(case: &mut Case<'_>, input: &str) {
    case.source(input);
    let source = case.adb.installed_identity().unwrap().unwrap();
    case.prepare(true).unwrap();
    let journal = case.journal();
    assert_eq!(case.ui.rewrites, 1);
    assert_eq!(case.ui.approvals.len(), 1);
    assert_eq!(case.ui.approvals[0]["source"], source);
    assert_eq!(
        case.ui.approvals[0]["normal"],
        journal.record["apks"]["normal"]
    );
    assert_eq!(journal.record["setup"]["source"], source);
    assert_ne!(
        source["signers"],
        journal.record["apks"]["normal"]["signers"]
    );
    assert_eq!(journal.record["apks"]["normal"]["debuggable"], false);
    assert_eq!(
        case.adb.installed_identity().unwrap().unwrap(),
        journal.record["apks"]["normal"]
    );
    case.verify_normal();
}

fn run(name: &str, case: &mut Case<'_>) -> bool {
    case.source(match name {
        "test_official_before_consent_reopen_reuses_normal_but_still_asks"
        | "test_stop_before_official_consent_cancels_without_producer_or_dialog" => "official",
        "test_interrupted_signing_output_is_retained_never_overwritten"
        | "test_receipt_publication_cut_leaves_output_uncommitted"
        | "test_changed_phone_source_blocks_restart_before_copy_or_sign"
        | "test_tampered_receipt_falls_back_to_fresh_generation" => "local",
        _ => "named",
    });
    match name {
        "test_official_conversion_signs_normal_once_and_pins_before_consent" => {
            official(case, "official")
        }
        "test_rename_failure_still_converts_official_once" => {
            official(case, "no-label");
            assert!(
                case.ui
                    .logs
                    .iter()
                    .any(|line| line.contains("leaving the app name"))
            );
        }
        "test_already_signed_named_source_has_zero_signs_or_installs" => {
            case.prepare(true).unwrap();
            let mut journal = case.journal();
            assert_eq!(
                journal.record["apks"]["source"],
                journal.record["apks"]["normal"]
            );
            install_prepared(
                &mut case.adb,
                &mut case.owner,
                &mut journal,
                "normal",
                "no-op",
                false,
            )
            .unwrap();
            assert_eq!(case.ui.rewrites, 0);
            assert_eq!(case.adb.runner.installs, 0);
        }
        "test_official_before_consent_reopen_reuses_normal_but_still_asks"
        | "test_stop_before_official_consent_cancels_without_producer_or_dialog" => {
            cancelled(case.prepare(false));
            assert_eq!(case.adb.runner.uninstalls, 0);
            assert_eq!(case.ui.rewrites, 1);
            case.verify_normal();
            let stopped = name.starts_with("test_stop");
            if stopped {
                case.owner.stop().unwrap();
            }
            case.reopen();
            if stopped {
                case.producer = None;
                cancelled(case.resume());
                assert_eq!(case.ui.approvals.len(), 1);
                assert_eq!(case.adb.runner.uninstalls, 0);
                assert_eq!(case.adb.runner.installs, 0);
            } else {
                case.resume().unwrap();
                assert_eq!(case.ui.approvals.len(), 2);
                assert_eq!(case.ui.approvals[0], case.ui.approvals[1]);
                assert_eq!(case.adb.runner.uninstalls, 1);
            }
            assert_eq!(case.ui.rewrites, 1);
        }
        "test_access_receipt_reopen_skips_signing_and_keeps_manifest_only_content"
        | "test_ensure_access_reuses_receipt_with_zero_resigning" => {
            case.prepare(true).unwrap();
            let access = case.access();
            let body = fs::read(&access).unwrap();
            case.reopen();
            let mut journal = case.journal();
            let normal = journal.apk("normal").unwrap();
            assert_ne!(access, normal);
            assert_eq!(journal.record["apks"]["access"]["debuggable"], true);
            assert_eq!(
                journal.record["apks"]["access"]["signers"],
                journal.record["apks"]["normal"]["signers"]
            );
            if name.starts_with("test_ensure") {
                ensure_access_for_work(
                    &mut case.adb,
                    &mut case.owner,
                    &mut journal,
                    case.bundle,
                    case.producer.as_ref(),
                    &mut |_, _| panic!("rewrote saved access"),
                )
                .unwrap();
                assert_eq!(case.adb.runner.installs, 1);
            } else {
                assert_eq!(case.access(), access);
            }
            assert_eq!(fs::read(access).unwrap(), body);
            assert_eq!(case.ui.rewrites, 1);
        }
        "test_torn_receipt_and_tampered_apk_never_reuse" => {
            case.prepare(true).unwrap();
            let mut journal = case.journal();
            let manifest = normal_manifest(&journal);
            let path = receipt(&journal);
            let original = fs::read(&path).unwrap();
            fs::write(&path, b"{\"committed\":").unwrap();
            refused(
                case.proofs(&mut journal).verify("normal", &manifest),
                "ArtifactError",
            );
            fs::write(path, original).unwrap();
            let normal = journal.apk("normal").unwrap();
            let mut apk = fs::read(&normal).unwrap();
            apk.extend_from_slice(b"tampering");
            fs::write(normal, apk).unwrap();
            refused(
                case.proofs(&mut journal).verify("normal", &manifest),
                "ArtifactError",
            );
        }
        "test_producer_missing_or_changed_declines_reuse_but_safety_normal_is_available"
        | "test_fresh_without_producer_remains_possible_and_publishes_no_receipt" => {
            let fresh = name.starts_with("test_fresh");
            if fresh {
                case.producer = None;
            }
            case.prepare(true).unwrap();
            let mut journal = case.journal();
            let manifest = normal_manifest(&journal);
            if fresh {
                assert!(!receipt(&journal).exists());
            } else {
                case.producer.as_mut().unwrap()["components"]["executable"] =
                    json!({"size": 1, "sha256": "a".repeat(64)});
                refused(
                    case.proofs(&mut journal).verify("normal", &manifest),
                    "ArtifactError",
                );
                case.producer = None;
                refused(
                    case.proofs(&mut journal).verify("normal", &manifest),
                    "ArtifactError",
                );
            }
            assert_eq!(
                verify_prepared(&case.owner, &mut journal, "normal").unwrap(),
                journal.apk("normal").unwrap()
            );
        }
        "test_restart_copies_only_exact_receipted_generation_without_signing"
        | "test_tampered_receipt_falls_back_to_fresh_generation" => {
            case.prepare(true).unwrap();
            let mut old = case.journal();
            let saved = ["source", "normal"].map(|role| fs::read(old.apk(role).unwrap()).unwrap());
            let tampered = name.starts_with("test_tampered");
            if tampered {
                fs::write(receipt(&old), b"{}").unwrap();
            }
            case.reopen();
            case.restart(&mut old);
            for (role, bytes) in ["source", "normal"].into_iter().zip(saved) {
                assert_eq!(fs::read(old.apk(role).unwrap()).unwrap(), bytes);
            }
            if tampered {
                assert_eq!(fs::read(receipt(&old)).unwrap(), b"{}");
            }
            assert_eq!(case.ui.rewrites, if tampered { 2 } else { 0 });
            assert_eq!(case.adb.runner.source_pulls, if tampered { 2 } else { 1 });
        }
        "test_interrupted_signing_output_is_retained_never_overwritten" => {
            let target = case.root.join("output.apk");
            fs::write(&target, b"half signed").unwrap();
            refused(
                case.sign(&case.inputs.join("local.apk"), &target),
                "PatchError",
            );
            assert_eq!(fs::read(target).unwrap(), b"half signed");
        }
        "test_receipt_publication_cut_leaves_output_uncommitted" => {
            let mut journal = ApkJournal::new(&mut case.owner, true).unwrap();
            // Occupy the receipt slot so publication fails after pinning the signed APK.
            fs::create_dir(receipt(&journal)).unwrap();
            refused(case.normal(&mut journal, None), "ArtifactError");
            verify_prepared(&case.owner, &mut journal, "normal").unwrap();
            let manifest = normal_manifest(&journal);
            refused(
                case.proofs(&mut journal).verify("normal", &manifest),
                "ArtifactError",
            );
            assert_eq!(case.adb.runner.uninstalls, 0);
        }
        "test_changed_phone_source_blocks_restart_before_copy_or_sign" => {
            case.prepare(true).unwrap();
            let journal = case.journal();
            case.source("official");
            refused(
                retire_preparation(&mut case.adb, &mut case.owner).map(|_| ()),
                "PatchError",
            );
            assert_eq!(case.journal().directory, journal.directory);
            assert!(journal.apk("normal").unwrap().exists());
            assert_eq!(case.ui.rewrites, 1);
        }
        "test_manifest_or_signing_identity_change_invalidates_reuse" => {
            case.prepare(true).unwrap();
            let mut journal = case.journal();
            let mut manifest = normal_manifest(&journal);
            manifest.extend_from_slice(b"changed option");
            refused(
                case.proofs(&mut journal).verify("normal", &manifest),
                "ArtifactError",
            );
            let manifest = normal_manifest(&journal);
            let changed = case.root.join("changed-bundle");
            fs::create_dir_all(changed.join("key")).unwrap();
            fs::copy(
                case.bundle.join("key/cert.der"),
                changed.join("key/cert.der"),
            )
            .unwrap();
            fs::write(changed.join("key/key.pk8"), b"changed key").unwrap();
            let mut proofs = case.proofs(&mut journal);
            proofs.bundle = &changed;
            refused(proofs.verify("normal", &manifest), "ArtifactError");
        }
        "test_self_consistent_receipt_cannot_bless_nonmanifest_content_changes" => {
            case.prepare(true).unwrap();
            let mut journal = case.journal();
            let normal = journal.apk("normal").unwrap();
            let unsigned = case.root.join("forged.unsigned");
            let forged = case.root.join("forged.apk");
            apk_tools::rewrite_apk(
                &normal,
                &unsigned,
                &HashMap::from([("assets/game.dat".into(), b"wrong content".to_vec())]),
                &mut |_, _| {},
            )
            .unwrap();
            apk_tools::sign_v2(
                &unsigned,
                &forged,
                &fs::read(case.bundle.join("key/key.pk8")).unwrap(),
                &fs::read(case.bundle.join("key/cert.der")).unwrap(),
            )
            .unwrap();
            fs::copy(forged, &normal).unwrap();
            let mut record = read_record(&journal.path).unwrap();
            let output = apk_tools::apk_identity(&normal).unwrap();
            record["apks"]["normal"] = output.clone();
            journal.save(&case.owner, &record).unwrap();
            let path = receipt(&journal);
            let mut value = read_record(&path).unwrap();
            value["output"] = output;
            value["content_key"] =
                json!(identity_key(&prepared_apk_content(&normal).unwrap()).unwrap());
            fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
            let manifest = normal_manifest(&journal);
            refused(
                case.proofs(&mut journal).verify("normal", &manifest),
                "ArtifactError",
            );
        }
        "test_dangling_apk_and_signing_output_links_are_rejected" => {
            let journal = ApkJournal::new(&mut case.owner, true).unwrap();
            let missing = case.root.join("must-stay-absent.apk");
            let link = journal.directory.join("source.apk");
            if let Err(error) = symlink(&missing, &link) {
                assert!(
                    error.kind() == ErrorKind::PermissionDenied
                        || error.raw_os_error() == Some(1314),
                    "{error}"
                );
                return false;
            }
            refused(journal.apk("source"), "SessionError");
            let output = case.root.join("dangling.apk");
            for suffix in ["apk", "unsigned"] {
                let link = output.with_extension(suffix);
                symlink(&missing, &link).unwrap();
                refused(
                    case.sign(&case.inputs.join("named.apk"), &output),
                    "PatchError",
                );
                assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
                fs::remove_file(link).unwrap();
            }
            assert!(!missing.exists());
        }
        _ => panic!("unknown check {name}"),
    }
    true
}

#[cfg(unix)]
use std::os::unix::fs::symlink;
#[cfg(windows)]
use std::os::windows::fs::symlink_file as symlink;

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let self_check = matches!(args.as_slice(), [flag] if flag == Path::new("--self-check"));
    let _temp = self_check
        .then(|| windows_test_support::resolved_temp_dir("windows-signing-self-check"));
    let (work, fixtures, bundle, vectors) = if let Some(temp) = _temp.as_ref() {
        let fixtures = temp.path().join("fixtures");
        let bundle = PathBuf::from("resources");
        windows_test_support::build_signing_fixtures(&fixtures, &bundle)
            .expect("build synthetic signing APK fixtures");
        (
            temp.path().to_path_buf(),
            fixtures,
            bundle,
            PathBuf::from("rust/hokace/core/fixtures/run_artifacts/vectors.json"),
        )
    } else if let [work, fixtures, bundle, vectors] = args.as_slice() {
        (work.clone(), fixtures.clone(), bundle.clone(), vectors.clone())
    } else {
        panic!("usage: check_windows_signing --self-check | <disposable-work> <fixtures> <bundle> <vectors>");
    };
    let producer = &read_record(&vectors).unwrap()["receipt"]["identity"]["producer"];
    let root = work.join("rust-signing");
    fs::create_dir(&root).unwrap();
    let mut reports = serde_json::Map::new();
    for (index, name) in [
        "test_official_conversion_signs_normal_once_and_pins_before_consent",
        "test_already_signed_named_source_has_zero_signs_or_installs",
        "test_rename_failure_still_converts_official_once",
        "test_official_before_consent_reopen_reuses_normal_but_still_asks",
        "test_access_receipt_reopen_skips_signing_and_keeps_manifest_only_content",
        "test_torn_receipt_and_tampered_apk_never_reuse",
        "test_producer_missing_or_changed_declines_reuse_but_safety_normal_is_available",
        "test_fresh_without_producer_remains_possible_and_publishes_no_receipt",
        "test_restart_copies_only_exact_receipted_generation_without_signing",
        "test_interrupted_signing_output_is_retained_never_overwritten",
        "test_receipt_publication_cut_leaves_output_uncommitted",
        "test_changed_phone_source_blocks_restart_before_copy_or_sign",
        "test_tampered_receipt_falls_back_to_fresh_generation",
        "test_manifest_or_signing_identity_change_invalidates_reuse",
        "test_ensure_access_reuses_receipt_with_zero_resigning",
        "test_stop_before_official_consent_cancels_without_producer_or_dialog",
        "test_self_consistent_receipt_cannot_bless_nonmanifest_content_changes",
        "test_dangling_apk_and_signing_output_links_are_rejected",
    ]
    .into_iter()
    .enumerate()
    {
        eprintln!("Rust: {name}");
        let mut case = Case::new(root.join(index.to_string()), &fixtures, &bundle, producer);
        let report = if run(name, &mut case) {
            case.report()
        } else {
            json!({"skip": true})
        };
        reports.insert(name.into(), report);
    }
    if self_check {
        let total = reports.len();
        let skipped = reports
            .values()
            .filter(|v| v.get("skip").and_then(Value::as_bool) == Some(true))
            .count();
        let passed = total - skipped;
        println!(
            "PASS check_windows_signing --self-check: {passed}/{total} passed ({skipped} skipped)"
        );
    } else {
        println!("{}", Value::Object(reports));
    }
}
