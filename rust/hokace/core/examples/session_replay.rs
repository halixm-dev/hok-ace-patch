use hokace_core::{patch_session as ps, scan::PyError};
use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
};

#[derive(Default)]
struct Clock {
    uuid: AtomicUsize,
    time: AtomicUsize,
}

struct Inventory {
    files: Value,
    directories: Value,
    trace: Vec<Value>,
    lose_reply: bool,
}

struct TraceAdb<'a> {
    serial: &'a str,
    user: u32,
    output: &'a str,
    trace: Vec<Value>,
}

struct ScriptedProcess<'a> {
    events: &'a std::cell::RefCell<Vec<Value>>,
    responses: std::slice::Iter<'a, Value>,
}

impl hokace_core::adb_device::Runner for ScriptedProcess<'_> {
    fn run(
        &mut self,
        _: &Path,
        args: &[std::ffi::OsString],
        timeout: std::time::Duration,
    ) -> Result<hokace_core::adb_device::Output, PyError> {
        assert_eq!(timeout.as_secs(), 180);
        let mut argv: Vec<_> = args.iter().map(|arg| arg.to_string_lossy()).collect();
        let response = self.responses.next().expect("recorded process reply");
        if argv.get(2).is_some_and(|arg| arg == "pull") {
            let destination = Path::new(args.last().unwrap());
            if destination
                .file_name()
                .is_some_and(|name| name == "observed.apk")
            {
                if let Some(fixture) = response["fixture"].as_str() {
                    fs::copy(fixture, destination).unwrap();
                }
                *argv.last_mut().unwrap() = "<observed.apk>".into();
            }
        }
        self.events.borrow_mut().push(json!(argv));
        let bytes = |key| {
            response[key]
                .as_str()
                .unwrap_or_default()
                .as_bytes()
                .to_vec()
        };
        Ok(hokace_core::adb_device::Output {
            success: response["returncode"].as_i64().unwrap_or_default() == 0,
            stdout: bytes("stdout"),
            stderr: bytes("stderr"),
        })
    }
}

fn normalize_upload(text: &str) -> String {
    static UPLOAD: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"/[0-9a-f-]{36}\.upload").unwrap());
    UPLOAD.replace_all(text, "/upload-id.upload").into_owned()
}

impl hokace_core::device_transport::Adb for TraceAdb<'_> {
    fn serial(&self) -> &str {
        self.serial
    }
    fn android_user(&self) -> u32 {
        self.user
    }
    fn shell(&mut self, command: &str) -> Result<String, PyError> {
        self.trace.push(json!(["shell", normalize_upload(command)]));
        Ok(self.output.to_owned())
    }
    fn push(&mut self, source: &Path, destination: &str) -> Result<(), PyError> {
        self.trace.push(json!([
            "adb",
            "push",
            source,
            normalize_upload(destination)
        ]));
        Ok(())
    }
}

impl hokace_core::device_transaction::FileTransport for &mut Inventory {
    fn inventory(&mut self, _: &str) -> Result<Value, PyError> {
        Ok(json!({"files": self.files, "directories": self.directories}))
    }

    fn write(
        &mut self,
        _: &str,
        name: &str,
        source: &Path,
        before: &Value,
        after: &Value,
    ) -> Result<(), PyError> {
        self.trace.push(json!(["write", name, before, after]));
        assert_eq!(&self.files[name], before);
        assert_eq!(&hokace_core::run_artifacts::file_identity(source)?, after);
        self.files[name] = after.clone();
        if self.lose_reply {
            return Err(PyError::new("RuntimeError", "simulated lost reply"));
        }
        Ok(())
    }

    fn remove(&mut self, _: &str, name: &str, before: &Value) -> Result<(), PyError> {
        self.trace.push(json!(["remove", name, before]));
        assert_eq!(
            self.files
                .as_object_mut()
                .unwrap()
                .shift_remove(name)
                .as_ref(),
            Some(before)
        );
        Ok(())
    }

