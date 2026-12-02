//! Compares `hokace_core::qts_relocate` against rust/harness/relocate_tap.py.
//!
//!     cargo run --release -p hokace-core --example relocate_replay -- <dir> <scratch>

use hokace_core::asset_fingerprints as af;
use hokace_core::qts::ChunkSlot;
use hokace_core::qts_relocate::{self, Shard};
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

fn result(r: Result<Value, PyError>) -> Value {
    match r {
        Ok(value) => json!({"ok": value}),
        Err(error) => json!({"error": format!("{}: {}", error.class, error.message)}),
    }
}

fn u(v: &Value) -> u64 {
    v.as_u64().unwrap()
}

fn slot(v: &Value) -> ChunkSlot {
    ChunkSlot {
        file_hash: u(&v["file_hash"]),
        chunk_id: u(&v["chunk_id"]) as u32,
        uncompressed_size: 0,
        compressed_size: 0,
        slot_offset: u(&v["slot_offset"]),
        slot_size: 0,
        payload_offset: 0,
        trailer_offset: 0,
        hash1: u(&v["hash1"]),
        header_flags: u(&v["header_flags"]) as u32,
        reserved: u(&v["reserved"]) as u32,
    }
}

fn offsets_digest(offsets: &HashMap<u32, HashSet<u32>>) -> String {
    let mut keys: Vec<_> = offsets.keys().copied().collect();
    keys.sort_unstable();
    let text = keys
        .iter()
        .map(|k| {
            let mut values: Vec<_> = offsets[k].iter().copied().collect();
            values.sort_unstable();
            let values: Vec<String> = values.iter().map(u32::to_string).collect();
            format!("{k}:{}", values.join(","))
        })
        .collect::<Vec<_>>()
        .join(";");
    hex(&Sha256::digest(text.as_bytes()))
}

fn apply(shard: &mut Shard, op: &Value) -> Result<Value, PyError> {
    let kind = op["op"].as_str().unwrap();
    let reserved = op.get("reserved").and_then(Value::as_u64).map(|r| r as u32);
    match kind {
        "relocate" | "append_slot" => {
            let data = payload(u(&op["seed"]), u(&op["len"]) as usize);
            let s = slot(&op["slot"]);
            let raw = u(&op["raw_size"]) as u32;
            let offset = if kind == "relocate" {
                shard.relocate(&s, &data, raw, reserved)?
            } else {
                shard.append_slot(&s, &data, raw, reserved)?
            };
            Ok(json!(offset))
        }
        "append_record" => {
            let mut record = payload(u(&op["seed"]), u(&op["len"]) as usize);
            let size = (record.len() as u32).to_le_bytes();
            record[8..12].copy_from_slice(&size);
            Ok(json!(shard.append_record(&record, u(&op["key"]) as u32)?))
        }
        "insert_key" => {
            shard.insert_key(u(&op["key"]) as u32, u(&op["value"]))?;
            Ok(Value::Null)
        }
        "split_root_leaf" => shard.split_root_leaf().map(|()| Value::Null),
        "split_leaf" => shard
            .split_leaf(u(&op["logical"]) as u32)
            .map(|()| Value::Null),
        "btree_offsets" => Ok(json!(offsets_digest(&qts_relocate::btree_offsets(shard)?))),
        "state" => Ok(json!([
            shard.data_end,
            shard.leaves,
            shard.relocated,
            shard.data.len()
        ])),
        other => panic!("unknown op {other}"),
    }
}

