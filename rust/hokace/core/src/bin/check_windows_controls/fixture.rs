use std::{
    cell::RefCell,
    ffi::OsString,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
    time::Duration,
};

use hokace_core::{
    adb_device::{self, AdbDevice, Output, patch_error},
    device_transport::ShellTransport,
    game_data_pull::PullHost,
    patch_session::OwnedRun,
    patcher_core::{PreparationHost, WorkflowHost},
    scan::PyError,
    translation_payload::BuildHost,
};
use std::cell::Cell;
use std::fs;
use std::path::PathBuf;
use hokace_core::{
    apk_preparation::apk_manifest,
    apk_tools, axml,
    device_transaction::FileTransport,
    game_data_pull::LAYER,
    patch_session::{ApkJournal, Env, PACKAGE, RunStore, SystemEnv},
    run_artifacts::{canonical_bytes, read_record},
    translation_payload::Payload,
    windows_checkpoints::{Checkpoints, owned_attempt, publish_snapshot},
};
use serde_json::{Map, Value, json};
use super::windows_test_support::{self, SigningMode, TempDir, fake_adb::FakeAdb};

pub const SERIAL: &str = "fixture-phone";
const STOP: u8 = 1;
const CLOSE: u8 = 2;

#[derive(Clone, Default)]
pub struct Control(Arc<AtomicU8>);

impl Control {
    pub fn queue(&self, signal: &str) {
        let flag = match signal {
            "stop" => STOP,
            "close" => CLOSE,
            _ => panic!("Unknown control: {signal}"),
        };
        self.0.fetch_or(flag, Ordering::Relaxed);
    }

    pub fn key(&self) -> Option<&'static str> {
        match self.0.load(Ordering::Relaxed) {
            flags if flags & STOP != 0 => Some("error_cancelled"),
            flags if flags & CLOSE != 0 => Some("error_close_preserved"),
            _ => None,
        }
    }

    pub fn boundary(&self) -> Result<(), PyError> {
        self.key().map_or(Ok(()), |key| Err(patch_error(key, &[])))
    }

    fn persist(&self, owner: &mut OwnedRun) -> Result<(), PyError> {
        let flags = self.0.load(Ordering::Relaxed);
        owner.apply_control(flags & STOP != 0, flags & CLOSE != 0)?;
        Ok(())
    }
}

fn write_bytes(path: &Path, bytes: &[u8]) -> super::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, bytes)?;
    Ok(())
}

fn copy_tree(source: &Path, target: &Path) -> super::Result<()> {
    fs::create_dir_all(target)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let dest = target.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &dest)?;
        } else {
            fs::copy(entry.path(), dest)?;
        }
    }
    Ok(())
}

fn publish_json(path: &Path, value: &Value) -> super::Result<()> {
    fs::write(path, canonical_bytes(value)?)?;
    Ok(())
}

pub enum Fixture {
    Process(ProcessFixture),
    InProcess {
        _temp: TempDir,
        adb: FakeAdb,
        scenario: String,
        normal_apk_bytes: Vec<u8>,
        pending_signal: Rc<Cell<Option<&'static str>>>,
        cut_seen: bool,
    },
}

impl Fixture {
    pub fn start(python: &Path, harness: &Path, scenario: &str) -> super::Result<(Shared, Value)> {
        let (inner, setup) = ProcessFixture::start(python, harness, scenario)?;
        Ok((Rc::new(RefCell::new(Self::Process(inner))), setup))
    }