    fn clear_temp(&mut self, _: &str, name: &str) -> Result<(), PyError> {
        self.trace.push(json!(["clear", name]));
        Ok(())
    }

    fn directories(&mut self, _: &str, names: &[Value]) -> Result<(), PyError> {
        self.trace.push(json!(["directories", names]));
        Ok(())
    }
}

impl ps::Env for Clock {
    fn uuid4(&self) -> String {
        format!(
            "00000000-0000-4000-8000-{:012x}",
            self.uuid.fetch_add(1, Relaxed) + 1
        )
    }

    fn now(&self) -> String {
        format!(
            "2026-11-28T12:00:00.{:06}+00:00",
            self.time.fetch_add(1, Relaxed) + 1
        )
    }

    fn pid(&self) -> u32 {
        4242
    }
}

#[derive(Default)]
struct Replay {
    stores: HashMap<String, Arc<ps::RunStore>>,
    runs: HashMap<String, ps::OwnedRun>,
    journals: HashMap<String, (String, ps::ApkJournal)>,
    clock: Arc<Clock>,
    root: PathBuf,
}

fn read_text(path: &Path) -> std::io::Result<String> {
    Ok(fs::read_to_string(path)?
        .replace("\r\n", "\n")
        .replace('\r', "\n"))
}

fn path_error(error: std::io::Error, path: &Path, target: Option<&Path>) -> PyError {
    let (class, message) = match (error.raw_os_error(), target) {
        (Some(2), _) => (
            "FileNotFoundError",
            "[WinError 2] The system cannot find the file specified",
        ),
        (Some(5), _) => ("PermissionError", "[WinError 5] Access is denied"),
        (Some(32), None) => ("PermissionError", "[Errno 13] Permission denied"),
        _ => panic!("unexpected filesystem error on {}: {error}", path.display()),
    };
    let repr = |path: &Path| {
        let list = hokace_core::pyos::py_str(&json!([path]));
        list[1..list.len() - 1].to_owned()
    };
    let suffix = target.map_or_else(String::new, |path| format!(" -> {}", repr(path)));
    PyError::new(class, format!("{message}: {}{suffix}", repr(path)))
}

fn files(root: &Path, dir: &Path, out: &mut Map<String, Value>) {
    for entry in fs::read_dir(dir).unwrap().map(Result::unwrap) {
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).unwrap();
        #[cfg(windows)]
        let linked = {
            use std::os::windows::fs::MetadataExt;
            meta.file_attributes() & 0x400 != 0
        };
        #[cfg(not(windows))]
        let linked = meta.is_symlink();
        if meta.is_dir() && !linked {
            files(root, &path, out);
        } else if meta.is_file()
            && path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        {
            out.insert(
                path.strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
                json!(read_text(&path).unwrap()),
            );
        }
    }
}