fn shard_case(args: &Value, scratch: &Path) -> Value {
    let source = PathBuf::from(args["source"].as_str().unwrap());
    let target = scratch.join("shard.db");
    let mut data = fs::read(&source).unwrap();
    if let Some(cut) = args["cut"].as_u64() {
        data.truncate(cut as usize);
    }
    fs::write(&target, &data).unwrap();
    let opened = Shard::open(&target);
    let mut shard = match opened {
        Ok(shard) => shard,
        Err(error) => {
            return json!({"ok": {"open": result(Err(error)), "ops": [], "save": null}});
        }
    };
    let ops: Vec<Value> = args["ops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|op| result(apply(&mut shard, op)))
        .collect();
    let saved = match shard.save() {
        Ok(()) => {
            let data = fs::read(&target).unwrap();
            json!({"ok": [hex(&Sha256::digest(&data)), data.len()]})
        }
        Err(error) => result(Err(error)),
    };
    fs::remove_file(&target).unwrap();
    json!({"ok": {"open": {"ok": null}, "ops": ops, "save": saved}})
}

fn read_raw_case(folder: &Path) -> Value {
    let package = Package::open(folder).unwrap();
    let mut fallbacks = Vec::new();
    let slots: HashMap<u64, BTreeMap<u32, scan::Slot>> =
        scan::build_slot_map(&package, &mut fallbacks).unwrap();
    let digests: Vec<Value> = package
        .entries
        .keys()
        .map(|&hash| {
            let raw = qts_relocate::read_raw(&package, &slots, hash).unwrap();
            json!([hash, raw.map(|raw| hex(&Sha256::digest(&raw)))])
        })
        .collect();
    json!({"ok": digests})
}

fn unreachable_case(args: &Value) -> Value {
    let package = Package::open(Path::new(args["package"].as_str().unwrap())).unwrap();
    let wanted: HashSet<u64> = args["wanted"].as_array().unwrap().iter().map(u).collect();
    result(
        qts_relocate::unreachable_slots(&package, &wanted).map(|failures| {
            json!(
                failures
                    .into_iter()
                    .map(|(path, key, offset)| json!([path.display().to_string(), key, offset]))
                    .collect::<Vec<_>>()
            )
        }),
    )
}

fn edited(raw: Vec<u8>, edit: &str) -> Vec<u8> {
    let (kind, amount) = edit.split_once(':').unwrap_or((edit, "0"));
    let amount: usize = amount.parse().unwrap();
    match kind {
        "same" => raw,
        "append" => {
            let mut raw = raw;
            let extra = payload(raw.len() as u64, amount);
            raw.extend(extra);
            raw
        }
        "cut" => {
            let keep = raw.len().saturating_sub(amount);
            raw[..keep].to_vec()
        }
        "empty" => Vec::new(),
        other => panic!("unknown edit {other}"),
    }
}

fn copy_dir(from: &Path, to: &Path) {
    let _ = fs::remove_dir_all(to);
    fs::create_dir_all(to).unwrap();
    for item in fs::read_dir(from).unwrap() {
        let item = item.unwrap();
        fs::copy(item.path(), to.join(item.file_name())).unwrap();
    }
}

fn insert_case(a: &Value, scratch: &Path) -> Value {
    let package_id = a["package_id"].as_str().unwrap();
    let source = Package::open(Path::new(a["source"].as_str().unwrap())).unwrap();
    let slots = scan::build_slot_map(&source, &mut Vec::new()).unwrap();
    let target = scratch.join("insert").join(package_id);
    copy_dir(Path::new(a["pristine"].as_str().unwrap()), &target);
    let assets: Vec<(u64, Vec<u8>)> = a["assets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|spec| {
            let hash = u(&spec["hash"]);
            let raw = if source.entries.contains_key(&hash) {
                let raw = qts_relocate::read_raw(&source, &slots, hash)
                    .unwrap()
                    .unwrap();
                edited(raw, spec["edit"].as_str().unwrap())
            } else {
                b"x".to_vec()
            };
            (hash, raw)
        })
        .collect();
    let mut logs = Vec::new();
    let written = hokace_core::qts_insert::add_assets(
        package_id,
        &target,
        &assets,
        &source,
        None,
        &mut |line| logs.push(line),
    );
    let files: Vec<Value> = [format!("{package_id}.db"), format!("{package_id}_0.db")]
        .into_iter()
        .map(|name| {
            let digest = hex(&Sha256::digest(fs::read(target.join(&name)).unwrap()));
            json!([name, digest])
        })
        .collect();
    fs::remove_dir_all(&target).unwrap();
    json!({"result": result(written.map(|w| json!(w))), "log": logs, "files": files})
}

