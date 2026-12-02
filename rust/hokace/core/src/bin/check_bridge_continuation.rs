//! Offline continuation probes, using disposable files and a synthetic stage host.

use std::{
    env,
    error::Error,
    fs, panic,
    path::{Path, PathBuf},
    process::ExitCode,
};

use hokace_core::{
    mobile_snapshot::{self, build_checkpoint as bridge, removal, translation},
    pristine_delta as delta,
    pyos::{self, Layout},
    run_artifacts as artifacts,
    scan::PyError,
};
use serde_json::{Value, json};
use sha2::Digest;

type Check<T> = Result<T, Box<dyn Error>>;
const RUN: &str = "91e93575-6767-45f6-8144-80bfa64ece0f";
const APK: &[u8] = b"synthetic normal APK; not installed or parsed";
const SOURCE: &str = "packages/1/1.db";
const WATCHDOG: &str = "Watchdog/BrokenList.db";
const DELTA: &str = "pristine-delta.bin";
const HASHES: &str = "staged-hashes.json";

const RECEIPT: &str = artifacts::RECEIPT_NAME;
const REPORT: &str = "out/package1_stage_manifest.json";
const META: &str = "out/package1_metadata_axwzfeqp";
const MARKER: &str = "redownload.json";
const BOUNDARIES: [&str; 5] = [
    "artifacts_verified",
    "artifacts_synced",
    "receipt_synced",
    "receipt_committed",
    "receipt_read_back",
];

struct Fixture {
    root: PathBuf,
    engine: PathBuf,
    session: PathBuf,
    snapshot: PathBuf,
    keep: PathBuf,
    apk: PathBuf,
    identity: Value,
    calls: usize,
}

fn io(error: std::io::Error) -> PyError {
    PyError::new("OSError", error.to_string())
}

fn write(path: &Path, value: &Value) -> Result<(), PyError> {
    fs::write(path, pyos::dumps(value, Layout::Inline)).map_err(io)
}

fn string(value: &Value) -> &str {
    value.as_str().expect("checkpoint string")
}

fn hashes(output: &Path) -> Result<Value, PyError> {
    Ok(Value::Object(
        artifacts::tree_manifest(output, &["device_patch_summary.json"])?
            .as_object()
            .expect("tree manifest")
            .iter()
            .map(|(name, file)| (name.clone(), file["sha256"].clone()))
            .collect(),
    ))
}

