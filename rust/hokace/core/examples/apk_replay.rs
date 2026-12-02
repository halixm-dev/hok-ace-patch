//! Compares `hokace_core::apk_tools` against rust/harness/apk_tap.py.
//!
//!     cargo run --release -p hokace-core --example apk_replay -- <dir> [<apksigner.bat>]
//!
//! `rewrite` is held to the entry listing (ADR-023); the Rust rewrite is then signed by the Rust
//! `sign_v2`, read back by `apk_identity`, and, given `apksigner`, verified by it. `sign`,
//! `signed_with` and `identity` are held to Python's bytes and values. Outputs go to `<dir>/rust/`.

use hokace_core::apk_tools;
use hokace_core::pyzip::ZipFile;
use hokace_core::scan::PyError;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn sha_file(path: &Path) -> String {
    let mut digest = Sha256::new();
    let mut file = File::open(path).unwrap();
    let mut buffer = vec![0; 1 << 20];
    loop {
        let n = file.read(&mut buffer).unwrap();
        if n == 0 {
            break;
        }
        digest.update(&buffer[..n]);
    }
    hex(&digest.finalize())
}

fn failure(error: PyError) -> Value {
    json!({"error": {"class": error.class, "message": error.message}})
}

/// `apk_tap.listing`.
fn listing(path: &Path) -> Result<Value, PyError> {
    let mut archive = ZipFile::open(path)?;
    let mut raw = File::open(path).unwrap();
    let members = archive.members.clone();
    let mut entries = Vec::new();
    let mut aligned = true;
    for member in &members {
        let mut data = Vec::new();
        archive.copy_member(member, &mut data)?;
        entries.push(json!([
            member.filename,
            member.compress_type,
            member.file_size,
            hex(&Sha256::digest(&data))
        ]));
        if member.compress_type == 0 {
            let mut header = [0u8; 30];
            raw.seek(SeekFrom::Start(member.header_offset)).unwrap();
            raw.read_exact(&mut header).unwrap();
            let skip = u64::from(u16::from_le_bytes([header[26], header[27]]))
                + u64::from(u16::from_le_bytes([header[28], header[29]]));
            aligned &= (member.header_offset + 30 + skip) % 4 == 0;
        }
    }
    Ok(json!({"entries": entries, "aligned": aligned}))
}

