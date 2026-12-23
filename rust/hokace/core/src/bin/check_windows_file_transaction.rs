//! Exercise the Windows file transaction against the offline reference fake device.

#[path = "windows_test_support/mod.rs"]
mod windows_test_support;

use std::{
    cell::RefCell,
    collections::BTreeMap,
    env, fs,
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, ExitCode, Stdio},
    sync::Arc,
};

use hokace_core::{
    device_transaction::{DeviceTransaction, FileTransport},
    device_transport::{Adb, ShellTransport},
    patch_session::{Env, OwnedRun, PACKAGE, RunStore, SystemEnv},
    pristine_delta as delta, run_artifacts as artifacts,
    scan::PyError,
};
use serde_json::{Value, json};
use windows_test_support::fake_adb::{FakeAdb, Faults};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const SERIAL: &str = "fixture-phone";
const ALL_CASES: [&str; 21] = [
    "before_upload",
    "after_upload",
    "before_temp_copy",
    "after_temp_copy",
    "before_temp_hash",
    "after_temp_hash",
    "before_rename",
    "partial-copy",
    "explicit-removal",
    "unrelated-delta",
    "lost-reply",
    "interrupted-rollback",
    "watchdog-rollback",
    "external-change",
    "corrupt-live",
    "normal-failure",
    "finalize-replay",
    "remove-retired",
    "retry-budget",
    "stop-rollback",
    "staged-corruption",
];
const CUTS: [&str; 7] = [
    "before_upload",
    "after_upload",
    "before_temp_copy",
    "after_temp_copy",
    "before_temp_hash",
    "after_temp_hash",
    "before_rename",
];

fn error(message: impl Into<String>) -> PyError {
    PyError::new("FixtureError", message)
}

fn fixture_io(error_value: io::Error) -> PyError {
    error(error_value.to_string())
}

enum Fixture {
    Process(ProcessFixture),
    InProcess(FakeAdb),
}

impl Fixture {
    fn start(python: &Path, harness: &Path, root: &Path) -> Result<Self> {
        Ok(Self::Process(ProcessFixture::start(python, harness, root)?))
    }

    fn in_process(root: &Path) -> Result<Self> {
        Ok(Self::InProcess(FakeAdb::new(&root.join("phone"))?))
    }

    fn request(&mut self, body: Value) -> std::result::Result<Value, PyError> {
        match self {
            Self::Process(inner) => inner.request(body),
            Self::InProcess(adb) => match body["op"].as_str().unwrap_or_default() {
                "shell" => {
                    let cmd = body["command"]
                        .as_str()
                        .ok_or_else(|| error("Missing shell command"))?;
                    Ok(json!(adb.shell(cmd)?))
                }
                "push" => {
                    let src = body["source"]
                        .as_str()
                        .ok_or_else(|| error("Missing push source"))?;
                    let dst = body["destination"]
                        .as_str()
                        .ok_or_else(|| error("Missing push destination"))?;
                    adb.push(Path::new(src), dst)?;
                    Ok(Value::Null)
                }
                "faults" => {
                    let cuts_obj = body["cuts"]
                        .as_object()
                        .ok_or_else(|| error("Missing faults cuts object"))?;
                    let mut cuts = Vec::with_capacity(cuts_obj.len());
                    for (k, v) in cuts_obj {
                        let count = v
                            .as_u64()
                            .ok_or_else(|| error("Invalid fault cut count"))?
                            as usize;
                        cuts.push((k.clone(), count));
                    }
                    adb.faults = Faults::with_cuts(cuts)?;
                    Ok(Value::Null)
                }
                "partial" => {
                    adb.partial_temp_copy = body["bytes"].as_u64().map(|n| n as usize);
                    Ok(Value::Null)
                }
                "corrupt-rename" => {
                    adb.corrupt_rename = true;
                    Ok(Value::Null)
                }
                "counts" => Ok(adb.counts_json()),
                "last-write" => adb
                    .last_write_name()
                    .map(|name| json!(name))
                    .ok_or_else(|| error("No recorded file-transaction write")),
                op => Err(error(format!("Unexpected fixture request op: {op}"))),
            },
        }
    }

