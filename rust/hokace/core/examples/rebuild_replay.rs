//! Compares `hokace_core::package_rebuild` against rust/harness/rebuild_tap.py.
//!
//!     cargo run --release -p hokace-core --example rebuild_replay -- <dir>
//!
//! The calls run in the recorded order in one process, at the tap's own paths (its `--work`), so
//! `source_package` and the extracted folders compare as recorded.

use hokace_core::catalog::{self, CatalogData};
use hokace_core::package_rebuild as pr;
use hokace_core::qts_relocate::read_raw;
use hokace_core::scan::{self, Package, PyError};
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

fn refused(set: &HashSet<u64>) -> Value {
    let mut names: Vec<String> = set.iter().map(|h| format!("{h:016X}")).collect();
    names.sort();
    json!(names)
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let dir = PathBuf::from(&args[1]);
    let calls = BufReader::new(fs::File::open(dir.join("calls.jsonl")).unwrap());
    let mut catalogs: HashMap<String, CatalogData> = HashMap::new();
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
        let catalog_dir = a.get("catalog").and_then(Value::as_str).map(Path::new);
        let catalog = a
            .get("catalog")
            .and_then(Value::as_str)
            .map(|c| &catalogs[c]);
        let got = match function {
            "extract_prime" => {
                let target = PathBuf::from(a["target"].as_str().unwrap());
                let ids: Option<HashSet<String>> = a["ids"]
                    .as_array()
                    .map(|ids| ids.iter().map(|i| i.as_str().unwrap().to_owned()).collect());
                result(
                    pr::extract_prime(
                        Path::new(a["apk"].as_str().unwrap()),
                        ids.as_ref(),
                        &target,
                        a["index_only"].as_bool().unwrap(),
                    )
                    .map(|found| {
                        let found: serde_json::Map<String, Value> = found
                            .into_iter()
                            .map(|(k, v)| (k, json!(v.display().to_string())))
                            .collect();
                        json!({"found": found, "files": tree(&target)})
                    }),
                )
            }
            "transform" => {
                let package = Package::open(Path::new(a["package"].as_str().unwrap())).unwrap();
                let slots = scan::build_slot_map(&package, &mut Vec::new()).unwrap();
                let mut transform = pr::Transform::new(
                    catalog.unwrap(),
                    catalog_dir.unwrap(),
                    &hashes(&a["candidates"]),
                );
                let mut logs = Vec::new();
                let mut results = Vec::new();
                for &file_hash in package.entries.keys() {
                    if !transform.wants(file_hash)
                        || slots.get(&file_hash).is_none_or(BTreeMap::is_empty)
                    {
                        continue;
                    }
                    let Some(raw) = read_raw(&package, &slots, file_hash)
                        .unwrap()
                        .filter(|r| !r.is_empty())
                    else {
                        continue;
                    };
                    let r = transform
                        .apply(file_hash, &raw, &mut |l| logs.push(l))
                        .map(|new| digest(new.as_deref()));
                    results.push(json!([format!("{file_hash:016X}"), result(r)]));
                }
                json!({"results": results, "log": logs, "refused": refused(&transform.refused)})
            }
            "add_prime_only" => {
                let work = PathBuf::from(a["work"].as_str().unwrap());
                let output = work.join("append-out");
                if a["case"] != "staged" {
                    let _ = fs::remove_dir_all(&output);
                    fs::create_dir_all(&output).unwrap();
                    if let Some(seed) = a.get("seed").and_then(Value::as_str) {
                        let seed = Path::new(seed);
                        let package = output.join(seed.file_name().unwrap());
                        fs::create_dir(&package).unwrap();
                        for entry in fs::read_dir(seed).unwrap() {
                            let entry = entry.unwrap();
                            fs::copy(entry.path(), package.join(entry.file_name())).unwrap();
                        }
                    }
                }
                let skip: HashSet<String> = a["skip"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| s.as_str().unwrap().to_owned())
                    .collect();
                let mut transform = pr::Transform::new(catalog.unwrap(), catalog_dir.unwrap(), &[]);
                let mut logs = Vec::new();
                let r = pr::add_prime_only(
                    Path::new(a["game"].as_str().unwrap()),
                    Path::new(a["apk"].as_str().unwrap()),
                    &mut transform,
                    &work,
                    &output,
                    &skip,
                    &mut |l| logs.push(l),
                )
                .map(|(entries, skipped)| json!([entries, skipped]));
                json!({"result": result(r), "log": logs, "refused": refused(&transform.refused), "files": tree(&output)})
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
                let show = |v: &Value| v.to_string().chars().take(900).collect::<String>();
                println!(
                    "MISMATCH {function} {}\n  want {}\n  have {}",
                    show(a),
                    show(&record["result"]),
                    show(&got)
                );
            }
        }
        println!(
            "{function} {} done",
            a.get("case").or(a.get("package")).unwrap_or(&Value::Null)
        );
    }
    for (function, (count, bad)) in &by_fn {
        println!("{function}: {count} calls, {bad} mismatches");
    }
    println!("{total} calls, {failed} mismatches");
    if failed > 0 {
        std::process::exit(1);
    }
}