/// The normal APK's rewrite, as the app makes it: the debuggable manifest, no v1 files, then v2.
/// Its entries must be the source's (ADR-023); returns 1 when anything fails.
fn real_rewrite(
    source: &Path,
    dir: &Path,
    key: &[u8],
    cert: &[u8],
    apksigner: Option<&str>,
) -> usize {
    let mut archive = ZipFile::open(source).unwrap();
    let manifest_member = archive
        .members
        .iter()
        .find(|m| m.filename == "AndroidManifest.xml")
        .unwrap()
        .clone();
    let mut manifest = Vec::new();
    archive
        .copy_member(&manifest_member, &mut manifest)
        .unwrap();
    drop(archive);
    let debug = hokace_core::axml::patch(&manifest, true).unwrap();
    let replacements = HashMap::from([("AndroidManifest.xml".to_owned(), debug.clone())]);
    let target = dir.join("real.rewritten.apk");
    let started = std::time::Instant::now();
    apk_tools::rewrite_apk(source, &target, &replacements, &mut |_, _| {}).unwrap();
    let rewrite_seconds = started.elapsed().as_secs_f64();
    let want: Vec<Value> = listing(source).unwrap()["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| {
            let upper = row[0].as_str().unwrap().to_uppercase();
            !(upper.starts_with("META-INF/")
                && apk_tools::SIGNATURE_SUFFIXES
                    .iter()
                    .any(|s| upper.ends_with(s)))
        })
        .map(|row| {
            if row[0] == "AndroidManifest.xml" {
                json!([row[0], row[1], debug.len(), hex(&Sha256::digest(&debug))])
            } else {
                row.clone()
            }
        })
        .collect();
    let have = listing(&target).unwrap();
    let mut bad = 0;
    if have["entries"].as_array().unwrap() != &want || have["aligned"] != true {
        println!("real rewrite: entries or alignment differ from the source");
        bad = 1;
    }
    let signed = dir.join("real.signed.apk");
    apk_tools::sign_v2(&target, &signed, key, cert).unwrap();
    fs::remove_file(&target).unwrap();
    let identity = apk_tools::apk_identity(&signed).unwrap();
    if identity["debuggable"] != true || !apk_tools::signed_with(&signed, cert).unwrap() {
        println!("real rewrite: identity {identity}");
        bad = 1;
    }
    if let Some(tool) = apksigner {
        let output = Command::new("cmd")
            .args(["/C", tool, "verify", "--min-sdk-version", "24"])
            .arg(&signed)
            .output()
            .unwrap();
        if !output.status.success() {
            println!(
                "apksigner refused the real rewrite: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
            bad = 1;
        }
    }
    fs::remove_file(&signed).unwrap();
    println!(
        "real rewrite of {}: {} entries, rewrite {rewrite_seconds:.1}s, {}",
        source.display(),
        want.len(),
        if bad == 0 {
            "same entries, aligned, signed and verified"
        } else {
            "FAILED"
        }
    );
    bad
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().expect("usage: apk_replay <dir> [apksigner]"));
    let apksigner = args.next();
    let rust_dir = dir.join("rust");
    let _ = fs::remove_dir_all(&rust_dir);
    fs::create_dir_all(&rust_dir).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let key = fs::read(root.join("resources/key/key.pk8")).unwrap();
    let cert = fs::read(root.join("resources/key/cert.der")).unwrap();
    let foreign = fs::read(dir.join("inputs/foreign-cert.der")).unwrap();
    let calls = BufReader::new(File::open(dir.join("calls.jsonl")).unwrap());
    let mut by_fn: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let (mut total, mut failed, mut verified, mut unverified) = (0, 0, 0, 0);
    for (line_number, line) in calls.lines().enumerate() {
        let record: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let function = record["fn"].as_str().unwrap();
        let a = &record["args"];
        let got = match function {
            "rewrite" => {
                let source = PathBuf::from(a["source"].as_str().unwrap());
                let replacements: HashMap<String, Vec<u8>> = a["replacements"]
                    .as_object()
                    .unwrap()
                    .iter()
                    .map(|(name, data)| (name.clone(), unhex(data.as_str().unwrap())))
                    .collect();
                let case = a["case"].as_str().unwrap();
                let target = rust_dir.join(format!("{case}.rewritten.apk"));
                match apk_tools::rewrite_apk(&source, &target, &replacements, &mut |_, _| {}) {
                    Ok(()) => {
                        let got = listing(&target).map_or_else(failure, |l| json!({"ok": l}));
                        // The Rust rewrite, Rust-signed, must read back and verify.
                        let signed = rust_dir.join(format!("{case}.signed.apk"));
                        apk_tools::sign_v2(&target, &signed, &key, &cert).unwrap();
                        assert!(
                            apk_tools::signed_with(&signed, &cert).unwrap(),
                            "{case}: not signed with ours"
                        );
                        // apksigner reads the manifest before the signature, so it cannot judge
                        // an APK without one.
                        let has_manifest = got["ok"]["entries"]
                            .as_array()
                            .is_some_and(|e| e.iter().any(|row| row[0] == "AndroidManifest.xml"));
                        if let Some(tool) = apksigner.as_ref().filter(|_| has_manifest) {
                            let output = Command::new("cmd")
                                .args(["/C", tool, "verify", "--min-sdk-version", "24"])
                                .arg(&signed)
                                .output()
                                .unwrap();
                            if output.status.success() {
                                verified += 1;
                            } else {
                                unverified += 1;
                                println!(
                                    "apksigner refused {case}: {}",
                                    String::from_utf8_lossy(&output.stderr).trim()
                                );
                            }
                        }
                        got
                    }
                    Err(error) => failure(error),
                }
            }
            "sign" => {
                let source = PathBuf::from(a["source"].as_str().unwrap());
                let case = a["case"].as_str().unwrap();
                let target = rust_dir.join(format!("{case}.python-input.signed.apk"));
                match apk_tools::sign_v2(&source, &target, &key, &cert) {
                    Ok(()) => json!({"ok": sha_file(&target)}),
                    Err(error) => failure(error),
                }
            }
            "signed_with" => {
                let apk = PathBuf::from(a["apk"].as_str().unwrap());
                let which = if a["cert"] == "ours" { &cert } else { &foreign };
                apk_tools::signed_with(&apk, which).map_or_else(failure, |ok| json!({"ok": ok}))
            }
            "identity" => {
                let apk = PathBuf::from(a["apk"].as_str().unwrap());
                apk_tools::apk_identity(&apk).map_or_else(failure, |ok| json!({"ok": ok}))
            }
            other => panic!("unknown fn {other}"),
        };
        total += 1;
        let entry = by_fn.entry(function.to_owned()).or_default();
        entry.0 += 1;
        if got != record["result"] {
            failed += 1;
            entry.1 += 1;
            if failed <= 10 {
                let show = |v: &Value| v.to_string().chars().take(900).collect::<String>();
                println!(
                    "MISMATCH line {line_number} {function} {}\n  want {}\n  have {}",
                    show(a),
                    show(&record["result"]),
                    show(&got)
                );
            }
        }
    }
    for (function, (count, bad)) in &by_fn {
        println!("{function}: {count} calls, {bad} mismatches");
    }
    if apksigner.is_some() {
        println!("apksigner: {verified} Rust rewrites verified, {unverified} refused");
    }
    println!("{total} calls, {failed} mismatches");
    if let Ok(real) = std::env::var("HOK_APK_REAL") {
        // Two copies of a 2 GB APK: the system temp folder, not <dir>.
        let work = std::env::temp_dir().join("hokace-apk-real");
        fs::create_dir_all(&work).unwrap();
        unverified += real_rewrite(Path::new(&real), &work, &key, &cert, apksigner.as_deref());
        let _ = fs::remove_dir_all(&work);
    }
    let _ = fs::remove_dir_all(&rust_dir);
    if failed > 0 || unverified > 0 {
        std::process::exit(1);
    }
}
