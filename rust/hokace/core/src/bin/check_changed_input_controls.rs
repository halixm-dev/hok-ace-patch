//! Changed engine/game real controls: saved work is refused, and redone work matches a fresh run.
//!
//!     check_changed_input_controls --game-a <pristine dump, older> \
//!         --game-b <pristine dump, newer> --work <empty dir outside the repo> \
//!         [--engine-assets <dir>] [--apk <path>]
//!
//! Cases 1-5 run real `hokace_core::mobile_snapshot::build_checkpoint` operations over unpacked
//! Android engine assets (`--engine-assets` or the Flutter Android build output).
//! Case 6 verifies that engine/catalog/same-size-comment changes alter the Windows tree-manifest
//! producer identity and cause `run_artifacts::verify_receipt` to refuse a staged receipt published
//! under the old producer.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use hokace_core::mobile_snapshot::{self, build_checkpoint, mixed};
use hokace_core::pristine_delta;
use hokace_core::pyos;
use hokace_core::run_artifacts;
use hokace_core::scan::PyError;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

type Check<T> = Result<T, Box<dyn Error>>;

const CHANGED_SOURCE: &str = "取消";
const SNAPSHOT_BUDGET_BYTES: u64 = 64 * 1024 * 1024 * 1024;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .expect("repo root")
        .to_path_buf()
}

fn new_uuid_v4() -> Check<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| format!("getrandom failed: {e}"))?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15]
    ))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn copy_tree(src: &Path, dst: &Path, skip: &[&str]) -> Check<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        if let Some(text) = name.to_str()
            && skip.contains(&text)
        {
            continue;
        }
        let from = entry.path();
        let to = dst.join(&name);
        let meta = fs::symlink_metadata(&from)?;
        if meta.is_dir() {
            copy_tree(&from, &to, skip)?;
        } else if meta.is_file() {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

fn unpack_engine(assets: &Path, destination: &Path) -> Check<PathBuf> {
    if !assets.is_dir() {
        return Err(format!(
            "Engine assets missing at {}; pass --engine-assets <dir> or build Flutter Android first",
            assets.display()
        )
        .into());
    }
    fn walk(base: &Path, dir: &Path, dest: &Path) -> Check<()> {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            let meta = fs::symlink_metadata(&path)?;
            if meta.is_dir() {
                walk(base, &path, dest)?;
            } else if meta.is_file() {
                let rel = path
                    .strip_prefix(base)?
                    .to_string_lossy()
                    .replace('\\', "/");
                let name = rel.strip_suffix(".payload").unwrap_or(&rel);
                let target = dest.join(name);
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::copy(&path, &target)?;
            }
        }
        Ok(())
    }
    walk(assets, assets, destination)?;
    Ok(destination.to_path_buf())
}

fn change_catalog(engine: &Path) -> Check<String> {
    let path = engine.join("catalog/catalog.json.gz");
    let compressed = fs::read(&path)?;
    let mut decoder = GzDecoder::new(&compressed[..]);
    let mut text = String::new();
    decoder.read_to_string(&mut text)?;
    let mut catalog: Value = serde_json::from_str(&text)?;
    let unique = catalog["unique"]
        .as_object_mut()
        .ok_or("catalog missing unique object")?;
    let current = unique
        .get(CHANGED_SOURCE)
        .and_then(Value::as_str)
        .ok_or("catalog missing CHANGED_SOURCE")?
        .to_uppercase();
    unique.insert(CHANGED_SOURCE.to_owned(), Value::String(current));
    let encoded = serde_json::to_vec(&catalog)?;
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&encoded)?;
    fs::write(&path, encoder.finish()?)?;
    Ok(CHANGED_SOURCE.to_owned())
}

fn change_comment_same_size(path: &Path) -> Check<String> {
    let mut data = fs::read(path)?;
    let original_len = data.len();
    let hash_at = data
        .iter()
        .position(|&b| b == b'#')
        .ok_or_else(|| format!("{} has no comment", path.display()))?;
    let mut idx = hash_at + 1;
    while idx < data.len() && matches!(data[idx], b' ' | b'\r' | b'\n') {
        idx += 1;
    }
    if idx >= data.len() {
        return Err(format!("no comment byte to flip in {}", path.display()).into());
    }
    data[idx] = if data[idx] != b'X' { b'X' } else { b'Y' };
    fs::write(path, &data)?;
    if fs::metadata(path)?.len() as usize != original_len {
        return Err("comment flip changed file size".into());
    }
    Ok(path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file")
        .to_owned())
}

