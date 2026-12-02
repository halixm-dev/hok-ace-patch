//! Stop the development patcher at the fixture commit boundary and verify file rollback.

use std::{
    env,
    ffi::OsString,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    process::{Child, Command, ExitCode, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

use hokace_core::{
    adb_device::ProcessRunner,
    patch_session::{Env, SystemEnv},
    pyjson,
    pyos::{self, Layout},
    scan::PyError,
};
use regex::Regex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const APP: &str = "dev.halixm.hokacepatcher";
const FIXTURE: &str = "io.github.hokace.fixture";
const RUNNER: &str = "dev.halixm.hokacepatcher.test/androidx.test.runner.AndroidJUnitRunner";
const TEST: &str = "dev.halixm.hokacepatcher.ProcessDeathFixtureProbeTest";
const BOUNDARY: &str = "index-renamed-before-acknowledgement";
const USAGE: &str = "Usage: check_android_process_death --adb <path> --serial <serial> --output <new-dir> [--recover-case <uuid>]";

type Result<T> = std::result::Result<T, PyError>;

fn runtime(message: impl Into<String>) -> PyError {
    PyError::new("RuntimeError", message)
}

fn os(error: io::Error, path: &Path) -> PyError {
    pyos::os_error(&error, pyos::Call::Win, &[path])
}

fn canonical_uuid(value: &str) -> Result<String> {
    let hex = value
        .replace("urn:", "")
        .replace("uuid:", "")
        .trim_matches(['{', '}'])
        .replace('-', "");
    if hex.len() != 32 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(PyError::new(
            "ValueError",
            "badly formed hexadecimal UUID string",
        ));
    }
    let hex = hex.to_ascii_lowercase();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

fn field<'a>(value: &'a Value, key: &str) -> Result<&'a Value> {
    value
        .get(key)
        .ok_or_else(|| PyError::new("KeyError", format!("'{key}'")))
}

fn parse_json(bytes: &[u8]) -> Result<Value> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    serde_json::from_slice(bytes).map_err(|error| {
        let message = std::str::from_utf8(bytes)
            .ok()
            .and_then(pyjson::decode_error)
            .unwrap_or_else(|| error.to_string());
        PyError::new("JSONDecodeError", message)
    })
}

struct Probe {
    adb: PathBuf,
    serial: String,
    output: PathBuf,
    case: String,
    recovery: bool,
}

impl Probe {
    fn arguments(&self, tail: &[&str]) -> Vec<OsString> {
        ["-s", self.serial.as_str()]
            .into_iter()
            .chain(tail.iter().copied())
            .map(OsString::from)
            .collect()
    }

    fn adb(&self, tail: &[&str], timeout: u64, check: bool) -> Result<Vec<u8>> {
        let arguments = self.arguments(tail);
        let (output, code) =
            ProcessRunner.run_with_code(&self.adb, &arguments, Duration::from_secs(timeout))?;
        if check && !output.success {
            let args: Vec<_> = std::iter::once(self.adb.as_os_str())
                .chain(arguments.iter().map(OsString::as_os_str))
                .map(|argument| argument.to_string_lossy())
                .collect();
            let code = code.unwrap_or(-1);
            return Err(PyError::new(
                "CalledProcessError",
                format!(
                    "Command '{}' returned non-zero exit status {code}.",
                    pyos::py_str(&json!(args))
                ),
            ));
        }
        Ok(output.stdout)
    }

    fn receipt(&self, name: &str) -> Result<Value> {
        let path = format!(
            "files/process-death-fixture-probes/{}/{name}.json",
            self.case
        );
        parse_json(&self.adb(&["exec-out", "run-as", APP, "cat", &path], 30, true)?)
    }