impl Replay {
    fn run(&mut self, op: &str, a: &Value) -> Result<Value, PyError> {
        let s = |key: &str| a[key].as_str().unwrap();
        let b = |key: &str| a[key].as_bool().unwrap_or(false);
        let at = |key: &str| self.root.join(s(key));
        let changes = || a["changes"].as_object().unwrap();
        match op {
            "reset" => {
                self.journals.clear();
                self.runs.clear();
                self.stores.clear();
                self.clock = Arc::default();
                if self.root.exists() {
                    fs::remove_dir_all(&self.root).unwrap();
                }
                fs::create_dir_all(&self.root).unwrap();
            }
            "mkdir" => fs::create_dir_all(at("path")).unwrap(),
            "write" => fs::write(at("path"), s("text")).unwrap(),
            "copy_fixture" => {
                fs::copy(s("source"), at("path")).unwrap();
            }
            "prepared_content" => {
                return hokace_core::windows_checkpoints::prepared_apk_content(Path::new(s(
                    "source",
                )));
            }
            "write_empty_delta" => {
                use hokace_core::pristine_delta::{Delta, encode};
                let delta = Delta {
                    files: Vec::new(),
                    info: json!({}),
                    assets: None,
                    bodies: None,
                };
                fs::write(at("path"), encode(&delta)).unwrap();
            }
            "active_delta_identity" => {
                return hokace_core::windows_checkpoints::active_delta_identity(&at("path"));
            }
            "adb_client" => {
                let events = std::cell::RefCell::new(Vec::new());
                let mut client = hokace_core::adb_device::AdbDevice::new(
                    self.root.join("adb.exe"),
                    ScriptedProcess {
                        events: &events,
                        responses: a["responses"].as_array().unwrap().iter(),
                    },
                );
                let mut boundary = || {
                    events.borrow_mut().push(json!(["boundary"]));
                    Ok(())
                };
                client.boundary = Some(&mut boundary);
                let user = |value: &Value| value.as_u64().map(|value| value.try_into().unwrap());
                if let Some(serial) = a["serial"].as_str() {
                    client.bind(serial, user(&a["user"]))?;
                }
                let cmd = || a["args"][0].as_str().unwrap();
                let value = match s("mode") {
                    "bind" => {
                        client.bind(cmd(), user(&a["args"][1]))?;
                        Value::Null
                    }
                    "shell" => json!(client.shell(cmd(), b("check"))?),
                    "exec_out" => json!(client.exec_out(cmd())?),
                    "installed_identity" => json!(client.installed_identity()?),
                    "install" => {
                        client.install(Path::new(cmd()))?;
                        Value::Null
                    }
                    _ => {
                        let argv: Vec<&std::ffi::OsStr> = a["args"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|arg| arg.as_str().unwrap().as_ref())
                            .collect();
                        json!(client.run(&argv, b("check"))?)
                    }
                };
                return Ok(
                    json!({"value": value, "events": events.borrow().as_slice(), "user": client.selected_user()}),
                );
            }
            "shell_transport" => {
                use hokace_core::{
                    device_transaction::FileTransport, device_transport::ShellTransport,
                };
                let mut transport = ShellTransport::new(TraceAdb {
                    serial: s("serial"),
                    user: a["user"].as_u64().unwrap().try_into().unwrap(),
                    output: a["output"].as_str().unwrap_or_default(),
                    trace: Vec::new(),
                });
                transport.reserve_bytes = a["reserve"].as_u64().unwrap();
                transport.bind_target(&a["target"])?;
                let session = s("session");
                match s("operation") {
                    "inventory" => {
                        let inventory = transport.inventory(session)?;
                        return Ok(json!({"inventory": inventory, "trace": transport.adb.trace}));
                    }
                    "write" => transport.write(
                        session,
                        s("name"),
                        &at("source"),
                        &a["before"],
                        &a["after"],
                    )?,
                    "remove" => transport.remove(session, s("name"), &a["before"])?,
                    "clear_temp" => transport.clear_temp(session, s("name"))?,
                    "directories" => {
                        transport.directories(session, a["names"].as_array().unwrap())?
                    }
                    _ => unreachable!(),
                }
                return Ok(json!({"trace": transport.adb.trace}));
            }
            "transaction_validate" => hokace_core::device_transaction::validate_journal(
                &a["record"],
                s("run_id"),
                &a["target"],
                s("session"),
            )?,
            "transaction_verify_metadata" => {
                hokace_core::device_transaction::verify_final_metadata(&a["record"], &at("path"))?
            }
            "transaction_material"
            | "transaction_reconcile"
            | "transaction_apply"
            | "transaction_prepare"
            | "transaction_rollback"
            | "transaction_finalize"
            | "transaction_reapply" => {
                let run = self.runs.get_mut(s("run")).unwrap();
                let mut inventory = Inventory {
                    files: a["live"].clone(),
                    directories: a["directories"].clone(),
                    trace: Vec::new(),
                    lose_reply: b("lose_reply"),
                };
                let mut tx =
                    hokace_core::device_transaction::DeviceTransaction::new(run, &mut inventory)?;
                match op {
                    "transaction_reconcile" => return tx.reconcile(),
                    "transaction_material" => {
                        tx.verify_material(b("outputs"))?;
                        return Ok(Value::Null);
                    }
                    "transaction_apply" => tx.apply()?,
                    "transaction_prepare" => {
                        let outputs = a["outputs"]
                            .as_object()
                            .unwrap()
                            .iter()
                            .map(|(name, value)| {
                                (
                                    name.clone(),
                                    value.as_str().map(|path| self.root.join(path)),
                                )
                            })
                            .collect();
                        let metadata = a["metadata"]
                            .as_object()
                            .unwrap()
                            .iter()
                            .map(|(name, value)| {
                                (name.clone(), self.root.join(value.as_str().unwrap()))
                            })
                            .collect();
                        tx.prepare(
                            &outputs,
                            &metadata,
                            b("remove_delta"),
                            a["cycle"].as_u64().unwrap(),
                        )?;
                        return Ok(Value::Null);
                    }
                    "transaction_rollback" => tx.rollback()?,
                    "transaction_finalize" => {
                        tx.finalize(&at("path"), |_| {
                            if b("fail_normal") {
                                return Err(PyError::new(
                                    "RuntimeError",
                                    "simulated normal APK failure",
                                ));
                            }
                            Ok(())
                        })?;
                        inventory.trace.push(json!(["verify_normal"]));
                    }
                    _ => tx.reapply()?,
                }
                return Ok(json!({"trace": inventory.trace, "live": inventory.files}));
            }
            "remove" => {
                let path = at("path");
                fs::remove_file(&path).map_err(|error| path_error(error, &path, None))?;
            }
            "hardlink" => {
                let source = at("source");
                let target = at("path");
                fs::hard_link(&source, &target)
                    .map_err(|error| path_error(error, &source, Some(&target)))?;
            }
            "junction" => {
                let path = at("path");
                let target = at("target");
                let output = std::process::Command::new("cmd")
                    .args(["/c", "mklink", "/J"])
                    .arg(&path)
                    .arg(&target)
                    .output()
                    .unwrap();
                if let Some(code) = output.status.code().filter(|&code| code != 0) {
                    let command = hokace_core::pyos::py_str(&json!([
                        "cmd", "/c", "mklink", "/J", path, target
                    ]));
                    return Err(PyError::new(
                        "CalledProcessError",
                        format!("Command '{command}' returned non-zero exit status {code}."),
                    ));
                }
            }
            "read" => {
                let path = at("path");
                return Ok(json!(
                    read_text(&path).map_err(|error| path_error(error, &path, None))?
                ));
            }
            "validate" => {
                ps::validate(&a["record"], Path::new(s("root")))?;
                return Ok(a["record"].clone());
            }
            "validate_apk_identity" => {
                ps::validate_apk_identity(&a["value"])?;
                return Ok(a["value"].clone());
            }
            "next_action" => return Ok(json!(ps::next_action(&a["record"]))),
            "resume_point" => {
                let saved = &a["saved"];
                let flag = |key: &str| saved[key].as_bool().unwrap();
                let phase = |key: &str| saved[key].as_str().map(str::to_owned);
                return Ok(json!(
                    ps::resume_point(&ps::SavedRun {
                        apk_session: flag("apk_session"),
                        normal_recorded: flag("normal_recorded"),
                        source_unconverted: flag("source_unconverted"),
                        setup_phase: phase("setup_phase"),
                        access_unrecorded: flag("access_unrecorded"),
                        tx_phase: phase("tx_phase"),
                        stop_requested: flag("stop_requested"),
                    })
                    .value()
                ));
            }
            "iso" => {
                return ps::iso_has_timezone(s("text"))
                    .map(|v| json!(v))
                    .map_err(|_| {
                        PyError::new(
                            "ValueError",
                            format!("Invalid isoformat string: '{}'", s("text")),
                        )
                    });
            }
            "exact_root" => return Ok(json!(ps::exact_root(Path::new(s("path")))?)),
            "store" => {
                let store = ps::RunStore::new(&at("state"), self.clock.clone())?;
                self.stores.insert(s("name").into(), Arc::new(store));
            }
            "discover" => {
                let selected = a["selected"].as_str().map(|path| self.root.join(path));
                return Ok(json!(
                    self.stores[s("store")].discover(selected.as_deref())?
                ));
            }
            "load" => return self.stores[s("store")].load(&at("root")),
            "claim" => {
                let id = a["run_id_of"]
                    .as_str()
                    .map(|name| self.runs[name].run_id.as_str())
                    .or_else(|| a["run_id"].as_str());
                let run = ps::claim(&self.stores[s("store")], &at("root"), &a["target"], id)?;
                let result = json!({"run_id": run.run_id, "record": run.record});
                self.runs.insert(s("run").into(), run);
                return Ok(result);
            }
            "journal_load" | "journal_update" | "journal_apk" => {
                let (owner, journal) = self.journals.get_mut(s("journal")).unwrap();
                let owner = self.runs.get(owner).unwrap();
                match op {
                    "journal_load" => return journal.load(owner),
                    "journal_update" => journal.update(owner, changes())?,
                    _ => return Ok(json!(journal.apk(s("role"))?)),
                }
            }
            _ if op.starts_with("prepared_") => {
                use hokace_core::{pyzip::ZipFile, windows_checkpoints::PreparedApks};
                let mut apk = ZipFile::open(Path::new(s("manifest_apk")))?;
                let member = apk
                    .members
                    .iter()
                    .find(|member| member.filename == "AndroidManifest.xml")
                    .unwrap()
                    .clone();
                let mut manifest = Vec::new();
                apk.copy_member(&member, &mut manifest)?;
                let (_, journal) = self.journals.get_mut(s("journal")).unwrap();
                let mut prepared = PreparedApks {
                    owner: &self.runs[s("run")],
                    journal,
                    producer: (!a["producer"].is_null()).then_some(&a["producer"]),
                    bundle: Path::new("resources"),
                };
                let role = s("role");
                return match op {
                    "prepared_identity" => prepared.identity(role, &manifest),
                    "prepared_publish" => {
                        prepared.publish(role, &manifest)?;
                        Ok(Value::Null)
                    }
                    "prepared_verify" => Ok(json!(prepared.verify(role, &manifest)?)),
                    _ => panic!("unknown op {op}"),
                };
            }
            _ if op.starts_with("checkpoint_") => {
                use hokace_core::windows_checkpoints::{self, Checkpoints};
                let run = self.runs.get_mut(s("run")).unwrap();
                let path = at("session");
                let checkpoints = Checkpoints::new(run, &path)?;
                return match op {
                    "checkpoint_snapshot" => checkpoints.snapshot(),
                    "checkpoint_identity" => {
                        checkpoints.identity(&a["apks"], &a["producer"], b("snapshot_only"))
                    }
                    "checkpoint_verify_snapshot" => {
                        checkpoints.verify_snapshot(&a["apks"], &a["live"])
                    }
                    "checkpoint_publish_snapshot" => {
                        let producer = (!a["producer"].is_null()).then_some(&a["producer"]);
                        windows_checkpoints::publish_snapshot(run, &path, &a["apks"], producer)?;
                        Ok(Value::Null)
                    }
                    "checkpoint_owned_attempt" => Ok(json!(windows_checkpoints::owned_attempt(
                        run,
                        &path,
                        s("kind")
                    )?)),
                    "checkpoint_publish_build" => {
                        checkpoints.publish_build(&at("root"), &a["identity"], b("remove"))
                    }
                    "checkpoint_build_root" => Ok(json!(checkpoints.build_root())),
                    "checkpoint_reset_pristine" => {
                        checkpoints.reset_pristine_input()?;
                        Ok(Value::Null)
                    }
                    "checkpoint_verify_build" => {
                        Ok(json!(checkpoints.verify_build(&a["identity"])?))
                    }
                    _ => panic!("unknown op {op}"),
                };
            }
            _ => {
                let run = self.runs.get_mut(s("run")).unwrap();
                let key = || s("key");
                match op {
                    "authorize" => return run.authorize(s("action"), s("language")),
                    "update" => return run.update(changes()),
                    "stop" => return run.stop(),
                    "preserve_close" => return run.preserve_close(),
                    "apply_control" => return Ok(json!(run.apply_control(b("stop"), b("close"))?)),
                    "winding_down" => return Ok(json!(run.winding_down())),
                    "read_only" => run.dispatch_read_only = b("value"),
                    "begin_attempt" => {
                        return Ok(json!(run.begin_attempt(
                            key(),
                            b("destructive"),
                            b("safety_recovery")
                        )?));
                    }
                    "attempt" => {
                        let operation = ps::Operation {
                            key: key().into(),
                            safety: b("safety"),
                            destructive: b("destructive"),
                        };
                        return Ok(json!(run.attempt(
                            &operation,
                            b("retained_invalid"),
                            a["failure"].as_str(),
                            |_, number| {
                                if s("outcome") == "raise" {
                                    Err(PyError::new("RuntimeError", "boom"))
                                } else {
                                    Ok(number)
                                }
                            }
                        )?));
                    }
                    "complete_observed" => run.complete_observed(key())?,
                    "rearm_idempotent" => return Ok(json!(run.rearm_idempotent()?)),
                    "record_failure" => run.record_failure(key(), s("failure"))?,
                    "complete_attempt" => run.complete_attempt(key(), b("reconciled"))?,
                    "invalidate_checkpoint" => run.invalidate_checkpoint(key(), b("proof"))?,
                    "wait" => run.wait(key(), s("reason"))?,
                    "rearm" => run.rearm(key(), b("safe"), b("explicit"), b("safety"))?,
                    "close" => run.close(),
                    "prune_sessions" => {
                        return Ok(json!(hokace_core::windows_checkpoints::prune_sessions(
                            run,
                            &at("keep"),
                        )?));
                    }
                    "journal" => {
                        let journal = ps::ApkJournal::new(run, b("create"))?;
                        let result =
                            json!({"directory": journal.directory, "record": journal.record});
                        self.journals
                            .insert(s("name").into(), (s("run").into(), journal));
                        return Ok(result);
                    }
                    _ => panic!("unknown op {op}"),
                }
            }
        }
        Ok(Value::Null)
    }
}

fn main() {
    let recording = PathBuf::from(std::env::args_os().nth(1).expect("recording directory"));
    let lines = BufReader::new(fs::File::open(recording.join("calls.jsonl")).unwrap()).lines();
    let mut replay = Replay {
        root: std::env::current_dir()
            .unwrap()
            .join("build")
            .join("hokace-session-codex"),
        ..Replay::default()
    };
    let mut count = 0;
    let mut errors = 0;
    for line in lines {
        count += 1;
        let call: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let op = call["fn"].as_str().unwrap();
        let result = match replay.run(op, &call["args"]) {
            Ok(value) => json!({"ok": value}),
            Err(error) => json!({"error": {"class": error.class, "message": error.message}}),
        };
        let mut actual_files = Map::new();
        files(&replay.root, &replay.root, &mut actual_files);
        if result != call["result"] || actual_files != *call["files"].as_object().unwrap() {
            if errors < 20 {
                eprintln!(
                    "{count} {op}, files match {}\n  want {}\n  have {result}",
                    actual_files == *call["files"].as_object().unwrap(),
                    call["result"]
                );
            }
            errors += 1;
        }
    }
    println!("{count} calls, {errors} mismatches");
    assert_eq!(errors, 0);
}
