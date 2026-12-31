use std::{
    ffi::OsString,
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::Arc,
    time::Duration,
};

use hokace_core::{
    adb_device::{AdbDevice, Output, Runner, patch_error},
    apk_preparation::{apk_manifest, ensure_access_for_work},
    apk_tools,
    device_transaction::{DeviceTransaction, FileTransport},
    device_transport::ShellTransport,
    game_data_pull::{LAYER, PullHost},
    patch_session::{ApkJournal, Env, OwnedRun, PACKAGE, RunStore, SystemEnv},
    patcher_core::{PreparationHost, WorkflowHost, continue_run},
    pristine_delta,
    run_artifacts::{canonical_bytes, read_record, tree_manifest},
    scan::PyError,
    translation_payload::{BuildHost, Payload, apply_checkpoint},
    windows_checkpoints::{Checkpoints, PreparedApks, owned_attempt, publish_snapshot},
};
use serde_json::{Map, Value, json};

use super::Result;

const SERIAL: &str = "fixture-phone";
const VERSION: &str = r#"{"version":"synthetic"}"#;

pub(super) fn map(value: &Value) -> &Map<String, Value> {
    value.as_object().expect("fixture object")
}

pub(super) fn publish(path: &Path, value: &Value) -> std::result::Result<(), PyError> {
    let bytes = canonical_bytes(value)?;
    fs::write(path, bytes)
        .map_err(|err| PyError::new("FixtureError", format!("{}: {err}", path.display())))
}

