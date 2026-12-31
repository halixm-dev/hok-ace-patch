//! Process-backed ADB client bound to one phone and Android user.

use std::{
    ffi::{OsStr, OsString},
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdout, Command, Stdio},
    sync::{Arc, LazyLock, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use crate::{
    apk_tools,
    device_transport::Adb,
    patch_session::{Env, PACKAGE, SystemEnv},
    pyos,
    scan::PyError,
};

const TIMEOUT: Duration = Duration::from_secs(180);
const USER_COMMAND: &str = "am get-current-user";
const DEVICE_COMMANDS: &[&str] = &[
    "shell",
    "exec-out",
    "pull",
    "push",
    "install",
    "uninstall",
    "reconnect",
    "get-state",
    "get-serialno",
    "wait-for-device",
];

static UI: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../resources/ui/strings.json"))
        .expect("bundled UI strings")
});

pub fn patch_error(key: &str, values: &[(&str, &str)]) -> PyError {
    let template = UI["strings"][key]["en"].as_str().expect("known UI error");
    let mut text = String::new();
    let mut rest = template;
    while let Some((prefix, after)) = rest.split_once('{') {
        let (name, tail) = after.split_once('}').expect("placeholder");
        text.push_str(prefix);
        text.push_str(
            values
                .iter()
                .find(|(key, _)| *key == name)
                .expect("error value")
                .1,
        );
        rest = tail;
    }
    text.push_str(rest);
    PyError::new("PatchError", text).with_detail(crate::scan::PyErrorDetail::PatchKey {
        key: key.into(),
        values: values
            .iter()
            .map(|(key, value)| ((*key).into(), (*value).into()))
            .collect(),
    })
}

fn target_error(detail: &str) -> PyError {
    patch_error("error_run_target", &[("detail", detail)])
}

fn identity_error(detail: &str) -> PyError {
    patch_error("error_apk_identity", &[("detail", detail)])
}

fn read_error(output: &str) -> PyError {
    patch_error("error_read_failed", &[("output", output)])
}

fn parse_failure(error: &PyError) -> bool {
    matches!(
        error.class,
        "OSError"
            | "PermissionError"
            | "FileNotFoundError"
            | "ValueError"
            | "KeyError"
            | "IndexError"
            | "BadZipFile"
            | "NotADirectoryError"
            | "IsADirectoryError"
    )
}

struct ApkAudit(PathBuf);

impl Drop for ApkAudit {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("observed.apk"));
        let _ = fs::remove_dir(&self.0);
    }
}

fn valid_serial(serial: &str) -> bool {
    (1..=256).contains(&serial.len())
        && serial
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.:-".contains(&byte))
}

pub struct Output {
    pub success: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

pub trait Runner {
    fn run(
        &mut self,
        program: &Path,
        args: &[OsString],
        timeout: Duration,
    ) -> Result<Output, PyError>;

    fn stream<T>(
        &mut self,
        program: &Path,
        args: &[OsString],
        consume: impl FnOnce(&mut dyn Read) -> Result<T, PyError>,
    ) -> Result<T, PyError> {
        let result = self.run(program, args, TIMEOUT)?;
        let value = consume(&mut result.stdout.as_slice())?;
        if !result.success {
            return Err(read_error(&String::from_utf8_lossy(
                &result.stderr[..result.stderr.len().min(4096)],
            )));
        }
        Ok(value)
    }

    fn to_file(
        &mut self,
        program: &Path,
        args: &[OsString],
        target: &Path,
        mut file: fs::File,
    ) -> Result<Output, PyError> {
        let result = self.run(program, args, TIMEOUT)?;
        file.write_all(&result.stdout)
            .map_err(|error| pyos::os_error(&error, pyos::Call::Win, &[target]))?;
        Ok(result)
    }
}

pub struct ProcessRunner;

fn adb_command(program: &Path, args: &[OsString]) -> Command {
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
}

struct ArchiveReader {
    stdout: ChildStdout,
    last_read: Arc<Mutex<Instant>>,
}

impl Read for ArchiveReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        *self.last_read.lock().unwrap() = Instant::now();
        self.stdout.read(buf)
    }
}

struct ArchiveProcess {
    child: Arc<Mutex<Child>>,
    stop: mpsc::Sender<()>,
    watchdog: Option<thread::JoinHandle<()>>,
}

