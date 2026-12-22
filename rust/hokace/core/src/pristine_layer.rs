//! Rebuild the Windows build input from saved pristine knowledge.

use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io,
    path::Path,
};

use serde_json::{Value, json};

use crate::{
    adb_device::patch_error,
    game_data_pull::LAYER,
    patch_session::OwnedRun,
    pristine_delta::{self as delta, DELTA_NAME, Layer, STAGED_HASHES_NAME},
    run_artifacts,
    scan::PyError,
    translation_payload::{PENDING_DELTA, read_delta},
    windows_checkpoints::Checkpoints,
};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Restored {
    pub rebuilt: Option<Vec<String>>,
    pub replaced: Vec<String>,
    pub foreign_base: bool,
}

pub fn restore_pristine(
    owner: &OwnedRun,
    session: &Path,
    keep: &Path,
    info: &Value,
    log: &mut dyn FnMut(String),
) -> Result<Restored, PyError> {
    if !owner.holds_locks() {
        return Err(patch_error(
            "error_run_state",
            &[("detail", "Snapshot lacks run ownership")],
        ));
    }
    Checkpoints::new(owner, session)?.snapshot()?;
    let layer = session.join(LAYER);
    let mut saved = read_delta(keep, DELTA_NAME)?;
    let pending = read_delta(keep, PENDING_DELTA)?;
    if saved.is_none() && pending.is_none() {
        saved = bootstrap(owner, session, keep, info, log)?;
    }
    let translated = delta::files_at(
        &layer,
        &delta::load_staged_hashes(&keep.join(STAGED_HASHES_NAME)),
    )?;
    let Some(primary) = saved.as_ref().or(pending.as_ref()) else {
        if delta::layer_verdict(&translated, None, None).kind == Layer::NoRecord {
            log("  this phone holds files this patcher wrote, but no record of their original bytes".into());
            return Err(patch_error("error_cannot_rebuild", &[]));
        }
        log("  no pristine delta for this phone: building from the files as pulled".into());
        return Ok(Restored::default());
    };
    let fallback = saved.as_ref().and(pending.as_ref());
    let report = delta::rebuild(&layer, primary, &layer, fallback, &mut |_| ())?;
    let mut verdict = delta::layer_verdict(&translated, Some(&report), None);
    if verdict.kind == Layer::Stale {
        log(format!(
            "  the pristine delta no longer matches ({} file(s) differ) and no file holds this patcher's translation: building from the files as pulled",
            report.unmatched.len()
        ));
        return Ok(Restored::default());
    }
    let mut replaced = Vec::new();
    if verdict.kind == Layer::Mixed {
        for name in &verdict.names {
            log(format!(
                "  {name}: {} since the last install",
                report.unmatched[name]
            ));
        }
        let (accepted, mut refused, other_refusals) =
            delta::accept_replaced(&layer, primary, &report, fallback)?;
        refused.extend(other_refusals);
        for (package, reason) in &refused {
            log(format!(
                "  package {package} cannot be read as untranslated: {reason}"
            ));
        }
        verdict = delta::layer_verdict(&translated, Some(&report), Some(&refused));
        if verdict.kind == Layer::Changed {
            log(format!(
                "  cannot rebuild from the pristine delta: {} file(s) changed",
                report.unmatched.len()
            ));
            return Err(patch_error("error_files_changed", &[]));
        }
        replaced = accepted;
        log(format!(
            "  {} file(s) the game update replaced hold none of this patcher's translation: building from them as the update left them",
            replaced.len()
        ));
    }
    if verdict.kind == Layer::Uncovered {
        log(format!(
            "  still translated after the rebuild: {}",
            verdict.names.join(", ")
        ));
        return Err(patch_error("error_uncovered_files", &[]));
    }
    let mut detail = format!(
        "  rebuilt {} files from the pristine delta",
        report.rebuilt.len()
    );
    if !report.pristine.is_empty() {
        detail.push_str(&format!(
            " ({} already untranslated)",
            report.pristine.len()
        ));
    }
    log(detail);
    Ok(Restored {
        rebuilt: Some(report.rebuilt),
        foreign_base: primary
            .info
            .get("foreign_base")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        replaced,
    })
}