impl Fixture {
    fn new(parent: &Path, name: &str) -> Check<Self> {
        let root = parent.join(name);
        fs::create_dir(&root)?;
        let engine = root.join("engine");
        fs::create_dir(&engine)?;
        fs::write(
            engine.join("code.bin"),
            b"synthetic producer, never Android engine bytes",
        )?;
        let session = root.join("session");
        fs::create_dir(&session)?;
        let snapshot = session.join("snapshot");
        let keep = root.join("keep");
        fs::create_dir(&keep)?;
        let apk = root.join("normal.apk");
        fs::write(&apk, APK)?;
        let mut archive = tar::Builder::new(Vec::new());
        for (name, bytes) in [
            ("packages/1/1.info", br#"{"version":"fixture"}"#.as_slice()),
            (SOURCE, b"pristine"),
            ("packages/1/1_0.db", b"unchanged"),
            (WATCHDOG, b"rollback watchdog"),
        ] {
            let mut header = tar::Header::new_ustar();
            header.set_mode(0o644);
            header.set_size(bytes.len() as u64);
            archive.append_data(&mut header, name, bytes)?;
        }
        mobile_snapshot::extract_snapshot(
            archive.into_inner()?.as_slice(),
            &snapshot,
            1024 * 1024,
        )?;
        let mut fixture = Self {
            root,
            engine,
            session,
            snapshot,
            keep,
            apk,
            identity: Value::Null,
            calls: 0,
        };
        fixture.identity = fixture.measure(false)?;
        fixture.publish_snapshot()?;
        Ok(fixture)
    }

    fn measure(&self, remove: bool) -> Result<Value, PyError> {
        let files = artifacts::tree_manifest(&self.snapshot, &["manifest.json", RECEIPT])?;
        let normal = artifacts::file_identity(&self.apk)?;
        let key = artifacts::identity_key(&artifacts::tree_manifest(&self.engine, &[])?)?;
        let producer = json!({"schema": 1, "complete": true, "kind": "android", "components": {
            "installed_apks": {"base.apk": normal},
            "engine": {
                "manifest_sha256": sha2::Sha256::digest(b"fixture manifest").iter().map(|byte| format!("{byte:02x}")).collect::<String>(),
                "files_key": key
            },
            "native": {"packaged_in_apks": true}, "abi": ["fixture-abi"]
        }});
        Ok(bridge::measure_identity(
            &self.engine,
            &self.session,
            &self.apk,
            Some(&self.keep),
            &bridge::IdentityEvidence {
                target: &json!({"device":"fixture", "provider":"root", "android_user":0,
                    "package":"com.tencent.tmgp.osgame"})
                .to_string(),
                request: &json!({"action":if remove {"remove"} else {"translate"},
                    "language":"en", "options":{}})
                .to_string(),
                current_files: &files.to_string(),
                readiness: r#"{"fixture_closed_and_downloads_finished":true}"#,
                prepared_apks: r#"{"fixture":true}"#,
                producer: &producer.to_string(),
            },
            |error, _| error,
        )?["identity"]
            .clone())
    }

    fn publish_snapshot(&self) -> Result<Value, PyError> {
        Ok(mobile_snapshot::checkpoint_snapshot(&self.snapshot, &self.identity, RUN, true)?.0)
    }

    fn inputs<'a>(&'a self, identity: &'a Value) -> bridge::Inputs<'a> {
        bridge::Inputs {
            engine: &self.engine,
            session: &self.session,
            keep: Some(&self.keep),
            apk: &self.apk,
            run_id: RUN,
            identity,
        }
    }

    fn build(
        &mut self,
        remove: bool,
        identified: bool,
        stage: impl FnMut(&Path, &Value) -> Result<Value, PyError>,
    ) -> Result<Value, PyError> {
        let apk = artifacts::file_identity(&self.apk)?;
        let mut host = StageHost { calls: 0, stage };
        let identity = if identified {
            &self.identity
        } else {
            &Value::Null
        };
        let result = bridge::build(
            &bridge::Request {
                inputs: self.inputs(identity),
                apk_sha256: string(&apk["sha256"]),
                language: "en",
                remove,
            },
            &mut host,
        );
        self.calls += host.calls;
        result
    }

    fn inspect(&self, receipt: &Value, identity: &Value) -> Result<Value, PyError> {
        bridge::inspect(
            &self.inputs(identity),
            string(&receipt["attempt"]),
            |error, _| error,
        )
    }

    fn reset(&self, attempt: &Path, owner: &str) -> Result<(), PyError> {
        bridge::reset_attempt(
            &self.session,
            owner,
            attempt.file_name().unwrap().to_str().unwrap(),
            "staged",
        )
    }

    fn attempts(&self) -> Check<Vec<PathBuf>> {
        Ok(fs::read_dir(self.session.join("build-attempts"))?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<Result<_, _>>()?)
    }

    fn killed(&self, link: bool) -> Check<PathBuf> {
        let parent = self.session.join("build-attempts");
        fs::create_dir_all(&parent)?;
        let attempt = artifacts::create_attempt(&parent, RUN, "staged")?;
        let scratch = attempt.join("scratch");
        fs::create_dir(&scratch)?;
        if link {
            link_dir(&self.snapshot, scratch.join("snapshot"))?;
        }
        Ok(attempt)
    }
}

struct StageHost<F> {
    stage: F,
    calls: usize,
}

impl<F: FnMut(&Path, &Value) -> Result<Value, PyError>> bridge::Host for StageHost<F> {
    type Error = PyError;

