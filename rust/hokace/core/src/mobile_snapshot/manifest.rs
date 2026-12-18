//! Snapshot manifest schema 1/2 validation, stored-subset queries, and package materialization.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::scan::PyError;

use super::{MAX_FILES, validate_path, value_error};

pub(super) fn is_lower_hex_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn validate_file_entry(entry: &Value) -> Result<(), PyError> {
    let Some(obj) = entry.as_object() else {
        return Err(value_error("Unsupported snapshot manifest"));
    };
    if obj.get("bytes").and_then(Value::as_u64).is_none() {
        return Err(value_error("Unsupported snapshot manifest"));
    }
    let Some(sha) = obj.get("sha256").and_then(Value::as_str) else {
        return Err(value_error("Unsupported snapshot manifest"));
    };
    if !is_lower_hex_sha256(sha) {
        return Err(value_error("Unsupported snapshot manifest"));
    }
    Ok(())
}

/// Return the validated manifest schema version (`1` or `2`).
pub fn manifest_schema(manifest: &Value) -> Result<u64, PyError> {
    let Some(map) = manifest.as_object() else {
        return Err(value_error("Unsupported snapshot manifest"));
    };
    match map.get("schema") {
        // Schema 1 keeps Python's `== 1` acceptance (`true` and `1.0`) for harness parity.
        Some(Value::Bool(true)) => Ok(1),
        Some(Value::Number(n)) if n.as_f64() == Some(1.0) => Ok(1),
        Some(Value::Number(n)) if n.as_u64() == Some(2) => Ok(2),
        _ => Err(value_error("Unsupported snapshot manifest")),
    }
}

/// Extract `<pkg>` from a canonical `packages/<pkg>/<rest>` relative path.
pub fn package_of_path(path: &str) -> Option<&str> {
    let rest = path.strip_prefix("packages/")?;
    let (pkg, tail) = rest.split_once('/')?;
    (!pkg.is_empty() && !tail.is_empty()).then_some(pkg)
}

/// Return the canonical sorted set of snapshot-relative paths materialized on disk.
///
/// - Schema 1: must not contain `"stored"`; every file in `"files"` is stored.
/// - Schema 2: must contain top-level `"stored"` as a sorted, duplicate-free array of canonical
///   relative paths that are a subset of `"files"`, and every entry in `"files"` must be valid.
pub fn stored_paths(manifest: &Value) -> Result<BTreeSet<String>, PyError> {
    let schema = manifest_schema(manifest)?;
    let map = manifest
        .as_object()
        .ok_or_else(|| value_error("Unsupported snapshot manifest"))?;
    let files = map
        .get("files")
        .and_then(Value::as_object)
        .ok_or_else(|| value_error("Unsupported snapshot manifest"))?;
    if files.is_empty() || files.len() > MAX_FILES {
        return Err(value_error("Unsupported snapshot manifest"));
    }
    for (name, entry) in files {
        validate_path(name, false)?;
        if schema == 2 {
            validate_file_entry(entry)?;
        }
    }
    if schema == 1 {
        if map.contains_key("stored") {
            return Err(value_error("Unsupported snapshot manifest"));
        }
        return Ok(files.keys().cloned().collect());
    }
    let Some(raw_stored) = map.get("stored").and_then(Value::as_array) else {
        return Err(value_error("Unsupported snapshot manifest"));
    };
    if raw_stored.len() > files.len() {
        return Err(value_error("Unsupported snapshot manifest"));
    }
    let mut stored = BTreeSet::new();
    let mut prev: Option<&str> = None;
    for item in raw_stored {
        let Some(path) = item.as_str() else {
            return Err(value_error("Unsupported snapshot manifest"));
        };
        validate_path(path, false)?;
        if !files.contains_key(path) {
            return Err(value_error("Unsupported snapshot manifest"));
        }
        if let Some(last) = prev
            && last >= path
        {
            return Err(value_error("Unsupported snapshot manifest"));
        }
        prev = Some(path);
        stored.insert(path.to_owned());
    }
    Ok(stored)
}