fn names(v: &Value) -> Option<HashSet<String>> {
    v.as_array().map(|list| {
        list.iter()
            .map(|n| n.as_str().unwrap().to_owned())
            .collect()
    })
}

fn fingerprint_case(function: &str, a: &Value) -> Value {
    let path = |key: &str| PathBuf::from(a[key].as_str().unwrap());
    match function {
        "package_assets" => result(
            af::package_assets(&path("package"), names(&a["wanted"]).as_ref()).map(|found| {
                json!(
                    found
                        .into_iter()
                        .map(|(n, d)| json!([n, d]))
                        .collect::<Vec<_>>()
                )
            }),
        ),
        "stored" => result(af::stored(&path("package")).map(|found| {
            json!(
                found
                    .into_iter()
                    .map(|(n, (c, chunks))| json!([
                        n,
                        [
                            c,
                            chunks
                                .into_iter()
                                .map(|(i, s, d)| json!([i, s, d]))
                                .collect::<Vec<_>>()
                        ]
                    ]))
                    .collect::<Vec<_>>()
            )
        })),
        "asset_bodies" => result(
            af::asset_bodies(&path("package"), &names(&a["wanted"]).unwrap()).map(|found| {
                json!(
                    found
                        .into_iter()
                        .map(|(n, (record, head, chunks))| json!([
                            n,
                            hex(&Sha256::digest(&record)),
                            head,
                            chunks
                                .into_iter()
                                .map(|(s, d)| json!([s, hex(&Sha256::digest(&d))]))
                                .collect::<Vec<_>>()
                        ]))
                        .collect::<Vec<_>>()
                )
            }),
        ),
        "changed_assets" => result(af::changed_assets(&path("pristine"), &path("staged")).map(
            |found| {
                json!(
                    found
                        .into_iter()
                        .map(|(n, (before, after))| json!([n, [before, after]]))
                        .collect::<Vec<_>>()
                )
            },
        )),
        _ => unreachable!(),
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let dir = PathBuf::from(&args[1]);
    let scratch = PathBuf::from(&args[2]);
    fs::create_dir_all(&scratch).unwrap();
    let calls = BufReader::new(fs::File::open(dir.join("calls.jsonl")).unwrap());
    let (mut total, mut failed) = (0, 0);
    let mut by_fn: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for line in calls.lines() {
        let call: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let function = call["fn"].as_str().unwrap();
        let a = &call["args"];
        let got = match function {
            "red_black" => json!({"ok": a["counts"].as_array().unwrap().iter().map(|n| {
                let (root, links) = qts_relocate::red_black(u(n) as usize);
                json!([root, links])
            }).collect::<Vec<_>>()}),
            "chunk_size_for" => result(
                qts_relocate::chunk_size_for(
                    u(&a["length"]),
                    u(&a["chunk_size"]),
                    u(&a["chunk_count"]),
                )
                .map(|size| json!(size)),
            ),
            "shard" => shard_case(a, &scratch),
            "read_raw" => read_raw_case(Path::new(a["package"].as_str().unwrap())),
            "unreachable_slots" => unreachable_case(a),
            "add_assets" => insert_case(a, &scratch),
            "package_assets" | "stored" | "asset_bodies" | "changed_assets" => {
                fingerprint_case(function, a)
            }
            other => panic!("unknown fn {other}"),
        };
        total += 1;
        let entry = by_fn.entry(function.to_owned()).or_default();
        entry.0 += 1;
        if got != call["result"] {
            failed += 1;
            entry.1 += 1;
            if failed <= 5 {
                let want = call["result"].to_string();
                let have = got.to_string();
                let at = want
                    .bytes()
                    .zip(have.bytes())
                    .position(|(x, y)| x != y)
                    .unwrap_or(want.len().min(have.len()));
                let from = at.saturating_sub(200);
                println!(
                    "MISMATCH {function} {}\n  want …{}\n  have …{}",
                    a.get("name").or(a.get("package")).unwrap_or(&Value::Null),
                    &want[from..(at + 300).min(want.len())],
                    &have[from..(at + 300).min(have.len())]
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
