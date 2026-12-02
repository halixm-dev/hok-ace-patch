//! Offline asset restore check over an isolated pristine, staged and mixed fixture.

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use hokace_core::asset_fingerprints::{asset_bodies, package_assets, stored};
use hokace_core::mobile_snapshot::mixed;
use hokace_core::pristine_delta as delta;
use hokace_core::scan::Package;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

type Check<T> = Result<T, Box<dyn Error>>;

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn sorted(map: &indexmap::IndexMap<String, String>) -> BTreeMap<&str, &str> {
    map.iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect()
}

fn copy_package(source: &Path, target: &Path) -> Check<()> {
    fs::create_dir_all(target)?;
    for file in fs::read_dir(source)? {
        let file = file?;
        fs::copy(file.path(), target.join(file.file_name()))?;
    }
    Ok(())
}

fn require(condition: bool, label: &str) -> Check<()> {
    if !condition {
        return Err(label.to_owned().into());
    }
    Ok(())
}

fn check(root: &Path) -> Check<Value> {
    let pristine = root.join("pristine");
    let staged = root.join("staged");
    let mixed_layer = root.join("session/snapshot/packages");
    let work = root.join("rust");
    fs::create_dir(&work)?;
    let record = delta::make(&pristine, &staged, Some(json!({"check": "restore"})), true)?;
    let assets = record.assets.as_ref().ok_or("missing asset fingerprints")?;
    let bodies = record.bodies.as_ref().ok_or("missing kept bodies")?;
    let mut kept = serde_json::Map::new();
    for (package, entries) in assets {
        let modified = entries
            .iter()
            .filter(|(_, (before, _))| !before.is_null())
            .map(|(name, _)| name.clone())
            .collect::<std::collections::HashSet<_>>();
        let originals = asset_bodies(&pristine.join(package), &modified)?;
        let package_bodies = bodies.get(package);
        require(
            package_bodies.map_or(0, |items| items.len()) == modified.len(),
            "unexpected kept asset count",
        )?;
        for name in &modified {
            let body = &package_bodies.ok_or("no bodies for modified assets")?[name];
            let (index, head, chunks) = &originals[name];
            require(
                &body.record == index
                    && body.head_size == i64::from(*head)
                    && body
                        .chunks
                        .iter()
                        .map(|(raw, payload)| (*raw, payload))
                        .eq(chunks
                            .iter()
                            .map(|(raw, payload)| (u64::from(*raw), payload))),
                "kept bytes differ from pristine",
            )?;
        }
        if !modified.is_empty() {
            kept.insert(package.clone(), json!(modified.len()));
        }
    }
    let encoded = delta::encode(&record);
    require(
        delta::decode(&encoded)? == record,
        "delta round trip failed",
    )?;
    let line = encoded[delta::MAGIC.len()..]
        .iter()
        .position(|byte| *byte == b'\n')
        .ok_or("missing delta header")?
        + delta::MAGIC.len();
    let header: Value = serde_json::from_slice(&encoded[delta::MAGIC.len()..line])?;
    let ranges = hokace_core::pyzlib::decompressobj(&encoded[line + 1..])?;
    require(
        ranges.eof
            && json!(ranges.output.len()) == header["body_bytes"]
            && json!(digest(&ranges.output)) == header["body_sha256"],
        "legacy reader could not read the ranges",
    )?;
    let legacy = delta::Delta {
        bodies: None,
        ..record.clone()
    };
    let legacy_bytes = delta::encode(&legacy);
    require(
        delta::decode(&legacy_bytes)? == legacy
            && !legacy_bytes
                .windows(b"asset_bodies".len())
                .any(|part| part == b"asset_bodies"),
        "legacy delta round trip failed",
    )?;
    let report = delta::rebuild(
        &mixed_layer,
        &record,
        &work.join("rebuilt"),
        None,
        &mut |_| {},
    )?;
    let (accepted, restorable, refused) =
        delta::accept_replaced(&mixed_layer, &record, &report, None)?;
    let (legacy_accepted, legacy_restorable, legacy_refused) =
        delta::accept_replaced(&mixed_layer, &legacy, &report, None)?;
    require(
        !restorable.is_empty() && legacy_restorable.is_empty(),
        "fixture did not exercise legacy refusal of restorable assets",
    )?;
    let mut restored = serde_json::Map::new();
    for package in restorable.keys() {
        let target = work.join("restore").join(package);
        copy_package(&mixed_layer.join(package), &target)?;
        let before = stored(&target)?;
        let original = stored(&pristine.join(package))?;
        let names = delta::restore_assets(&target, &assets[package], &bodies[package])?;
        let after = stored(&target)?;
        let fingerprints = package_assets(&target, Some(&names.iter().cloned().collect()))?;
        require(
            !names.is_empty()
                && names.iter().all(|name| {
                    after.get(name) == original.get(name)
                        && json!(fingerprints[name]) == assets[package][name].0
                }),
            "restored asset differs from pristine",
        )?;
        require(
            before
                .iter()
                .all(|(name, value)| names.contains(name) || after.get(name) == Some(value)),
            "restore changed an unrelated asset",
        )?;
        require(
            delta::restore_assets(&target, &assets[package], &bodies[package])?.is_empty(),
            "restore was not idempotent",
        )?;
        let token_copy = work.join("token").join(package);
        copy_package(&mixed_layer.join(package), &token_copy)?;
        let index = Package::open(&token_copy)?;
        let hash = u64::from_str_radix(&names[0], 16)?;
        let mut bytes = fs::read(&index.index_path)?;
        bytes[index.entries[&hash].entry_offset as usize + delta::TOKEN_START] ^= 1;
        fs::write(&index.index_path, bytes)?;
        let error = delta::restore_assets(&token_copy, &assets[package], &bodies[package])
            .expect_err("changed token was accepted");
        require(
            error.message.contains("check token"),
            "unexpected changed-token refusal",
        )?;
        restored.insert(
            package.clone(),
            json!({"names": names, "token_error": error.message}),
        );
    }
    let keep = root.join("keep");
    let decision = mixed::decide(&mixed_layer, &work.join("decision"), &record, &report, &[])?;
    let manifest: Value =
        serde_json::from_slice(&fs::read(root.join("session/snapshot/manifest.json"))?)?;
    let cache = mixed::cache::Cache::default();
    let session = root.join("session");
    let engine = root.join("engine");
    let inputs = mixed::cache::Inputs {
        engine: Some(&engine),
        session: &session,
        keep: &keep,
        manifest: Some(&manifest),
    };
    let mut steps = Vec::new();
    for step in ["first", "reuse", "marker", "restart"] {
        if step == "marker" {
            fs::write(
                keep.join("restore-refused.json"),
                json!({"packages": [restorable.first().ok_or("no restorable package")?.0]})
                    .to_string(),
            )?;
        }
        if step == "restart" {
            fs::remove_file(keep.join("restore-refused.json"))?;
            cache.clear();
        }
        let (result, stats) = cache.decide(&inputs, &report, true)?;
        require(
            !session.join("restore-trial").exists(),
            "decision left a trial copy",
        )?;
        steps.push(json!({"step": step, "refused": sorted(&result.refused), "computed": stats.computed, "reused": stats.reused, "recorded": stats.recorded, "invalidated": stats.invalidated, "restores": result.restores, "copied_bytes": result.copied_bytes}));
    }
    let taken: BTreeMap<_, _> = decision
        .taken
        .iter()
        .map(|(key, files)| (key, sorted(files)))
        .collect();
    Ok(
        json!({"encoded": digest(&encoded), "legacy_encoded": digest(&legacy_bytes), "kept": kept,
        "accepted": accepted, "restorable": sorted(&restorable), "refused": sorted(&refused),
        "legacy": [legacy_accepted, sorted(&legacy_restorable), sorted(&legacy_refused)], "restored": restored,
        "decision": [decision.accepted, taken, sorted(&decision.refused), decision.failed], "cache": steps}),
    )
}

fn main() -> Check<()> {
    let mut args = std::env::args_os().skip(1);
    let root = PathBuf::from(
        args.next()
            .ok_or("usage: check_asset_restore <fixture-directory>")?,
    );
    require(
        args.next().is_none(),
        "usage: check_asset_restore <fixture-directory>",
    )?;
    println!("{}", check(&root)?);
    Ok(())
}