fn change_manifest_same_size(engine: &Path) -> Check<String> {
    let path = engine.join("manifest.json");
    let mut data = fs::read(&path)?;
    let original_len = data.len();
    let idx = data
        .iter()
        .position(|&b| b.is_ascii_hexdigit())
        .ok_or("manifest.json has no hex digit to flip")?;
    data[idx] = if data[idx] != b'0' { b'0' } else { b'1' };
    fs::write(&path, &data)?;
    if fs::metadata(&path)?.len() as usize != original_len {
        return Err("manifest flip changed file size".into());
    }
    Ok("manifest.json".to_owned())
}

struct Controls {
    work: PathBuf,
    patcher_apk: PathBuf,
    cache: mixed::cache::Cache,
    events: Vec<Value>,
}

impl Controls {
    fn new(work: PathBuf, patcher_apk: PathBuf) -> Self {
        Self {
            work,
            patcher_apk,
            cache: mixed::cache::Cache::default(),
            events: Vec::new(),
        }
    }

    fn log(&mut self, case: &str, verdict: &str, detail: Value) {
        let mut entry = Map::new();
        entry.insert("case".into(), json!(case));
        entry.insert("verdict".into(), json!(verdict));
        if let Some(obj) = detail.as_object() {
            for (k, v) in obj {
                entry.insert(k.clone(), v.clone());
            }
        }
        println!("[{verdict}] {case} {detail}");
        self.events.push(Value::Object(entry));
    }

    fn producer(&self, engine: &Path) -> Check<Value> {
        let manifest_sha = sha256_hex(&fs::read(engine.join("manifest.json"))?);
        let files_key = run_artifacts::identity_key(&run_artifacts::tree_manifest(engine, &[])?)?;
        Ok(json!({
            "schema": 1,
            "complete": true,
            "kind": "android",
            "components": {
                "installed_apks": {
                    "base.apk": run_artifacts::file_identity(&self.patcher_apk)?,
                },
                "engine": {
                    "manifest_sha256": manifest_sha,
                    "files_key": files_key,
                },
                "native": {"packaged_in_apks": true},
                "abi": ["control-host"],
            }
        }))
    }

    fn identity(
        &self,
        engine: &Path,
        session: &Path,
        apk: &Path,
        keep: &Path,
        files_override: Option<&Value>,
        producer_override: Option<&Value>,
    ) -> Result<Value, PyError> {
        let files = match files_override {
            Some(v) => v.clone(),
            None => {
                let manifest = mobile_snapshot::verify_snapshot(&session.join("snapshot"))?;
                let mut map = Map::new();
                if let Some(entries) = manifest["files"].as_object() {
                    for (name, item) in entries {
                        map.insert(
                            name.clone(),
                            json!({"size": item["bytes"], "sha256": item["sha256"]}),
                        );
                    }
                }
                Value::Object(map)
            }
        };
        let producer = match producer_override {
            Some(v) => v.clone(),
            None => self
                .producer(engine)
                .map_err(|e| PyError::new("RuntimeError", e.to_string()))?,
        };
        let target = json!({
            "device": "control",
            "provider": "root",
            "android_user": 0,
            "package": "com.tencent.tmgp.osgame",
        });
        let request = json!({"action": "translate", "language": "en", "options": {}});
        let readiness = json!({"control_closed_and_downloads_finished": true});
        let prepared = json!({"root": run_artifacts::file_identity(apk)?});

        let target_s = serde_json::to_string(&target).unwrap();
        let request_s = serde_json::to_string(&request).unwrap();
        let files_s = serde_json::to_string(&files).unwrap();
        let readiness_s = serde_json::to_string(&readiness).unwrap();
        let prepared_s = serde_json::to_string(&prepared).unwrap();
        let producer_s = serde_json::to_string(&producer).unwrap();

        let evidence = build_checkpoint::IdentityEvidence {
            target: &target_s,
            request: &request_s,
            current_files: &files_s,
            readiness: &readiness_s,
            prepared_apks: &prepared_s,
            producer: &producer_s,
        };
        let value = build_checkpoint::measure_identity(
            engine,
            session,
            apk,
            Some(keep),
            &evidence,
            |error, _| error,
        )?;
        if value["reusable"] != Value::Bool(true) {
            return Err(PyError::new(
                "AssertionError",
                format!("identity not reusable: {value}"),
            ));
        }
        Ok(value["identity"].clone())
    }