    fn fixture_hash(&self) -> Result<String> {
        let output = self.adb(&["shell", "pm", "path", "--user", "0", FIXTURE], 30, true)?;
        let text = String::from_utf8_lossy(&output);
        let pattern = Regex::new(r"\Apackage:(/data/app/[A-Za-z0-9._/~+=-]+/base\.apk)\z").unwrap();
        let path = pattern
            .captures(text.trim())
            .and_then(|matched| matched.get(1))
            .filter(|path| {
                path.as_str()
                    .trim_start_matches('/')
                    .split('/')
                    .all(|part| !matches!(part, "" | "." | ".."))
            })
            .ok_or_else(|| runtime("Fixture is missing or split; no process-death test started"))?;
        let blob = self.adb(&["exec-out", "cat", path.as_str()], 30, true)?;
        if !blob.starts_with(b"PK") || !(1000..=1024 * 1024).contains(&blob.len()) {
            return Err(runtime("Invalid fixture APK read-back"));
        }
        Ok(Sha256::digest(blob)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect())
    }

    fn require_idle(&self) -> Result<()> {
        let services = self.adb(&["shell", "dumpsys", "activity", "services", APP], 30, true)?;
        let text = String::from_utf8_lossy(&services);
        if text.contains(&format!("{APP}/.PatchWorkerService"))
            || text.contains(&format!("{APP}/{APP}.PatchWorkerService"))
        {
            return Err(runtime(
                "Foreground patch/recovery service is active; stop safely before this fixture diagnostic",
            ));
        }
        for (folder, terminal) in [
            ("sessions", ["COMPLETE", "CANCELLED"]),
            ("first-setups", ["READY", "CANCELLED"]),
        ] {
            let list = format!("[ ! -d files/{folder} ] || ls -1 files/{folder}");
            let names = self.adb(&["exec-out", "run-as", APP, "sh", "-c", &list], 30, true)?;
            for name in String::from_utf8_lossy(&names).lines() {
                if name == "coordinator.lock" {
                    continue;
                }
                if let Some(staging) = name.strip_prefix(".creating-") {
                    canonical_uuid(staging)?;
                    continue;
                }
                if canonical_uuid(name)? != name {
                    return Err(runtime("Unrecognized session entry"));
                }
                let path = format!("files/{folder}/{name}/journal.json");
                let journal =
                    parse_json(&self.adb(&["exec-out", "run-as", APP, "cat", &path], 30, true)?)?;
                let phase = field(&journal, "phase")?.as_str().unwrap_or_default();
                if !terminal.contains(&phase) {
                    return Err(runtime(format!(
                        "Unfinished {folder} must be recovered before killing the feasibility app"
                    )));
                }
                if folder == "sessions"
                    && (!pyos::truthy(field(&journal, "normal_verified")?)
                        || pyos::truthy(field(&journal, "packages_dirty")?)
                        || !field(&journal, "mutation_intent")?.is_null())
                {
                    return Err(runtime(
                        "Terminal patch journal still has unresolved recovery state",
                    ));
                }
            }
        }
        for suffix in ["", ".bak"] {
            let read = format!(
                "[ ! -f files/emergency-restore.json{suffix} ] || cat files/emergency-restore.json{suffix}"
            );
            let bytes = self.adb(&["exec-out", "run-as", APP, "sh", "-c", &read], 30, true)?;
            if bytes.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            let emergency = parse_json(&bytes)?;
            let status = field(&emergency, "status")?;
            if field(&emergency, "schema")? != 1
                || !matches!(
                    status.as_str(),
                    Some("verification_pending" | "apk_verified")
                )
            {
                return Err(runtime("Unrecognized emergency recovery record"));
            }
            if status == "verification_pending" {
                return Err(runtime(
                    "Emergency APK verification is pending; finish it before the fixture diagnostic",
                ));
            }
        }
        Ok(())
    }

    fn spawn_instrumentation(&self, phase: &str) -> Result<Child> {
        let path = self.output.join(format!("{phase}.log"));
        let log = File::create(&path).map_err(|error| os(error, &path))?;
        let stderr = log.try_clone().map_err(|error| os(error, &path))?;
        let mut command = Command::new(&self.adb);
        command
            .args(self.arguments(&[
                "shell",
                "am",
                "instrument",
                "-w",
                "-r",
                "-e",
                "class",
                TEST,
                "-e",
                "probePhase",
                phase,
                "-e",
                "probeCase",
                &self.case,
                RUNNER,
            ]))
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(stderr);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        command.spawn().map_err(|error| os(error, &self.adb))
    }

