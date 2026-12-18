//! Selective Android snapshot package and shard selection.
//!
//! Derives the union of numeric packages whose shard files must be copied from the live game
//! layer based on extracted metadata indexes, the pinned build APK, kept delta/markers, session
//! outputs/refusals, and Re-download inspection candidates.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::broken_list;
use crate::catalog::load_catalog;
use crate::extra_text::TABLES;
use crate::hand_card_titles;
use crate::languages;
use crate::mobile_graphics::DEVICE_REVISIONS;
use crate::package_rebuild::extract_prime;
use crate::pristine_delta;
use crate::pyos;
use crate::run_artifacts::read_record;
use crate::scan::{Package, PyError};

use super::capture::is_shard_file;
use super::manifest::{package_of_path, stored_paths};
use super::{redownload, removal};

/// Inputs needed to compute which live shard files must be copied into a selective snapshot.
pub struct SelectionInputs<'a> {
    pub manifest: &'a Value,
    pub snapshot_dir: &'a Path,
    pub engine: &'a Path,
    pub language: &'a str,
    pub apk: &'a Path,
    pub keep: Option<&'a Path>,
    pub session: Option<&'a Path>,
    pub scratch: &'a Path,
}

/// Deterministic package selection plan with per-package reasons and selected shard paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionPlan {
    pub packages: BTreeMap<String, Vec<String>>,
    pub files: BTreeSet<String>,
    pub bytes: u64,
}

impl SelectionPlan {
    pub fn to_json(&self) -> Value {
        let mut pkgs = Map::new();
        for (pkg, reasons) in &self.packages {
            pkgs.insert(
                pkg.clone(),
                Value::Array(reasons.iter().cloned().map(Value::String).collect()),
            );
        }
        json!({
            "schema": 1,
            "packages": Value::Object(pkgs),
            "files": self.files.iter().cloned().collect::<Vec<_>>(),
            "bytes": self.bytes,
        })
    }
}

struct ScratchDir(PathBuf);

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn is_numeric_pkg(name: &str) -> bool {
    !name.is_empty() && name.len() <= 10 && name.bytes().all(|b| b.is_ascii_digit())
}

fn pkg_from_relative(path: &str) -> Option<&str> {
    let trimmed = path.strip_prefix("packages/").unwrap_or(path);
    let pkg = trimmed.split('/').next()?;
    is_numeric_pkg(pkg).then_some(pkg)
}

fn collect_marker_packages(path: &Path, out: &mut BTreeSet<String>) {
    let Ok(record) = read_record(path) else {
        return;
    };
    if let Some(pkgs) = record.get("packages") {
        if let Some(obj) = pkgs.as_object() {
            for key in obj.keys() {
                if is_numeric_pkg(key) {
                    out.insert(key.clone());
                }
            }
        } else if let Some(arr) = pkgs.as_array() {
            for item in arr {
                if let Some(key) = item.as_str()
                    && is_numeric_pkg(key)
                {
                    out.insert(key.to_owned());
                }
            }
        }
    }
    if let Some(files) = record.get("files").and_then(Value::as_array) {
        for item in files {
            if let Some(s) = item.as_str()
                && let Some(pkg) = pkg_from_relative(s)
            {
                out.insert(pkg.to_owned());
            }
        }
    }
}

fn collect_staged_hash_packages(path: &Path, out: &mut BTreeSet<String>) {
    let Ok(bytes) = fs::read(path) else {
        return;
    };
    let Ok(val) = serde_json::from_slice::<Value>(&bytes) else {
        return;
    };
    if let Some(obj) = val.as_object() {
        for key in obj.keys() {
            if let Some(pkg) = pkg_from_relative(key) {
                out.insert(pkg.to_owned());
            }
        }
    }
}