impl Drop for ArchiveProcess {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(watchdog) = self.watchdog.take() {
            let _ = watchdog.join();
        }
        let mut child = self.child.lock().unwrap();
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn read_archive<T>(
    program: &Path,
    args: &[OsString],
    stall: Duration,
    poll: Duration,
    consume: impl FnOnce(&mut dyn Read) -> Result<T, PyError>,
) -> Result<T, PyError> {
    let os = |error| pyos::os_error(&error, pyos::Call::Win, &[program]);
    let mut child = adb_command(program, args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(os)?;
    let last_read = Arc::new(Mutex::new(Instant::now()));
    let mut reader = ArchiveReader {
        stdout: child.stdout.take().expect("piped stdout"),
        last_read: Arc::clone(&last_read),
    };
    let mut stderr = child.stderr.take().expect("piped stderr");
    let (send_errors, errors) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let result = (|| {
            let mut prefix = Vec::new();
            (&mut stderr).take(4096).read_to_end(&mut prefix)?;
            io::copy(&mut stderr, &mut io::sink())?;
            Ok(prefix)
        })();
        let _ = send_errors.send(result);
    });
    let child = Arc::new(Mutex::new(child));
    let watched = Arc::clone(&child);
    let (stop, stopped) = mpsc::channel();
    let watchdog = thread::spawn(move || {
        while stopped.recv_timeout(poll) == Err(mpsc::RecvTimeoutError::Timeout) {
            if last_read.lock().unwrap().elapsed() >= stall {
                let _ = watched.lock().unwrap().kill();
                break;
            }
        }
    });
    let process = ArchiveProcess {
        child,
        stop,
        watchdog: Some(watchdog),
    };
    let result = consume(&mut reader)?;
    drop(reader);
    let status = loop {
        let status = process.child.lock().unwrap().try_wait().map_err(os)?;
        if let Some(status) = status {
            break status;
        }
        thread::sleep(Duration::from_millis(10));
    };
    if !status.success() {
        let detail = errors
            .recv_timeout(poll)
            .ok()
            .transpose()
            .map_err(os)?
            .unwrap_or_default();
        return Err(read_error(&String::from_utf8_lossy(&detail)));
    }
    Ok(result)
}

#[cfg(all(test, windows))]
mod archive_tests {
    use super::*;

    #[test]
    fn archive_reads_stdout_and_reports_child_failure() {
        let run = |script: &str| {
            read_archive(
                Path::new("cmd.exe"),
                &["/d".into(), "/c".into(), script.into()],
                Duration::from_secs(5),
                Duration::from_millis(10),
                |reader| {
                    let mut output = Vec::new();
                    reader
                        .read_to_end(&mut output)
                        .map_err(|error| PyError::new("OSError", error.to_string()))?;
                    Ok(output)
                },
            )
        };
        assert!(run("echo snapshot").unwrap().starts_with(b"snapshot"));
        let error = run("echo archive failed 1>&2 & exit /b 1").unwrap_err();
        assert!(error.message.contains("archive failed"));
    }

    #[test]
    fn archive_watchdog_unblocks_a_stalled_read() {
        let start = Instant::now();
        let result = read_archive(
            Path::new("powershell.exe"),
            &[
                "-NoProfile".into(),
                "-Command".into(),
                "Start-Sleep -Seconds 10".into(),
            ],
            Duration::from_millis(100),
            Duration::from_millis(10),
            |reader| {
                let mut data = Vec::new();
                reader
                    .read_to_end(&mut data)
                    .map_err(|error| PyError::new("OSError", error.to_string()))?;
                Ok(data)
            },
        );
        assert_eq!(result.unwrap_err().class, "PatchError");
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}

fn drain(mut reader: impl Read + Send + 'static) -> mpsc::Receiver<io::Result<Vec<u8>>> {
    let (send, receive) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = reader.read_to_end(&mut bytes).map(|_| bytes);
        let _ = send.send(result);
    });
    receive
}

impl Runner for ProcessRunner {
    fn run(
        &mut self,
        program: &Path,
        args: &[OsString],
        timeout: Duration,
    ) -> Result<Output, PyError> {
        self.run_with_code(program, args, timeout)
            .map(|(output, _)| output)
    }

    fn stream<T>(
        &mut self,
        program: &Path,
        args: &[OsString],
        consume: impl FnOnce(&mut dyn Read) -> Result<T, PyError>,
    ) -> Result<T, PyError> {
        read_archive(program, args, TIMEOUT, Duration::from_secs(5), consume)
    }

