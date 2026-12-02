//! Compares `hokace_core::unity_package_installer` against rust/harness/stage_tap.py.
//!
//!     cargo run --release -p hokace-core --example stage_replay -- <dir>
//!
//! The calls run at the tap's own paths, in the recorded order, over the replacement folders the
//! tap kept under `<dir>/inputs/`.

use hokace_core::scan::Package;
use hokace_core::unity_package_installer as upi;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::{env, fs};

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `extensions_tap.tree`: `sorted(folder.rglob("*"))` files, relative, with their SHA-256.
fn tree(folder: &Path) -> Value {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(Vec<String>, String)>) {
        let Ok(items) = fs::read_dir(dir) else { return };
        for item in items {
            let path = item.unwrap().path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let parts = path
                    .strip_prefix(root)
                    .unwrap()
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                out.push((parts, hex(&Sha256::digest(fs::read(&path).unwrap()))));
            }
        }
    }
    let mut rows = Vec::new();
    walk(folder, folder, &mut rows);
    rows.sort_by_key(|(parts, _)| parts.iter().map(|p| p.to_lowercase()).collect::<Vec<_>>());
    json!(
        rows.into_iter()
            .map(|(p, d)| json!([p.join("/"), d]))
            .collect::<Vec<_>>()
    )
}

fn failure(class: &str, message: &str, hash: Option<u64>) -> Value {
    json!({"error": {"class": class, "message": message, "runtime": class == "RuntimeError",
                     "hash": hash.map(|h| format!("{h:016X}"))}})
}

fn main() {
    let dir = PathBuf::from(env::args().nth(1).expect("usage: stage_replay <dir>"));
    let calls = BufReader::new(fs::File::open(dir.join("calls.jsonl")).unwrap());
    let mut by_fn: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let (mut total, mut failed) = (0, 0);
    for (line_number, line) in calls.lines().enumerate() {
        let record: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let function = record["fn"].as_str().unwrap();
        let a = &record["args"];
        let package_dir = PathBuf::from(a["package"].as_str().unwrap());
        let replacements = PathBuf::from(a["replacements"].as_str().unwrap());
        let got = match function {
            "capacity" => match upi::capacity_report(&package_dir, &replacements) {
                Ok(report) => json!({"ok": report}),
                Err(error) => failure(error.class, &error.message, None),
            },
            "stage" => {
                let stage_root = PathBuf::from(a["stage_root"].as_str().unwrap());
                let _ = fs::remove_dir_all(&stage_root);
                let package = Package::open(&package_dir).unwrap();
                let donations = a["donations"].as_bool().unwrap();
                let mut got = match upi::stage_unity_package(
                    &stage_root,
                    &replacements,
                    &package,
                    donations,
                    None,
                ) {
                    Ok(report) => json!({"ok": report}),
                    Err(error) => failure(&error.class, &error.message, error.staging_hash),
                };
                got["files"] = tree(&stage_root);
                let _ = fs::remove_dir_all(&stage_root);
                got
            }
            other => panic!("unknown fn {other}"),
        };
        total += 1;
        let entry = by_fn.entry(function.to_owned()).or_default();
        entry.0 += 1;
        if got != record["result"] {
            failed += 1;
            entry.1 += 1;
            if failed <= 8 {
                let show = |v: &Value| v.to_string().chars().take(1200).collect::<String>();
                println!(
                    "MISMATCH line {line_number} {function} {}\n  want {}\n  have {}",
                    show(a),
                    show(&record["result"]),
                    show(&got)
                );
                if let (Some(w), Some(h)) = (record["result"].as_object(), got.as_object()) {
                    for (key, value) in w {
                        if h.get(key) != Some(value) {
                            println!("  differs: {key}");
                        }
                    }
                }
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