    fn faults(&mut self, cuts: Value) -> std::result::Result<(), PyError> {
        self.request(json!({"op": "faults", "cuts": cuts}))?;
        Ok(())
    }
}

struct ProcessFixture {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

#[allow(dead_code)]
impl ProcessFixture {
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
        let input = child.stdin.take().expect("piped fixture input");
        let output = BufReader::new(child.stdout.take().expect("piped fixture output"));
        Ok(Self {
            child,
            input: Some(input),
            output,
        })
    }

    fn request(&mut self, body: Value) -> std::result::Result<Value, PyError> {
        let input = self.input.as_mut().expect("fixture input");
        writeln!(input, "{body}").map_err(fixture_io)?;
        input.flush().map_err(fixture_io)?;
        let mut line = String::new();
        self.output.read_line(&mut line).map_err(fixture_io)?;
        let value: Value = serde_json::from_str(&line).map_err(|cause| error(cause.to_string()))?;
        if let Some(message) = value.get("error").and_then(Value::as_str) {
            return Err(PyError::new("PatchError", message));
        }
        value
            .get("ok")
            .cloned()
            .ok_or_else(|| error("Invalid fixture response"))
    }

    fn faults(&mut self, cuts: Value) -> std::result::Result<(), PyError> {
        self.request(json!({"op": "faults", "cuts": cuts}))?;
        Ok(())
    }
}

impl Drop for ProcessFixture {
    fn drop(&mut self) {
        self.input.take();
        let _ = self.child.wait();
    }
}

struct Device<'a>(&'a RefCell<Fixture>);

impl Adb for Device<'_> {
    fn serial(&self) -> &str {
        SERIAL
    }

    fn android_user(&self) -> u32 {
        0
    }

    fn shell(&mut self, command: &str) -> std::result::Result<String, PyError> {
        self.0
            .borrow_mut()
            .request(json!({"op": "shell", "command": command}))?
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| error("Expected fixture shell output"))
    }

    fn push(&mut self, source: &Path, destination: &str) -> std::result::Result<(), PyError> {
        self.0
            .borrow_mut()
            .request(json!({"op": "push", "source": source, "destination": destination}))?;
        Ok(())
    }
}

fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    fs::create_dir_all(path.parent().expect("fixture destination parent"))?;
    fs::write(path, bytes)?;
    Ok(())
}

fn transport(fixture: &RefCell<Fixture>) -> ShellTransport<Device<'_>> {
    ShellTransport {
        adb: Device(fixture),
        reserve_bytes: 1,
    }
}

fn files(root: &Path) -> Result<Value> {
    Ok(artifacts::tree_manifest(root, &[])?)
}

fn cut_fixture(
    owner: &mut OwnedRun,
    fake: &RefCell<Fixture>,
    phone: &Path,
    prefix: &str,
) -> Result<()> {
    assert!(CUTS.contains(&prefix));
    let mut tx = DeviceTransaction::new(owner, transport(fake))?;
    let before = transport(fake).inventory(&tx.session)?;
    fake.borrow_mut().faults(json!({prefix: 1}))?;
    assert_eq!(tx.apply().unwrap_err().class, "PatchError", "{prefix}");
    assert_eq!(transport(fake).inventory(&tx.session)?, before, "{prefix}");
    let raw = files(phone)?;
    for name in raw.as_object().expect("package manifest").keys() {
        if before["files"].get(format!("packages/{name}")).is_none() {
            let filename = name.rsplit('/').next().unwrap();
            assert!(filename.starts_with(&format!(".hok-{}-", tx.session)));
            assert!(filename.ends_with(".tmp"));
        }
    }
    assert_eq!(
        fake.borrow_mut().request(json!({"op": "counts"}))?["live_bytes"],
        0
    );
    tx.rollback()?;
    let originals: BTreeMap<_, _> = before["files"]
        .as_object()
        .unwrap()
        .iter()
        .filter_map(|(name, identity)| name.strip_prefix("packages/").map(|path| (path, identity)))
        .collect();
    assert_eq!(files(phone)?, json!(originals));
    Ok(())
}

