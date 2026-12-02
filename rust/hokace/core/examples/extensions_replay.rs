//! Compares `hokace_core::device_extensions` against rust/harness/extensions_tap.py.
//!
//!     cargo run --release -p hokace-core --example extensions_replay -- <dir> <scratch>

use hokace_core::catalog;
use hokace_core::device_extensions as de;
use hokace_core::qts_relocate;
use hokace_core::scan::{self, Package, PyError};
use indexmap::IndexMap;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::{env, fs};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn payload(seed: u64, length: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(length + 32);
    let mut i = 0;
    while out.len() < length {
        out.extend(Sha256::digest(format!("{seed}:{i}").as_bytes()));
        i += 1;
    }
    out.truncate(length);
    out
}

fn edited(raw: Vec<u8>, edit: &str) -> Vec<u8> {
    let (kind, amount) = edit.split_once(':').unwrap_or((edit, "0"));
    let amount: usize = amount.parse().unwrap();
    match kind {
        "same" => raw,
        "append" => {
            let extra = payload(raw.len() as u64, amount);
            let mut raw = raw;
            raw.extend(extra);
            raw
        }
        "cut" => raw[..raw.len().saturating_sub(amount)].to_vec(),
        "empty" => Vec::new(),
        other => panic!("unknown edit {other}"),
    }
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
    // Python sorts the paths themselves; compare in that order (case-blind on Windows).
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
        fs::copy(item.path(), to.join(item.file_name())).unwrap();
    }
}

fn u(v: &Value) -> u64 {
    v.as_u64().unwrap()
}

fn write_case(a: &Value, scratch: &Path) -> Value {
    let folder = PathBuf::from(a["package"].as_str().unwrap());
    let package = Package::open(&folder).unwrap();
    let slots = scan::build_slot_map(&package, &mut Vec::new()).unwrap();
    let target = scratch.join("write").join(folder.file_name().unwrap());
    copy_dir(&folder, &target);
    let mut jobs: IndexMap<u64, Vec<u8>> = IndexMap::new();
    for spec in a["jobs"].as_array().unwrap() {
        let hash = u(&spec["hash"]);
        let raw = if package.entries.contains_key(&hash) {
            qts_relocate::read_raw(&package, &slots, hash)
                .unwrap()
                .unwrap_or_default()
        } else {
            b"x".to_vec()
        };
        jobs.insert(hash, edited(raw, spec["edit"].as_str().unwrap()));
    }
    let jobs: Vec<(u64, Vec<u8>)> = jobs.into_iter().collect();
    let got = result(de::write_assets(&target, &jobs).map(|(w, r)| json!([w, r])));
    let files = tree(&target);
    fs::remove_dir_all(&target).unwrap();
    json!({"result": got, "files": files})
}

fn exclude_case(a: &Value, scratch: &Path) -> Value {
    let package = Package::open(Path::new(a["package"].as_str().unwrap())).unwrap();
    let out = scratch.join("exclude");
    let _ = fs::remove_dir_all(&out);
    let mut logs = Vec::new();
    let got = de::exclude_extra_chunks(
        &package,
        Path::new(a["replacements"].as_str().unwrap()),
        &out,
        &mut |line| logs.push(line),
    );
    // Python records the folder as the work path it was given.
    let got = result(got.map(|(target, excluded)| json!([target.display().to_string(), excluded])));
    json!({"result": got, "log": logs, "files": tree(&out)})
}

fn relocate_case(a: &Value, scratch: &Path) -> Value {
    let package = Package::open(Path::new(a["package"].as_str().unwrap())).unwrap();
    let output = scratch.join("relocate");
    let _ = fs::remove_dir_all(&output);
    let dropped: Vec<(u64, PathBuf)> = a["dropped"]
        .as_array()
        .unwrap()
        .iter()
        .map(|pair| (u(&pair[0]), PathBuf::from(pair[1].as_str().unwrap())))
        .collect();
    let mut logs = Vec::new();
    let got = result(
        de::relocate_text(&package, &output, &dropped, &mut |line| logs.push(line))
            .map(|(w, r)| json!([w, r])),
    );
    let files = tree(&output);
    let _ = fs::remove_dir_all(&output);
    json!({"result": got, "log": logs, "files": files})
}