fn bootstrap(
    owner: &OwnedRun,
    session: &Path,
    keep: &Path,
    info: &Value,
    log: &mut dyn FnMut(String),
) -> Result<Option<delta::Delta>, PyError> {
    let sessions = owner.root.join("sessions");
    let mut candidates = fs::read_dir(&sessions)
        .map_err(|error| PyError::os(&error, &sessions))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<io::Result<Vec<_>>>()
        .map_err(|error| PyError::os(&error, &sessions))?;
    candidates.sort_unstable_by(|a, b| b.cmp(a));
    let layer = session.join(LAYER);
    let known = delta::load_staged_hashes(&keep.join(STAGED_HASHES_NAME));
    for old in candidates {
        let staged = old.join("staged");
        let backup = old.join("device-backup.tar");
        let summary = staged.join("device_patch_summary.json");
        if old == session || !summary.is_file() || !backup.is_file() {
            continue;
        }
        let names = delta::package_files(&staged)?;
        if names.is_empty() {
            continue;
        }
        let mut matches = true;
        for name in &names {
            let live = layer.join(name);
            if !live.is_file()
                || delta::sha256_file(&live)? != delta::sha256_file(&staged.join(name))?
            {
                matches = false;
                break;
            }
        }
        if !matches {
            continue;
        }
        let Some(summary) = fs::read(summary)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        else {
            continue;
        };
        if delta::text_not_pristine(&summary)?.is_some() {
            continue;
        }
        let original = session.join(format!("bootstrap-{}", owner.store.uuid4()));
        fs::create_dir(&original).map_err(|error| PyError::os(&error, &original))?;
        let result = (|| {
            let wanted = names
                .iter()
                .map(|name| format!("packages/{name}"))
                .collect::<HashSet<_>>();
            if !extract_bootstrap(&backup, &original, &wanted)? {
                return Ok(None);
            }
            let source = original.join("packages");
            if !delta::files_at(&source, &known)?.is_empty() {
                return Ok(None);
            }
            let mut info = info.clone();
            info["bootstrapped_from"] =
                json!(old.file_name().unwrap_or_default().to_string_lossy());
            delta::make(&source, &staged, Some(info), false).map(Some)
        })();
        let _ = fs::remove_dir_all(&original);
        let saved = match result {
            Ok(Some(saved)) => saved,
            Ok(None) => continue,
            Err(error)
                if error.class == "ReadError"
                    || error.class == "OSError"
                    || matches!(
                        error.detail.as_deref(),
                        Some(crate::scan::PyErrorDetail::Os { .. })
                    ) =>
            {
                continue;
            }
            Err(error) => return Err(error),
        };
        delta::write(&saved, &keep.join(DELTA_NAME))?;
        delta::record_staged_hashes(&keep.join(STAGED_HASHES_NAME), saved.staged_hashes())?;
        log(format!(
            "  made a pristine delta from the kept session {}",
            old.file_name().unwrap_or_default().to_string_lossy()
        ));
        return Ok(Some(saved));
    }
    Ok(None)
}

fn extract_bootstrap(
    backup: &Path,
    original: &Path,
    wanted: &HashSet<String>,
) -> Result<bool, PyError> {
    let file = File::open(backup).map_err(|error| PyError::os(&error, backup))?;
    let mut archive = tar::Archive::new(file);
    let read_error = |error: io::Error| PyError::new("ReadError", error.to_string());
    let mut seen = HashSet::new();
    for entry in archive.entries().map_err(read_error)? {
        let mut entry = entry.map_err(read_error)?;
        let path = entry.path_bytes().into_owned();
        let Ok(name) = std::str::from_utf8(&path) else {
            continue;
        };
        let kind = entry.header().entry_type();
        if !wanted.contains(name)
            || !(kind.is_file() || kind.is_contiguous() || kind.is_gnu_sparse())
        {
            continue;
        }
        if !seen.insert(name.to_owned()) {
            return Ok(false);
        }
        run_artifacts::relative_path(&json!(name))?;
        let path = original.join(name);
        let parent = path.parent().expect("backup path parent");
        fs::create_dir_all(parent).map_err(|error| PyError::os(&error, parent))?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|error| PyError::os(&error, &path))?;
        if io::copy(&mut entry, &mut output).map_err(read_error)? != entry.size() {
            return Ok(false);
        }
    }
    Ok(seen.len() == wanted.len())
}