    fn arm(&self, process: &mut Option<Child>, report: &mut Value) -> Result<Value> {
        *process = Some(self.spawn_instrumentation("arm")?);
        let child = process.as_mut().unwrap();
        let deadline = Instant::now() + Duration::from_secs(90);
        let armed = loop {
            if Instant::now() >= deadline {
                return Err(runtime("No durable arm receipt within 90 seconds"));
            }
            match self.receipt("armed") {
                Ok(receipt) => break receipt,
                Err(error) if matches!(error.class, "JSONDecodeError" | "CalledProcessError") => {
                    if child
                        .try_wait()
                        .map_err(|error| os(error, &self.adb))?
                        .is_some()
                    {
                        return Err(runtime(
                            "Arm instrumentation ended before its durable commit receipt; inspect arm.log",
                        ));
                    }
                }
                Err(error) => return Err(error),
            }
            thread::sleep(Duration::from_millis(500));
        };
        if armed["case"] != self.case || armed["boundary"] != BOUNDARY {
            return Err(runtime("Unexpected arm boundary"));
        }
        let pid = field(&armed, "pid")?;
        let pids = self.adb(&["shell", "pidof", APP], 30, true)?;
        let shown_pid = pyos::py_str(pid);
        if !String::from_utf8_lossy(&pids)
            .split_whitespace()
            .any(|live| live == shown_pid)
        {
            return Err(runtime(
                "Armed app PID is no longer live; no additional kill issued",
            ));
        }
        report["observed_live_pid"] = pid.clone();
        report["force_stop_output"] = json!(String::from_utf8_lossy(&self.adb(
            &["shell", "am", "force-stop", APP],
            30,
            true
        )?));
        let status = wait(child, &self.adb, 20)?;
        let remaining = self.adb(&["shell", "pidof", APP], 15, false)?;
        if !remaining.iter().all(u8::is_ascii_whitespace) {
            return Err(runtime("App process remains after force-stop"));
        }
        report["observed_app_absent_after_kill"] = json!(true);
        report["arm_adb_exit"] = json!(status.code());
        *process = None;
        Ok(armed)
    }

    fn write_report(&self, name: &str, value: &Value) -> Result<()> {
        let text = pyos::dumps(value, Layout::Indent2);
        pyos::write_text(&self.output.join(name), &format!("{text}\n"))
    }

    fn run(&self, process: &mut Option<Child>, report: &mut Value) -> Result<()> {
        self.require_idle()?;
        report["idle_app_preflight_passed"] = json!(true);
        report["fixture_apk_before"] = json!(self.fixture_hash()?);
        let armed = if self.recovery {
            self.receipt("armed")?
        } else {
            self.arm(process, report)?
        };
        report["armed"] = armed.clone();
        self.write_report("armed.json", &armed)?;
        let mut recovery = self.spawn_instrumentation("recover")?;
        let status = match wait(&mut recovery, &self.adb, 120) {
            Ok(status) => status,
            Err(error) => {
                let _ = recovery.kill();
                let _ = recovery.wait();
                return Err(error);
            }
        };
        let log = self.output.join("recover.log");
        let bytes = fs::read(&log).map_err(|error| os(error, &log))?;
        let output = String::from_utf8_lossy(&bytes);
        if !status.success() || !output.contains("OK (1 test)") || output.contains("FAILURES!!!") {
            return Err(runtime(
                "Recovery instrumentation did not pass; retained fixture ownership and snapshot permit recovery retry",
            ));
        }
        let restored = self.receipt("recovered")?;
        let journal = field(&restored, "journal")?;
        if field(&restored, "case")? != &self.case
            || field(&restored, "pid")? == field(&armed, "pid")?
            || field(&restored, "verified_files")? != 5
            || pyos::truthy(field(&restored, "apk_install_tested")?)
            || pyos::truthy(field(journal, "packages_dirty")?)
            || !field(journal, "mutation_intent")?.is_null()
            || pyos::truthy(field(journal, "normal_verified")?)
            || field(journal, "phase")? != "RESTORING"
        {
            return Err(runtime(
                "Recovered receipt does not prove the required file-only rollback",
            ));
        }
        report["recovered"] = restored.clone();
        self.write_report("recovered.json", &restored)?;
        report["fixture_apk_after"] = json!(self.fixture_hash()?);
        if report["fixture_apk_after"] != report["fixture_apk_before"] {
            return Err(runtime("Fixture APK changed"));
        }
        let cleaned = self.adb(&["shell", "run-as", FIXTURE, "sh", "-c",
            "'[ ! -e files/QtsVFSCache ] && [ ! -e files/hokace-process-probe-owner ] && printf fixture-clean'"], 30, true)?;
        if String::from_utf8_lossy(&cleaned).trim() != "fixture-clean" {
            return Err(runtime("Fixture cleanup not independently confirmed"));
        }
        report["fixture_cleanup_verified"] = json!(true);
        report["passed"] = json!(true);
        Ok(())
    }
}