    fn session(
        &self,
        name: &str,
        dump: &Path,
        engine: &Path,
        apk: &Path,
    ) -> Check<(PathBuf, PathBuf, String, Value)> {
        let session = self.work.join(name);
        let keep = self.work.join(format!("{name}-keep"));
        fs::create_dir(&session)?;
        fs::create_dir(&keep)?;
        mobile_snapshot::extract_snapshot_file(
            &dump.join("device-backup.tar"),
            &session.join("snapshot"),
            SNAPSHOT_BUDGET_BYTES,
        )?;
        let run_id = new_uuid_v4()?;
        let identity = self.identity(engine, &session, apk, &keep, None, None)?;
        mobile_snapshot::checkpoint_snapshot(&session.join("snapshot"), &identity, &run_id, true)?;
        Ok((session, keep, run_id, identity))
    }

    #[allow(clippy::too_many_arguments)]
    fn build(
        &mut self,
        label: &str,
        engine: &Path,
        session: &Path,
        keep: &Path,
        run_id: &str,
        apk: &Path,
        identity: &Value,
    ) -> Check<Value> {
        let started = Instant::now();
        let apk_sha = run_artifacts::file_identity(apk)?["sha256"]
            .as_str()
            .ok_or("missing apk sha256")?
            .to_owned();
        let request = build_checkpoint::Request {
            inputs: build_checkpoint::Inputs {
                engine,
                session,
                keep: Some(keep),
                apk,
                run_id,
                identity,
            },
            apk_sha256: &apk_sha,
            language: "en",
            remove: false,
        };
        let mut measured = None;
        let result = build_checkpoint::build_native(
            &request,
            &self.cache,
            || Ok("2026-12-16T00:00:00Z".to_owned()),
            |error, _| error,
            &mut measured,
        )?;
        if result["reusable"] != Value::Bool(true) {
            return Err(format!("{label}: build result not reusable").into());
        }
        self.log(
            label,
            "BUILT",
            json!({
                "seconds": started.elapsed().as_secs(),
                "attempt": result["attempt"],
                "counts": result["summary"]["counts"],
            }),
        );
        Ok(result)
    }

    #[allow(clippy::too_many_arguments)]
    fn inspect(
        &self,
        engine: &Path,
        session: &Path,
        keep: &Path,
        run_id: &str,
        apk: &Path,
        result: &Value,
        identity: &Value,
    ) -> Result<Value, PyError> {
        let attempt = result["attempt"]
            .as_str()
            .ok_or_else(|| PyError::new("ValueError", "missing attempt"))?;
        let inputs = build_checkpoint::Inputs {
            engine,
            session,
            keep: Some(keep),
            apk,
            run_id,
            identity,
        };
        build_checkpoint::inspect(&inputs, attempt, |error, _| error)
    }

    fn refused<T>(&mut self, case: &str, result: Result<T, PyError>) -> Check<()> {
        match result {
            Err(error) => {
                let text = format!("{}: {}", error.class, error.message);
                let clipped: String = text.chars().take(300).collect();
                self.log(case, "PASS", json!({"refused": clipped}));
                Ok(())
            }
            Ok(_) => {
                self.log(case, "FAIL", json!({"refused": null}));
                Err(format!("{case}: changed input was accepted").into())
            }
        }
    }