    fn to_file(
        &mut self,
        program: &Path,
        args: &[OsString],
        _: &Path,
        file: fs::File,
    ) -> Result<Output, PyError> {
        self.run_with_stdout(program, args, TIMEOUT, file.into())
            .map(|(output, _)| output)
    }
}

impl ProcessRunner {
    /// Capture the diagnostic exit code alongside the command's two streams.
    pub fn run_with_code(
        &mut self,
        program: &Path,
        args: &[OsString],
        timeout: Duration,
    ) -> Result<(Output, Option<i32>), PyError> {
        self.run_with_stdout(program, args, timeout, Stdio::piped())
    }

    fn run_with_stdout(
        &mut self,
        program: &Path,
        args: &[OsString],
        timeout: Duration,
        stdout: Stdio,
    ) -> Result<(Output, Option<i32>), PyError> {
        let mut command = adb_command(program, args);
        command.stdout(stdout).stderr(Stdio::piped());
        let start = Instant::now();
        let os = |error| pyos::os_error(&error, pyos::Call::Win, &[program]);
        let expired = || {
            let argv = std::iter::once(program.as_os_str())
                .chain(args.iter().map(OsString::as_os_str))
                .map(|arg| arg.to_string_lossy())
                .collect::<Vec<_>>();
            PyError::new(
                "TimeoutExpired",
                format!(
                    "Command '{}' timed out after {} seconds",
                    pyos::py_str(&json!(argv)),
                    timeout.as_secs()
                ),
            )
        };
        let mut child = command.spawn().map_err(os)?;
        let stdout = child.stdout.take().map(drain);
        let stderr = drain(child.stderr.take().expect("piped stderr"));
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if start.elapsed() < timeout => thread::sleep(Duration::from_millis(10)),
                result => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(result.err().map_or_else(expired, os));
                }
            }
        };
        let receive = |pipe: mpsc::Receiver<io::Result<Vec<u8>>>| {
            pipe.recv_timeout(timeout.saturating_sub(start.elapsed()))
                .map_err(|_| expired())?
                .map_err(os)
        };
        Ok((
            Output {
                success: status.success(),
                stdout: stdout.map(receive).transpose()?.unwrap_or_default(),
                stderr: receive(stderr)?,
            },
            status.code(),
        ))
    }
}

pub type Boundary<'a> = &'a mut dyn FnMut() -> Result<(), PyError>;

pub struct AdbDevice<'a, R = ProcessRunner> {
    executable: PathBuf,
    serial: Option<String>,
    user: Option<u32>,
    pub boundary: Option<Boundary<'a>>,
    pub runner: R,
}

impl<R: Runner> AdbDevice<'_, R> {
    pub fn exec_out_stream<T>(
        &mut self,
        command: &str,
        consume: impl FnOnce(&mut dyn Read) -> Result<T, PyError>,
    ) -> Result<T, PyError> {
        self.begin_read()?;
        let argv = self.arguments(&["exec-out".as_ref(), command.as_ref()])?;
        self.runner.stream(&self.executable, &argv, consume)
    }

    fn begin_read(&mut self) -> Result<(), PyError> {
        if let Some(boundary) = &mut self.boundary {
            boundary()?;
        }
        self.assert_target()?;
        Ok(())
    }

    pub fn exec_out_to_file(
        &mut self,
        command: &str,
        target: &Path,
        progress: &mut dyn FnMut(u64),
    ) -> Result<(), PyError> {
        self.begin_read()?;
        let os = |error| pyos::os_error(&error, pyos::Call::Win, &[target]);
        let file = fs::File::create(target).map_err(os)?;
        let argv = self.arguments(&["exec-out".as_ref(), command.as_ref()])?;
        let result = self.runner.to_file(&self.executable, &argv, target, file)?;
        progress(fs::metadata(target).map_err(os)?.len());
        if !result.success {
            return Err(read_error(&String::from_utf8_lossy(&result.stderr)));
        }
        Ok(())
    }
}

