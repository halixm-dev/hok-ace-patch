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
use serde_json::{Value, json};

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

pub struct Fixture {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

type Shared = Rc<RefCell<Fixture>>;

impl Fixture {
    pub fn start(python: &Path, harness: &Path, scenario: &str) -> super::Result<(Shared, Value)> {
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
        Ok((Rc::new(RefCell::new(fixture)), setup))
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

impl Drop for Fixture {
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