    fn payload(result: &Value) -> Check<Value> {
        let root = PathBuf::from(
            result["result_root"]
                .as_str()
                .ok_or("missing result_root")?,
        );
        let hashes: Value = serde_json::from_slice(&fs::read(root.join("staged-hashes.json"))?)?;
        let delta = pristine_delta::read(Path::new(
            result["delta_path"].as_str().ok_or("missing delta_path")?,
        ))?;
        let mut delta_rows: Vec<Value> = delta
            .files
            .iter()
            .map(|entry| {
                let ranges_digest = sha256_hex(
                    &entry
                        .ranges
                        .iter()
                        .flat_map(|(offset, data)| {
                            let mut buf = Vec::with_capacity(8 + data.len());
                            buf.extend_from_slice(&offset.to_le_bytes());
                            buf.extend_from_slice(data);
                            buf
                        })
                        .collect::<Vec<_>>(),
                );
                json!([
                    entry.path,
                    entry.pristine_sha256,
                    entry.staged_sha256,
                    ranges_digest,
                ])
            })
            .collect();
        delta_rows.sort_by_key(|v| v[0].as_str().unwrap_or("").to_owned());

        let assets_value = match &delta.assets {
            None => Value::Null,
            Some(packages) => {
                let mut outer = Map::new();
                let mut pkg_keys: Vec<_> = packages.keys().collect();
                pkg_keys.sort();
                for pkg in pkg_keys {
                    let mut inner = Map::new();
                    let mut asset_keys: Vec<_> = packages[pkg].keys().collect();
                    asset_keys.sort();
                    for asset in asset_keys {
                        let (before, after) = &packages[pkg][asset];
                        inner.insert(asset.clone(), json!([before, after]));
                    }
                    outer.insert(pkg.clone(), Value::Object(inner));
                }
                Value::Object(outer)
            }
        };
        let mut bodies_hasher = Sha256::new();
        if let Some(packages) = &delta.bodies {
            let mut pkg_keys: Vec<_> = packages.keys().collect();
            pkg_keys.sort();
            for pkg in pkg_keys {
                bodies_hasher.update(pkg.as_bytes());
                bodies_hasher.update(b"\0");
                let mut asset_keys: Vec<_> = packages[pkg].keys().collect();
                asset_keys.sort();
                for asset in asset_keys {
                    let body = &packages[pkg][asset];
                    bodies_hasher.update(asset.as_bytes());
                    bodies_hasher.update(b"\0");
                    bodies_hasher.update(body.head_size.to_le_bytes());
                    bodies_hasher.update((body.record.len() as u64).to_le_bytes());
                    bodies_hasher.update(&body.record);
                    bodies_hasher.update((body.chunks.len() as u64).to_le_bytes());
                    for (chunk_id, chunk_bytes) in &body.chunks {
                        bodies_hasher.update(chunk_id.to_le_bytes());
                        bodies_hasher.update((chunk_bytes.len() as u64).to_le_bytes());
                        bodies_hasher.update(chunk_bytes);
                    }
                }
            }
        }
        let mut bodies_digest = String::with_capacity(64);
        for byte in bodies_hasher.finalize() {
            use std::fmt::Write as _;
            let _ = write!(bodies_digest, "{byte:02x}");
        }
        let summary = &result["summary"];
        let mut skipped = Map::new();
        for key in ["text_skipped", "textures_skipped"] {
            if let Some(val) = summary.get(key) {
                skipped.insert(key.into(), val.clone());
            }
        }
        Ok(json!({
            "hashes": hashes,
            "delta": delta_rows,
            "assets": assets_value,
            "bodies": bodies_digest,
            "counts": summary["counts"],
            "skipped": skipped,
        }))
    }

    fn same(&mut self, case: &str, first: &Value, second: &Value) -> Check<()> {
        let a = Self::payload(first)?;
        let b = Self::payload(second)?;
        if a == b {
            let count = a["hashes"].as_object().map_or(0, Map::len);
            self.log(case, "PASS", json!({"files": count, "counts": a["counts"]}));
            return Ok(());
        }
        let mut keys: BTreeSet<String> = BTreeSet::new();
        if let Some(obj) = a["hashes"].as_object() {
            keys.extend(obj.keys().cloned());
        }
        if let Some(obj) = b["hashes"].as_object() {
            keys.extend(obj.keys().cloned());
        }
        let differing: Vec<String> = keys
            .into_iter()
            .filter(|k| a["hashes"].get(k) != b["hashes"].get(k))
            .take(20)
            .collect();
        self.log(
            case,
            "FAIL",
            json!({
                "differing": differing,
                "counts": [a["counts"], b["counts"]],
                "delta_equal": a["delta"] == b["delta"],
            }),
        );
        Err(case.into())
    }
}

