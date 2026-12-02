//! Compares `hokace_core::mobile_graphics` against rust/harness/graphics_tap.py.
//!
//!     cargo run --release -p hokace-core --example graphics_replay -- <dir>
//!
//! The calls run in the recorded order in one process, as the tap's did: the ASTC encoder's first
//! block sets a process-wide quirk. The tap's `<work>` (BC7 copies, shifted textures) must remain.

use hokace_core::mobile_graphics::{self as mg, Graphic, Sprites};
use hokace_core::scan::{self, Package, PyError};
use hokace_core::{catalog, qts_relocate};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::{env, fs};

fn digest(value: Option<Vec<u8>>) -> Value {
    match value {
        None => Value::Null,
        Some(bytes) => {
            let hash: String = Sha256::digest(&bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            json!({"sha256": hash, "len": bytes.len()})
        }
    }
}

fn result<T>(r: Result<T, PyError>, map: impl FnOnce(T) -> Value) -> Value {
    match r {
        Ok(value) => json!({"ok": map(value)}),
        Err(error) => json!({"error": format!("{}: {}", error.class, error.message)}),
    }
}

fn graphic(value: &Value) -> Option<Graphic> {
    value.as_object().cloned()
}

fn sprites(value: &Value) -> Option<Sprites> {
    value.as_object().map(|map| {
        map.iter()
            .map(|(k, v)| {
                let v: Vec<i64> = v
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|n| n.as_i64().unwrap())
                    .collect();
                (k.clone(), [v[0], v[1], v[2], v[3]])
            })
            .collect()
    })
}

type Slots = HashMap<u64, BTreeMap<u32, scan::Slot>>;

struct Packages(HashMap<String, (Package, Slots)>);

impl Packages {
    fn raw(&mut self, folder: &str, hash: u64) -> Vec<u8> {
        let (package, slots) = self.0.entry(folder.to_owned()).or_insert_with(|| {
            let package = Package::open(Path::new(folder)).unwrap();
            let slots = scan::build_slot_map(&package, &mut Vec::new()).unwrap();
            (package, slots)
        });
        qts_relocate::read_raw(package, slots, hash)
            .unwrap()
            .unwrap_or_default()
    }
}

fn call(a: &Value, raw: &[u8]) -> Result<Option<Vec<u8>>, PyError> {
    let catalog = PathBuf::from(a["catalog"].as_str().unwrap());
    let hash = a["hash"].as_str().unwrap();
    let kind = a.get("kind").and_then(Value::as_str).unwrap_or("");
    let found = sprites(&a["sprites"]);
    match graphic(&a["graphic"]) {
        None if kind == "label_texture"
            || (kind.is_empty()
                && mg::label_texture_size(u64::from_str_radix(hash, 16).unwrap()).is_some()) =>
        {
            mg::label_texture(raw, hash, &catalog, "astc")
        }
        None => match found.filter(|s| !s.is_empty()) {
            Some(s) => mg::label_atlas(raw, hash, &catalog, &s, "astc"),
            None => Ok(None),
        },
        Some(g) => mg::english_raw(raw, &g, &catalog, found.as_ref()),
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let dir = PathBuf::from(&args[1]);
    let calls = BufReader::new(fs::File::open(dir.join("calls.jsonl")).unwrap());
    let mut packages = Packages(HashMap::new());
    let mut by_fn: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let (mut total, mut failed) = (0, 0);
    for line in calls.lines() {
        let call_record: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let function = call_record["fn"].as_str().unwrap();
        let a = &call_record["args"];
        let want = call_record["result"].clone();
        let got = match function {
            "layout" => {
                let (size, w, h) = (
                    a["raw_size"].as_u64().unwrap() as usize,
                    a["width"].as_u64().unwrap() as usize,
                    a["height"].as_u64().unwrap() as usize,
                );
                json!({
                    "astc": {"ok": mg::astc_layout(size, w, h).map(|(x, y)| json!([x, y]))},
                    "offset": {"ok": mg::offset_layouts(size, w, h).iter().map(|(t, x, y)| json!([t, x, y])).collect::<Vec<_>>()},
                })
            }
            "label_rows" => {
                let g = a["graphic"].as_object().cloned().unwrap();
                match std::panic::catch_unwind(|| mg::label_rows(&g, a["height"].as_i64().unwrap()))
                {
                    Ok(rows) => json!({"ok": rows.map(|(t, b)| json!([t, b]))}),
                    Err(_) => json!({"error": "IndexError: list index out of range"}),
                }
            }
            "catalog_graphics" => {
                let data =
                    catalog::load_catalog(Path::new(a["catalog"].as_str().unwrap())).unwrap();
                let merged = mg::catalog_graphics(&data.graphics);
                json!({"ok": merged.keys().map(|h| format!("{h:016X}")).collect::<Vec<_>>()})
            }
            "texture" => {
                let hash = u64::from_str_radix(a["hash"].as_str().unwrap(), 16).unwrap();
                let raw = packages.raw(a["package"].as_str().unwrap(), hash);
                assert_eq!(digest(Some(raw.clone())), a["input"], "input bytes differ");
                result(call(a, &raw), digest)
            }
            "again" => {
                let hash = u64::from_str_radix(a["hash"].as_str().unwrap(), 16).unwrap();
                let raw = packages.raw(a["package"].as_str().unwrap(), hash);
                let once = call(a, &raw).unwrap().unwrap();
                json!({"once": digest(Some(once.clone())), "twice": result(call(a, &once), digest)})
            }
            "bc7" => {
                let data = fs::read(a["path"].as_str().unwrap()).unwrap();
                let catalog = PathBuf::from(a["catalog"].as_str().unwrap());
                let s = sprites(&a["sprites"]).unwrap();
                let hash = a["hash"].as_str().unwrap();
                let r = match graphic(&a["graphic"]) {
                    None => mg::label_atlas(&data, hash, &catalog, &s, "bc7"),
                    Some(g) => mg::port_atlas(&data, &g, &catalog, &s, "bc7"),
                };
                result(r, digest)
            }
            "rgba32" => {
                let size = a["size"].as_u64().unwrap() as usize;
                let codec = a.get("codec").and_then(Value::as_str).unwrap_or("rgba32");
                let catalog = PathBuf::from(a["catalog"].as_str().unwrap());
                result(
                    mg::label_texture(&vec![0; size], a["hash"].as_str().unwrap(), &catalog, codec),
                    digest,
                )
            }
            "splice" => {
                let data = fs::read(a["path"].as_str().unwrap()).unwrap();
                let g = graphic(&a["graphic"]).unwrap();
                let catalog = PathBuf::from(a["catalog"].as_str().unwrap());
                result(
                    mg::splice_label(
                        &data,
                        &g,
                        &catalog,
                        a["width"].as_u64().unwrap() as usize,
                        a["height"].as_u64().unwrap() as usize,
                        a["fmt"].as_str().unwrap(),
                    ),
                    digest,
                )
            }
            other => panic!("unknown fn {other}"),
        };
        total += 1;
        let entry = by_fn.entry(function.to_owned()).or_default();
        entry.0 += 1;
        if got != want {
            failed += 1;
            entry.1 += 1;
            if failed <= 12 {
                println!(
                    "MISMATCH {function} {} {}\n  want {}\n  have {}",
                    a.get("hash").unwrap_or(&Value::Null),
                    a.get("kind").unwrap_or(&Value::Null),
                    want,
                    got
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