fn exercise(case: &str, root: &Path, mut owner: OwnedRun, fake: &RefCell<Fixture>) -> Result<()> {
    let phone = root.join("phone");
    if CUTS.contains(&case) {
        return cut_fixture(&mut owner, fake, &phone, case);
    }
    let mut tx = DeviceTransaction::new(&mut owner, transport(fake))?;
    let before = transport(fake).inventory(&tx.session)?;
    match case {
        "partial-copy" => {
            fake.borrow_mut()
                .request(json!({"op":"partial", "bytes":3}))?;
            assert_eq!(tx.apply().unwrap_err().class, "PatchError");
            assert_eq!(transport(fake).inventory(&tx.session)?, before);
            fake.borrow_mut()
                .request(json!({"op":"partial", "bytes":null}))?;
        }
        "explicit-removal" => {
            tx.apply()?;
            assert!(!phone.join("1/1.db").exists());
        }
        "lost-reply" => {
            fake.borrow_mut().faults(json!({"after_rename":1}))?;
            tx.apply()?;
            assert_eq!(tx.record.as_ref().unwrap()["phase"], "payload_verified");
            assert_eq!(
                fake.borrow_mut().request(json!({"op":"counts"}))?,
                json!({"renames":2,"live_bytes":0,"installs":0})
            );
        }
        "interrupted-rollback" => {
            fake.borrow_mut().faults(json!({"before_temp_copy":2}))?;
            assert_eq!(tx.apply().unwrap_err().class, "PatchError");
            fake.borrow_mut().faults(json!({"after_temp_copy":1}))?;
            assert_eq!(tx.rollback().unwrap_err().class, "PatchError");
            fake.borrow_mut().faults(json!({}))?;
        }
        "watchdog-rollback" => {
            tx.apply()?;
            fake.borrow_mut().faults(json!({"before_temp_copy":3}))?;
            assert_eq!(tx.rollback().unwrap_err().class, "PatchError");
            assert_eq!(
                fake.borrow_mut().request(json!({"op":"last-write"}))?,
                "Watchdog/empty-marker"
            );
            fake.borrow_mut().faults(json!({}))?;
        }
        "external-change" => {
            tx.apply()?;
            write(&phone.join("1/1_0.db"), b"game update")?;
            assert_eq!(tx.audit().unwrap_err().class, "SessionError");
            assert_eq!(tx.rollback().unwrap_err().class, "SessionError");
            assert_eq!(fs::read(phone.join("1/1_0.db"))?, b"game update");
            return Ok(());
        }
        "corrupt-live" => {
            fake.borrow_mut().request(json!({"op":"corrupt-rename"}))?;
            assert!(tx.apply().is_err());
            assert_ne!(tx.record.as_ref().unwrap()["phase"], "payload_verified");
            assert_eq!(tx.rollback().unwrap_err().class, "SessionError");
            return Ok(());
        }
        "normal-failure" => {
            tx.apply()?;
            let keep = root.join("work/pristine");
            assert!(
                tx.finalize(&keep, |_| Err(PyError::new("SessionError", "fixture")))
                    .is_err()
            );
            assert_eq!(tx.record.as_ref().unwrap()["phase"], "payload_verified");
            assert!(
                tx.directory
                    .join("transaction-meta/pending-delta.bin")
                    .is_file()
            );
            assert!(!keep.join("delta.bin").exists());
            return Ok(());
        }
        "finalize-replay" | "remove-retired" => {
            tx.apply()?;
            let keep = root.join("work/pristine");
            let retained = tx.directory.join("transaction-meta/new-hashes.json");
            let hashes = fs::read(&retained)?;
            let mut normal_audits = 0;
            let cut = tx.finalize(&keep, |_| {
                normal_audits += 1;
                fs::remove_file(&retained).map_err(fixture_io)
            });
            assert!(cut.is_err());
            assert_eq!(tx.record.as_ref().unwrap()["phase"], "finalizing");
            fs::write(&retained, &hashes)?;
            let removing = case == "remove-retired";
            if removing {
                assert!(!keep.join("delta.bin").exists());
                let old = tx.directory.join("transaction-meta/old-delta.bin");
                assert_eq!(
                    artifacts::file_identity(&old)?,
                    tx.record.as_ref().unwrap()["metadata"]["old-delta.bin"]
                );
            } else {
                assert!(keep.join("delta.bin").is_file());
                // Model a lost final receipt with both metadata files already published.
                fs::copy(&retained, keep.join("staged-hashes.json"))?;
            }
            drop(tx);
            let mut reopened = DeviceTransaction::new(&mut owner, transport(fake))?;
            for _ in 0..2 {
                reopened.finalize(&keep, |_| {
                    normal_audits += 1;
                    Ok(())
                })?;
            }
            let record = reopened.record.as_ref().unwrap();
            assert_eq!(record["phase"], "finalized");
            assert_eq!(normal_audits, 3);
            assert_eq!(keep.join("delta.bin").exists(), !removing);
            assert_eq!(
                artifacts::file_identity(&keep.join("staged-hashes.json"))?,
                record["metadata"]["new-hashes.json"]
            );
            return Ok(());
        }
        "retry-budget" => {
            tx.apply()?;
            tx.rollback()?;
            drop(tx);
            let mut reopened = DeviceTransaction::new(&mut owner, transport(fake))?;
            reopened.reapply()?;
            reopened.rollback()?;
            drop(reopened);
            let mut reopened = DeviceTransaction::new(&mut owner, transport(fake))?;
            assert_eq!(reopened.reapply().unwrap_err().class, "SessionError");
            drop(reopened);
            assert_eq!(
                owner.record.as_ref().unwrap()["retry"]["files_apply"]["attempts"],
                2
            );
            return Ok(());
        }
        "stop-rollback" => {
            tx.apply()?;
            drop(tx);
            owner.stop()?;
            let mut reopened = DeviceTransaction::new(&mut owner, transport(fake))?;
            reopened.rollback()?;
            assert_eq!(transport(fake).inventory(&reopened.session)?, before);
            assert_eq!(reopened.reapply().unwrap_err().class, "SessionError");
            drop(reopened);
            assert_eq!(owner.record.as_ref().unwrap()["stop_requested"], true);
            return Ok(());
        }
        "staged-corruption" => {
            tx.apply()?;
            write(&tx.directory.join("staged/1/1.db"), b"lost staging")?;
            assert!(tx.audit().is_err());
        }
        _ => return Err(format!("Unknown fixture case {case}").into()),
    }
    drop(tx);
    let mut reopened = DeviceTransaction::new(&mut owner, transport(fake))?;
    reopened.rollback()?;
    assert_eq!(transport(fake).inventory(&reopened.session)?, before);
    Ok(())
}