impl AdbDevice<'_, ProcessRunner> {
    /// Run ADB from persistent storage so its server releases the app bundle.
    pub fn from_bundle(work: &Path, bundle: &Path) -> Result<Self, PyError> {
        let destination = work.join("adb");
        pyos::mkdir(&destination, true)?;
        let source = bundle.join("adb");
        let os = |error, path: &Path| pyos::os_error(&error, pyos::Call::Win, &[path]);
        for entry in fs::read_dir(&source).map_err(|error| os(error, &source))? {
            let entry = entry.map_err(|error| os(error, &source))?;
            let item = entry.path();
            let target = destination.join(entry.file_name());
            let size = entry.metadata().map_err(|error| os(error, &item))?.len();
            if !fs::metadata(&target).is_ok_and(|meta| meta.len() == size) {
                fs::copy(&item, &target).map_err(|error| os(error, &target))?;
            }
        }
        Ok(Self::new(destination.join("adb.exe"), ProcessRunner))
    }
}

impl<R: Runner> AdbDevice<'_, R> {
    pub fn new(executable: PathBuf, runner: R) -> Self {
        Self {
            executable,
            serial: None,
            user: None,
            boundary: None,
            runner,
        }
    }

    pub fn bind(&mut self, serial: &str, user: Option<u32>) -> Result<(), PyError> {
        if !valid_serial(serial)
            || self.serial.as_deref().is_some_and(|saved| serial != saved)
            || self
                .user
                .zip(user)
                .is_some_and(|(saved, observed)| saved != observed)
        {
            return Err(target_error(serial));
        }
        self.serial = Some(serial.to_owned());
        if user.is_some() {
            self.user = user;
        }
        Ok(())
    }

    pub fn selected_user(&self) -> Option<u32> {
        self.user
    }

    pub fn arguments(&self, args: &[&OsStr]) -> Result<Vec<OsString>, PyError> {
        let operation = args
            .first()
            .and_then(|value| value.to_str())
            .unwrap_or_default();
        if (args.len() == 1 && matches!(operation, "start-server" | "devices"))
            || args == ["devices", "-l"]
        {
            return Ok(args.iter().map(|arg| arg.to_os_string()).collect());
        }
        let serial = self
            .serial
            .as_deref()
            .ok_or_else(|| target_error("Select the saved phone first"))?;
        if !DEVICE_COMMANDS.contains(&operation) {
            return Err(target_error("Unsafe ADB target override"));
        }
        let mut argv = vec![OsString::from("-s"), serial.into()];
        argv.extend(args.iter().map(|arg| arg.to_os_string()));
        Ok(argv)
    }

    pub fn assert_target(&mut self) -> Result<u32, PyError> {
        let output = self.run(&["shell".as_ref(), USER_COMMAND.as_ref()], true)?;
        let user = output
            .parse::<u32>()
            .ok()
            .filter(|_| output.bytes().all(|byte| byte.is_ascii_digit()))
            .ok_or_else(|| target_error("Cannot verify Android user"))?;
        if self.user.is_some_and(|current| current != user) {
            return Err(target_error(&format!("Android user {user}")));
        }
        self.user = Some(user);
        if user != 0 {
            return Err(target_error("Use the phone's owner profile (user 0)"));
        }
        Ok(user)
    }

    pub fn run(&mut self, args: &[&OsStr], check: bool) -> Result<String, PyError> {
        if let Some(boundary) = &mut self.boundary {
            boundary()?;
        }
        let operation = args
            .first()
            .and_then(|value| value.to_str())
            .unwrap_or_default();
        if matches!(operation, "push" | "install" | "uninstall" | "reconnect") {
            self.assert_target()?;
        }
        let argv = self.arguments(args)?;
        let result = self.runner.run(&self.executable, &argv, TIMEOUT)?;
        let output = [
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr),
        ]
        .concat()
        .replace("\r\n", "\n")
        .replace('\r', "\n");
        let output = output.trim();
        if check && !result.success {
            let command = args
                .iter()
                .map(|value| value.to_string_lossy())
                .collect::<Vec<_>>()
                .join(" ");
            return Err(patch_error(
                "error_adb_failed",
                &[("command", &command), ("output", output)],
            ));
        }
        Ok(output.to_owned())
    }

    pub fn shell(&mut self, command: &str, check: bool) -> Result<String, PyError> {
        if command != USER_COMMAND {
            self.assert_target()?;
        }
        self.run(&["shell".as_ref(), command.as_ref()], check)
    }

    pub fn exec_out(&mut self, command: &str) -> Result<String, PyError> {
        self.assert_target()?;
        self.run(&["exec-out".as_ref(), command.as_ref()], true)
    }

    /// Independently read the installed APK and verify path and hash stability.
    pub fn installed_identity(&mut self) -> Result<Option<Value>, PyError> {
        self.assert_target()?;
        let listed = self.shell(&format!("pm list packages --user 0 {PACKAGE}"), true)?;
        if listed.is_empty() {
            return Ok(None);
        }
        if listed != format!("package:{PACKAGE}") {
            return Err(identity_error("Package enumeration is ambiguous"));
        }
        let path_command = format!("pm path {PACKAGE}");
        let path = self.shell(&path_command, true)?;
        let remote = path
            .strip_prefix("package:")
            .filter(|path| {
                path.starts_with("/data/app/")
                    && path.ends_with(".apk")
                    && path
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"_./=+~-".contains(&byte))
                    && !path.split('/').any(|part| part == "..")
            })
            .ok_or_else(|| identity_error("Cannot verify a single installed APK"))?;
        let sum_command = format!("sha256sum '{remote}'");
        let before = self.shell(&sum_command, true)?;
        let before: Vec<_> = before.split_whitespace().collect();
        if before.len() != 2
            || before[0].len() != 64
            || !before[0]
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(identity_error("Installed APK hash unavailable"));
        }
        let parent = self
            .executable
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let directory = parent.join(format!("apk-audit-{}", SystemEnv.uuid4()));
        fs::create_dir(&directory)
            .map_err(|error| pyos::os_error(&error, pyos::Call::Win, &[&directory]))?;
        let temporary = ApkAudit(directory);
        let local = temporary.0.join("observed.apk");
        self.run(&["pull".as_ref(), remote.as_ref(), local.as_os_str()], true)?;
        let parsed = apk_tools::apk_identity(&local);
        let digest = match &parsed {
            Ok(value) => value["sha256"].as_str().expect("APK digest").to_owned(),
            Err(error) if parse_failure(error) => {
                pyos::sha256_file(&local).map_err(|error| read_error(&error.message))?
            }
            Err(error) => return Err(error.clone()),
        };
        let after = self.shell(&sum_command, true)?;
        if !after.split_whitespace().eq(before.iter().copied())
            || self.shell(&path_command, true)? != path
        {
            return Err(identity_error("Installed APK changed during observation"));
        }
        if digest != before[0] {
            return Err(read_error(
                "APK copied over USB differs from the phone's checksum",
            ));
        }
        let parsed = parsed.map_err(|error| identity_error(&error.message))?;
        if parsed["package"] != PACKAGE {
            return Err(identity_error("Installed APK belongs to another package"));
        }
        Ok(Some(parsed))
    }

    /// Confirm installation by independent observation, including a lost ADB reply.
    pub fn install(&mut self, apk: &Path) -> Result<(), PyError> {
        self.assert_target()?;
        let expected = apk_tools::apk_identity(apk).map_err(|error| {
            if parse_failure(&error) {
                identity_error(&error.message)
            } else {
                error
            }
        })?;
        let output = match self.run(&["install".as_ref(), "-r".as_ref(), apk.as_os_str()], false) {
            Ok(output) => output,
            Err(error)
                if error.class == "PatchError"
                    || matches!(
                        error.class,
                        "OSError" | "PermissionError" | "FileNotFoundError" | "NotADirectoryError"
                    ) =>
            {
                error.message
            }
            Err(error) => return Err(error),
        };
        if self.installed_identity()?.as_ref() == Some(&expected) {
            return Ok(());
        }
        if output.contains("INSTALL_FAILED_USER_RESTRICTED") {
            return Err(patch_error("error_install_blocked", &[]));
        }
        if output.contains("INSTALL_FAILED_VERIFICATION_FAILURE") {
            return Err(patch_error("error_play_protect_blocked", &[]));
        }
        Err(patch_error("error_install_failed", &[("output", &output)]))
    }
}

impl<R: Runner> Adb for AdbDevice<'_, R> {
    fn serial(&self) -> &str {
        self.serial.as_deref().unwrap_or_default()
    }
    fn android_user(&self) -> u32 {
        self.user.unwrap_or(u32::MAX)
    }
    fn shell(&mut self, command: &str) -> Result<String, PyError> {
        self.shell(command, true)
    }
    fn push(&mut self, source: &Path, destination: &str) -> Result<(), PyError> {
        self.run(
            &["push".as_ref(), source.as_os_str(), destination.as_ref()],
            true,
        )?;
        Ok(())
    }
}