    pub fn in_process(scenario: &str, resources: &Path) -> super::Result<(Shared, Value)> {
        const VERSION: &str = r#"{"version":"synthetic"}"#;
        let temp = windows_test_support::resolved_temp_dir(&format!("win-ctrl-{scenario}"));
        let base = temp.path();
        let work = base.join("work");
        let phone = base.join("phone");
        let state = base.join("state");
        fs::create_dir(&work)?;

        let mut pristine_1_0 = Vec::with_capacity(256 * 512);
        for _ in 0..512 {
            pristine_1_0.extend(0u8..=255u8);
        }
        let pristine_1 = b"index".repeat(400);
        let pristine_15_0 = b"texture".repeat(900);
        write_bytes(&phone.join("1/1_0.db"), &pristine_1_0)?;
        write_bytes(&phone.join("1/1.db"), &pristine_1)?;
        write_bytes(&phone.join("15/15_0.db"), &pristine_15_0)?;
        write_bytes(&phone.join("1/1.info"), VERSION.as_bytes())?;

        let mut fake = FakeAdb::new(&phone)?;
        fake.require_debuggable_run_as = true;

        let target = json!({"serial": SERIAL, "android_user": 0, "package": PACKAGE});
        let store = Arc::new(RunStore::new(&state, Arc::new(SystemEnv))?);
        let mut owner = OwnedRun::new(&store, &work, &target, None)?;
        owner.authorize("translate", "en")?;
        owner.update(json!({"lifecycle": "preparing"}).as_object().unwrap())?;

        let vectors_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/run_artifacts/vectors.json");
        let producer = read_record(&vectors_path)?["receipt"]["identity"]["producer"].clone();

        let mut journal = ApkJournal::new(&mut owner, true)?;
        let normal_path = journal.apk("normal")?;
        windows_test_support::build_synthetic_apk(
            &normal_path,
            PACKAGE,
            1,
            false,
            SigningMode::Patcher,
            resources,
            &[],
        )?;
        fs::copy(&normal_path, journal.apk("source")?)?;
        let access_manifest = axml::patch(&apk_manifest(&normal_path)?, true)
            .map_err(|e| format!("Patch fixture manifest: {e:?}"))?;
        let access_path = journal.apk("access")?;
        windows_test_support::build_synthetic_apk(
            &access_path,
            PACKAGE,
            1,
            true,
            SigningMode::Patcher,
            resources,
            &[("AndroidManifest.xml", &access_manifest)],
        )?;
        let mut apks = Map::new();
        for role in ["source", "normal", "access"] {
            apks.insert(role.into(), apk_tools::apk_identity(&journal.apk(role)?)?);
        }
        journal.update(&owner, json!({"apks": apks}).as_object().unwrap())?;
        let apks_val = journal.record["apks"].clone();
        publish_json(
            &journal.directory.join("preparation-source.json"),
            &json!({
                "schema": 1,
                "run_id": owner.run_id,
                "target": target,
                "source": apks_val["source"],
            }),
        )?;

        // Match the Python fixture: install access APK for snapshot capture without
        // pre-publishing the preparation receipt (recovery_with_fixture publishes it).
        let normal_apk_bytes = fs::read(&normal_path)?;
        fake.installed = Some(fs::read(&access_path)?);
        let mut setup_adb = AdbDevice::new(work.join("no-adb.exe"), fake);
        setup_adb.bind(SERIAL, Some(0))?;

        let child = SystemEnv.uuid4();
        let mut children = owner.record.as_ref().unwrap()["children"]
            .as_object()
            .unwrap()
            .clone();
        children.insert("data_session".into(), json!(child));
        owner.update(json!({"children": children}).as_object().unwrap())?;
        let session = work.join("sessions").join(&child);
        copy_tree(&phone, &session.join("recovery/packages"))?;
        copy_tree(&phone, &session.join(LAYER))?;

        let mut live = ShellTransport {
            adb: &mut setup_adb,
            reserve_bytes: 1,
        }
        .inventory(&child)?;
        live["target"] = target.clone();
        publish_json(&session.join("recovery-manifest.json"), &live)?;
        let hashes = live["files"]
            .as_object()
            .unwrap()
            .iter()
            .filter_map(|(name, id)| {
                name.strip_prefix("packages/")
                    .map(|p| (p.to_owned(), id["sha256"].clone()))
            })
            .collect::<Map<_, _>>();
        publish_json(
            &session.join("pull.json"),
            &json!({
                "data_version": VERSION,
                "target": target,
                "mode": "full",
                "sha256": hashes,
            }),
        )?;
        publish_snapshot(&mut owner, &session, &apks_val, Some(&producer))?;
        owner.update(json!({"lifecycle": "snapshot"}).as_object().unwrap())?;

        if matches!(
            scenario,
            "close_after_rename" | "stop_on_normal" | "stop_after_finalize"
        ) {
            let attempt = owned_attempt(&mut owner, &session, "build")?;
            let staged = attempt.join("payload");
            let mut english_1_0 = b"EN".repeat(100);
            english_1_0.extend_from_slice(&pristine_1_0[200..]);
            english_1_0.extend_from_slice(b"added");
            let mut english_15_0 = pristine_15_0.clone();
            english_15_0.extend_from_slice(b"x");
            write_bytes(&staged.join("1/1_0.db"), &english_1_0)?;
            write_bytes(&staged.join("15/15_0.db"), &english_15_0)?;
            let summary = json!({
                "counts": {"tables": 2},
                "text_skipped": [],
                "language": "en",
                "packages": [{
                    "package_id": "1",
                    "mode": "full",
                    "stage_report": {"replacement_count": 2},
                }],
            });
            let identity = Checkpoints::new(&owner, &session)?.identity(
                &apks_val,
                &producer,
                false,
            )?;
            Payload {
                owner: &owner,
                session: &session,
                attempt: &attempt,
                keep: &work.join("pristine"),
                info: json!({"data_version": VERSION}),
                remove: false,
            }
            .publish(
                &summary,
                Some(staged.as_path()),
                &[],
                Some(&identity),
                &mut |_| (),
            )?;
            owner.update(json!({"lifecycle": "building"}).as_object().unwrap())?;
            owner.update(json!({"lifecycle": "staged"}).as_object().unwrap())?;
        }

        let run_id = owner.run_id.clone();
        owner.close();
        drop(owner);

        let mut adb = setup_adb.runner;
        let pending_signal: Rc<Cell<Option<&'static str>>> = Rc::new(Cell::new(None));
        if scenario == "close_after_rename" {
            let sig = Rc::clone(&pending_signal);
            adb.faults.set_on_hit(move |name| {
                if name == "after_rename" {
                    sig.set(Some("close"));
                }
            });
        }

        let facts = json!({
            "work": work.to_string_lossy(),
            "state": state.to_string_lossy(),
            "phone": phone.to_string_lossy(),
            "session": session.to_string_lossy(),
            "target": target,
            "run_id": run_id,
            "producer": producer,
        });
        let fixture = Self::InProcess {
            _temp: temp,
            adb,
            scenario: scenario.to_owned(),
            normal_apk_bytes,
            pending_signal,
            cut_seen: false,
        };
        Ok((Rc::new(RefCell::new(fixture)), facts))
    }