fn windows_tree_producer(root: &Path) -> Check<Value> {
    let mut components = Map::new();
    let manifest = run_artifacts::tree_manifest(root, &[])?;
    let files = manifest.as_object().map_or(0, Map::len);
    components.insert(
        "bundle".into(),
        json!({
            "manifest_key": run_artifacts::identity_key(&manifest)?,
            "files": files,
        }),
    );
    let exe_path = std::env::current_exe()?;
    let exe = run_artifacts::file_identity(&exe_path)?;
    components.insert("native".into(), json!({"binary": exe.clone()}));
    components.insert("executable".into(), exe);
    Ok(json!({
        "schema": 1,
        "complete": true,
        "kind": "windows-frozen",
        "components": components,
    }))
}

fn windows_case(controls: &mut Controls, repo: &Path, work: &Path) -> Check<()> {
    let mut producers: BTreeMap<&str, Value> = BTreeMap::new();
    for label in ["base", "catalog", "same-size"] {
        let root = work.join(format!("windows-{label}"));
        for name in ["flutter", "rust", "resources"] {
            copy_tree(
                &repo.join(name),
                &root.join(name),
                &["__pycache__", "target", "build", ".dart_tool"],
            )?;
        }
        if label == "catalog" {
            change_catalog(&root.join("resources"))?;
        } else if label == "same-size" {
            change_comment_same_size(&root.join("rust/hokace/Cargo.toml"))?;
        }
        producers.insert(label, windows_tree_producer(&root)?);
    }
    let mut key_map = Map::new();
    let mut unique_keys = BTreeSet::new();
    for (label, value) in &producers {
        let key = run_artifacts::identity_key(value)?;
        unique_keys.insert(key.clone());
        key_map.insert((*label).to_owned(), json!(&key[..16]));
    }
    let distinct = unique_keys.len() == 3;
    controls.log(
        "windows producer changes for both engine changes",
        if distinct { "PASS" } else { "FAIL" },
        json!({"keys": key_map}),
    );
    if !distinct {
        return Err("windows producer keys were not distinct".into());
    }

    let make_id = |producer: &Value| -> Result<Value, PyError> {
        run_artifacts::make_input_identity(run_artifacts::Inputs {
            target: json!({
                "device": "control",
                "android_user": 0,
                "package": "com.tencent.tmgp.osgame",
                "provider": "adb",
            }),
            request: json!({
                "action": "translate",
                "language": "en",
                "options": {
                    "fit_only": false,
                    "cycle_assets": [],
                    "normal_manifest": "saved-intent",
                },
            }),
            game: json!({
                "files": {"packages/1/1.db": {"size": 1, "sha256": "0".repeat(64)}},
                "readiness": "control",
            }),
            apks: json!({"normal": {"sha256": "1".repeat(64)}}),
            delta: Value::Null,
            translation: json!({"scope": "complete-producer"}),
            producer: producer.clone(),
        })
    };

    let staged = work.join("windows-staged");
    fs::create_dir(&staged)?;
    fs::write(staged.join("out.bin"), b"staged control payload")?;
    fs::write(staged.join("delta.pending.bin"), b"staged control delta")?;
    fs::write(
        staged.join("device_patch_summary.json"),
        run_artifacts::canonical_bytes(&json!({"control": true}))?,
    )?;
    let refs = json!({
        "summary": "device_patch_summary.json",
        "delta": "delta.pending.bin",
        "manifest": "expected-output-manifest.json",
    });
    let tree = run_artifacts::tree_manifest(&staged, &[])?;
    let mut files = Map::new();
    if let Some(obj) = tree.as_object() {
        for (k, v) in obj {
            if k != "device_patch_summary.json" && k != "delta.pending.bin" {
                files.insert(k.clone(), v.clone());
            }
        }
    }
    fs::write(
        staged.join("expected-output-manifest.json"),
        run_artifacts::canonical_bytes(&json!({"schema": 1, "files": files}))?,
    )?;
    let base_id = make_id(&producers["base"])?;
    run_artifacts::publish_receipt(
        &staged,
        &base_id,
        &new_uuid_v4()?,
        "staged",
        Some(&refs),
        None,
        None,
    )?;
    run_artifacts::verify_receipt(&staged, Some(&base_id), None, Some("staged"))?;
    for label in ["catalog", "same-size"] {
        let changed_id = make_id(&producers[label])?;
        controls.refused(
            &format!("windows staged receipt under the {label} producer"),
            run_artifacts::verify_receipt(&staged, Some(&changed_id), None, Some("staged")),
        )?;
    }
    Ok(())
}

