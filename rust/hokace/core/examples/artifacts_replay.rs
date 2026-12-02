//! Compares `hokace_core::run_artifacts` and `patch_summary` against rust/harness/artifacts_tap.py.
//!
//!     cargo run --release -p hokace-core --example artifacts_replay -- <dir>
//!
//! Scripts run in the folder the tap recorded, so paths in error texts agree.

use hokace_core::patch_summary as ps;
use hokace_core::run_artifacts as ra;
use hokace_core::scan::PyError;
use serde_json::{Value, json};
use std::collections::BTreeMap;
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

fn strings(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .map(|items| items.iter().map(|v| v.as_str().unwrap()).collect())
        .unwrap_or_default()
}

fn step(root: &Path, s: &Value) -> Result<Value, PyError> {
    let path = |key: &str| root.join(s[key].as_str().unwrap_or(""));
    match s["op"].as_str().unwrap() {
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
        "rmdir" => {
            fs::remove_dir_all(path("path")).unwrap();
            Ok(Value::Null)
        }
        "link" => {
            fs::hard_link(path("source"), path("path")).unwrap();
            Ok(Value::Null)
        }
        "tree" => ra::tree_manifest(&path("path"), &strings(&s["exclude"])),
        "verify_manifest" => {
            ra::verify_manifest(root, &s["manifest"], &strings(&s["exclude"])).map(|()| Value::Null)
        }
        "file_identity" => ra::file_identity(&path("path")),
        "publish" => {
            let target = s
                .get("failpoint")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let mut kill = |name: &str| {
                if target.as_deref() == Some(name) {
                    Err(PyError::new("InterruptedError", name))
                } else {
                    Ok(())
                }
            };
            ra::publish_receipt(
                root,
                &s["identity"],
                s["run_id"].as_str().unwrap(),
                s["stage"].as_str().unwrap(),
                s.get("references"),
                s.get("expected"),
                Some(&mut kill),
            )
        }
        "verify" => ra::verify_receipt(
            root,
            s.get("identity"),
            s.get("input_key").and_then(Value::as_str),
            s.get("stage").and_then(Value::as_str),
        ),
        "rewrite" => {
            let receipt = root.join(ra::RECEIPT_NAME);
            let mut record: Value = serde_json::from_slice(&fs::read(&receipt).unwrap()).unwrap();
            let field = s["field"].as_str().unwrap();
            if s["value"] == "<delete>" {
                record.as_object_mut().unwrap().shift_remove(field);
            } else {
                record[field] = s["value"].clone();
            }
            fs::write(&receipt, ra::canonical_bytes(&record).unwrap()).unwrap();
            Ok(Value::Null)
        }
        "clean_temps" => {
            for item in fs::read_dir(root).unwrap() {
                let name = item.unwrap().file_name().to_string_lossy().into_owned();
                if name.starts_with(&format!(".{}.", ra::RECEIPT_NAME)) && name.ends_with(".tmp") {
                    fs::remove_file(root.join(name)).unwrap();
                }
            }
            Ok(Value::Null)
        }
        "create_attempt" => {
            let made = ra::create_attempt(
                root,
                s["run_id"].as_str().unwrap(),
                s["stage"].as_str().unwrap(),
            )?;
            let owner = fs::read_to_string(made.join("attempt-owner.json")).unwrap();
            let name = made.file_name().unwrap().to_string_lossy().len();
            fs::remove_dir_all(&made).unwrap();
            Ok(json!([name, owner]))
        }
        other => panic!("unknown op {other}"),
    }
}

fn script(a: &Value) -> Value {
    let root = PathBuf::from(a["root"].as_str().unwrap());
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let out: Vec<Value> = a["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| result(step(&root, s)))
        .collect();
    let _ = fs::remove_dir_all(&root);
    json!({"ok": out})
}

fn record_case(a: &Value) -> Value {
    let folder = env::temp_dir()
        .join("hokace-wave4-artifacts")
        .join("records");
    let path = folder.join("record.json");
    match a["case"].as_str().unwrap() {
        "missing" | "directory" | "hard-link" => {
            let target = PathBuf::from(a["path"].as_str().unwrap());
            if a["case"] == "hard-link" {
                fs::create_dir_all(target.parent().unwrap()).unwrap();
                fs::write(&target, b"{\"a\": 1}").unwrap();
                let alias = target.with_file_name("alias.json");
                let _ = fs::remove_file(&alias);
                fs::hard_link(&target, &alias).unwrap();
                let got = result(ra::read_record(&target));
                fs::remove_file(alias).unwrap();
                fs::remove_file(&target).unwrap();
                return got;
            }
            if a["case"] == "directory" {
                fs::create_dir_all(&target).unwrap();
            }
            return result(ra::read_record(&target));
        }
        _ => {}
    }
    fs::create_dir_all(&folder).unwrap();
    let data = match a["bytes"].as_str() {
        Some(hex) => unhex(hex),
        None => {
            let size = a["size"].as_u64().unwrap() as usize;
            if a["case"] == "oversize" {
                vec![b' '; size]
            } else {
                let mut data = b"{}".to_vec();
                data.resize(size, b' ');
                data
            }
        }
    };
    fs::write(&path, data).unwrap();
    result(ra::read_record(&path))
}

fn fields(a: &Value) -> ra::Inputs {
    let f = &a["fields"];
    ra::Inputs {
        target: f["target"].clone(),
        request: f["request"].clone(),
        game: f["game"].clone(),
        apks: f["apks"].clone(),
        delta: f["delta"].clone(),
        translation: f["translation"].clone(),
        producer: f["producer"].clone(),
    }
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
            "canonical" => result(ra::canonical_bytes(&a["value"]).and_then(|bytes| {
                Ok(json!([
                    String::from_utf8(bytes).unwrap(),
                    ra::identity_key(&a["value"])?
                ]))
            })),
            "relative_path" => result(ra::relative_path(&a["name"]).map(|s| json!(s))),
            "validate_manifest" => {
                result(ra::validate_manifest(&a["manifest"]).map(|()| json!(true)))
            }
            "check_input" => result(
                ra::check_input(&a["identity"])
                    .and_then(|()| ra::identity_key(&a["identity"]))
                    .map(|k| json!(k)),
            ),
            "make_input_identity" => result(ra::make_input_identity(fields(a))),
            "installed_state_key" => result(
                ra::installed_state_key(&a["identity"], &a["files"], &a["installed"], &a["delta"])
                    .map(|k| json!(k)),
            ),
            "read_record" => record_case(a),
            "script" => script(a),
            "count" => {
                let summary = &a["summary"];
                json!({
                    "translated": result(ps::count_translated(summary).map(|(t, i)| json!([t, i]))),
                    "graphics": {"ok": ps::count_untranslated_graphics(summary)},
                    "text": {"ok": ps::count_untranslated_text(summary)},
                })
            }
            other => panic!("unknown fn {other}"),
        };
        total += 1;
        let entry = by_fn.entry(function.to_owned()).or_default();
        entry.0 += 1;
        if got != want {
            failed += 1;
            entry.1 += 1;
            if failed <= 8 {
                let (w, h) = (want.to_string(), got.to_string());
                let at = w
                    .bytes()
                    .zip(h.bytes())
                    .position(|(x, y)| x != y)
                    .unwrap_or(0);
                let from = at.saturating_sub(150);
                println!(
                    "MISMATCH {function} {}\n  want …{}\n  have …{}",
                    a.get("name").or(a.get("case")).unwrap_or(&Value::Null),
                    w.get(from..(at + 250).min(w.len())).unwrap_or(""),
                    h.get(from..(at + 250).min(h.len())).unwrap_or("")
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