/// Return package IDs (`packages/<id>/...`) whose every full-manifest file is in `stored`.
pub fn materialized_packages(manifest: &Value) -> Result<BTreeSet<String>, PyError> {
    let stored = stored_paths(manifest)?;
    let files = manifest
        .get("files")
        .and_then(Value::as_object)
        .ok_or_else(|| value_error("Unsupported snapshot manifest"))?;
    let mut complete: BTreeMap<&str, bool> = BTreeMap::new();
    for name in files.keys() {
        if let Some(pkg) = package_of_path(name) {
            let is_stored = stored.contains(name);
            complete
                .entry(pkg)
                .and_modify(|all| *all &= is_stored)
                .or_insert(is_stored);
        }
    }
    Ok(complete
        .into_iter()
        .filter_map(|(pkg, all)| all.then(|| pkg.to_owned()))
        .collect())
}

/// Fail closed with `PatchError` if any requested package present in `manifest["files"]` is not
/// fully materialized in `stored`.
pub fn require_materialized_packages<'a>(
    manifest: &Value,
    packages: impl IntoIterator<Item = &'a str>,
) -> Result<(), PyError> {
    let materialized = materialized_packages(manifest)?;
    let files = manifest
        .get("files")
        .and_then(Value::as_object)
        .ok_or_else(|| value_error("Unsupported snapshot manifest"))?;
    let listed: BTreeSet<&str> = files.keys().filter_map(|p| package_of_path(p)).collect();
    let mut missing: Vec<&str> = packages
        .into_iter()
        .filter(|pkg| listed.contains(*pkg) && !materialized.contains(*pkg))
        .collect();
    missing.sort_unstable();
    missing.dedup();
    if !missing.is_empty() {
        return Err(PyError::new(
            "PatchError",
            format!(
                "Snapshot is missing required package files: {}",
                missing.join(", ")
            ),
        ));
    }
    Ok(())
}

