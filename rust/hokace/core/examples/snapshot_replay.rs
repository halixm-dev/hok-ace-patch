//! Compares `hokace_core::mobile_snapshot` against rust/harness/snapshot_tap.py.
//!
//!     cargo run --release -p hokace-core --example snapshot_replay -- <dir>
//!
//! Extracts and scripts run at the paths the tap recorded, so paths in error texts agree; the tap's
//! `<work>/tars` must still be there.

use hokace_core::mobile_snapshot as ms;
use hokace_core::scan::PyError;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::{env, fs};

fn result(r: Result<Value, PyError>) -> Value {
    match r {
        Ok(value) => json!({"ok": value}),
        Err(error) => json!({"error": format!("{}: {}", error.class, error.message)}),
    }
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

fn walk(root: &Path, at: &Path, out: &mut Vec<String>) {
    for entry in fs::read_dir(at).unwrap() {
        let path = entry.unwrap().path();
        let name = path
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if path.is_dir() {
            out.push(format!("{name}/"));
            walk(root, &path, out);
        } else {
            out.push(format!("{name} {}", fs::metadata(&path).unwrap().len()));
        }
    }
}

fn listing(path: &Path) -> Value {
    if !path.exists() {
        return Value::Null;
    }
    let mut out = Vec::new();
    walk(path, path, &mut out);
    out.sort();
    json!(out)
}

fn hashes(value: &Value) -> HashSet<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect()
}

fn extract(a: &Value) -> Value {
    let tar = PathBuf::from(a["tar"].as_str().unwrap());
    let dest = PathBuf::from(a["dest"].as_str().unwrap());
    if a.get("keep").is_none() {
        let _ = fs::remove_dir_all(&dest);
    } else {
        fs::create_dir_all(&dest).unwrap();
    }
    // A negative or oversized budget is refused before use; u64 carries every recorded value but -1.
    let maximum = a["maximum"].as_u64().unwrap_or(0);
    let got = if a["mode"] == "path" {
        result(ms::extract_snapshot_file(&tar, &dest, maximum))
    } else {
        let file = fs::File::open(&tar).unwrap();
        result(ms::extract_snapshot_stream(file, &dest, maximum))
    };
    let manifest = dest.join("manifest.json");
    let raw = if manifest.exists() {
        json!(hex(&fs::read(&manifest).unwrap()))
    } else {
        Value::Null
    };
    let out = json!({"result": got, "after": listing(&dest), "manifest": raw});
    if a.get("keep").is_none() {
        let _ = fs::remove_dir_all(&dest);
    }
    out
}

fn step(root: &Path, tars: &Path, s: &Value) -> Result<Value, PyError> {
    let path = |key: &str| root.join(s[key].as_str().unwrap_or(""));
    match s["op"].as_str().unwrap() {
        "extract" => ms::extract_snapshot_file(
            &tars.join(s["tar"].as_str().unwrap()),
            &path("path"),
            ms::MAX_BYTES,
        ),
        "verify" => ms::verify_snapshot(&path("path")),
        "read_manifest" => ms::read_manifest(&path("path")),
        "files_at" => ms::verify_snapshot(&path("path"))
            .map(|m| json!(ms::package_files_at(&m, &hashes(&s["hashes"])))),
        "write" => {
            let target = path("path");
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::write(&target, unhex(s["hex"].as_str().unwrap())).unwrap();
            Ok(Value::Null)
        }
        "unlink" => {
            fs::remove_file(path("path")).unwrap();
            Ok(Value::Null)
        }
        "mkdir" => {
            fs::create_dir_all(path("path")).unwrap();
            Ok(Value::Null)
        }
        "checkpoint" => ms::checkpoint_snapshot(
            &path("path"),
            &s["identity"],
            s["run_id"].as_str().unwrap(),
            s["publish"].as_bool().unwrap_or(false),
        )
        .map(|(receipt, manifest)| json!([receipt, manifest])),
        other => panic!("unknown op {other}"),
    }
}

fn script(a: &Value) -> Value {
    let root = PathBuf::from(a["root"].as_str().unwrap());
    let tars = PathBuf::from(a["tars"].as_str().unwrap());
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let out: Vec<Value> = a["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| result(step(&root, &tars, s)))
        .collect();
    let _ = fs::remove_dir_all(&root);
    json!({"ok": out})
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let dir = PathBuf::from(&args[1]);
    let calls = BufReader::new(fs::File::open(dir.join("calls.jsonl")).unwrap());
    let mut by_fn: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let (mut total, mut failed) = (0, 0);
    for line in calls.lines() {
        let call: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let function = call["fn"].as_str().unwrap();
        let a = &call["args"];
        let want = call["result"].clone();
        let got = match function {
            "validate_path" => result(
                ms::validate_path(
                    a["name"].as_str().unwrap(),
                    a["directory"].as_bool().unwrap(),
                )
                .map(|()| Value::Null),
            ),
            "package_files_at" => {
                json!({"ok": ms::package_files_at(&a["manifest"], &hashes(&a["hashes"]))})
            }
            "extract" => extract(a),
            "script" => script(a),
            other => panic!("unknown fn {other}"),
        };
        total += 1;
        let entry = by_fn.entry(function.to_owned()).or_default();
        entry.0 += 1;
        if got != want {
            failed += 1;
            entry.1 += 1;
            if failed <= 10 {
                let (w, h) = (want.to_string(), got.to_string());
                let at = w
                    .bytes()
                    .zip(h.bytes())
                    .position(|(x, y)| x != y)
                    .unwrap_or(0);
                let from = at.saturating_sub(120);
                println!(
                    "MISMATCH {function} {} {}\n  want …{}\n  have …{}",
                    a.get("name").unwrap_or(&Value::Null),
                    a.get("mode").unwrap_or(&Value::Null),
                    w.get(from..(at + 200).min(w.len())).unwrap_or(""),
                    h.get(from..(at + 200).min(h.len())).unwrap_or("")
                );
            }
        }
    }
    for (function, (count, bad)) in &by_fn {
        println!("{function}: {count} calls, {bad} mismatches");
    }
    println!("{total} calls, {failed} mismatches");
    if failed > 0 {
        std::process::exit(1);
    }
}
