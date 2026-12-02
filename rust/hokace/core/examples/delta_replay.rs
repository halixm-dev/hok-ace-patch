//! Compares `hokace_core::pristine_delta` against rust/harness/delta_tap.py.
//!
//! Run from the repository root (the tap records some paths relative to it):
//!
//!     cargo run --release --manifest-path rust/hokace/Cargo.toml -p hokace-core --example delta_replay -- <dir> <scratch>

use hokace_core::pristine_delta as pd;
use hokace_core::scan::{Package, PyError};
use indexmap::IndexMap;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::{env, fs};

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn result(r: Result<Value, PyError>) -> Value {
    match r {
        Ok(value) => json!({"ok": value}),
        Err(error) => json!({"error": format!("{}: {}", error.class, error.message)}),
    }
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

fn copy_dir(from: &Path, to: &Path) {
    let _ = fs::remove_dir_all(to);
    fs::create_dir_all(to).unwrap();
    for item in fs::read_dir(from).unwrap() {
        let item = item.unwrap();
        if item.path().is_dir() {
            copy_dir(&item.path(), &to.join(item.file_name()));
        } else {
            fs::copy(item.path(), to.join(item.file_name())).unwrap();
        }
    }
}

fn junk(path: &Path) {
    let mut file = fs::OpenOptions::new().append(true).open(path).unwrap();
    file.write_all(&[0xa5; 100]).unwrap();
}

fn digest(delta: &pd::Delta) -> Value {
    let data = pd::encode(delta);
    json!({"sha256": hex(&Sha256::digest(&data)), "bytes": data.len()})
}

fn sorted(set: HashSet<String>) -> Vec<String> {
    let mut out: Vec<String> = set.into_iter().collect();
    out.sort();
    out
}

fn make_case(a: &Value) -> Value {
    let got = pd::make(
        Path::new(a["pristine"].as_str().unwrap()),
        Path::new(a["staged"].as_str().unwrap()),
        Some(a["info"].clone()),
        a["fingerprint"].as_bool().unwrap(),
    )
    .map(|delta| {
        let data = pd::encode(&delta);
        let end = data[pd::MAGIC.len()..]
            .iter()
            .position(|&b| b == b'\n')
            .unwrap()
            + pd::MAGIC.len();
        json!({
            "sha256": hex(&Sha256::digest(&data)),
            "bytes": data.len(),
            "header": String::from_utf8(data[pd::MAGIC.len()..end].to_vec()).unwrap(),
            "staged_hashes": sorted(delta.staged_hashes()),
            "range_bytes": delta.range_bytes(),
            "kept_body_bytes": delta.kept_body_bytes(),
        })
    });
    result(got)
}

fn map(items: &IndexMap<String, String>) -> Value {
    Value::Object(items.iter().map(|(k, v)| (k.clone(), json!(v))).collect())
}

fn report_value(report: &pd::RebuildReport) -> Value {
    let unmatched: serde_json::Map<String, Value> = report
        .unmatched
        .iter()
        .map(|(k, v)| (k.clone(), json!(v)))
        .collect();
    json!({"rebuilt": report.rebuilt, "pristine": report.pristine, "unmatched": unmatched})
}

fn rebuild_case(a: &Value, scratch: &Path) -> Value {
    let layer = scratch.join("case-layer");
    copy_dir(Path::new(a["source"].as_str().unwrap()), &layer);
    let in_place = a["in_place"].as_bool().unwrap();
    let out = if in_place {
        layer.clone()
    } else {
        scratch.join("case-out")
    };
    if !in_place {
        let _ = fs::remove_dir_all(&out);
        fs::create_dir_all(&out).unwrap();
    }
    let main = pd::read(Path::new(a["delta"].as_str().unwrap())).unwrap();
    let extra = a["fallback"]
        .as_str()
        .map(|p| pd::read(Path::new(p)).unwrap());
    let mut logs = Vec::new();
    let report = pd::rebuild(&layer, &main, &out, extra.as_ref(), &mut |line| {
        logs.push(line)
    });
    let got = result(report.as_ref().map(report_value).map_err(Clone::clone));
    let files = tree(&out);
    let accept = match (&report, in_place) {
        (Ok(report), false) => result(
            pd::accept_replaced(&layer, &main, report, extra.as_ref()).map(
                |(accepted, restorable, refused)| {
                    json!([accepted, map(&restorable), map(&refused)])
                },
            ),
        ),
        _ => Value::Null,
    };
    json!({"result": got, "log": logs, "files": files, "accept": accept})
}

fn restore_case(a: &Value, scratch: &Path) -> Value {
    let package = a["package"].as_str().unwrap();
    let target = scratch.join("restore").join(package);
    let _ = fs::remove_dir_all(target.parent().unwrap());
    copy_dir(Path::new(a["source"].as_str().unwrap()), &target);
    let main = pd::read(Path::new(a["delta"].as_str().unwrap())).unwrap();
    let assets = main.assets.clone().unwrap_or_default();
    let mut recorded = assets.get(package).cloned().unwrap_or_default();
    match a["prep"].as_str() {
        Some("junk") => junk(&target.join(format!("{package}_0.db"))),
        Some("token") => {
            let pkg = Package::open(&target).unwrap();
            let mut index = fs::read(&pkg.index_path).unwrap();
            let first = recorded
                .iter()
                .find(|(_, (before, _))| !before.is_null())
                .unwrap()
                .0;
            let entry = &pkg.entries[&u64::from_str_radix(first, 16).unwrap()];
            index[entry.entry_offset as usize + 60] ^= 0xff;
            fs::write(&pkg.index_path, index).unwrap();
        }
        _ => {}
    }
    if a["only_modified"].as_bool().unwrap() {
        recorded.retain(|_, (before, _)| !before.is_null());
    }
    let empty = IndexMap::new();
    let bodies = main
        .bodies
        .as_ref()
        .and_then(|b| b.get(package))
        .unwrap_or(&empty);
    let got = result(pd::restore_assets(&target, &recorded, bodies).map(|names| json!(names)));
    let files = tree(&target);
    let _ = fs::remove_dir_all(scratch.join("restore"));
    json!({"result": got, "files": files})
}

fn report_of(value: &Value) -> Option<pd::RebuildReport> {
    if value.is_null() {
        return None;
    }
    let list = |key: &str| -> Vec<String> {
        value[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect()
    };
    let unmatched = value["unmatched"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| {
            let state = match v.as_str().unwrap() {
                "changed" => pd::CHANGED,
                "missing" => pd::MISSING,
                other => panic!("{other}"),
            };
            (k.clone(), state)
        })
        .collect();
    Some(pd::RebuildReport {
        rebuilt: list("rebuilt"),
        pristine: list("pristine"),
        unmatched,
    })
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect()
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let dir = PathBuf::from(&args[1]);
    let scratch = PathBuf::from(&args[2]);
    fs::create_dir_all(&scratch).unwrap();
    let calls = BufReader::new(fs::File::open(dir.join("calls.jsonl")).unwrap());
    let mut by_fn: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let (mut total, mut failed) = (0, 0);
    let hashes_path = scratch.join("hashes").join(pd::STAGED_HASHES_NAME);
    let _ = fs::remove_dir_all(hashes_path.parent().unwrap());
    let mut pending_writes: Vec<(String, Value)> = Vec::new();
    for line in calls.lines() {
        let call: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let function = call["fn"].as_str().unwrap();
        let a = &call["args"];
        let want = call["result"].clone();
        let got = match function {
            "make" => make_case(a),
            "decode" => {
                result(pd::read(Path::new(a["path"].as_str().unwrap())).map(|d| digest(&d)))
            }
            "rebuild" => rebuild_case(a, &scratch),
            "restore_assets" => restore_case(a, &scratch),
            "text_not_pristine" => result(pd::text_not_pristine(&a["summary"]).map(|r| json!(r))),
            "layer_verdict" => {
                let refused: Option<IndexMap<String, String>> = a["refused"].as_object().map(|m| {
                    m.iter()
                        .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()))
                        .collect()
                });
                let report = report_of(&a["report"]);
                let verdict = pd::layer_verdict(
                    &strings(&a["translated"]),
                    report.as_ref(),
                    refused.as_ref(),
                );
                json!({"ok": [verdict.kind.value(), verdict.names]})
            }
            "files_at" => {
                let hashes = match a["delta"].as_str() {
                    Some(path) => pd::read(Path::new(path)).unwrap().staged_hashes(),
                    None => HashSet::new(),
                };
                result(
                    pd::files_at(Path::new(a["layer"].as_str().unwrap()), &hashes)
                        .map(|n| json!(n)),
                )
            }
            "staged_hashes" => {
                // The tap wrote raw files between its recorded steps; replay those first.
                for (_, bytes) in pending_writes.drain(..) {
                    fs::write(&hashes_path, bytes.as_str().unwrap()).unwrap();
                }
                if a["kind"] == "record" {
                    pd::record_staged_hashes(&hashes_path, strings(&a["value"])).unwrap();
                }
                let file = fs::read(&hashes_path).ok().map(|b| hex(&b));
                json!({"ok": sorted(pd::load_staged_hashes(&hashes_path)), "file": file})
            }
            other => panic!("unknown fn {other}"),
        };
        // The raw writes between staged_hashes steps: the tap's fixed sequence.
        if function == "staged_hashes" {
            let step = by_fn.get("staged_hashes").map_or(0, |e| e.0) + 1;
            let next = match step {
                4 => Some("{bad"),
                5 => Some("{\"sha256\": \"ab\"}"),
                6 => Some("{\"x\": 1}"),
                _ => None,
            };
            if let Some(text) = next {
                pending_writes.push((String::new(), json!(text)));
            }
        }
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
                    a.get("name").unwrap_or(&Value::Null),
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