struct Args {
    game_a: PathBuf,
    game_b: PathBuf,
    work: PathBuf,
    engine_assets: Option<PathBuf>,
    apk: Option<PathBuf>,
}

fn parse_args() -> Check<Args> {
    let mut game_a = None;
    let mut game_b = None;
    let mut work = None;
    let mut engine_assets = None;
    let mut apk = None;
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--game-a" => {
                game_a = Some(PathBuf::from(args.next().ok_or("--game-a requires path")?))
            }
            "--game-b" => {
                game_b = Some(PathBuf::from(args.next().ok_or("--game-b requires path")?))
            }
            "--work" => work = Some(PathBuf::from(args.next().ok_or("--work requires path")?)),
            "--engine-assets" => {
                engine_assets = Some(PathBuf::from(
                    args.next().ok_or("--engine-assets requires path")?,
                ))
            }
            "--apk" => apk = Some(PathBuf::from(args.next().ok_or("--apk requires path")?)),
            other => {
                return Err(format!(
                    "Unknown argument {other}. Usage: check_changed_input_controls --game-a <dir> --game-b <dir> --work <empty-dir-outside-repo> [--engine-assets <dir>] [--apk <path>]"
                )
                .into());
            }
        }
    }
    Ok(Args {
        game_a: game_a.ok_or("--game-a is required")?,
        game_b: game_b.ok_or("--game-b is required")?,
        work: work.ok_or("--work is required")?,
        engine_assets,
        apk,
    })
}