fn wait(child: &mut Child, adb: &Path, seconds: u64) -> Result<ExitStatus> {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|error| os(error, adb))? {
            return Ok(status);
        }
        if started.elapsed() >= Duration::from_secs(seconds) {
            return Err(PyError::new(
                "TimeoutExpired",
                format!("Instrumentation timed out after {seconds} seconds"),
            ));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn options() -> Result<Probe> {
    let mut args = env::args_os().skip(1);
    let (mut adb, mut serial, mut output, mut case) = (None, None, None, None);
    while let Some(flag) = args.next() {
        let value = args.next().ok_or_else(|| runtime(USAGE))?;
        match flag.to_str() {
            Some("--adb") if adb.is_none() => adb = Some(value.into()),
            Some("--serial") if serial.is_none() => {
                serial = Some(value.into_string().map_err(|_| runtime(USAGE))?)
            }
            Some("--output") if output.is_none() => output = Some(value.into()),
            Some("--recover-case") if case.is_none() => {
                case = Some(canonical_uuid(
                    value.to_str().ok_or_else(|| runtime(USAGE))?,
                )?)
            }
            _ => return Err(runtime(USAGE)),
        }
    }
    Ok(Probe {
        adb: adb.ok_or_else(|| runtime(USAGE))?,
        serial: serial.ok_or_else(|| runtime(USAGE))?,
        output: output.ok_or_else(|| runtime(USAGE))?,
        recovery: case.is_some(),
        case: case.unwrap_or_else(|| SystemEnv.uuid4()),
    })
}

fn run() -> Result<()> {
    let probe = options()?;
    if let Some(parent) = probe
        .output
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent).map_err(|error| os(error, parent))?;
    }
    fs::create_dir(&probe.output).map_err(|error| os(error, &probe.output))?;
    let mut report = json!({"schema":1, "case":probe.case, "serial":probe.serial, "passed":false,
        "scope":"actual app process death and fixed disposable fixture file rollback; no APK install"});
    let started = Instant::now();
    let mut child = None;
    let result = probe.run(&mut child, &mut report);
    if let Some(mut child) = child
        && child.try_wait().ok().flatten().is_none()
    {
        // An error may mean the armed PID is gone. Clean up only the host child.
        let _ = child.kill();
        let _ = child.wait();
    }
    if let Err(error) = &result {
        report["error"] = json!(error.message);
        report["retry"] = json!(format!(
            "Use --recover-case {} with a fresh output directory if armed.json exists",
            probe.case
        ));
    }
    report["elapsed_seconds"] = json!((started.elapsed().as_secs_f64() * 1000.0).round() / 1000.0);
    probe.write_report("report.json", &report)?;
    println!(
        "{}",
        pyos::dumps(
            &json!({
                "case":probe.case, "passed":report["passed"], "elapsed_seconds":report["elapsed_seconds"]
            }),
            Layout::Inline
        )
    );
    result
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
