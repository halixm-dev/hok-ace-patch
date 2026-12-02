//! Compares `hokace_core::build_device_patch` against rust/harness/build_patch_tap.py.
//!
//!     cargo run --release -p hokace-core --example build_patch_replay -- <dir>
//!
//! Run from the repository root: the calls run at the tap's own paths, in the recorded order, in one
//! process (the ASTC encoder's first block sets a process-wide quirk). The in-place stager is the
//! runtime's, reached through rust/harness/stage_bridge.py (`HOK_PYTHON`, default
//! `.venv\Scripts\python.exe`); with `HOK_STAGER=rust` it is `unity_package_installer::RuntimeStager`,
//! the Rust port of the same stager.

use hokace_core::build_device_patch::{
    self as bdp, MetadataAsset, Options, StageFailure, StageRequest, Stager,
};
use hokace_core::catalog_supplement::Supplement;
use hokace_core::scan::{Package, PyError};
use hokace_core::unity_package_installer::RuntimeStager;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::{env, fs};

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn tree(folder: &Path) -> Value {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
        let Ok(items) = fs::read_dir(dir) else { return };
        for item in items {
            let path = item.unwrap().path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let name = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(name, hex(&Sha256::digest(fs::read(&path).unwrap())));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(folder, folder, &mut out);
    let mut rows: Vec<(String, String)> = out.into_iter().collect();
    rows.sort_by_key(|(name, _)| name.to_lowercase().replace('/', "\u{0}"));
    json!(
        rows.into_iter()
            .map(|(n, d)| json!([n, d]))
            .collect::<Vec<_>>()
    )
}

fn strip_timings(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(k, _)| !k.ends_with("seconds"))
                .map(|(k, v)| (k.clone(), strip_timings(v)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(strip_timings).collect()),
        other => other.clone(),
    }
}