/// Fail closed with `PatchError` if `relative` exists in `manifest["files"]` but is omitted from
/// `stored`.
pub fn require_stored_if_listed(manifest: &Value, relative: &str) -> Result<(), PyError> {
    let stored = stored_paths(manifest)?;
    let listed = manifest
        .get("files")
        .and_then(Value::as_object)
        .is_some_and(|files| files.contains_key(relative));
    if listed && !stored.contains(relative) {
        return Err(PyError::new(
            "PatchError",
            format!("Snapshot is missing required file: {relative}"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use serde_json::{Map, Value, json};
    use sha2::{Digest, Sha256};

    use super::*;
    use crate::mobile_snapshot::{
        checkpoint_snapshot, read_manifest, removal, translation, verify_snapshot,
    };

    fn tmp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "hokace_manifest_test_{label}_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    fn sha_hex(bytes: &[u8]) -> String {
        let mut out = String::with_capacity(64);
        for b in Sha256::digest(bytes) {
            out.push_str(&format!("{b:02x}"));
        }
        out
    }

    fn write_file(root: &std::path::Path, rel: &str, bytes: &[u8]) -> Value {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("mkdir parent");
        }
        fs::write(&path, bytes).expect("write");
        json!({"bytes": bytes.len() as u64, "sha256": sha_hex(bytes)})
    }

    fn sample_identity(manifest: &Value) -> Value {
        let mut game_files = Map::new();
        for (k, v) in manifest["files"].as_object().unwrap() {
            game_files.insert(
                k.clone(),
                json!({"size": v["bytes"], "sha256": v["sha256"]}),
            );
        }
        let h = "a".repeat(64);
        json!({
            "schema": 1,
            "target": {
                "package": "com.tencent.tmgp.sgame",
                "android_user": 0,
                "device": "dev-1",
                "provider": "shizuku"
            },
            "request": {
                "action": "translate",
                "language": "en",
                "options": {}
            },
            "game": {"files": game_files, "readiness": {"ok": true}},
            "apks": {"base.apk": {"size": 10, "sha256": h}},
            "delta": null,
            "translation": {"catalog": {"size": 10, "sha256": h}},
            "producer": {
                "schema": 1,
                "complete": true,
                "kind": "android",
                "components": {
                    "installed_apks": {"base.apk": {"size": 10, "sha256": h}},
                    "engine": {"manifest_sha256": h, "files_key": h},
                    "native": {"packaged_in_apks": true},
                    "abi": ["arm64-v8a"]
                }
            }
        })
    }

    #[test]
    fn schema1_is_full_and_rejects_stored_field() {
        let h1 = sha_hex(b"one");
        let h2 = sha_hex(b"two");
        let m1 = json!({
            "schema": 1,
            "files": {
                "packages/1/1.db": {"bytes": 3, "sha256": h1},
                "packages/1/1.info": {"bytes": 3, "sha256": h2},
            },
            "directories": ["packages", "packages/1"],
            "bytes": 6,
            "game_info": {"version": "1.0"}
        });
        let stored = stored_paths(&m1).expect("schema 1 stored");
        assert_eq!(stored.len(), 2);
        assert!(stored.contains("packages/1/1.db"));
        assert!(stored.contains("packages/1/1.info"));

        let mut bad = m1.clone();
        bad["stored"] = json!(["packages/1/1.db"]);
        assert!(stored_paths(&bad).is_err());
    }

    #[test]
    fn schema2_validates_stored_subset_order_uniqueness_and_materialized_packages() {
        let h = sha_hex(b"payload");
        let manifest = json!({
            "schema": 2,
            "files": {
                "packages/1/1.db": {"bytes": 7, "sha256": h},
                "packages/1/1.info": {"bytes": 7, "sha256": h},
                "packages/2/2.db": {"bytes": 7, "sha256": h},
                "packages/2/2.info": {"bytes": 7, "sha256": h},
                "packages/3/3.db": {"bytes": 7, "sha256": h},
                "Watchdog/BrokenList.db": {"bytes": 7, "sha256": h}
            },
            "stored": [
                "Watchdog/BrokenList.db",
                "packages/1/1.db",
                "packages/1/1.info",
                "packages/2/2.info"
            ],
            "directories": ["Watchdog", "packages", "packages/1", "packages/2", "packages/3"],
            "bytes": 42,
            "game_info": {"version": "1.0"}
        });
        let stored = stored_paths(&manifest).expect("valid schema 2");
        assert_eq!(stored.len(), 4);
        let mats = materialized_packages(&manifest).expect("materialized");
        assert_eq!(mats, BTreeSet::from(["1".to_owned()]));

        // Package 1 is materialized; packages 2 (partial shard) and 3 (absent) must fail closed.
        require_materialized_packages(&manifest, ["1"]).expect("pkg 1 ok");
        let err = require_materialized_packages(&manifest, ["1", "2", "3"]).unwrap_err();
        assert_eq!(err.class, "PatchError");
        assert!(err.message.contains("2, 3"));

        // Unsorted stored rejected.
        let mut unsorted = manifest.clone();
        unsorted["stored"] = json!(["packages/1/1.info", "packages/1/1.db"]);
        assert!(stored_paths(&unsorted).is_err());

        // Duplicate stored rejected.
        let mut dup = manifest.clone();
        dup["stored"] = json!(["packages/1/1.db", "packages/1/1.db"]);
        assert!(stored_paths(&dup).is_err());

        // Stored path not in files rejected.
        let mut unknown = manifest.clone();
        unknown["stored"] = json!(["packages/9/9.db"]);
        assert!(stored_paths(&unknown).is_err());
    }

    #[test]
    fn verify_and_checkpoint_schema2_stored_subset_and_full_identity() {
        let root = tmp_dir("schema2_verify_cp");
        let e1_db = write_file(&root, "packages/1/1.db", b"pkg1-db");
        let e1_info = write_file(&root, "packages/1/1.info", br#"{"version":"1.0"}"#);
        let e_wd = write_file(&root, "Watchdog/BrokenList.db", b"wd");
        // Package 2 is in full manifest, NOT stored on disk.
        let e2_db = json!({"bytes": 9, "sha256": sha_hex(b"pkg2-live")});

        let manifest = json!({
            "schema": 2,
            "files": {
                "packages/1/1.db": e1_db,
                "packages/1/1.info": e1_info,
                "packages/2/2.db": e2_db,
                "Watchdog/BrokenList.db": e_wd
            },
            "stored": [
                "Watchdog/BrokenList.db",
                "packages/1/1.db",
                "packages/1/1.info"
            ],
            "directories": ["Watchdog", "packages", "packages/1", "packages/2"],
            "bytes": 35,
            "game_info": {"version": "1.0"}
        });
        fs::write(
            root.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();

        // read_manifest and verify_snapshot succeed for stored subset.
        let parsed = read_manifest(&root).expect("read schema 2");
        assert_eq!(parsed["schema"], 2);
        verify_snapshot(&root).expect("verify schema 2");

        // Checkpoint publishes receipt with ONLY stored + manifest.json, while identity keeps full files.
        let identity = sample_identity(&manifest);
        let (receipt, _) =
            checkpoint_snapshot(&root, &identity, "run-s2", true).expect("publish checkpoint");
        let artifacts = receipt["artifacts"].as_object().unwrap();
        assert!(artifacts.contains_key("manifest.json"));
        assert!(artifacts.contains_key("packages/1/1.db"));
        assert!(artifacts.contains_key("packages/1/1.info"));
        assert!(artifacts.contains_key("Watchdog/BrokenList.db"));
        assert!(!artifacts.contains_key("packages/2/2.db"));
        assert!(
            receipt["identity"]["game"]["files"]
                .as_object()
                .unwrap()
                .contains_key("packages/2/2.db")
        );

        // Reuse succeeds with matching full identity.
        checkpoint_snapshot(&root, &identity, "run-s2", false).expect("reuse checkpoint");

        // Changing a NON-stored live file in identity["game"]["files"] is still detected!
        let mut updated_identity = identity.clone();
        updated_identity["game"]["files"]["packages/2/2.db"]["sha256"] =
            json!(sha_hex(b"pkg2-updated"));
        let err = checkpoint_snapshot(&root, &updated_identity, "run-s2", false).unwrap_err();
        assert_eq!(err.class, "ArtifactError");

        // Extra file on disk (even if listed in full manifest) is rejected by verify_snapshot.
        write_file(&root, "packages/2/2.db", b"pkg2-live");
        assert!(verify_snapshot(&root).is_err());
        fs::remove_file(root.join("packages/2/2.db")).unwrap();

        // Tampered stored file is rejected.
        fs::write(root.join("packages/1/1.db"), b"tamperd").unwrap();
        assert!(verify_snapshot(&root).is_err());
        fs::write(root.join("packages/1/1.db"), b"pkg1-db").unwrap();

        // Missing stored file is rejected.
        fs::remove_file(root.join("packages/1/1.db")).unwrap();
        assert!(verify_snapshot(&root).is_err());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn translation_prepare_and_unfinished_download_respect_schema2_stored_subset() {
        let root = tmp_dir("schema2_prepare");
        let snapshot = root.join("snapshot");
        let e1_db = write_file(&snapshot, "packages/1/1.db", b"pkg1-db");
        let e1_info = write_file(&snapshot, "packages/1/1.info", br#"{"version":"1.0"}"#);
        let e2_info = write_file(&snapshot, "packages/2/2.info", br#"{"version":"1.0"}"#);
        let e2_db = json!({"bytes": 9, "sha256": sha_hex(b"pkg2-live")});
        let apk = root.join("base.apk");
        fs::write(&apk, b"apk-bytes").unwrap();

        let manifest = json!({
            "schema": 2,
            "files": {
                "packages/1/1.db": e1_db,
                "packages/1/1.info": e1_info,
                "packages/2/2.db": e2_db,
                "packages/2/2.info": e2_info,
                "Watchdog/BrokenList.db": {"bytes": 2, "sha256": sha_hex(b"wd")}
            },
            "stored": [
                "packages/1/1.db",
                "packages/1/1.info",
                "packages/2/2.info"
            ],
            "directories": ["Watchdog", "packages", "packages/1", "packages/2"],
            "bytes": 50,
            "game_info": {"version": "1.0"}
        });

        // Package 2 has 2.info on disk and 2.db in manifest["files"]: not an unfinished download.
        removal::refuse_unfinished_download(&snapshot.join("packages"), &manifest)
            .expect("not unfinished when db is in full manifest");

        // Missing Watchdog/BrokenList.db in stored fails closed when required.
        let wd_err = require_stored_if_listed(&manifest, "Watchdog/BrokenList.db").unwrap_err();
        assert_eq!(wd_err.class, "PatchError");

        // translation::prepare writes only stored packages into control.json verified_source_files.
        let restored = json!({"mode": "direct", "sha256": {}, "deleted": []});
        translation::prepare(&root, &apk, &sha_hex(b"apk-bytes"), &manifest, &restored)
            .expect("prepare");
        let control: Value =
            serde_json::from_slice(&fs::read(root.join("control.json")).unwrap()).unwrap();
        let verified = control["verified_source_files"].as_object().unwrap();
        assert!(verified.contains_key("1/1.db"));
        assert!(verified.contains_key("1/1.info"));
        assert!(verified.contains_key("2/2.info"));
        assert!(!verified.contains_key("2/2.db"));

        // If restored["sha256"] references a non-materialized package (pkg 2), prepare fails closed.
        let root2 = tmp_dir("schema2_prepare_fail");
        fs::create_dir_all(root2.join("snapshot/packages")).unwrap();
        let bad_restored =
            json!({"mode": "direct", "sha256": {"2/2.db": sha_hex(b"x")}, "deleted": []});
        let err = translation::prepare(
            &root2,
            &apk,
            &sha_hex(b"apk-bytes"),
            &manifest,
            &bad_restored,
        )
        .unwrap_err();
        assert_eq!(err.class, "PatchError");

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&root2);
    }

    #[test]
    fn translation_prepare_allows_unstored_shards_when_metadata_index_is_stored() {
        let root = tmp_dir("schema2_prepare_meta_index");
        let snapshot = root.join("snapshot");
        let e1_db = write_file(&snapshot, "packages/1/1.db", b"pkg1-db");
        let e1_info = write_file(&snapshot, "packages/1/1.info", br#"{"version":"1.0"}"#);
        let e1_shard = write_file(&snapshot, "packages/1/1_0.db", b"pkg1-shard");
        let e2_db = write_file(&snapshot, "packages/2/2.db", b"pkg2-index");
        let e2_info = write_file(&snapshot, "packages/2/2.info", br#"{"version":"1.0"}"#);
        let e2_shard = json!({"bytes": 12, "sha256": sha_hex(b"pkg2-shard!!")});
        let apk = root.join("base.apk");
        fs::write(&apk, b"apk-bytes").unwrap();

        let manifest = json!({
            "schema": 2,
            "files": {
                "packages/1/1.db": e1_db,
                "packages/1/1.info": e1_info,
                "packages/1/1_0.db": e1_shard,
                "packages/2/2.db": e2_db,
                "packages/2/2.info": e2_info,
                "packages/2/2_0.db": e2_shard
            },
            "stored": [
                "packages/1/1.db",
                "packages/1/1.info",
                "packages/1/1_0.db",
                "packages/2/2.db",
                "packages/2/2.info"
            ],
            "directories": ["packages", "packages/1", "packages/2"],
            "bytes": 80,
            "game_info": {"version": "1.0"}
        });

        let restored = json!({"mode": "direct", "sha256": {}, "deleted": []});
        translation::prepare(&root, &apk, &sha_hex(b"apk-bytes"), &manifest, &restored)
            .expect("prepare succeeds when unselected pkg 2 has metadata index stored and shard unstored");
        let control: Value =
            serde_json::from_slice(&fs::read(root.join("control.json")).unwrap()).unwrap();
        let verified = control["verified_source_files"].as_object().unwrap();
        assert!(verified.contains_key("1/1.db"));
        assert!(verified.contains_key("1/1_0.db"));
        assert!(verified.contains_key("2/2.db"));
        assert!(verified.contains_key("2/2.info"));
        assert!(!verified.contains_key("2/2_0.db"));

        // If restored["sha256"] references pkg 2 (whose shard is unstored), prepare fails closed.
        let root2 = tmp_dir("schema2_prepare_meta_index_fail");
        fs::create_dir_all(root2.join("snapshot/packages")).unwrap();
        let bad_restored =
            json!({"mode": "direct", "sha256": {"2/2.db": sha_hex(b"x")}, "deleted": []});
        let err = translation::prepare(
            &root2,
            &apk,
            &sha_hex(b"apk-bytes"),
            &manifest,
            &bad_restored,
        )
        .unwrap_err();
        assert_eq!(err.class, "PatchError");

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&root2);
    }

    #[test]
    fn redownload_plan_skips_unselected_package_shards_and_fails_closed_on_missing_index() {
        use flate2::Compression;
        use flate2::write::GzEncoder;
        use std::io::Write;

        let root = tmp_dir("selective_redownload_plan");
        let engine = root.join("engine");
        let session = root.join("session");
        let keep = root.join("keep");
        fs::create_dir_all(&keep).unwrap();

        for lang_code in ["en", "id"] {
            let lang = crate::languages::get(lang_code).unwrap();
            let dir = engine.join(lang.catalog);
            fs::create_dir_all(&dir).unwrap();
            let raw = json!({
                "schema": 1,
                "unique": {},
                "contextual": [],
                "table_hashes": [],
                "graphics": []
            })
            .to_string();
            let mut gz = GzEncoder::new(Vec::new(), Compression::default());
            gz.write_all(raw.as_bytes()).unwrap();
            fs::write(dir.join("catalog.json.gz"), gz.finish().unwrap()).unwrap();
        }

        const BASE_DATA_OFFSET: usize = 106_496;
        const ENTRY_SIZE: usize = 128;
        let stopper = (BASE_DATA_OFFSET + ENTRY_SIZE) as u32;
        let mut db999 = vec![0u8; BASE_DATA_OFFSET + ENTRY_SIZE];
        db999[8..12].copy_from_slice(&stopper.to_le_bytes());
        db999[BASE_DATA_OFFSET..BASE_DATA_OFFSET + 4]
            .copy_from_slice(&(BASE_DATA_OFFSET as u32).to_le_bytes());
        db999[BASE_DATA_OFFSET + 4..BASE_DATA_OFFSET + 8]
            .copy_from_slice(&(-1i32).to_le_bytes());
        db999[BASE_DATA_OFFSET + 8..BASE_DATA_OFFSET + 12]
            .copy_from_slice(&(ENTRY_SIZE as u32).to_le_bytes());
        db999[BASE_DATA_OFFSET + 24..BASE_DATA_OFFSET + 28]
            .copy_from_slice(&48u32.to_le_bytes());
        db999[BASE_DATA_OFFSET + 76..BASE_DATA_OFFSET + 84]
            .copy_from_slice(&0xCAFE_BABE_1234_5678u64.to_le_bytes());

        let snapshot = session.join("snapshot");
        fs::create_dir_all(snapshot.join("packages/999")).unwrap();
        fs::create_dir_all(snapshot.join("Watchdog")).unwrap();
        fs::write(snapshot.join("packages/999/999.db"), &db999).unwrap();

        let shard999 = b"unstored-shard-bytes";
        let manifest = json!({
            "schema": 2,
            "bytes": (db999.len() + shard999.len()) as u64,
            "directories": ["Watchdog", "packages", "packages/999"],
            "game_info": {"version": "1.0"},
            "files": {
                "packages/999/999.db": {"bytes": db999.len(), "sha256": sha_hex(&db999)},
                "packages/999/999_0.db": {"bytes": shard999.len(), "sha256": sha_hex(shard999)}
            },
            "stored": ["packages/999/999.db"]
        });
        fs::write(
            snapshot.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();

        let decisions = crate::mobile_snapshot::mixed::cache::Cache::default();
        let mut measured = None;
        let err = crate::mobile_snapshot::redownload::plan(
            &engine,
            &session,
            &keep,
            None,
            &decisions,
            &mut measured,
            |error, _| error,
        )
        .unwrap_err();
        assert_eq!(err.class, "PatchError");
        assert!(
            matches!(
                err.detail.as_deref(),
                Some(crate::scan::PyErrorDetail::Refusal(
                    crate::facade::Refusal::NothingToRedownload { .. }
                ))
            ),
            "expected NothingToRedownload, got: {err:?}"
        );

        // Removing 999.db from stored and disk must fail closed before opening it.
        fs::remove_file(snapshot.join("packages/999/999.db")).unwrap();
        let mut bad_manifest = manifest;
        bad_manifest["stored"] = json!([]);
        fs::write(
            snapshot.join("manifest.json"),
            serde_json::to_vec_pretty(&bad_manifest).unwrap(),
        )
        .unwrap();
        let err2 = crate::mobile_snapshot::redownload::plan(
            &engine,
            &session,
            &keep,
            None,
            &decisions,
            &mut measured,
            |error, _| error,
        )
        .unwrap_err();
        assert_eq!(err2.class, "PatchError");
        assert!(
            err2.message.contains("packages/999/999.db"),
            "unexpected error: {err2:?}"
        );

        let _ = fs::remove_dir_all(&root);
    }
}