fn run() -> Check<ExitCode> {
    let args = parse_args()?;
    let (game_a, game_b, work_arg) = (args.game_a, args.game_b, args.work);
    let repo = pyos::resolve(&repo_root());
    let work = pyos::resolve(&work_arg);
    if work.starts_with(&repo) || (work.exists() && fs::read_dir(&work)?.next().is_some()) {
        return Err("--work must be a new or empty folder outside the repository".into());
    }
    fs::create_dir_all(&work)?;

    let engine_assets = args.engine_assets.unwrap_or_else(|| {
        repo.join("flutter/build/app/generated/engine-assets/engine")
    });
    let e1 = unpack_engine(&engine_assets, &work.join("engine-e1"))?;
    let e2 = work.join("engine-e2");
    copy_tree(&e1, &e2, &[])?;
    let changed_source = change_catalog(&e2)?;
    let e3 = work.join("engine-e3");
    copy_tree(&e1, &e3, &[])?;
    let changed_tool = change_manifest_same_size(&e3)?;

    let patcher_apk = args
        .apk
        .unwrap_or_else(|| repo.join("artifacts/hok-ace-patch.apk"));
    let mut controls = Controls::new(work.clone(), patcher_apk);

    let mut apks: BTreeMap<&str, PathBuf> = BTreeMap::new();
    for (label, dump) in [("a", &game_a), ("b", &game_b)] {
        let record: Value = serde_json::from_slice(&fs::read(dump.join("snapshot.json"))?)?;
        let apk = PathBuf::from(record["normal_apk"].as_str().ok_or("missing normal_apk")?);
        let expected_sha = record["normal_apk_sha256"]
            .as_str()
            .ok_or("missing normal_apk_sha256")?;
        if run_artifacts::file_identity(&apk)?["sha256"].as_str() != Some(expected_sha) {
            return Err(format!("{} is not the dump's normal APK", apk.display()).into());
        }
        apks.insert(label, apk);
    }
    controls.log(
        "setup",
        "INFO",
        json!({
            "changed_source": changed_source,
            "changed_tool": changed_tool,
            "apks": {"a": apks["a"].to_string_lossy(), "b": apks["b"].to_string_lossy()},
        }),
    );

    // 1. Same inputs.
    let (s1, k1, run1, id_a) = controls.session("s1", &game_a, &e1, &apks["a"])?;
    let r1 = controls.build(
        "build A (engine 1)",
        &e1,
        &s1,
        &k1,
        &run1,
        &apks["a"],
        &id_a,
    )?;
    let reused = controls.inspect(&e1, &s1, &k1, &run1, &apks["a"], &r1, &id_a)?;
    let ok = reused["attempt"] == r1["attempt"] && reused["reusable"] == Value::Bool(true);
    controls.log(
        "same inputs reuse the saved build, no staging call",
        if ok { "PASS" } else { "FAIL" },
        json!({}),
    );
    if !ok {
        return Err("saved build was not reused".into());
    }

    // 2. Game change A -> B, measured live by the coordinator.
    let retired = work.join("s2-b-snapshot");
    mobile_snapshot::extract_snapshot_file(
        &game_b.join("device-backup.tar"),
        &retired,
        SNAPSHOT_BUDGET_BYTES,
    )?;
    let live_b_manifest = mobile_snapshot::verify_snapshot(&retired)?;
    let mut live_b_map = Map::new();
    if let Some(entries) = live_b_manifest["files"].as_object() {
        for (name, item) in entries {
            live_b_map.insert(
                name.clone(),
                json!({"size": item["bytes"], "sha256": item["sha256"]}),
            );
        }
    }
    let live_b = Value::Object(live_b_map);
    controls.refused(
        "game A->B: identity over the old snapshot",
        controls.identity(&e1, &s1, &apks["a"], &k1, Some(&live_b), None),
    )?;
    fs::rename(s1.join("snapshot"), s1.join("snapshot-retired-a"))?;
    fs::rename(&retired, s1.join("snapshot"))?;
    let id_b_in_s1 = controls.identity(&e1, &s1, &apks["b"], &k1, None, None)?;
    mobile_snapshot::checkpoint_snapshot(&s1.join("snapshot"), &id_b_in_s1, &run1, true)?;
    controls.refused(
        "game A->B: old build under the new identity",
        controls.inspect(&e1, &s1, &k1, &run1, &apks["b"], &r1, &id_b_in_s1),
    )?;
    let r2 = controls.build(
        "rebuild B in the continued session",
        &e1,
        &s1,
        &k1,
        &run1,
        &apks["b"],
        &id_b_in_s1,
    )?;
    let (s2, k2, run2, id_b) = controls.session("s2", &game_b, &e1, &apks["b"])?;
    let r3 = controls.build(
        "fresh build B (engine 1)",
        &e1,
        &s2,
        &k2,
        &run2,
        &apks["b"],
        &id_b,
    )?;
    controls.same("game A->B: rebuild equals fresh build", &r2, &r3)?;

    // 3. Same-size game change.
    let target_name = live_b
        .as_object()
        .ok_or("live_b not object")?
        .iter()
        .find(|(name, item)| {
            name.starts_with("packages/") && item["size"].as_u64().unwrap_or(0) > 0
        })
        .map(|(name, _)| name.clone())
        .ok_or("no non-empty package file in live_b")?;
    let mut changed = live_b.clone();
    changed[&target_name]["sha256"] = Value::String("f".repeat(64));
    controls.refused(
        &format!("same-size game change ({target_name})"),
        controls.identity(&e1, &s2, &apks["b"], &k2, Some(&changed), None),
    )?;

    // 4. Engine change: one catalog string.
    let id_b_e2 = controls.identity(&e2, &s2, &apks["b"], &k2, None, None)?;
    controls.refused(
        "engine change: saved build under the new engine",
        controls.inspect(&e2, &s2, &k2, &run2, &apks["b"], &r3, &id_b_e2),
    )?;
    let r3_root = PathBuf::from(r3["result_root"].as_str().ok_or("missing r3 result_root")?);
    let completion = run_artifacts::file_identity(&r3_root.join("build-receipt.json"))?["sha256"]
        .as_str()
        .ok_or("missing receipt sha256")?
        .to_owned();
    let copy_inputs = build_checkpoint::Inputs {
        engine: &e2,
        session: &s2,
        keep: Some(&k2),
        apk: &apks["b"],
        run_id: &run2,
        identity: &id_b_e2,
    };
    controls.refused(
        "engine change: completed-output copy",
        build_checkpoint::copy_completed(&copy_inputs, &r3_root, &completion, |error, _| error),
    )?;
    mobile_snapshot::checkpoint_snapshot(&s2.join("snapshot"), &id_b_e2, &run2, false)?;
    controls.log("engine change keeps the snapshot", "PASS", json!({}));
    let r4 = controls.build(
        "rebuild B with engine 2 in the continued session",
        &e2,
        &s2,
        &k2,
        &run2,
        &apks["b"],
        &id_b_e2,
    )?;
    let (s3, k3, run3, id_b_fresh_e2) = controls.session("s3", &game_b, &e2, &apks["b"])?;
    let r5 = controls.build(
        "fresh build B (engine 2)",
        &e2,
        &s3,
        &k3,
        &run3,
        &apks["b"],
        &id_b_fresh_e2,
    )?;
    controls.same("engine change: rebuild equals fresh build", &r4, &r5)?;
    let before = Controls::payload(&r3)?["hashes"].clone();
    let after = Controls::payload(&r4)?["hashes"].clone();
    let mut keys: BTreeSet<String> = BTreeSet::new();
    if let Some(obj) = before.as_object() {
        keys.extend(obj.keys().cloned());
    }
    if let Some(obj) = after.as_object() {
        keys.extend(obj.keys().cloned());
    }
    let moved: Vec<String> = keys
        .into_iter()
        .filter(|k| before.get(k) != after.get(k))
        .collect();
    controls.log(
        "engine change reaches the output",
        if !moved.is_empty() { "PASS" } else { "FAIL" },
        json!({"changed_files": moved}),
    );
    if moved.is_empty() {
        return Err("the catalog change did not reach the staged output".into());
    }

    // 5. Same-size engine change.
    let e1_producer = controls.producer(&e1)?;
    controls.refused(
        "same-size engine change: identity with the old producer",
        controls.identity(&e3, &s2, &apks["b"], &k2, None, Some(&e1_producer)),
    )?;
    let id_b_e3 = controls.identity(&e3, &s2, &apks["b"], &k2, None, None)?;
    controls.refused(
        "same-size engine change: saved build",
        controls.inspect(&e3, &s2, &k2, &run2, &apks["b"], &r3, &id_b_e3),
    )?;

    // 6. Windows producer & receipt refusal.
    windows_case(&mut controls, &repo, &work)?;

    let report_path = work.join("report.json");
    fs::write(
        &report_path,
        serde_json::to_string_pretty(&controls.events)?,
    )?;
    let failed = controls
        .events
        .iter()
        .filter(|e| e["verdict"] == "FAIL")
        .count();
    let passed = controls
        .events
        .iter()
        .filter(|e| e["verdict"] == "PASS")
        .count();
    println!(
        "{}: {passed} checks passed; report {}",
        if failed > 0 { "FAIL" } else { "PASS" },
        report_path.display()
    );
    Ok(if failed > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_v4_format_is_valid() {
        let id = new_uuid_v4().expect("uuid");
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
    }

    #[test]
    fn windows_tree_producer_and_receipt_refusal_work_offline() {
        let temp =
            std::env::temp_dir().join(format!("hokace-controls-test-{}", new_uuid_v4().unwrap()));
        let fake_repo = temp.join("repo");
        fs::create_dir_all(fake_repo.join("flutter")).unwrap();
        fs::create_dir_all(fake_repo.join("rust/hokace")).unwrap();
        fs::create_dir_all(fake_repo.join("resources/catalog")).unwrap();
        fs::write(fake_repo.join("flutter/pubspec.yaml"), b"name: hokace_patcher\n").unwrap();
        fs::write(
            fake_repo.join("rust/hokace/Cargo.toml"),
            b"# comment\n[workspace]\n",
        )
        .unwrap();
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(br#"{"unique":{"\u53d6\u6d88":"Cancel"}}"#)
            .unwrap();
        fs::write(
            fake_repo.join("resources/catalog/catalog.json.gz"),
            enc.finish().unwrap(),
        )
        .unwrap();

        let work = temp.join("work");
        fs::create_dir_all(&work).unwrap();
        let mut controls = Controls::new(work.clone(), temp.join("unused.apk"));
        let res = windows_case(&mut controls, &fake_repo, &work);
        let _ = fs::remove_dir_all(&temp);
        res.expect("offline windows_case should pass");
    }
}