    pub fn request(&mut self, request: Value) -> Result<Value, PyError> {
        match self {
            Self::Process(inner) => inner.request(request),
            Self::InProcess {
                adb,
                scenario,
                normal_apk_bytes,
                pending_signal,
                cut_seen,
                ..
            } => {
                if request.get("op").and_then(Value::as_str) == Some("audit") {
                    let debuggable = adb
                        .installed_identity()?
                        .and_then(|id| id.get("debuggable").and_then(Value::as_bool))
                        .unwrap_or(false);
                    return Ok(json!({
                        "debuggable": debuggable,
                        "tars": adb.tars,
                        "cut_seen": *cut_seen,
                    }));
                }
                let args: Vec<String> = request["args"]
                    .as_array()
                    .ok_or_else(|| PyError::new("FixtureError", "Missing args array"))?
                    .iter()
                    .map(|v| v.as_str().unwrap_or_default().to_owned())
                    .collect();
                pending_signal.set(None);
                let mut response = match adb.run_adb_bytes(&args) {
                    Ok(stdout) => {
                        let stripped = if args.len() >= 2 && args[0] == "-s" {
                            &args[2..]
                        } else {
                            &args[..]
                        };
                        if scenario == "stop_on_normal"
                            && stripped.first().map(String::as_str) == Some("install")
                        {
                            if let Some(apk_path) = stripped.last() {
                                if fs::read(apk_path).ok().as_deref()
                                    == Some(normal_apk_bytes.as_slice())
                                {
                                    pending_signal.set(Some("stop"));
                                }
                            }
                        }
                        json!({
                            "success": true,
                            "stdout": String::from_utf8_lossy(&stdout),
                        })
                    }
                    Err(error) => json!({
                        "success": false,
                        "stderr": error.message,
                    }),
                };
                if let Some(sig) = pending_signal.take() {
                    if !*cut_seen {
                        response["control"] = json!(sig);
                        *cut_seen = true;
                    }
                }
                Ok(response)
            }
        }
    }
}

pub struct ProcessFixture {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

type Shared = Rc<RefCell<Fixture>>;

impl ProcessFixture {
    pub fn start(python: &Path, harness: &Path, scenario: &str) -> super::Result<(Self, Value)> {
        let mut child = Command::new(python)
            .arg(harness)
            .arg("--serve")
            .arg(scenario)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let mut fixture = Self {
            child,
            input: Some(input),
            output,
        };
        let setup = fixture.read()?;
        Ok((fixture, setup))
    }

    fn read(&mut self) -> Result<Value, PyError> {
        let mut line = String::new();
        self.output.read_line(&mut line).map_err(io_error)?;
        serde_json::from_str(&line).map_err(|error| {
            PyError::new(
                "FixtureError",
                format!("Fake ADB response {line:?}: {error}"),
            )
        })
    }