pub fn check_first_delta(
    summary: &Value,
    replaced: &[String],
    log: &mut dyn FnMut(String),
) -> Result<Option<String>, PyError> {
    if replaced.is_empty() {
        if let Some(reason) = delta::foreign_translation_signal(summary)? {
            log(format!(
                "  another patcher's translation is present ({reason}); installing over the current files (removing the translation later will restore these pre-install files, not stock Chinese)"
            ));
            return Ok(Some(reason));
        }
        return Ok(None);
    }
    if let Some(reason) = delta::text_not_pristine(summary)? {
        log(format!("  not the pristine layer: {reason}"));
        return Err(patch_error("error_update_kept_translation", &[]));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        device_transaction::publish,
        patch_session::{Env, PACKAGE, RunStore, SystemEnv},
    };
    use std::sync::Arc;

    #[test]
    fn repatch_refuses_mixed_or_unrecorded_translation_and_accepts_a_replaced_layer() {
        use crate::scan::PyErrorDetail;

        let summary = json!({
            "counts": {"tables": 2}, "text_skipped": [], "language": "en",
            "packages": [{"package_id":"15","mode":"graphics","stage_report":{"replacement_count":1}}]
        });
        let foreign_reason = check_first_delta(&summary, &[], &mut |_| ()).unwrap();
        assert!(foreign_reason.is_some());
        let bridged = json!({
            "counts": {"tables": 2, "bridged_from_english": 5}, "text_skipped": [], "language": "id",
            "packages": [{"package_id":"1","mode":"full","stage_report":{"replacement_count":2}}]
        });
        assert_eq!(
            check_first_delta(&bridged, &[], &mut |_| ()).unwrap().as_deref(),
            Some("the text pass bridged 5 English string(s) from an existing translation")
        );
        let error = check_first_delta(&summary, &["1/1_0.db".into()], &mut |_| ()).unwrap_err();
        assert!(
            matches!(error.detail.as_deref(), Some(PyErrorDetail::PatchKey { key, .. })
                         if key == "error_update_kept_translation")
        );
        let cases = [
            (
                "mixed",
                b"repair".as_slice(),
                b"translated texture".as_slice(),
                Some("error_files_changed"),
            ),
            (
                "replaced",
                b"new table".as_slice(),
                b"new texture".as_slice(),
                None,
            ),
            (
                "unrecorded",
                b"translated table".as_slice(),
                b"translated texture".as_slice(),
                Some("error_cannot_rebuild"),
            ),
        ];
        for (name, table, texture, expected) in cases {
            let root =
                std::env::temp_dir().join(format!("hokace-repatch-{name}-{}", SystemEnv.uuid4()));
            let old = root.join("original");
            let staged = root.join("staged");
            for (base, first, second) in [
                (
                    &old,
                    b"pristine table".as_slice(),
                    b"pristine texture".as_slice(),
                ),
                (
                    &staged,
                    b"translated table".as_slice(),
                    b"translated texture".as_slice(),
                ),
            ] {
                for (relative, bytes) in [("1/1_0.db", first), ("15/15_0.db", second)] {
                    let path = base.join(relative);
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    fs::write(path, bytes).unwrap();
                }
            }
            let keep = root.join("pristine");
            let delta = delta::make(&old, &staged, None, false).unwrap();
            delta::record_staged_hashes(&keep.join(STAGED_HASHES_NAME), delta.staged_hashes())
                .unwrap();
            if name != "unrecorded" {
                delta::write(&delta, &keep.join(DELTA_NAME)).unwrap();
            }
            let store = Arc::new(RunStore::new(&root.join("state"), Arc::new(SystemEnv)).unwrap());
            let target = json!({"serial":"fixture","android_user":0,"package":PACKAGE});
            let mut owner = OwnedRun::new(&store, &root, &target, None).unwrap();
            owner.authorize("translate", "en").unwrap();
            let child = SystemEnv.uuid4();
            owner
                .update(
                    json!({"children":{"data_session":child}})
                        .as_object()
                        .unwrap(),
                )
                .unwrap();
            let session = owner.root.join("sessions").join(child);
            let recovery = session.join("recovery");
            for base in [session.join(LAYER), recovery.join("packages")] {
                for (relative, bytes) in [("1/1_0.db", table), ("15/15_0.db", texture)] {
                    let path = base.join(relative);
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    fs::write(path, bytes).unwrap();
                }
            }
            let manifest = run_artifacts::tree_manifest(&recovery, &[]).unwrap();
            publish(&session.join("recovery-manifest.json"), &json!({
                "target":target, "directories":["packages","packages/1","packages/15"], "files":manifest
            })).unwrap();
            let mut logs = Vec::new();
            let result = restore_pristine(&owner, &session, &keep, &json!({}), &mut |message| {
                logs.push(message)
            });
            if let Some(expected) = expected {
                let error = result.unwrap_err();
                assert!(
                    matches!(error.detail.as_deref(), Some(PyErrorDetail::PatchKey { key, .. })
                                 if key == expected),
                    "{name}: {error:?}"
                );
            } else {
                assert_eq!(result.unwrap(), Restored::default());
                assert!(logs.iter().any(|line| line.contains("no longer matches")));
            }
            assert_eq!(
                run_artifacts::tree_manifest(&recovery, &[]).unwrap(),
                manifest
            );
            drop(owner);
            fs::remove_dir_all(&root).unwrap();
        }
    }

    #[test]
    fn legacy_backup_bootstraps_and_rebuilds_the_owned_layer() {
        let root =
            std::env::temp_dir().join(format!("hokace-bootstrap-test-{}", SystemEnv.uuid4()));
        fs::create_dir(&root).unwrap();
        let store = Arc::new(RunStore::new(&root.join("state"), Arc::new(SystemEnv)).unwrap());
        let target = json!({"serial":"fixture", "android_user":0, "package":PACKAGE});
        let mut owner = OwnedRun::new(&store, &root, &target, None).unwrap();
        owner.authorize("remove", "en").unwrap();
        let child = SystemEnv.uuid4();
        owner
            .update(
                json!({"children":{"data_session":child}})
                    .as_object()
                    .unwrap(),
            )
            .unwrap();
        let old = owner.root.join("sessions/old");
        let session = owner.root.join("sessions").join(child);
        let layer = session.join(LAYER);
        let recovery = session.join("recovery");
        for folder in [
            old.join("staged/1"),
            layer.join("1"),
            recovery.join("packages/1"),
        ] {
            fs::create_dir_all(folder).unwrap();
        }
        for file in [
            old.join("staged/1/one.db"),
            layer.join("1/one.db"),
            recovery.join("packages/1/one.db"),
        ] {
            fs::write(file, b"translated").unwrap();
        }
        let summary = old.join("staged/device_patch_summary.json");
        let mut backup = tar::Builder::new(File::create(old.join("device-backup.tar")).unwrap());
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o644);
        header.set_size(8);
        backup
            .append_data(&mut header, "packages/1/one.db", &b"original"[..])
            .unwrap();
        drop(backup.into_inner().unwrap());
        publish(
            &session.join("recovery-manifest.json"),
            &json!({"target":target, "directories":["packages", "packages/1"],
            "files":run_artifacts::tree_manifest(&recovery, &[]).unwrap()}),
        )
        .unwrap();
        let keep = owner.root.join("keep");
        fs::write(
            &summary,
            json!({"counts":{"tables":1}, "packages":[{"mode":"graphics", "stage_report":{"replacement_count":1}}]}).to_string(),
        )
        .unwrap();
        assert!(
            bootstrap(&owner, &session, &keep, &json!({}), &mut |_| ())
                .unwrap()
                .is_none()
        );
        assert!(!keep.join(DELTA_NAME).exists());
        assert_eq!(fs::read(layer.join("1/one.db")).unwrap(), b"translated");
        fs::write(
            &summary,
            json!({"counts":{"tables":1}, "packages":[{"mode":"full", "stage_report":{"replacement_count":1}}]}).to_string(),
        )
        .unwrap();
        let report = restore_pristine(
            &owner,
            &session,
            &keep,
            &json!({"patcher":"windows"}),
            &mut |_| (),
        )
        .unwrap();
        assert_eq!(report.rebuilt.unwrap(), ["1/one.db"]);
        assert_eq!(fs::read(layer.join("1/one.db")).unwrap(), b"original");
        assert_eq!(
            fs::read(recovery.join("packages/1/one.db")).unwrap(),
            b"translated"
        );
        assert_eq!(
            read_delta(&keep, DELTA_NAME).unwrap().unwrap().info["bootstrapped_from"],
            "old"
        );
        // The fresh Remove path uses the normal retained-delta location.
        fs::rename(&keep, owner.root.join("pristine")).unwrap();
        for lifecycle in ["preparing", "snapshot"] {
            owner
                .update(json!({"lifecycle":lifecycle}).as_object().unwrap())
                .unwrap();
        }
        struct Host;
        impl crate::translation_payload::BuildHost for Host {
            fn control_boundary(&mut self) -> Result<(), PyError> {
                Ok(())
            }
            fn start(&mut self, _: &str) {
                panic!("Remove must not build translations");
            }
            fn progress(&mut self, _: &str) -> Result<(), PyError> {
                unreachable!()
            }
            fn log(&mut self, _: &str) {}
            fn done(&mut self, _: &str) {
                unreachable!()
            }
        }
        let apk = root.join("normal.apk");
        fs::write(&apk, b"fixture").unwrap();
        fs::write(session.join("pull.json"), b"{\"data_version\":\"fixture\"}").unwrap();
        let hash = "a".repeat(64);
        let producer = json!({"schema":1, "complete":true, "kind":"windows-frozen", "components":{
            "executable":{"size":1, "sha256":hash}, "bundle":{"manifest_key":hash,"files":1},
            "native":{"module":{"size":1,"sha256":hash}}
        }});
        let apks = json!({"normal":{"size":7,"sha256":hash,"package":PACKAGE,"version":5,"signers":[hash],"debuggable":false}});
        let request = |available_space| crate::translation_payload::FreshBuild {
            session: &session,
            resources: &root,
            normal_apk: &apk,
            apks: &apks,
            producer: Some(&producer),
            info: json!({}),
            available_space,
        };
        let (summary, committed) =
            crate::translation_payload::stage_or_reuse(&mut owner, request(u64::MAX), &mut Host)
                .unwrap();
        assert_eq!(summary, json!({"packages":[], "removed":["1/one.db"]}));
        assert_eq!(
            fs::read(committed.join("payload/1/one.db")).unwrap(),
            b"original"
        );
        assert!(!committed.join(PENDING_DELTA).exists());
        assert_eq!(
            crate::translation_payload::stage_or_reuse(&mut owner, request(0), &mut Host).unwrap(),
            (summary, committed.clone())
        );
        fs::write(committed.join("payload/1/one.db"), b"tampered").unwrap();
        let (_, rebuilt) =
            crate::translation_payload::stage_or_reuse(&mut owner, request(u64::MAX), &mut Host)
                .unwrap();
        assert_ne!(rebuilt, committed);
        assert_eq!(
            fs::read(rebuilt.join("payload/1/one.db")).unwrap(),
            b"original"
        );
        drop(owner);
        fs::remove_dir_all(root).unwrap();
    }
}
