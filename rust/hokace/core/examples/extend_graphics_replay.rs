//! Compares `hokace_core::device_extensions::extend_graphics` against rust/harness/extend_graphics_tap.py.
//!
//!     cargo run --release -p hokace-core --example extend_graphics_replay -- <dir> <scratch>
//!
//! The calls run in the recorded order in one process, as the tap's did: the ASTC encoder's first
//! block sets a process-wide quirk.

use hokace_core::catalog::{self, CatalogData};
use hokace_core::device_extensions as de;
use hokace_core::scan::PyError;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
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

fn main() {
    let args: Vec<String> = env::args().collect();
    let dir = PathBuf::from(&args[1]);
    let output = PathBuf::from(&args[2]).join("extend-graphics-out");
    let calls = BufReader::new(fs::File::open(dir.join("calls.jsonl")).unwrap());
    let mut catalogs: HashMap<String, CatalogData> = HashMap::new();
    let (mut total, mut failed) = (0, 0);
    for line in calls.lines() {
        let record: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let a = &record["args"];
        let catalog_dir = a["catalog"].as_str().unwrap();
        let catalog = catalogs
            .entry(catalog_dir.to_owned())
            .or_insert_with(|| catalog::load_catalog(Path::new(catalog_dir)).unwrap());
        let _ = fs::remove_dir_all(&output);
        fs::create_dir_all(&output).unwrap();
        let skip: HashSet<String> = a["skip"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap().to_owned())
            .collect();
        let candidates: Vec<u64> = a["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|h| u64::from_str_radix(h.as_str().unwrap(), 16).unwrap())
            .collect();
        let mut logs = Vec::new();
        let got = result(
            de::extend_graphics(
                Path::new(a["game"].as_str().unwrap()),
                catalog,
                Path::new(catalog_dir),
                &output,
                &mut |line| logs.push(line),
                &skip,
                &candidates,
            )
            .map(|(reports, skipped)| json!([reports, skipped])),
        );
        let have = json!({"result": got, "log": logs, "files": tree(&output)});
        total += 1;
        if have != record["result"] {
            failed += 1;
            let show = |v: &Value| v.to_string().chars().take(1500).collect::<String>();
            println!(
                "MISMATCH {}
  want {}
  have {}",
                a,
                show(&record["result"]),
                show(&have)
            );
        }
        println!("{} {} done", a["catalog"], a["game"]);
    }
    let _ = fs::remove_dir_all(&output);
    println!("{total} calls, {failed} mismatches");
    if failed > 0 {
        std::process::exit(1);
    }
}