/// extensions_tap.resize: a staged package 1 whose card dictionaries name another chunk size.
fn resize(game: &Path, output: &Path) {
    let source = game
        .join("WXQ_Data")
        .join("Package")
        .join("builtin")
        .join("1");
    let target = output.join("1");
    copy_dir(&source, &target);
    let package = Package::open(&target).unwrap();
    let mut index = fs::read(&package.index_path).unwrap();
    for (hash, _) in de::NATIVE_CHUNK_KEYS {
        if let Some(entry) = package.entries.get(&hash) {
            let at = (entry.entry_offset + u64::from(entry.head_size) + 24) as usize;
            index[at..at + 4].copy_from_slice(&0x80000u32.to_le_bytes());
        }
    }
    fs::write(&package.index_path, index).unwrap();
}

fn repair_case(a: &Value, scratch: &Path, catalog: &catalog::CatalogData) -> Value {
    let output = scratch.join("repair");
    if a["case"] != "staged" {
        let _ = fs::remove_dir_all(&output);
        fs::create_dir_all(&output).unwrap();
    }
    let skip: HashSet<String> = a["skip"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_owned())
        .collect();
    if a["case"] == "resized" {
        resize(Path::new(a["game"].as_str().unwrap()), &output);
    }
    let mut logs = Vec::new();
    let got = result(
        de::repair_card_dictionaries(
            Path::new(a["game"].as_str().unwrap()),
            catalog,
            &output,
            &mut |line| logs.push(line),
            &skip,
        )
        .map(|(r, s)| json!([r, s])),
    );
    json!({"result": got, "log": logs, "files": tree(&output)})
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let dir = PathBuf::from(&args[1]);
    let scratch = PathBuf::from(&args[2]);
    fs::create_dir_all(&scratch).unwrap();
    let catalog = catalog::load_catalog(&repo().join("resources").join("catalog")).unwrap();
    let calls = BufReader::new(fs::File::open(dir.join("calls.jsonl")).unwrap());
    let mut by_fn: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let (mut total, mut failed) = (0, 0);
    for line in calls.lines() {
        let call: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let function = call["fn"].as_str().unwrap();
        let a = &call["args"];
        let mut want = call["result"].clone();
        let got = match function {
            "write_assets" => write_case(a, &scratch),
            "exclude_extra_chunks" => {
                // The recorded folder is the tap's own scratch; compare its tail.
                if let Some(ok) = want["result"]["ok"].as_array_mut() {
                    ok[0] = json!("<work>");
                }
                let mut got = exclude_case(a, &scratch);
                if let Some(ok) = got["result"]["ok"].as_array_mut() {
                    ok[0] = json!("<work>");
                }
                got
            }
            "relocate_text" => relocate_case(a, &scratch),
            "repair_card_dictionaries" => repair_case(a, &scratch, &catalog),
            other => panic!("unknown fn {other}"),
        };
        total += 1;
        let entry = by_fn.entry(function.to_owned()).or_default();
        entry.0 += 1;
        if got != want {
            failed += 1;
            entry.1 += 1;
            if failed <= 5 {
                let (w, h) = (want.to_string(), got.to_string());
                let at = w
                    .bytes()
                    .zip(h.bytes())
                    .position(|(x, y)| x != y)
                    .unwrap_or(0);
                let from = at.saturating_sub(150);
                println!(
                    "MISMATCH {function} {}\n  want …{}\n  have …{}",
                    a.get("package").or(a.get("game")).unwrap_or(&Value::Null),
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