    pub fn request(&mut self, request: Value) -> Result<Value, PyError> {
        let input = self.input.as_mut().unwrap();
        writeln!(input, "{request}").map_err(io_error)?;
        input.flush().map_err(io_error)?;
        self.read()
    }
}

fn io_error(error: std::io::Error) -> PyError {
    PyError::new("FixtureError", error.to_string())
}

impl Drop for ProcessFixture {
    fn drop(&mut self) {
        self.input.take();
        let _ = self.child.wait();
    }
}

pub enum Runner {
    Local { allow_devices: bool },
    Fake(Shared, Control),
}

impl Runner {
    pub fn local(allow_devices: bool) -> Self {
        Self::Local { allow_devices }
    }
    pub fn fake(fixture: Shared, control: Control) -> Self {
        Self::Fake(fixture, control)
    }
}

impl adb_device::Runner for Runner {
    fn run(&mut self, _: &Path, args: &[OsString], _: Duration) -> Result<Output, PyError> {
        if let Self::Fake(fixture, control) = self {
            let args: Vec<_> = args.iter().map(|arg| arg.to_string_lossy()).collect();
            let result = fixture.borrow_mut().request(json!({"args": args}))?;
            if let Some(signal) = result["control"].as_str() {
                control.queue(signal);
            }
            let text = |key: &str| result[key].as_str().unwrap_or_default().as_bytes().to_vec();
            return Ok(Output {
                success: result["success"] == true,
                stdout: text("stdout"),
                stderr: text("stderr"),
            });
        }
        assert!(
            matches!(
                self,
                Self::Local {
                    allow_devices: true
                }
            ),
            "Unnecessary ADB call in offline recovery: {args:?}"
        );
        assert_eq!(args, ["devices"], "Unexpected device command in local case");
        Ok(Output {
            success: true,
            stdout: format!("List of devices attached\n{SERIAL}\tdevice\n").into_bytes(),
            stderr: vec![],
        })
    }
}

pub fn transport<'a, 'b>(
    adb: &'a mut AdbDevice<'b, Runner>,
) -> ShellTransport<&'a mut AdbDevice<'b, Runner>> {
    ShellTransport {
        adb,
        reserve_bytes: 1,
    }
}

#[derive(Default)]
pub struct Host {
    control: Control,
    pub halt_before_device: bool,
    pub fail_preparation: bool,
    pub audit_rearm: bool,
    pub on_build: Option<&'static str>,
    pub builds: u32,
    pub preparations: u32,
    registered: bool,
}

impl Host {
    pub fn new(control: Control) -> Self {
        Self {
            control,
            ..Self::default()
        }
    }
}

impl PreparationHost for Host {
    fn check_work_dir(&mut self, _: &Path) -> Result<(), PyError> {
        self.preparations += 1;
        assert!(self.fail_preparation, "Unexpected fresh preparation");
        Err(patch_error(
            "error_read_failed",
            &[("output", "private disconnected read")],
        ))
    }
    fn approve_conversion(&mut self, _: &Value) -> Result<bool, PyError> {
        panic!("Unexpected consent")
    }
    fn available_space(&mut self, _: &Path) -> Option<u64> {
        Some(u64::MAX)
    }
    fn wait_for_downloads(&mut self) -> Result<(), PyError> {
        panic!("Unexpected download wait")
    }
    fn log(&mut self, _: String) {}
    fn progress(&mut self, _: usize, _: usize) -> Result<(), PyError> {
        self.control.boundary()
    }
}

impl PullHost for Host {
    fn status(&mut self, _: &str) {
        panic!("Snapshot transfer repeated")
    }
    fn progress(&mut self, _: u64, _: f64) {
        panic!("Snapshot transfer repeated")
    }
    fn log(&mut self, _: &str) {}
    fn available_space(&mut self, _: &Path) -> Result<u64, PyError> {
        Ok(u64::MAX)
    }
    fn done(&mut self, _: &str) {
        panic!("Snapshot transfer repeated")
    }
}

impl BuildHost for Host {
    fn control_boundary(&mut self) -> Result<(), PyError> {
        self.control.boundary()
    }
    fn start(&mut self, _: &str) {
        self.builds += 1;
    }
    fn progress(&mut self, _: &str) -> Result<(), PyError> {
        if let Some(signal) = self.on_build.take() {
            self.control.queue(signal);
        }
        self.control.boundary()
    }
    fn log(&mut self, _: &str) {}
    fn done(&mut self, _: &str) {}
}

impl WorkflowHost for Host {
    fn register_control(&mut self, owner: &mut OwnedRun) -> Result<(), PyError> {
        owner.share_control()?;
        self.registered = true;
        Ok(())
    }

    fn persist_control(&mut self, owner: &mut OwnedRun) -> Result<(), PyError> {
        self.control.persist(owner)?;
        if self.halt_before_device {
            assert!(self.registered);
            return self.control.boundary();
        }
        if self.audit_rearm && self.registered {
            let record = owner.record.as_ref().unwrap();
            assert_eq!(record["stop_requested"], true);
            assert_eq!(record["continuation"], false);
            if record["retry"].get("control_reconcile_private").is_none() {
                assert!(
                    owner
                        .begin_attempt("uninstall_private", true, false)
                        .is_err()
                );
                return Err(PyError::new("FixtureError", "fixture_rearmed"));
            }
        }
        Ok(())
    }
}