/// Derive the required packages and their unstored shard files for a selective snapshot.
pub fn select_snapshot_files(inputs: &SelectionInputs<'_>) -> Result<SelectionPlan, PyError> {
    let stored = stored_paths(inputs.manifest)?;
    let manifest_files = inputs
        .manifest
        .get("files")
        .and_then(Value::as_object)
        .ok_or_else(|| PyError::value("Unsupported snapshot manifest"))?;

    let mut present_numeric: BTreeSet<String> = BTreeSet::new();
    for path in manifest_files.keys() {
        if let Some(pkg) = package_of_path(path)
            && is_numeric_pkg(pkg)
        {
            present_numeric.insert(pkg.to_owned());
        }
    }

    let mut reasons: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut add = |pkg: &str, reason: &str| {
        if present_numeric.contains(pkg) {
            reasons
                .entry(pkg.to_owned())
                .or_default()
                .insert(reason.to_owned());
        }
    };

    // (a) Base package "1" is always required.
    add("1", "base_package");

    // Inspect metadata indexes (`packages/<id>/<id>.db`) on disk.
    let packages_dir = inputs.snapshot_dir.join("packages");
    let mut device_keys: HashMap<String, HashSet<u64>> = HashMap::new();
    if packages_dir.is_dir() {
        for entry in fs::read_dir(&packages_dir).map_err(|e| PyError::os(&e, &packages_dir))? {
            let entry = entry.map_err(|e| PyError::os(&e, &packages_dir))?;
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if !path.is_dir() || !is_numeric_pkg(&name) {
                continue;
            }
            if TABLES.unity_text_packages.contains(name.as_str()) {
                add(&name, "unity_text");
            }
            if path.join(format!("{name}.db")).is_file()
                && let Ok(pkg) = Package::open(&path)
            {
                let keys: HashSet<u64> = pkg.entries.keys().copied().collect();
                device_keys.insert(name, keys);
            }
        }
    }

    // (a) + (b) Catalog discovery and APK prime packages.
    let catalog_dir = languages::get(inputs.language)
        .ok()
        .map(|lang| inputs.engine.join(lang.catalog));
    let mut wanted_all: HashSet<i128> = HashSet::new();
    let mut card_edit_keys: HashSet<u64> = HashSet::new();

    if let Some(catalog) = catalog_dir.as_deref()
        && catalog.join("catalog.json.gz").is_file()
    {
        let loaded =
            load_catalog(catalog).map_err(|error| PyError::new(error.class, error.message))?;
        let mut tables = loaded.known;
        tables.extend(
            TABLES
                .safe_assets
                .iter()
                .chain(&TABLES.script_assets)
                .copied()
                .map(i128::from),
        );
        let mut graphics_keys: HashSet<i128> = loaded.graphics.keys().copied().collect();
        graphics_keys.extend(DEVICE_REVISIONS.iter().map(|&(alias, _)| i128::from(alias)));

        wanted_all.extend(tables.iter().copied());
        wanted_all.extend(graphics_keys.iter().copied());

        for (name, keys) in &device_keys {
            if keys.iter().any(|&k| tables.contains(&i128::from(k))) {
                add(name, "catalog_text");
            }
            if keys.iter().any(|&k| graphics_keys.contains(&i128::from(k))) {
                add(name, "catalog_graphics");
            }
        }

        if let Some(keys) = device_keys.get(hand_card_titles::PACKAGE) {
            let edits = hand_card_titles::load_card_edits(catalog)
                .map_err(|error| PyError::new(error.class, error.message))?;
            card_edit_keys.extend(edits.iter().map(|(k, _)| *k));
            if edits.iter().any(|(k, _)| keys.contains(k)) {
                add(hand_card_titles::PACKAGE, "hand_card_titles");
            }
        }

        // (b) APK prime packages that could be appended.
        if inputs.apk.is_file() {
            let folder = inputs
                .scratch
                .join(format!("select-prime-{}", pyos::random_hex()));
            fs::create_dir_all(&folder).map_err(|e| PyError::os(&e, &folder))?;
            let folder = ScratchDir(folder);
            if let Ok(indexes) = extract_prime(inputs.apk, None, &folder.0, true) {
                for (name, prime_dir) in indexes {
                    if let (Some(keys), Ok(prime)) =
                        (device_keys.get(&name), Package::open(&prime_dir))
                    {
                        let adds_wanted = prime
                            .entries
                            .keys()
                            .any(|&k| wanted_all.contains(&i128::from(k)) && !keys.contains(&k));
                        let adds_cards = name == hand_card_titles::PACKAGE
                            && prime
                                .entries
                                .keys()
                                .any(|k| card_edit_keys.contains(k) && !keys.contains(k));
                        if adds_wanted || adds_cards {
                            add(&name, "apk_prime");
                        }
                    }
                }
            }
        }
    }

    // (c) Kept pristine delta, kept staged-hashes, and keep markers.
    let mut ours: HashSet<String> = HashSet::new();
    if let Some(keep) = inputs.keep {
        if let Ok(Some(delta)) = removal::read_kept_delta(keep) {
            for entry in &delta.files {
                if let Some(pkg) = pkg_from_relative(&entry.path) {
                    add(pkg, "kept_delta");
                    ours.insert(pkg.to_owned());
                }
            }
            for pkg in delta.assets.iter().flat_map(|m| m.keys()) {
                add(pkg, "kept_delta");
                ours.insert(pkg.clone());
            }
            for pkg in delta.bodies.iter().flat_map(|m| m.keys()) {
                add(pkg, "kept_delta");
                ours.insert(pkg.clone());
            }
        }
        let mut kept_staged = BTreeSet::new();
        collect_staged_hash_packages(&keep.join(pristine_delta::STAGED_HASHES_NAME), &mut kept_staged);
        for pkg in kept_staged {
            add(&pkg, "kept_staged_hashes");
            ours.insert(pkg);
        }
        let mut markers = BTreeSet::new();
        collect_marker_packages(&keep.join(removal::REDOWNLOAD), &mut markers);
        collect_marker_packages(&keep.join("restore-refused.json"), &mut markers);
        for pkg in markers {
            add(&pkg, "keep_marker");
        }
    }

    // (c) + (e) Session refusals, staged hashes, and existing staged outputs.
    if let Some(session) = inputs.session {
        let mut refused = BTreeSet::new();
        collect_marker_packages(&session.join("package-refused.json"), &mut refused);
        for pkg in refused {
            add(&pkg, "session_refused");
        }
        let mut sess_staged = BTreeSet::new();
        collect_staged_hash_packages(
            &session.join(pristine_delta::STAGED_HASHES_NAME),
            &mut sess_staged,
        );
        for pkg in sess_staged {
            add(&pkg, "session_staged");
        }
        let out_dir = session.join("out");
        if out_dir.is_dir()
            && let Ok(entries) = fs::read_dir(&out_dir)
        {
            for entry in entries.flatten() {
                if entry.path().is_dir() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if is_numeric_pkg(&name) {
                        add(&name, "session_out");
                    }
                }
            }
        }
    }

    // (d) Re-download inspection candidates (graphics candidates + Watchdog BrokenList overlap).
    let en_catalog = inputs.engine.join(languages::ENGLISH.catalog);
    let id_catalog = languages::get("id")
        .ok()
        .map(|lang| inputs.engine.join(lang.catalog));
    if en_catalog.join("catalog.json.gz").is_file()
        && id_catalog.is_some_and(|dir| dir.join("catalog.json.gz").is_file())
    {
        let redownload_gfx = redownload::graphics_candidates(inputs.engine)?;
        for (name, keys) in &device_keys {
            if keys.iter().any(|k| redownload_gfx.contains(k)) {
                add(name, "redownload_graphics");
            }
        }
    }
    let broken_path = inputs.snapshot_dir.join("Watchdog/BrokenList.db");
    if broken_path.is_file()
        && let Ok(listed) = broken_list::read(&broken_path)
    {
        for pkg in listed.assets.keys() {
            if ours.contains(pkg) {
                add(pkg, "watchdog_broken");
            }
        }
    }

    // Collect all unstored shard files belonging to selected packages.
    let mut files = BTreeSet::new();
    let mut bytes: u64 = 0;
    for (path, entry) in manifest_files {
        if stored.contains(path) || !is_shard_file(path) {
            continue;
        }
        if let Some(pkg) = package_of_path(path)
            && reasons.contains_key(pkg)
        {
            let size = entry["bytes"]
                .as_u64()
                .ok_or_else(|| PyError::value("Unsupported snapshot manifest"))?;
            bytes = bytes
                .checked_add(size)
                .ok_or_else(|| PyError::value("Snapshot exceeds its storage budget"))?;
            files.insert(path.clone());
        }
    }

    let packages = reasons
        .into_iter()
        .map(|(pkg, set)| (pkg, set.into_iter().collect()))
        .collect();

    Ok(SelectionPlan {
        packages,
        files,
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pristine_delta::{Delta, FileEntry};

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hokace_select_test_{label}_{}_{}",
            std::process::id(),
            pyos::random_hex()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn selects_base_kept_delta_staged_markers_and_skips_unrelated_shards() {
        let root = temp_dir("union");
        let snap = root.join("snapshot");
        let engine = root.join("engine");
        let keep = root.join("keep");
        let session = root.join("session");
        let apk = root.join("dummy.apk");
        fs::create_dir_all(snap.join("packages/1")).unwrap();
        fs::create_dir_all(snap.join("packages/20")).unwrap();
        fs::create_dir_all(snap.join("packages/30")).unwrap();
        fs::create_dir_all(snap.join("packages/40")).unwrap();
        fs::create_dir_all(snap.join("packages/99")).unwrap();
        fs::create_dir_all(&engine).unwrap();
        fs::create_dir_all(&keep).unwrap();
        fs::create_dir_all(session.join("out/40")).unwrap();
        fs::write(&apk, b"").unwrap();

        // Kept delta references package 20.
        let delta = Delta {
            files: vec![FileEntry {
                path: "20/20_0.db".to_owned(),
                pristine_size: 10,
                pristine_sha256: Some("a".repeat(64)),
                staged_size: 10,
                staged_sha256: "b".repeat(64),
                ranges: vec![],
            }],
            info: json!({}),
            assets: None,
            bodies: None,
        };
        pristine_delta::write(&delta, &keep.join("delta.bin")).unwrap();

        // Keep staged-hashes references package 30.
        fs::write(
            keep.join("staged-hashes.json"),
            json!({"30/30_0.db": "c".repeat(64)}).to_string(),
        )
        .unwrap();

        let h = "a".repeat(64);
        let manifest = json!({
            "schema": 2,
            "bytes": 1000,
            "directories": ["packages", "packages/1", "packages/20", "packages/30", "packages/40", "packages/99"],
            "game_info": {"version": "1.0"},
            "files": {
                "packages/1/1.info": {"bytes": 10, "sha256": h},
                "packages/1/1.db": {"bytes": 10, "sha256": h},
                "packages/1/1_0.db": {"bytes": 100, "sha256": h},
                "packages/20/20.db": {"bytes": 10, "sha256": h},
                "packages/20/20_0.db": {"bytes": 200, "sha256": h},
                "packages/30/30.db": {"bytes": 10, "sha256": h},
                "packages/30/30_0.db": {"bytes": 300, "sha256": h},
                "packages/40/40.db": {"bytes": 10, "sha256": h},
                "packages/40/40_0.db": {"bytes": 400, "sha256": h},
                "packages/99/99.db": {"bytes": 10, "sha256": h},
                "packages/99/99_0.db": {"bytes": 5000, "sha256": h},
            },
            "stored": [
                "packages/1/1.db",
                "packages/1/1.info",
                "packages/20/20.db",
                "packages/30/30.db",
                "packages/40/40.db",
                "packages/99/99.db"
            ]
        });

        let plan = select_snapshot_files(&SelectionInputs {
            manifest: &manifest,
            snapshot_dir: &snap,
            engine: &engine,
            language: "en",
            apk: &apk,
            keep: Some(&keep),
            session: Some(&session),
            scratch: &root,
        })
        .unwrap();

        assert!(plan.packages.contains_key("1"));
        assert!(plan.packages.contains_key("20"));
        assert!(plan.packages.contains_key("30"));
        assert!(plan.packages.contains_key("40"));
        assert!(!plan.packages.contains_key("99"));

        assert!(plan.files.contains("packages/1/1_0.db"));
        assert!(plan.files.contains("packages/20/20_0.db"));
        assert!(plan.files.contains("packages/30/30_0.db"));
        assert!(plan.files.contains("packages/40/40_0.db"));
        assert!(!plan.files.contains("packages/99/99_0.db"));
        assert_eq!(plan.bytes, 100 + 200 + 300 + 400);

        let _ = fs::remove_dir_all(&root);
    }
}
