//! Compares `hokace_core::device_extensions::port_graphics` against rust/harness/port_graphics_tap.py.
//!
//!     cargo run --release -p hokace-core --example port_graphics_replay -- <dir> <scratch>
//!
//! The calls run in the recorded order in one process, as the tap's did: the ASTC encoder's first
//! block sets a process-wide quirk, and the `staged` calls build on the `fresh` calls' output.

use hokace_core::catalog::{self, CatalogData};
use hokace_core::device_extensions as de;
use hokace_core::scan::{self, Package, PyError};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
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
    let output = PathBuf::from(&args[2]).join("graphics-out");
    let calls = BufReader::new(fs::File::open(dir.join("calls.jsonl")).unwrap());
    let mut current: Option<(String, String, CatalogData, Vec<Package>)> = None;
    let (mut total, mut failed) = (0, 0);
    for line in calls.lines() {
        let record: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let a = &record["args"];
        let (game, catalog_dir) = (a["game"].as_str().unwrap(), a["catalog"].as_str().unwrap());
        let fresh = current
            .as_ref()
            .is_none_or(|(g, c, _, _)| g != game || c != catalog_dir);
        if fresh {
            let data = catalog::load_catalog(Path::new(catalog_dir)).unwrap();
            let (packages, _) = scan::discover(Path::new(game), &data).unwrap();
            let _ = fs::remove_dir_all(&output);
            fs::create_dir_all(&output).unwrap();
            current = Some((game.to_owned(), catalog_dir.to_owned(), data, packages));
        }
        let (_, _, data, packages) = current.as_ref().unwrap();
        let id = a["package"].as_str().unwrap();
        let package = packages
            .iter()
            .find(|p| p.package_id == id)
            .expect("discovered package");
        let mut logs = Vec::new();
        let got = result(de::port_graphics(
            package,
            data,
            Path::new(catalog_dir),
            &output,
            &mut |line| logs.push(line),
        ));
        let have = json!({"result": got, "log": logs, "files": tree(&output.join(id))});
        total += 1;
        if have != record["result"] {
            failed += 1;
            if failed <= 8 {
                println!(
                    "MISMATCH {} {} {}\n  want {}\n  have {}",
                    a["case"], id, catalog_dir, record["result"], have
                );
            }
        }
    }
    let _ = fs::remove_dir_all(&output);
    println!("{total} calls, {failed} mismatches");
    if failed > 0 {
        std::process::exit(1);
    }
}