    fn damaged_delta(&self, error: PyError, _: PyError) -> PyError {
        error
    }
    fn elapsed(&mut self) -> Result<f64, PyError> {
        Ok(0.0)
    }
    fn stage(&mut self, scratch: &Path, snapshot: &Value, _: &Value) -> Result<Value, PyError> {
        self.calls += 1;
        (self.stage)(scratch, snapshot)
    }
}

fn stage(scratch: &Path, remove: bool, phone: bool) -> Result<Value, PyError> {
    translation::own(scratch)?;
    let output = scratch.join("out");
    fs::create_dir_all(output.join("1")).map_err(io)?;
    fs::write(output.join("1/1.db"), b"translated").map_err(io)?;
    fs::write(output.join("1/1_0.db"), b"restored pristine body").map_err(io)?;
    write(
        &output.join("device_patch_summary.json"),
        &json!({"language":"en", "packages":[]}),
    )?;
    if phone {
        for package in ["10", "1050016095", "15", "19", "20", "21"] {
            fs::create_dir(output.join(package)).map_err(io)?;
            for name in [format!("{package}.db"), format!("{package}_0.db")] {
                fs::write(
                    output.join(package).join(&name),
                    format!("synthetic staged {name}"),
                )
                .map_err(io)?;
            }
        }
    }
    let hashes = hashes(&output)?;
    write(&scratch.join(HASHES), &hashes)?;
    if phone {
        let report = json!({"status":"verified", "package_id":"1", "replacement_count":1,
            "verified_unrelated_assets":0, "batch_builder_invocations":1,
            "position_reference_updates":[], "position_reference_insertions":[], "slot_donation_updates":[],
            "assets":[{"hash":"0123456789ABCDEF", "chunks":1, "raw_size":10,
                "raw_sha256": hashes["1/1.db"]}],
            "files":(["1.db", "1_0.db"].map(|name| json!({"name": name, "source_sha256":"0".repeat(64),
                "staged_sha256":hashes[format!("1/{name}")]})))
        });
        write(&scratch.join(REPORT), &report)?;
        fs::create_dir(scratch.join(META)).map_err(io)?;
    }
    let mut summary = json!({"language":"en", "packages":[], "counts":{},
        "pristine":{"restored":["1/1_0.db"]}});
    let delta = if remove {
        summary["removed"] = json!(["1/1.db", "1/1_0.db"]);
        delta::Delta {
            files: vec![],
            info: json!({"patcher":"android", "removed":true}),
            assets: None,
            bodies: None,
        }
    } else {
        let info = (!phone).then(|| json!({"patcher":"android", "fixture_only":true}));
        delta::make(&scratch.join("snapshot/packages"), &output, info, false)?
    };
    delta::write(&delta, &scratch.join(DELTA))?;
    Ok(summary)
}

fn refuse<T: std::fmt::Debug>(result: Result<T, PyError>, class: &str, message: &str) -> PyError {
    let error = result.expect_err("fixture unexpectedly accepted");
    assert_eq!(error.class, class, "{error}");
    assert!(error.message.contains(message), "{error}");
    error
}

fn result_root(result: &Value) -> &Path {
    Path::new(string(&result["result_root"]))
}

fn no_publication(fixture: &Fixture) -> Check<()> {
    assert!(
        fixture
            .attempts()?
            .iter()
            .all(|path| !path.join("result").join(RECEIPT).exists())
    );
    Ok(())
}

#[cfg(unix)]
use std::os::unix::fs::symlink as link_dir;
#[cfg(windows)]
use std::os::windows::fs::symlink_dir as link_dir;

fn unlink_dir(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    return fs::remove_file(path);
    #[cfg(windows)]
    return fs::remove_dir(path);
}

fn build_checks(root: &Path, report: &mut Value) -> Check<()> {
    let mut fixture = Fixture::new(root, "reuse")?;
    let source_before = artifacts::tree_manifest(&fixture.snapshot, &[])?;
    let result = fixture.build(false, true, |p, _| stage(p, false, false))?;
    let output = result_root(&result);
    let before = artifacts::tree_manifest(output, &[])?;
    let manifest = artifacts::read_record(&output.join("final-manifest.json"))?;
    assert_eq!(manifest["files"]["metrics.json"], before["metrics.json"]);
    assert_eq!(fixture.inspect(&result, &fixture.identity)?, result);
    assert_eq!(fixture.calls, 1);
    assert_eq!(artifacts::tree_manifest(output, &[])?, before);
    report["test_complete_reuse_performs_zero_stage_calls"] = json!({
        "receipt": result["receipt"],
        "snapshot_receipt": artifacts::read_record(&fixture.snapshot.join(RECEIPT))?,
        "final_manifest": manifest,
        "finalization_plan": bridge::finalization_plan(output, false)?,
        "summary": result["summary"], "stage_calls": fixture.calls,
    });

    let mut mismatches = serde_json::Map::new();
    for (field, pointer) in [
        ("game", "/game/files/packages~11~11.db/sha256"),
        (
            "producer",
            "/producer/components/installed_apks/base.apk/sha256",
        ),
        ("apks", "/apks/normal/sha256"),
        ("delta", "/delta/present"),
    ] {
        let mut changed = fixture.identity.clone();
        *changed.pointer_mut(pointer).unwrap() = if field == "delta" {
            json!(true)
        } else {
            json!("f".repeat(64))
        };
        let err = refuse(fixture.inspect(&result, &changed), "ArtifactError", "");
        mismatches.insert(field.into(), json!(err.message));
    }
    report["test_changed_source_producer_apk_delta_declines_reuse"] = json!(mismatches);

    refuse(
        fixture.reset(output.parent().unwrap(), RUN),
        "PatchError",
        "retained",
    );
    refuse(
        fixture.reset(output.parent().unwrap(), "wrong-owner"),
        "ArtifactError",
        "Attempt owner differs",
    );
    assert_eq!(artifacts::tree_manifest(output, &[])?, before);
    refuse(
        bridge::clear_build(&fixture.session),
        "PatchError",
        "No build ownership",
    );
    assert_eq!(
        artifacts::tree_manifest(&fixture.snapshot, &[])?,
        source_before
    );
    report["test_reset_preserves_published_and_prior_checkpoint"] = json!([]);

    let mut fixture = Fixture::new(root, "source-drift")?;
    let source = fixture.snapshot.join(SOURCE);
    let error = refuse(
        fixture.build(false, true, |p, _| {
            let summary = stage(p, false, false)?;
            fs::write(&source, b"tampered").map_err(io)?;
            Ok(summary)
        }),
        "ValueError",
        "Snapshot file changed",
    );
    no_publication(&fixture)?;
    report["test_build_does_not_publish_when_source_changes_during_staging"] = json!(error.message);

    let mut fixture = Fixture::new(root, "declared")?;
    for (remove, identified) in [(false, true), (false, false), (true, true)] {
        if remove {
            fixture.identity = fixture.measure(true)?;
        }
        refuse(
            fixture.build(remove, identified, |p, _| {
                let mut summary = stage(p, remove, false)?;
                fs::remove_file(p.join("out/1/1_0.db")).map_err(io)?;
                write(&p.join(HASHES), &hashes(&p.join("out"))?)?;
                if remove {
                    summary["pristine"] = json!({"restored":[]});
                } else {
                    let delta =
                        delta::make(&p.join("snapshot/packages"), &p.join("out"), None, false)?;
                    delta::write(&delta, &p.join(DELTA))?;
                }
                Ok(summary)
            }),
            "ArtifactError",
            if remove {
                "Remove output differs"
            } else {
                "Declared restored output is missing"
            },
        );
    }
    no_publication(&fixture)?;
    report["test_declared_output_cannot_disappear_from_output_hashes_and_delta"] =
        json!(["identified", "unidentified"]);
    report["test_remove_declared_file_cannot_disappear_consistently"] = json!([]);

    let result = fixture.build(true, true, |p, _| stage(p, true, false))?;
    assert_eq!(result["receipt"]["references"]["delta"], Value::Null);
    assert_eq!(fixture.inspect(&result, &fixture.identity)?, result);
    assert!(!fixture.keep.join(delta::DELTA_NAME).exists());
    report["test_remove_receipt_explicit_null_delta"] = json!(result["receipt"]);

    refuse(
        fixture.build(false, false, |p, _| {
            let summary = stage(p, false, false)?;
            fs::remove_file(p.join("out/1/1_0.db")).map_err(io)?;
            Ok(summary)
        }),
        "ArtifactError",
        "Final staged hashes omit or differ",
    );
    let fresh = fixture.build(false, false, |p, _| stage(p, false, false))?;
    assert_eq!(fresh["reusable"], false);
    assert!(fresh["receipt"].is_null());
    assert!(!result_root(&fresh).join(RECEIPT).exists());
    report["test_no_producer_still_checks_final_output"] = json!([]);

    let mut fixture = Fixture::new(root, "invalid-products")?;
    let mutations = ["summary-only", "delta", "restored", "extra", "tamper"];
    for mutation in mutations {
        let result = fixture.build(false, true, |p, _| stage(p, false, false))?;
        let out = result_root(&result);
        match mutation {
            "summary-only" => fs::remove_file(out.join(RECEIPT))?,
            "delta" => fs::remove_file(out.join(DELTA))?,
            "restored" => fs::remove_file(out.join("out/1/1_0.db"))?,
            "extra" => fs::write(out.join("out/1/1_1.db"), b"extra")?,
            "tamper" => fs::write(out.join("out/1/1.db"), b"same-size!")?,
            _ => unreachable!(),
        }
        let error = fixture
            .inspect(&result, &fixture.identity)
            .expect_err(mutation);
        assert!(
            matches!(error.class, "ArtifactError" | "FileNotFoundError"),
            "{error}"
        );
    }
    report["test_summary_delta_restored_missing_extra_and_tampered_refuse"] = json!(mutations);
    Ok(())
}

fn metadata_checks(root: &Path, report: &mut Value) -> Check<()> {
    let mut fixture = Fixture::new(root, "metadata")?;
    let result = fixture.build(false, true, |p, _| stage(p, false, true))?;
    let output = result_root(&result);
    let hashes = artifacts::read_record(&output.join(HASHES))?;
    assert_eq!(hashes.as_object().unwrap().len(), 14);
    assert!(output.join(REPORT).is_file());
    assert!(result["receipt"]["artifacts"].get(REPORT).is_some());
    assert_eq!(fixture.inspect(&result, &fixture.identity)?, result);
    report["test_phone_runtime_metadata_does_not_enter_staged_payload"] = json!({
        "hashes": hashes, "receipt": result["receipt"],
    });

    let path = output.join(REPORT);
    let original = fs::read(&path)?;
    let mut metadata = artifacts::read_record(&path)?;
    metadata["verified_unrelated_assets"] = json!(1);
    write(&path, &metadata)?;
    refuse(
        fixture.inspect(&result, &fixture.identity),
        "ArtifactError",
        "",
    );
    fs::write(&path, original)?;
    let mutations = ["tamper", "extra", "empty-unknown-dir", "nonempty-metadata"];
    for mutation in mutations {
        let path = match mutation {
            "tamper" => output.join("out/1/1.db"),
            "extra" => output.join("out/1/unexpected.db"),
            "empty-unknown-dir" => output.join("out/unexpected"),
            "nonempty-metadata" => output.join(META).join("hidden.db"),
            _ => unreachable!(),
        };
        let saved = (mutation == "tamper")
            .then(|| fs::read(&path))
            .transpose()?;
        if mutation == "empty-unknown-dir" {
            fs::create_dir(&path)?;
        } else {
            fs::write(&path, b"corrupted!")?;
        }
        refuse(
            bridge::finalization_plan(output, false),
            "ArtifactError",
            "",
        );
        refuse(
            fixture.inspect(&result, &fixture.identity),
            "ArtifactError",
            "",
        );
        if let Some(saved) = saved {
            fs::write(path, saved)?;
        } else if path.is_dir() {
            fs::remove_dir(path)?;
        } else {
            fs::remove_file(path)?;
        }
    }
    assert_eq!(fixture.inspect(&result, &fixture.identity)?, result);
    report["test_metadata_receipt_tampering_and_final_numeric_changes_refuse_reuse"] =
        json!(mutations);

    let mut fixture = Fixture::new(root, "bad-metadata")?;
    let mutations = [
        "root-file",
        "root-dir",
        "metadata-body",
        "metadata-suffix",
        "metadata-orphan",
        "report-name",
        "status",
        "package",
        "schema",
        "asset-hash",
        "file-path",
        "nested-package",
        "empty-package",
    ];
    for mutation in mutations {
        refuse(
            fixture.build(false, true, |p, _| {
                let summary = stage(p, false, true)?;
                let path = p.join(REPORT);
                let mut metadata = artifacts::read_record(&path)?;
                match mutation {
                    "root-file" => {
                        fs::write(p.join("out/unexpected.db"), b"unknown").map_err(io)?
                    }
                    "root-dir" => fs::create_dir(p.join("out/unexpected")).map_err(io)?,
                    "metadata-body" => {
                        fs::write(p.join(META).join("payload.db"), b"hidden").map_err(io)?
                    }
                    "metadata-suffix" => {
                        fs::create_dir(p.join("out/package1_metadata_wrong")).map_err(io)?
                    }
                    "metadata-orphan" => {
                        fs::create_dir(p.join("out/package2_metadata_axwzfeqp")).map_err(io)?
                    }
                    "report-name" => {
                        fs::rename(&path, p.join("out/package1_other_manifest.json")).map_err(io)?
                    }
                    "status" => metadata["status"] = json!("incomplete"),
                    "package" => metadata["package_id"] = json!("10"),
                    "schema" => metadata["unknown"] = json!(true),
                    "asset-hash" => metadata["assets"][0]["raw_sha256"] = json!("bad"),
                    "file-path" => metadata["files"][0]["name"] = json!("../1.db"),
                    "nested-package" => fs::create_dir(p.join("out/1/nested")).map_err(io)?,
                    "empty-package" => fs::create_dir(p.join("out/2")).map_err(io)?,
                    _ => unreachable!(),
                }
                if mutation != "report-name" {
                    write(&path, &metadata)?;
                }
                Ok(summary)
            }),
            "ArtifactError",
            "",
        );
    }
    no_publication(&fixture)?;
    report["test_runtime_metadata_unknown_or_incomplete_output_refuses_publication"] =
        json!(mutations);
    Ok(())
}

fn reset_checks(root: &Path, report: &mut Value) -> Check<()> {
    let mut fixture = Fixture::new(root, "reset")?;
    let before = artifacts::tree_manifest(&fixture.snapshot, &[])?;
    refuse(
        fixture.build(false, true, |p, _| {
            stage(p, false, false)?;
            Err(PyError::new("InterruptedError", "native stage boundary"))
        }),
        "InterruptedError",
        "native stage boundary",
    );
    let failed = fixture.attempts()?.pop().unwrap();
    for _ in 0..2 {
        fixture.reset(&failed, RUN)?;
        assert_eq!(fs::read_dir(&failed)?.count(), 1);
        assert!(failed.join("attempt-owner.json").is_file());
    }
    let result = fixture.build(false, true, |p, _| stage(p, false, false))?;
    assert_ne!(
        string(&result["attempt"]),
        failed.file_name().unwrap().to_str().unwrap()
    );
    assert_eq!(fs::read(&fixture.apk)?, APK);
    report["test_interrupted_build_restarts_only_build_in_new_attempt"] = json!([]);

    for (link, test) in [
        (
            false,
            "test_crash_before_scratch_link_clears_empty_scratch_and_restarts_fresh",
        ),
        (
            true,
            "test_phone_c3_killed_before_build_owner_clears_link_never_target",
        ),
    ] {
        let attempt = fixture.killed(link)?;
        let owner = fs::read(attempt.join("attempt-owner.json"))?;
        fixture.reset(&attempt, RUN)?;
        assert!(!attempt.join("scratch").exists());
        assert_eq!(fs::read(attempt.join("attempt-owner.json"))?, owner);
        fixture.reset(&attempt, RUN)?;
        let fresh = fixture.build(false, true, |p, _| stage(p, false, false))?;
        assert_ne!(
            string(&fresh["attempt"]),
            attempt.file_name().unwrap().to_str().unwrap()
        );
        report[test] = json!([]);
    }

    let outside = fixture.root.join("outside");
    fs::create_dir(&outside)?;
    fs::write(outside.join("important.bin"), b"unrelated bytes")?;
    let mutations = [
        "extra file",
        "partial owner",
        "foreign link",
        "directory, not link",
    ];
    for mutation in mutations {
        let attempt = fixture.killed(true)?;
        let scratch = attempt.join("scratch");
        match mutation {
            "extra file" => fs::create_dir(scratch.join("out"))?,
            "partial owner" => fs::write(scratch.join("build-owner.json.partial"), b"{")?,
            _ => {
                let path = scratch.join("snapshot");
                unlink_dir(&path)?;
                if mutation == "foreign link" {
                    link_dir(&outside, &path)?;
                } else {
                    fs::create_dir(path)?;
                }
            }
        }
        let names = |p: &Path| -> Check<Vec<_>> {
            let mut names = fs::read_dir(p)?
                .map(|entry| entry.map(|e| e.file_name()))
                .collect::<Result<Vec<_>, _>>()?;
            names.sort();
            Ok(names)
        };
        let before = names(&scratch)?;
        refuse(
            fixture.reset(&attempt, RUN),
            "PatchError",
            "without ownership",
        );
        assert_eq!(names(&scratch)?, before);
    }
    report["test_scratch_without_build_owner_refuses_anything_unexpected"] = json!(mutations);

    let attempt = fixture.killed(true)?;
    refuse(
        fixture.reset(&attempt, "another-run"),
        "ArtifactError",
        "Attempt owner differs",
    );
    fs::remove_file(attempt.join("attempt-owner.json"))?;
    refuse(fixture.reset(&attempt, RUN), "FileNotFoundError", "");
    assert!(attempt.join("scratch/snapshot").is_symlink());
    report["test_scratch_without_build_owner_requires_attempt_owner"] = json!([]);

    let attempt = fixture.killed(false)?;
    translation::own(&attempt.join("scratch"))?;
    link_dir(&outside, attempt.join("scratch/out"))?;
    refuse(
        fixture.reset(&attempt, RUN),
        "PatchError",
        "linked build directory",
    );
    assert_eq!(fs::read(outside.join("important.bin"))?, b"unrelated bytes");
    assert_eq!(
        fs::read(fixture.snapshot.join(WATCHDOG))?,
        b"rollback watchdog"
    );
    report["test_reset_refuses_linked_products_and_preserves_watchdog"] = json!([]);

    let attempt = bridge::begin_snapshot_attempt(&fixture.session, RUN)?;
    let destination = Path::new(string(&attempt["destination"]));
    fs::create_dir(destination)?;
    fs::write(destination.join("partial.bin"), b"partial transport")?;
    bridge::reset_attempt(
        &fixture.session,
        RUN,
        string(&attempt["attempt"]),
        "snapshot",
    )?;
    assert!(!destination.exists());
    let fresh = bridge::begin_snapshot_attempt(&fixture.session, RUN)?;
    assert_ne!(fresh["attempt"], attempt["attempt"]);
    assert_eq!(artifacts::tree_manifest(&fixture.snapshot, &[])?, before);
    report["test_snapshot_attempt_reset_never_adopts_fragments"] = json!([]);
    Ok(())
}

fn publication_checks(root: &Path, report: &mut Value) -> Check<()> {
    let mut fixture = Fixture::new(root, "build-publication")?;
    let mut observed = serde_json::Map::new();
    // Inject interruptions in the receipt publisher used by both checkpoint entry points.
    // The build wrapper has no failpoint argument, so republish its audited products.
    for boundary in BOUNDARIES {
        let result = fixture.build(false, true, |p, _| stage(p, false, false))?;
        let out = result_root(&result);
        fs::remove_file(out.join(RECEIPT))?;
        interrupt_publication(
            out,
            &fixture.identity,
            "staged",
            &result["receipt"],
            boundary,
        );
        let committed = out.join(RECEIPT).is_file();
        let inspected = fixture.inspect(&result, &fixture.identity);
        if committed {
            assert_eq!(inspected?, result);
        } else {
            refuse(inspected, "ArtifactError", "");
        }
        assert_eq!(
            committed,
            matches!(boundary, "receipt_committed" | "receipt_read_back")
        );
        observed.insert(boundary.into(), json!(committed));
    }
    report["test_publication_interruption_before_after_commit"] = json!(observed);

    let mut observed = serde_json::Map::new();
    for boundary in BOUNDARIES {
        let fixture = Fixture::new(root, boundary)?;
        let receipt = artifacts::read_record(&fixture.snapshot.join(RECEIPT))?;
        fs::remove_file(fixture.snapshot.join(RECEIPT))?;
        interrupt_publication(
            &fixture.snapshot,
            &fixture.identity,
            "snapshot",
            &receipt,
            boundary,
        );
        let committed = fixture.snapshot.join(RECEIPT).is_file();
        let reopened =
            mobile_snapshot::checkpoint_snapshot(&fixture.snapshot, &fixture.identity, RUN, false);
        if committed {
            assert_eq!(reopened?.0, receipt);
        } else {
            refuse(reopened, "ArtifactError", "");
        }
        assert_eq!(
            committed,
            matches!(boundary, "receipt_committed" | "receipt_read_back")
        );
        observed.insert(boundary.into(), json!(committed));
    }
    report["test_snapshot_publication_interrupted_before_after_commit"] = json!(observed);

    let fixture = Fixture::new(root, "snapshot-damage")?;
    let reopen = |owner| {
        mobile_snapshot::checkpoint_snapshot(&fixture.snapshot, &fixture.identity, owner, false)
    };
    refuse(reopen("wrong"), "ArtifactError", "Snapshot owner differs");
    fs::write(fixture.snapshot.join("extra.bin"), b"outside manifest")?;
    refuse(reopen(RUN), "ArtifactError", "");
    fs::remove_file(fixture.snapshot.join("extra.bin"))?;
    let source = fixture.snapshot.join(SOURCE);
    fs::remove_file(&source)?;
    refuse(
        mobile_snapshot::verify_snapshot(&fixture.snapshot),
        "ValueError",
        "Snapshot file set changed",
    );
    report["test_snapshot_owner_source_extra_and_partial_refuse"] = json!([]);

    fs::remove_file(fixture.snapshot.join(RECEIPT))?;
    fs::write(&source, b"tampered")?;
    refuse(fixture.publish_snapshot(), "ArtifactError", "");
    assert!(!fixture.snapshot.join(RECEIPT).exists());
    report["test_snapshot_checkpoint_refuses_same_size_corruption_before_publication"] = json!([]);
    Ok(())
}

fn interrupt_publication(
    root: &Path,
    identity: &Value,
    stage: &str,
    receipt: &Value,
    boundary: &str,
) {
    let mut hit = |point: &str| {
        if point == boundary {
            Err(PyError::new("InterruptedError", point))
        } else {
            Ok(())
        }
    };
    refuse(
        artifacts::publish_receipt(
            root,
            identity,
            RUN,
            stage,
            Some(&receipt["references"]),
            Some(&receipt["artifacts"]),
            Some(&mut hit),
        ),
        "InterruptedError",
        boundary,
    );
}

fn seed_kept(fixture: &mut Fixture, packages: &[&str]) -> Check<()> {
    let staged = fixture.root.join("previous-install");
    fs::create_dir_all(staged.join("1"))?;
    fs::write(staged.join("1/1.db"), b"previous translation")?;
    let delta = delta::make(
        &fixture.snapshot.join("packages"),
        &staged,
        Some(json!({"patcher":"android", "fixture_only":true})),
        false,
    )?;
    delta::write(&delta, &fixture.keep.join(delta::DELTA_NAME))?;
    delta::record_staged_hashes(
        &fixture.keep.join(delta::STAGED_HASHES_NAME),
        delta.staged_hashes(),
    )?;
    write(&fixture.keep.join(MARKER), &json!({"packages": packages}))?;
    fixture.identity = fixture.measure(false)?;
    Ok(())
}

fn redownload_stage(
    scratch: &Path,
    manifest: &Value,
    keep: &Path,
    after_stage: impl FnOnce() -> Result<(), PyError>,
) -> Result<Value, PyError> {
    let claim = removal::check_update(&scratch.join("snapshot"), keep, manifest, |error, _| error)?;
    translation::own(scratch)?;
    let output = scratch.join("out");
    fs::create_dir_all(output.join("1")).map_err(io)?;
    fs::write(output.join("1/1.db"), b"translated").map_err(io)?;
    write(
        &output.join("device_patch_summary.json"),
        &json!({"language":"en", "packages":[]}),
    )?;
    write(&scratch.join(HASHES), &hashes(&output)?)?;
    after_stage()?;
    // Synthetic payloads have no asset layout. Build the real byte-range delta.
    let delta = delta::make(
        &scratch.join("snapshot/packages"),
        &output,
        Some(json!({"patcher":"android", "language":"en", "made":"fixture"})),
        false,
    )?;
    delta::write(&delta, &scratch.join(DELTA))?;
    let mut summary = json!({"language":"en", "counts":{"tables":1}, "text_skipped":[],
        "packages":[{"mode":"full","stage_report":{"replacement_count":1}}],
        "pristine":{"mode":"first","rebuilt":0,"already_pristine":0,"restored":[],
            "delta_bytes": delta.range_bytes(),"stale":0,"replaced":[],"assets_restored":[]}});
    if let Some(claim) = claim {
        summary["redownload_done"] = claim;
    }
    Ok(summary)
}

fn redownload_checks(root: &Path, report: &mut Value) -> Check<()> {
    let mut fixture = Fixture::new(root, "downloaded")?;
    seed_kept(&mut fixture, &["1"])?;
    let keep = fixture.keep.clone();
    let marker = keep.join(MARKER);
    let record = artifacts::file_identity(&marker)?;
    let before = artifacts::tree_manifest(&keep, &[])?;
    let result = fixture.build(false, true, |p, manifest| {
        redownload_stage(p, manifest, &keep, || Ok(()))
    })?;
    assert_eq!(artifacts::tree_manifest(&keep, &[])?, before);
    assert_eq!(result["summary"]["redownload_done"], record);
    assert_eq!(result["reusable"], true);
    assert_eq!(fixture.inspect(&result, &fixture.identity)?, result);
    assert_eq!(fixture.calls, 1);
    let out = result_root(&result);
    assert_eq!(
        bridge::finalization_plan(out, false)?["redownload_done"],
        record
    );

    let provenance = out.join("reuse-provenance.json");
    write(&provenance, &json!({}))?;
    assert!(bridge::finalization_plan(out, false)?["redownload_done"].is_null());
    fs::remove_file(provenance)?;
    report["test_copied_completed_output_never_drops_a_record"] = json!([]);

    // Publish knowledge into separate disposable copies to check the byte-identity guard.
    let newer = fixture.root.join("newer-record");
    fs::create_dir(&newer)?;
    fs::write(newer.join(MARKER), b"newer record")?;
    bridge::keep_delta(out, &newer)?;
    assert_eq!(fs::read(newer.join(MARKER))?, b"newer record");
    // keep_delta also publishes the next delta and staged hashes. Preserve those inputs here
    // to isolate the stale-output check to deleting the exact Re-download marker.
    let final_keep = fixture.root.join("final-keep");
    fs::create_dir(&final_keep)?;
    fs::copy(&marker, final_keep.join(MARKER))?;
    bridge::keep_delta(out, &final_keep)?;
    assert!(!final_keep.join(MARKER).exists());
    fs::remove_file(&marker)?;
    let mut expected = before;
    expected.as_object_mut().unwrap().shift_remove(MARKER);
    assert_eq!(artifacts::tree_manifest(&keep, &[])?, expected);
    refuse(
        fixture.inspect(&result, &fixture.identity),
        "ArtifactError",
        "Kept pristine delta identity changed",
    );
    fixture.identity = fixture.measure(false)?;
    assert!(fixture.identity["delta"]["files"][MARKER].is_null());
    let fresh = fixture.build(false, true, |p, manifest| {
        redownload_stage(p, manifest, &keep, || Ok(()))
    })?;
    assert!(fresh["summary"].get("redownload_done").is_none());
    assert!(bridge::finalization_plan(result_root(&fresh), false)?["redownload_done"].is_null());
    assert_eq!(fixture.inspect(&fresh, &fixture.identity)?, fresh);
    report["test_phone_f15a72e_build_after_redownload_keeps_record_and_publishes"] = json!({
        "record":record, "retry_claim":fresh["summary"].get("redownload_done"), "stage_calls":fixture.calls
    });

    let mut fixture = Fixture::new(root, "still-waiting")?;
    seed_kept(&mut fixture, &["1", "7"])?;
    let keep = fixture.keep.clone();
    let before = artifacts::tree_manifest(&keep, &[])?;
    let error = refuse(
        fixture.build(false, true, |p, manifest| {
            redownload_stage(p, manifest, &keep, || Ok(()))
        }),
        "PatchError",
        "has not downloaded",
    );
    assert_eq!(artifacts::tree_manifest(&keep, &[])?, before);
    no_publication(&fixture)?;
    report["test_redownload_record_still_waiting_refuses_and_is_kept"] = json!(error.message);

    let mut errors = serde_json::Map::new();
    for (index, label) in [
        MARKER,
        "redownload rewritten",
        delta::STAGED_HASHES_NAME,
        "restore-refused.json",
        delta::DELTA_NAME,
    ]
    .into_iter()
    .enumerate()
    {
        let mut fixture = Fixture::new(root, &format!("kept-drift-{index}"))?;
        seed_kept(&mut fixture, &["1"])?;
        let keep = fixture.keep.clone();
        let error = refuse(
            fixture.build(false, true, |p, manifest| {
                redownload_stage(p, manifest, &keep, || {
                    match label {
                        MARKER | delta::DELTA_NAME => {
                            fs::remove_file(keep.join(label)).map_err(io)?
                        }
                        "redownload rewritten" => {
                            write(&keep.join(MARKER), &json!({"packages":["2"]}))?
                        }
                        delta::STAGED_HASHES_NAME => {
                            delta::record_staged_hashes(&keep.join(label), ["f".repeat(64)])?
                        }
                        _ => write(&keep.join(label), &json!({"packages":["1"]}))?,
                    }
                    Ok(())
                })
            }),
            "PatchError",
            "kept delta",
        );
        no_publication(&fixture)?;
        errors.insert(label.into(), json!(error.message));
    }
    report["test_any_kept_change_during_build_still_refuses"] = json!(errors);
    Ok(())
}

fn run() -> Check<Value> {
    let mut args = env::args_os().skip(1);
    let parent = PathBuf::from(
        args.next()
            .ok_or("Usage: check_bridge_continuation <work-parent>")?,
    );
    if args.next().is_some() {
        return Err("Usage: check_bridge_continuation <work-parent>".into());
    }
    let parent = pyos::resolve(&parent.canonicalize()?);
    let root = artifacts::create_attempt(&parent, RUN, "staged")?;
    let result = panic::catch_unwind(|| -> Check<Value> {
        let mut report = json!({});
        build_checks(&root, &mut report)?;
        metadata_checks(&root, &mut report)?;
        reset_checks(&root, &mut report)?;
        publication_checks(&root, &mut report)?;
        redownload_checks(&root, &mut report)?;
        Ok(report)
    });
    let cleanup = fs::remove_dir_all(root);
    let report = match result {
        Ok(report) => report?,
        Err(payload) => panic::resume_unwind(payload),
    };
    cleanup?;
    Ok(report)
}

fn main() -> ExitCode {
    match run() {
        Ok(report) => {
            println!("{report}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