/// The tap's `reset`: the output gone, the work folder down to its prime extracts.
fn reset(work: &Path, output: &Path) {
    let _ = fs::remove_dir_all(output);
    if let Ok(items) = fs::read_dir(work) {
        for item in items.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            if name == "prime" || name == "prime-index" {
                continue;
            }
            let path = item.path();
            if path.is_dir() {
                let _ = fs::remove_dir_all(&path);
            } else {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

/// The runtime's stager in a Python child process.
struct Bridge {
    _child: Child,
    input: ChildStdin,
    answers: BufReader<ChildStdout>,
}

impl Bridge {
    fn start() -> Self {
        let python =
            env::var("HOK_PYTHON").unwrap_or_else(|_| r".venv\Scripts\python.exe".to_owned());
        let mut child = Command::new(python)
            .arg(r"rust\harness\stage_bridge.py")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the stage bridge starts");
        let input = child.stdin.take().unwrap();
        let answers = BufReader::new(child.stdout.take().unwrap());
        Self {
            _child: child,
            input,
            answers,
        }
    }

    fn ask(&mut self, request: Value) -> Result<Value, StageFailure> {
        writeln!(self.input, "{request}").unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        self.answers.read_line(&mut line).unwrap();
        let answer: Value = serde_json::from_str(&line).expect("a bridge answer");
        if let Some(ok) = answer.get("ok") {
            return Ok(ok.clone());
        }
        let error = &answer["error"];
        Err(StageFailure {
            class: error["class"].as_str().unwrap().to_owned(),
            message: error["message"].as_str().unwrap().to_owned(),
            runtime_error: error["runtime"].as_bool().unwrap(),
            staging_hash: error["hash"]
                .as_str()
                .map(|h| u64::from_str_radix(h, 16).unwrap()),
        })
    }
}

impl Stager for Bridge {
    fn stage(&mut self, request: &StageRequest) -> Result<Value, StageFailure> {
        let hashes: Map<String, Value> = request
            .source_hashes
            .iter()
            .map(|(k, v)| (k.clone(), json!(v)))
            .collect();
        self.ask(json!({
            "op": "stage",
            "game": request.game.display().to_string(),
            "replacements": request.replacements.display().to_string(),
            "output": request.output.display().to_string(),
            "package_dir": request.package.package_dir.display().to_string(),
            "donations": request.global_donations,
            "source_hashes": hashes,
        }))
    }

    fn capacity_report(
        &mut self,
        package_dir: &Path,
        replacements: &Path,
    ) -> Result<Value, StageFailure> {
        self.ask(
            json!({"op": "capacity", "package_dir": package_dir.display().to_string(),
                        "replacements": replacements.display().to_string()}),
        )
    }
}

fn error_text(error: &PyError) -> Value {
    json!({"error": format!("{}: {}", error.class, error.message)})
}

fn main() {
    let dir = PathBuf::from(env::args().nth(1).expect("usage: build_patch_replay <dir>"));
    let supplement = Supplement::load(Path::new(r"resources\catalog_supplement")).unwrap();
    let calls = BufReader::new(fs::File::open(dir.join("calls.jsonl")).unwrap());
    let mut stager: Box<dyn Stager> = if env::var("HOK_STAGER").is_ok_and(|v| v == "rust") {
        Box::new(RuntimeStager)
    } else {
        Box::new(Bridge::start())
    };
    let mut by_fn: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let (mut total, mut failed) = (0, 0);
    // Diagnosis: `HOK_REPLAY_ONLY=<case>` runs that one build_patch case alone (the ASTC encoder's
    // process-wide quirk may then differ), and `HOK_REPLAY_DUMP=<dir>` writes each mismatching
    // call's want and have there.
    let only = env::var("HOK_REPLAY_ONLY").ok();
    let dump = env::var("HOK_REPLAY_DUMP").ok().map(PathBuf::from);
    for (line_number, line) in calls.lines().enumerate() {
        let record: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let function = record["fn"].as_str().unwrap();
        let a = &record["args"];
        if only
            .as_ref()
            .is_some_and(|case| function != "build_patch" || a["case"] != case.as_str())
        {
            continue;
        }
        let got = match function {
            "confirm_retry_proofs" => {
                json!({"ok": bdp::confirm_retry_proofs(a["observations"].as_array().unwrap())})
            }
            "metadata" => {
                let package = Package::open(Path::new(a["package"].as_str().unwrap())).unwrap();
                let assets: Vec<MetadataAsset> = a["assets"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|row| MetadataAsset {
                        file_hash: u64::from_str_radix(row[0].as_str().unwrap(), 16).unwrap(),
                        raw_len: row[1].as_u64().unwrap() as u32,
                        chunk_count: row[2].as_u64().unwrap() as u32,
                    })
                    .collect();
                match bdp::synthetic_metadata_builder(&package, &assets) {
                    Ok(reports) => {
                        let out: Map<String, Value> = reports
                            .into_iter()
                            .map(|(hash, m)| {
                                let chunks: Vec<Value> = m
                                    .chunks
                                    .iter()
                                    .map(|(id, hash1, flags)| {
                                        json!({"id": id, "hash1": format!("{hash1:016X}"), "header_flags": flags})
                                    })
                                    .collect();
                                (format!("{hash:016X}"), json!({"descriptor": hex(&m.descriptor), "chunks": chunks}))
                            })
                            .collect();
                        json!({"ok": out})
                    }
                    Err(error) => error_text(&error),
                }
            }
            "build_patch" => {
                let work = PathBuf::from(a["work"].as_str().unwrap());
                let output = PathBuf::from(a["output"].as_str().unwrap());
                reset(&work, &output);
                let options = Options {
                    fit_only_mode: a["fit_only_mode"].as_bool().unwrap(),
                    apk: a["apk"].as_str().map(PathBuf::from),
                    builder_dir: None,
                    cycle_assets: a["cycle_assets"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|h| u64::from_str_radix(h.as_str().unwrap(), 16).unwrap())
                        .collect(),
                    staging_metrics: true,
                    retry_proofs: Some(a["retry_proofs"].clone()).filter(|v| !v.is_null()),
                };
                let mut logs = Vec::new();
                let built = bdp::build_patch(
                    Path::new(a["game"].as_str().unwrap()),
                    Path::new(a["catalog"].as_str().unwrap()),
                    &work,
                    &output,
                    &options,
                    &supplement,
                    stager.as_mut(),
                    &mut |l| logs.push(l),
                );
                let (result, metrics) = match built {
                    Ok(built) => (
                        json!({"ok": built.summary}),
                        built.metrics.unwrap_or(json!({})),
                    ),
                    Err(error) => (error_text(&error), json!({})),
                };
                json!({"result": result, "log": logs, "metrics": strip_timings(&metrics), "files": tree(&output)})
            }
            other => panic!("unknown fn {other}"),
        };
        total += 1;
        let entry = by_fn.entry(function.to_owned()).or_default();
        entry.0 += 1;
        if got != record["result"] {
            failed += 1;
            entry.1 += 1;
            if let Some(dump) = &dump {
                fs::create_dir_all(dump).unwrap();
                fs::write(
                    dump.join(format!("{line_number}.want.json")),
                    record["result"].to_string(),
                )
                .unwrap();
                fs::write(
                    dump.join(format!("{line_number}.have.json")),
                    got.to_string(),
                )
                .unwrap();
            }
            if failed <= 6 {
                let show = |v: &Value| v.to_string().chars().take(1500).collect::<String>();
                println!(
                    "MISMATCH {function} {}\n  want {}\n  have {}",
                    show(a),
                    show(&record["result"]),
                    show(&got)
                );
                if function == "build_patch" {
                    for key in ["result", "log", "metrics", "files"] {
                        if got[key] != record["result"][key] {
                            println!("  differs: {key}");
                        }
                    }
                    let (w, h) = (&record["result"]["log"], &got["log"]);
                    if w != h {
                        for (i, (x, y)) in w
                            .as_array()
                            .unwrap()
                            .iter()
                            .zip(h.as_array().unwrap())
                            .enumerate()
                        {
                            if x != y {
                                println!("  log line {i}:\n    want {x}\n    have {y}");
                                break;
                            }
                        }
                    }
                }
            }
        }
        println!("{function} {} done", a.get("case").unwrap_or(&Value::Null));
    }
    for (function, (count, bad)) in &by_fn {
        println!("{function}: {count} calls, {bad} mismatches");
    }
    println!("{total} calls, {failed} mismatches");
    if failed > 0 {
        std::process::exit(1);
    }
}
