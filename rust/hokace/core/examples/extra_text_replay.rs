//! Compares `hokace_core::extra_text` against rust/harness/extra_text_tap.py.
//!
//!     cargo run --release -p hokace-core --example extra_text_replay -- <dir> <scratch>
//!
//! The tap's `<work>/scripts` copies must remain.

use hokace_core::catalog::{self, CatalogData};
use hokace_core::extra_text as et;
use hokace_core::languages;
use hokace_core::scan::{Package, PyError};
use indexmap::IndexMap;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::{env, fs};

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn digest(value: Option<&[u8]>) -> Value {
    match value {
        None => Value::Null,
        Some(bytes) => json!({"sha256": hex(&Sha256::digest(bytes)), "len": bytes.len()}),
    }
}

fn result(r: Result<Value, PyError>) -> Value {
    match r {
        Ok(value) => json!({"ok": value}),
        Err(error) => json!({"error": format!("{}: {}", error.class, error.message)}),
    }
}

fn jobs(map: IndexMap<u64, Vec<u8>>) -> Value {
    json!(
        map.iter()
            .map(|(h, r)| json!([format!("{h:016X}"), digest(Some(r))]))
            .collect::<Vec<_>>()
    )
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

fn hashes(value: &Value) -> Vec<u64> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|h| u64::from_str_radix(h.as_str().unwrap(), 16).unwrap())
        .collect()
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let dir = PathBuf::from(&args[1]);
    let output = PathBuf::from(&args[2]).join("extend-out");
    let calls = BufReader::new(fs::File::open(dir.join("calls.jsonl")).unwrap());
    let mut catalogs: HashMap<String, CatalogData> = HashMap::new();
    let mut packages: HashMap<String, Package> = HashMap::new();
    let mut by_fn: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let (mut total, mut failed) = (0, 0);
    for line in calls.lines() {
        let record: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let function = record["fn"].as_str().unwrap();
        let a = &record["args"];
        if let Some(c) = a.get("catalog").and_then(Value::as_str) {
            catalogs
                .entry(c.to_owned())
                .or_insert_with(|| catalog::load_catalog(Path::new(c)).unwrap());
        }
        let catalog = a
            .get("catalog")
            .and_then(Value::as_str)
            .map(|c| &catalogs[c]);
        if function != "extend_text" {
            if let Some(g) = a.get("game").and_then(Value::as_str) {
                packages
                    .entry(g.to_owned())
                    .or_insert_with(|| Package::open(Path::new(g)).unwrap());
            }
        }
        let package = a
            .get("game")
            .and_then(Value::as_str)
            .and_then(|g| packages.get(g));
        let got = match function {
            "resolve_candidates" => result(
                et::resolve_candidates(a["selector"].as_str().unwrap())
                    .map(|v| json!(v.iter().map(|h| format!("{h:016X}")).collect::<Vec<_>>())),
            ),
            "pinyin_name" => json!({"ok": et::pinyin_name(a["text"].as_str().unwrap())}),
            "rewrite_script" => {
                let hash = u64::from_str_radix(a["hash"].as_str().unwrap(), 16).unwrap();
                let data = fs::read(a["path"].as_str().unwrap()).unwrap();
                let catalog = catalog.unwrap();
                let once = et::rewrite_script(hash, &data, catalog);
                let twice = once
                    .as_deref()
                    .and_then(|new| et::rewrite_script(hash, new, catalog));
                json!({"ok": {"once": digest(once.as_deref()), "twice": digest(twice.as_deref())}})
            }
            "rewrite_config" => {
                let hash = u64::from_str_radix(a["hash"].as_str().unwrap(), 16).unwrap();
                let package = package.unwrap();
                let slots = hokace_core::scan::build_slot_map(package, &mut Vec::new()).unwrap();
                let raw = hokace_core::qts_relocate::read_raw(package, &slots, hash)
                    .unwrap()
                    .unwrap();
                let terms = languages::get(a["terms"].as_str().unwrap())
                    .unwrap()
                    .resource_terms;
                let mut logs = Vec::new();
                let r = et::rewrite_config(
                    hash,
                    &raw,
                    catalog.unwrap(),
                    &mut |l| logs.push(l),
                    Some(terms),
                )
                .map(|new| digest(new.as_deref()));
                json!({"result": result(r), "log": logs})
            }
            "plan_scripts" => {
                let catalog = catalog.unwrap();
                let skip: HashSet<i128> = if a["skip"] == "catalog" {
                    catalog
                        .known
                        .iter()
                        .copied()
                        .chain(catalog.graphics.keys().copied())
                        .collect()
                } else {
                    HashSet::new()
                };
                result(et::plan_scripts(package.unwrap(), &skip).map(jobs))
            }
            "plan_package" => {
                let catalog = catalog.unwrap();
                let skip: HashSet<i128> = catalog
                    .known
                    .iter()
                    .copied()
                    .chain(catalog.graphics.keys().copied())
                    .collect();
                let mut logs = Vec::new();
                let r = et::plan_package(
                    package.unwrap(),
                    catalog,
                    &skip,
                    &mut |l| logs.push(l),
                    &hashes(&a["candidates"]),
                    None,
                )
                .map(jobs);
                json!({"result": result(r), "log": logs})
            }
            "plan_unity_package" => {
                result(et::plan_unity_package(package.unwrap(), catalog.unwrap()).map(jobs))
            }
            "extend_text" => {
                let _ = fs::remove_dir_all(&output);
                fs::create_dir_all(&output).unwrap();
                let c = a["catalog"].as_str().unwrap();
                let terms = languages::for_catalog(Path::new(c)).resource_terms;
                let skip: HashSet<String> = a["skip"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| s.as_str().unwrap().to_owned())
                    .collect();
                let mut logs = Vec::new();
                let r = et::extend_text(
                    Path::new(a["game"].as_str().unwrap()),
                    catalog.unwrap(),
                    &output,
                    &mut |l| logs.push(l),
                    &skip,
                    &hashes(&a["candidates"]),
                    Some(terms),
                )
                .map(Value::from);
                json!({"result": result(r), "log": logs, "files": tree(&output)})
            }
            other => panic!("unknown fn {other}"),
        };
        total += 1;
        let entry = by_fn.entry(function.to_owned()).or_default();
        entry.0 += 1;
        if got != record["result"] {
            failed += 1;
            entry.1 += 1;
            if failed <= 12 {
                let show = |v: &Value| v.to_string().chars().take(700).collect::<String>();
                println!(
                    "MISMATCH {function} {}\n  want {}\n  have {}",
                    show(a),
                    show(&record["result"]),
                    show(&got)
                );
            }
        }
    }
    let _ = fs::remove_dir_all(&output);
    for (function, (count, bad)) in &by_fn {
        println!("{function}: {count} calls, {bad} mismatches");
    }
    println!("{total} calls, {failed} mismatches");
    if failed > 0 {
        std::process::exit(1);
    }
}