pub(super) fn copy_tree(source: &Path, target: &Path) -> Result<()> {
    fs::create_dir_all(target)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let target = target.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

pub(super) struct Phone {
    child: Option<Child>,
    input: Option<ChildStdin>,
    output: Option<BufReader<ChildStdout>>, in_process: Option<super::windows_test_support::fake_adb::FakeAdb>,
}

impl Phone {
    fn start(python: &Path, harness: &Path, root: &Path) -> Result<Self> {
        let mut child = Command::new(python)
            .arg(harness)
            .arg("--serve")
            .arg(root)
            .env("PYTHONUTF8", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        let input = child.stdin.take();
        let output = BufReader::new(child.stdout.take().expect("fixture stdout"));
        Ok(Self {
            child: Some(child),
            input,
            output: Some(output), in_process: None,
        })
    }

    fn rpc(&mut self, request: Value) -> std::result::Result<Value, PyError> {
        let error = |cause: std::io::Error| PyError::new("FixtureError", cause.to_string());
        let input = self.input.as_mut().expect("fixture stdin");
        writeln!(input, "{request}").map_err(error)?;
        input.flush().map_err(error)?;
        let mut line = String::new();
        self.output.as_mut().expect("fixture stdout").read_line(&mut line).map_err(error)?;
        let response: Value = serde_json::from_str(&line).map_err(|cause| {
            PyError::new("FixtureError", format!("{request}: {cause} ({line:?})"))
        })?;
        if let Some(message) = response["error"].as_str() {
            let key = response["key"].as_str().expect("fixture error key");
            return Err(patch_error(
                key,
                &[
                    ("command", "fixture"),
                    ("output", message),
                    ("detail", message),
                ],
            ));
        }
        Ok(response["ok"].clone())
    }

    pub fn set_installed(&mut self, path: Option<&Path>) -> Result<()> {
        if let Some(adb) = self.in_process.as_mut() { adb.set_installed_from_path(path)?; } else { self.rpc(json!({"op":"installed","path":path}))?; }
        Ok(())
    }

    /// Refuse every install as the phone does, or accept them again. In-process phone only.
    pub fn refuse_installs(&mut self, refusal: Option<&str>) {
        let adb = self.in_process.as_mut().expect("in-process phone");
        adb.install_refusal = refusal.map(str::to_owned);
    }

    pub fn partial(&mut self, bytes: Option<u64>) -> Result<()> {
        if let Some(adb) = self.in_process.as_mut() { adb.partial_temp_copy = bytes.map(|n| n as usize); } else { self.rpc(json!({"op":"partial","bytes":bytes}))?; }
        Ok(())
    }

    fn require_access(&mut self, enabled: bool) -> Result<()> {
        if let Some(adb) = self.in_process.as_mut() { adb.require_debuggable_run_as = enabled; } else { self.rpc(json!({"op":"require-access","enabled":enabled}))?; }
        Ok(())
    }

    pub fn stats(&mut self) -> Result<Value> {
        if let Some(adb) = self.in_process.as_mut() { Ok(adb.stats_json()?) } else { Ok(self.rpc(json!({"op":"stats"}))?) }
    }

    pub fn audit(&mut self) -> Result<Value> {
        if let Some(adb) = self.in_process.as_mut() { Ok(json!(adb.events)) } else { Ok(self.rpc(json!({"op":"audit"}))?) }
    }
}

impl Runner for Phone {
    fn run(
        &mut self,
        _: &Path,
        args: &[OsString],
        _: Duration,
    ) -> std::result::Result<Output, PyError> {
        if let Some(adb) = self.in_process.as_mut() { return super::in_process::run_adb(adb, args); } let args: Vec<_> = args.iter().map(|arg| arg.to_string_lossy()).collect();
        let value = self.rpc(json!({"op":"adb","args":args}))?;
        Ok(Output {
            success: true,
            stdout: value.as_str().unwrap_or_default().as_bytes().to_vec(),
            stderr: Vec::new(),
        })
    }
}

impl Drop for Phone {
    fn drop(&mut self) {
        self.input.take();
        if let Some(mut child) = self.child.take() { let _ = child.wait(); }
    }
}

#[derive(Default)]
pub(super) struct Host {
    pub fresh_snapshot_requested: bool,
    pub builds: usize,
    pub consent_requests: usize,
    pub apk_progress: Option<usize>,
}

impl PreparationHost for Host {
    fn check_work_dir(&mut self, _: &Path) -> std::result::Result<(), PyError> {
        self.fresh_snapshot_requested = true;
        Err(PyError::new("FixtureError", "fresh snapshot requested"))
    }
    fn approve_conversion(&mut self, _: &Value) -> std::result::Result<bool, PyError> {
        self.consent_requests += 1;
        Ok(false)
    }
    fn available_space(&mut self, _: &Path) -> Option<u64> {
        Some(u64::MAX)
    }
    fn wait_for_downloads(&mut self) -> std::result::Result<(), PyError> {
        Err(PyError::new("FixtureError", "unexpected download wait"))
    }
    fn log(&mut self, _: String) {}
    fn progress(&mut self, _: usize, _: usize) -> std::result::Result<(), PyError> {
        let count = self
            .apk_progress
            .as_mut()
            .ok_or_else(|| PyError::new("FixtureError", "unexpected rewrite"))?;
        *count += 1;
        Ok(())
    }
}

impl PullHost for Host {
    fn status(&mut self, _: &str) {}
    fn progress(&mut self, _: u64, _: f64) {}
    fn log(&mut self, _: &str) {}
    fn available_space(&mut self, _: &Path) -> std::result::Result<u64, PyError> {
        Ok(u64::MAX)
    }
    fn done(&mut self, _: &str) {}
}

impl BuildHost for Host {
    fn control_boundary(&mut self) -> std::result::Result<(), PyError> {
        Ok(())
    }
    fn start(&mut self, _: &str) {
        self.builds += 1;
    }
    fn progress(&mut self, _: &str) -> std::result::Result<(), PyError> {
        Err(PyError::new(
            "FixtureError",
            "unexpected real translation build",
        ))
    }
    fn log(&mut self, _: &str) {}
    fn done(&mut self, _: &str) {}
}

impl WorkflowHost for Host {
    fn persist_control(&mut self, _: &mut OwnedRun) -> std::result::Result<(), PyError> {
        Ok(())
    }
}

pub(super) struct Fixture {
    pub root: PathBuf,
    pub inputs: PathBuf,
    pub bundle: PathBuf,
    pub store: Arc<RunStore>,
    pub owner: OwnedRun,
    pub adb: AdbDevice<'static, Phone>,
    pub session: PathBuf,
    pub apks: Value,
    pub producer: Value,
    pub summary: Value,
    pub builds: usize,
    pub remove: bool,
}

pub(super) fn shell<'a>(
    adb: &'a mut AdbDevice<'static, Phone>,
) -> ShellTransport<&'a mut AdbDevice<'static, Phone>> {
    ShellTransport {
        adb,
        reserve_bytes: 1,
    }
}

impl Fixture {
    pub fn new(
        root: &Path,
        inputs: &Path,
        bundle: &Path,
        python: &Path,
        harness: &Path,
        remove: bool,
        build_access: bool,
    ) -> Result<Self> {
        fs::create_dir(root)?;
        let root = hokace_core::patch_session::exact_root(root)?;
        let work = root.join("work");
        fs::create_dir(&work)?;
        let store = Arc::new(RunStore::new(&root.join("state"), Arc::new(SystemEnv))?);
        let target = json!({"serial": SERIAL, "android_user":0, "package":PACKAGE});
        let mut owner = OwnedRun::new(&store, &work, &target, None)?;
        owner.authorize(if remove { "remove" } else { "translate" }, "en")?;
        owner.update(map(&json!({"lifecycle":"preparing"})))?;
        copy_tree(&inputs.join("pristine"), &root.join("phone"))?;
        let phone = if python.as_os_str().is_empty() { Phone { child: None, input: None, output: None, in_process: Some(super::in_process::new_fake_adb(&root)?) } } else { Phone::start(python, harness, &root)? };
        let mut adb = AdbDevice::new(root.join("unused-fixture-adb.exe"), phone);
        adb.bind(SERIAL, Some(0))?;
        let mut fixture = Self {
            root,
            inputs: inputs.into(),
            bundle: bundle.into(),
            store,
            owner,
            adb,
            session: PathBuf::new(),
            apks: Value::Null,
            producer: read_record(&inputs.join("producer.json"))?,
            summary: read_record(&inputs.join("summary.json"))?,
            builds: 0,
            remove,
        };
        let mut journal = fixture.apk_journal(false, true, !build_access)?;
        fixture
            .adb
            .runner
            .set_installed(Some(&journal.apk("normal")?))?;
        fixture.ensure_access(&mut journal)?;
        fixture.apks = journal.record["apks"].clone();
        fixture.capture(true)?;
        fixture.lifecycle("snapshot")?;
        Ok(fixture)
    }

    pub fn apk_journal(
        &mut self,
        official: bool,
        normal: bool,
        access: bool,
    ) -> Result<ApkJournal> {
        let mut journal = ApkJournal::new(&mut self.owner, true)?;
        let mut apks = Map::new();
        for (role, input, needed) in [
            ("source", if official { "official" } else { "normal" }, true),
            ("normal", "normal", normal),
            ("access", "access", access),
        ] {
            if needed {
                let target = journal.apk(role)?;
                fs::copy(self.inputs.join(format!("{input}.apk")), &target)?;
                apks.insert(role.into(), apk_tools::apk_identity(&target)?);
            }
        }
        journal.update(&self.owner, map(&json!({"apks": apks})))?;
        self.apks = journal.record["apks"].clone();
        publish(
            &journal.directory.join("preparation-source.json"),
            &json!({
                "schema":1, "run_id":self.owner.run_id, "target":self.owner.target, "source":self.apks["source"]
            }),
        )?;
        if access {
            let manifest = apk_manifest(&journal.apk("access")?)?;
            PreparedApks {
                owner: &self.owner,
                journal: &mut journal,
                producer: Some(&self.producer),
                bundle: &self.bundle,
            }
            .publish("access", &manifest)?;
        }
        Ok(journal)
    }

    pub fn ensure_access(&mut self, journal: &mut ApkJournal) -> Result<()> {
        ensure_access_for_work(
            &mut self.adb,
            &mut self.owner,
            journal,
            &self.bundle,
            Some(&self.producer),
            &mut |_, _| Ok(()),
        )?;
        Ok(())
    }

    pub fn lifecycle(&mut self, phase: &str) -> Result<()> {
        self.owner.update(map(&json!({"lifecycle":phase})))?;
        Ok(())
    }

    pub fn capture(&mut self, copy_input: bool) -> Result<()> {
        let child = SystemEnv.uuid4();
        let mut children = map(&self.record()["children"]).clone();
        children.insert("data_session".into(), json!(child));
        self.owner.update(map(&json!({"children":children})))?;
        self.session = self.owner.root.join("sessions").join(&child);
        let phone = self.root.join("phone");
        copy_tree(&phone, &self.session.join("recovery/packages"))?;
        if copy_input {
            copy_tree(&phone, &self.session.join(LAYER))?;
        }
        let mut live = shell(&mut self.adb).inventory(&child)?;
        live["target"] = self.owner.target.clone();
        publish(&self.session.join("recovery-manifest.json"), &live)?;
        let hashes = map(&live["files"])
            .iter()
            .filter_map(|(name, id)| {
                name.strip_prefix("packages/")
                    .map(|path| (path.to_owned(), id["sha256"].clone()))
            })
            .collect::<Map<_, _>>();
        publish(
            &self.session.join("pull.json"),
            &json!({
                "data_version":VERSION, "target":self.owner.target, "mode":"full", "sha256":hashes,
            }),
        )?;
        publish_snapshot(
            &mut self.owner,
            &self.session,
            &self.apks,
            Some(&self.producer),
        )?;
        Ok(())
    }

    pub fn record(&self) -> &Value {
        self.owner.record.as_ref().expect("fixture owns run")
    }

    pub fn checkpoint(&self) -> Result<Checkpoints<'_>> {
        Ok(Checkpoints::new(&self.owner, &self.session)?)
    }

    pub fn identity(&self) -> Result<Value> {
        Ok(self
            .checkpoint()?
            .identity(&self.apks, &self.producer, false)?)
    }

    pub fn live(&mut self) -> Result<Value> {
        let child = self.session.file_name().unwrap().to_str().unwrap();
        Ok(shell(&mut self.adb).inventory(child)?)
    }

    pub fn summary_for_remove(&self, restored: &[String]) -> Value {
        json!({"packages": [], "removed": restored})
    }

    pub fn stage(&mut self, language: &str, restored: &[String]) -> Result<PathBuf> {
        let attempt = owned_attempt(&mut self.owner, &self.session, "build")?;
        let staged = attempt.join("payload");
        if !self.remove {
            self.builds += 1;
            copy_tree(&self.inputs.join(language), &staged)?;
        } else {
            self.summary = self.summary_for_remove(restored);
        }
        let root = Payload {
            owner: &self.owner,
            session: &self.session,
            attempt: &attempt,
            keep: &self.owner.root.join("pristine"),
            info: json!({"data_version":VERSION}),
            remove: self.remove,
        }
        .publish(
            &self.summary,
            (!self.remove).then_some(staged.as_path()),
            restored,
            Some(&self.identity()?),
            &mut |_| (),
        )?;
        self.lifecycle("building")?;
        self.lifecycle("staged")?;
        Ok(root)
    }

    pub fn apply(
        &mut self,
        root: &Path,
    ) -> std::result::Result<
        DeviceTransaction<'_, ShellTransport<&mut AdbDevice<'static, Phone>>>,
        PyError,
    > {
        self.owner.update(map(&json!({"lifecycle":"applying"})))?;
        let keep = self.owner.root.join("pristine");
        apply_checkpoint(
            &mut self.owner,
            shell(&mut self.adb),
            &self.session,
            root,
            &keep,
            self.remove,
            json!({"data_version":VERSION}),
        )
    }

    pub fn continue_work(&mut self, host: &mut Host) -> std::result::Result<Value, PyError> {
        continue_run(
            &mut self.adb,
            &mut self.owner,
            &self.bundle,
            Some(&self.producer),
            host,
        )
    }

    pub fn reopen(&mut self) -> Result<()> {
        let run_id = self.owner.run_id.clone();
        self.owner.close();
        self.owner = OwnedRun::new(
            &self.store,
            &self.owner.root,
            &self.owner.target,
            Some(&run_id),
        )?;
        Ok(())
    }

    pub fn fresh_repeat(&mut self) -> Result<(PathBuf, PathBuf)> {
        let old_session = self.session.clone();
        let old_journal = ApkJournal::new(&mut self.owner, false)?.directory;
        self.stage("en", &[])?;
        self.continue_work(&mut Host::default())?;
        assert_eq!(self.record()["lifecycle"], "finalized");
        self.owner.close();
        self.owner = OwnedRun::new(&self.store, &self.owner.root, &self.owner.target, None)?;
        self.owner.authorize("translate", "en")?;
        self.lifecycle("preparing")?;
        self.apk_journal(false, true, true)?;
        self.adb.runner.require_access(false)?;
        self.capture(false)?;
        self.adb.runner.require_access(true)?;
        Ok((old_session, old_journal))
    }

    pub fn preparation_gap(&mut self, official: bool, normal: bool) -> Result<ApkJournal> {
        self.owner
            .update(map(&json!({"lifecycle":"preparing","children":{}})))?;
        let journal = self.apk_journal(official, normal, false)?;
        self.adb
            .runner
            .set_installed(Some(&journal.apk("source")?))?;
        Ok(journal)
    }

    pub fn remove_snapshot(&mut self) -> Result<Vec<String>> {
        let phone = self.root.join("phone");
        copy_tree(&self.inputs.join("en"), &phone)?;
        let delta = pristine_delta::make(&self.inputs.join("pristine"), &phone, None, false)?;
        let keep = self.owner.root.join("pristine");
        fs::create_dir_all(&keep)?;
        pristine_delta::write(&delta, &keep.join("delta.bin"))?;
        pristine_delta::record_staged_hashes(
            &keep.join("staged-hashes.json"),
            delta.staged_hashes(),
        )?;
        self.capture(false)?;
        copy_tree(&self.inputs.join("pristine"), &self.session.join(LAYER))?;
        Ok(pristine_delta::package_files(&self.inputs.join("en"))?)
    }

    pub fn prepare_official_normal(&mut self) -> Result<()> {
        use hokace_core::apk_preparation::{NormalPreparation, prepare_normal};

        self.owner
            .update(map(&json!({"lifecycle":"preparing","children":{}})))?;
        let official = self.inputs.join("official.apk");
        self.adb.runner.set_installed(Some(&official))?;
        let mut journal = ApkJournal::new(&mut self.owner, true)?;
        let mut proofs = PreparedApks {
            owner: &self.owner,
            journal: &mut journal,
            producer: Some(&self.producer),
            bundle: &self.bundle,
        };
        let (_, conversion) = prepare_normal(
            &mut self.adb,
            &mut proofs,
            NormalPreparation {
                remote: "/data/app/fixture/base.apk",
                remove: false,
                retired: None,
            },
            &mut |_| (),
            &mut |_, _| Ok(()),
        )?;
        assert!(conversion);
        Ok(())
    }

    pub fn assert_pristine_phone(&self) -> Result<()> {
        assert_eq!(
            tree_manifest(&self.root.join("phone"), &[])?,
            tree_manifest(&self.inputs.join("pristine"), &[])?
        );
        Ok(())
    }
}