fn run_with_fixture(
    case: &str,
    root: &Path,
    make_fixture: impl FnOnce(&Path) -> Result<Fixture>,
) -> Result<()> {
    fs::create_dir(root)?;
    let work = root.join("work");
    fs::create_dir(&work)?;
    let store = Arc::new(RunStore::new(&root.join("state"), Arc::new(SystemEnv))?);
    let target = json!({"serial":SERIAL,"android_user":0,"package":PACKAGE});
    let mut owner = OwnedRun::new(&store, &work, &target, None)?;
    let remove = matches!(case, "explicit-removal" | "remove-retired");
    owner.authorize(if remove { "remove" } else { "translate" }, "en")?;
    let id = SystemEnv.uuid4();
    owner.update(
        json!({"lifecycle":"preparing","children":{"data_session":id}})
            .as_object()
            .unwrap(),
    )?;
    let session = work.join("sessions").join(&id);
    let phone = root.join("phone");
    let recovery = session.join("recovery");
    for (name, data) in [
        ("1/1.db", b"already translated before action".as_slice()),
        ("1/1_0.db", b"unchanged"),
        ("2/2.db", b"earlier translation"),
    ] {
        write(&phone.join(name), data)?;
        write(&recovery.join("packages").join(name), data)?;
    }
    for (name, data) in [
        ("nested/History.db", b"pre-action watchdog".as_slice()),
        ("empty-marker", b""),
    ] {
        write(&root.join("phone-watchdog").join(name), data)?;
        write(&recovery.join("Watchdog").join(name), data)?;
    }
    let fake = RefCell::new(make_fixture(root)?);
    let mut shell = transport(&fake);
    let mut inventory = shell.inventory(&id)?;
    inventory["target"] = target;
    fs::write(
        session.join("recovery-manifest.json"),
        artifacts::canonical_bytes(&inventory)?,
    )?;
    let staged = session.join("staged");
    for (name, data) in [
        ("1/1.db", b"new-language".as_slice()),
        ("1/1_0.db", b"unchanged"),
        ("2/2.db", b"new-second-language"),
    ] {
        write(&staged.join(name), data)?;
    }
    let pending = if remove {
        delta::Delta {
            files: Vec::new(),
            info: json!({}),
            assets: None,
            bodies: None,
        }
    } else {
        delta::make(&phone, &staged, None, false)?
    };
    let material = session.join("delta-material");
    fs::create_dir(&material)?;
    let delta_path = material.join("pending.bin");
    let hashes = material.join("hashes.json");
    delta::write(&pending, &delta_path)?;
    delta::record_staged_hashes(&hashes, pending.staged_hashes())?;
    let outputs = if matches!(case, "explicit-removal" | "unrelated-delta") {
        [("1/1.db".to_owned(), None)].into_iter().collect()
    } else {
        ["1/1.db", "2/2.db"]
            .into_iter()
            .map(|name| (name.to_owned(), Some(staged.join(name))))
            .collect()
    };
    let mut metadata = [
        ("pending-delta.bin".into(), delta_path),
        ("new-hashes.json".into(), hashes),
    ]
    .into_iter()
    .collect::<indexmap::IndexMap<_, _>>();
    if case == "remove-retired" {
        let keep = work.join("pristine");
        fs::create_dir(&keep)?;
        let old = keep.join("delta.bin");
        delta::write(&delta::make(&staged, &phone, None, false)?, &old)?;
        metadata.insert("old-delta.bin".into(), old);
    }
    let result = DeviceTransaction::new(&mut owner, shell)?.prepare(&outputs, &metadata, remove, 0);
    if case == "unrelated-delta" {
        assert_eq!(result.unwrap_err().class, "SessionError");
        let mut after = transport(&fake).inventory(&id)?;
        after["target"] = owner.target.clone();
        assert_eq!(after, inventory);
        assert_eq!(
            fake.borrow_mut().request(json!({"op":"counts"}))?,
            json!({"renames":0,"live_bytes":0,"installs":0})
        );
        return Ok(());
    }
    result?;
    exercise(case, root, owner, &fake)
}

fn self_check() -> Result<()> {
    let temp = windows_test_support::resolved_temp_dir("windows-file-tx-self-check");
    for case in ALL_CASES {
        let case_root = temp.path().join(case);
        run_with_fixture(case, &case_root, Fixture::in_process)
            .map_err(|err| format!("{case}: {err}"))?;
    }
    println!(
        "PASS check_windows_file_transaction --self-check ({} cases)",
        ALL_CASES.len()
    );
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let result = match args.as_slice() {
        [mode] if mode == "--self-check" => self_check(),
        [case, root, python, harness] => std::path::absolute(PathBuf::from(root))
            .map_err(Into::into)
            .and_then(|root| {
                run_with_fixture(&case.to_string_lossy(), &root, |r| {
                    Fixture::start(Path::new(python), Path::new(harness), r)
                })
            }),
        _ => Err("Usage: check_windows_file_transaction <case> <new-work-dir> <python> <fixture-harness>".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
