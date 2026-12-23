//! Offline probes of artifact identities and receipt publication.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use hokace_core::{pyos, run_artifacts as artifacts, scan::PyError};
use serde_json::{Value, json};

use super::CheckResult;

const PAYLOAD: &str = "1/1_0.db";
const SUMMARY: &str = "device_patch_summary.json";
const DELTA: &str = "pristine-delta.bin";
const MANIFEST: &str = "expected-output-manifest.json";

struct Fixture {
    root: PathBuf,
    references: Value,
}

impl Fixture {
    fn new() -> CheckResult<Self> {
        let root = std::env::temp_dir().join(format!("hokace-receipt-{}", pyos::random_hex()));
        fs::create_dir(&root)?;
        let fixture = Self {
            root,
            references: json!({"summary": SUMMARY, "delta": DELTA, "manifest": MANIFEST}),
        };
        fs::create_dir(fixture.root.join("1"))?;
        fs::write(fixture.root.join(PAYLOAD), b"tiny staged package")?;
        fs::write(fixture.root.join(SUMMARY), b"{}")?;
        fs::write(
            fixture.root.join(DELTA),
            b"fixture delta bytes; not a real game delta",
        )?;
        let payload = artifacts::file_identity(&fixture.root.join(PAYLOAD))?;
        fixture.write_record(MANIFEST, &json!({"schema": 1, "files": {PAYLOAD: payload}}))?;
        Ok(fixture)
    }

    fn write_record(&self, name: &str, value: &Value) -> CheckResult<()> {
        fs::write(self.root.join(name), artifacts::canonical_bytes(value)?)?;
        Ok(())
    }

    fn publish(
        &self,
        identity: &Value,
        run: &str,
        failpoint: Option<artifacts::Failpoint<'_>>,
    ) -> Result<Value, PyError> {
        artifacts::publish_receipt(
            &self.root,
            identity,
            run,
            "staged",
            Some(&self.references),
            None,
            failpoint,
        )
    }

    fn verify(&self, identity: Option<&Value>) -> Result<Value, PyError> {
        artifacts::verify_receipt(&self.root, identity, None, Some("staged"))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn require(ok: bool, message: impl Into<String>) -> CheckResult<()> {
    if ok {
        Ok(())
    } else {
        Err(message.into().into())
    }
}

fn refused<T>(result: Result<T, PyError>, operation: &str) -> CheckResult<()> {
    match result {
        Err(error)
            if matches!(
                error.class,
                "ArtifactError"
                    | "OSError"
                    | "FileNotFoundError"
                    | "PermissionError"
                    | "NotADirectoryError"
                    | "IsADirectoryError"
            ) =>
        {
            Ok(())
        }
        Err(error) => Err(format!("{operation}: unexpected error {error}").into()),
        Ok(_) => Err(format!("{operation}: unsafe or incomplete content was accepted").into()),
    }
}

fn vectors(vectors: &Value, fixture: &Fixture) -> CheckResult<()> {
    for vector in vectors["canonical"]
        .as_array()
        .ok_or("missing canonical vectors")?
    {
        let encoded = artifacts::canonical_bytes(&vector["value"])?;
        require(
            vector["canonical"].as_str().map(str::as_bytes) == Some(&encoded),
            "canonical bytes differ",
        )?;
        require(
            vector["key"] == artifacts::identity_key(&vector["value"])?,
            "identity key differs",
        )?;
    }
    for name in vectors["invalid_paths"]
        .as_array()
        .ok_or("missing path vectors")?
    {
        refused(artifacts::relative_path(name), &format!("path {name}"))?;
    }
    let duplicate = json!({"A": {"size": 1, "sha256": "0".repeat(64)},
                           "a": {"size": 1, "sha256": "0".repeat(64)}});
    refused(
        artifacts::validate_manifest(&duplicate),
        "case-colliding manifest",
    )?;
    let record = fixture.root.join("record.json");
    for malformed in vectors["invalid_json"]
        .as_array()
        .ok_or("missing JSON vectors")?
    {
        fs::write(
            &record,
            malformed.as_str().ok_or("expected JSON vector string")?,
        )?;
        refused(
            artifacts::read_record(&record),
            &format!("record {malformed}"),
        )?;
    }
    fs::write(&record, vec![b' '; artifacts::MAX_JSON + 1])?;
    refused(artifacts::read_record(&record), "oversized record")?;
    fs::remove_file(record)?;
    let expected = &vectors["receipt"];
    let receipt = fixture.publish(&expected["identity"], "fixture-run", None)?;
    require(
        &receipt == expected,
        "published receipt differs from shared vector",
    )?;
    require(
        fixture.verify(Some(&expected["identity"]))? == receipt,
        "receipt read-back differs",
    )?;
    Ok(())
}

fn publication(identity: &Value) -> CheckResult<()> {
    for boundary in [
        "artifacts_verified",
        "artifacts_synced",
        "receipt_synced",
        "receipt_committed",
        "receipt_read_back",
    ] {
        for old in [false, true] {
            let fixture = Fixture::new()?;
            if old {
                fixture.publish(identity, "old", None)?;
            }
            let mut stop = |point: &str| {
                if point == boundary {
                    Err(PyError::new("InterruptedError", boundary))
                } else {
                    Ok(())
                }
            };
            let context = format!("{boundary}, previous receipt {old}");
            require(
                fixture
                    .publish(identity, "new", Some(&mut stop))
                    .is_err_and(|error| {
                        error.class == "InterruptedError" && error.message == boundary
                    }),
                format!("{context}: publication boundary was missed"),
            )?;
            match fixture.verify(Some(identity)) {
                Ok(receipt) => {
                    let committed = matches!(boundary, "receipt_committed" | "receipt_read_back");
                    require(
                        (old || committed)
                            && receipt["run_id"] == if committed { "new" } else { "old" },
                        format!("{context}: wrong receipt survived"),
                    )?;
                }
                Err(error) => {
                    let missing = boundary == "receipt_synced"
                        || (!old && matches!(boundary, "artifacts_verified" | "artifacts_synced"));
                    require(
                        error.class == "ArtifactError" && missing,
                        format!("{context}: expected a verifiable receipt, got {error}"),
                    )?;
                }
            }
        }
    }
    Ok(())
}

fn symlink(source: &Path, target: &Path, directory: bool) -> std::io::Result<()> {
    #[cfg(windows)]
    if directory {
        std::os::windows::fs::symlink_dir(source, target)
    } else {
        std::os::windows::fs::symlink_file(source, target)
    }
    #[cfg(unix)]
    {
        let _ = directory;
        std::os::unix::fs::symlink(source, target)
    }
}

fn mutations(identity: &Value) -> CheckResult<()> {
    let fixture = Fixture::new()?;
    let first = fixture.publish(identity, "first", None)?;
    let second = fixture.publish(identity, "later", None)?;
    require(
        first["input_key"] == second["input_key"],
        "run provenance prevented reuse",
    )?;
    let payload = fixture.root.join(PAYLOAD);
    let original = fs::read(&payload)?;
    fs::write(&payload, vec![b'X'; original.len()])?;
    refused(fixture.verify(None), "same-size payload change")?;
    fs::write(&payload, &original)?;
    let alias = fixture.root.join("alias");
    fs::write(&alias, b"unexpected")?;
    refused(fixture.verify(None), "unexpected output")?;
    fs::remove_file(&alias)?;
    fs::remove_file(&payload)?;
    refused(fixture.verify(None), "missing output")?;
    fs::write(&payload, original)?;
    for (field, value) in [
        ("schema", json!(999)),
        ("committed", json!(false)),
        ("producer_key", json!("0".repeat(64))),
    ] {
        let mut bad = second.clone();
        bad[field] = value;
        fixture.write_record(artifacts::RECEIPT_NAME, &bad)?;
        refused(fixture.verify(None), field)?;
    }
    fixture.write_record(artifacts::RECEIPT_NAME, &second)?;
    for producer in [
        Value::Null,
        json!({}),
        json!({"schema": 1, "kind": "windows-frozen",
                                                  "complete": false, "components": {}}),
    ] {
        let mut bad = identity.clone();
        bad["producer"] = producer;
        refused(fixture.publish(&bad, "bad", None), "incomplete producer")?;
    }
    fs::hard_link(&payload, &alias)?;
    refused(fixture.verify(None), "hard-linked payload")?;
    fs::remove_file(&alias)?;
    if let Err(error) = symlink(&payload, &alias, false) {
        if error.kind() != std::io::ErrorKind::PermissionDenied
            && error.raw_os_error() != Some(1314)
        {
            return Err(error.into());
        }
        println!(
            "SKIP symlink creation: host permission unavailable; path/traversal checks still run"
        );
    } else {
        refused(fixture.verify(None), "symlinked payload")?;
        fs::remove_file(&alias)?;
        symlink(&fixture.root.join("1"), &alias, true)?;
        let result = refused(artifacts::tree_manifest(&alias, &[]), "symlink root");
        if cfg!(windows) {
            fs::remove_dir(&alias)?;
        } else {
            fs::remove_file(&alias)?;
        }
        result?;
    }
    fs::remove_file(fixture.root.join(artifacts::RECEIPT_NAME))?;
    refused(fixture.verify(None), "missing receipt")?;

    let mut summary_only = Fixture::new()?;
    for name in [PAYLOAD, DELTA, MANIFEST] {
        fs::remove_file(summary_only.root.join(name))?;
    }
    summary_only.references = json!({"summary": SUMMARY, "delta": null, "manifest": null});
    refused(
        summary_only.publish(identity, "summary-only", None),
        "summary-only stage",
    )?;

    let mut removal = Fixture::new()?;
    let mut intent = identity.clone();
    intent["request"]["action"] = json!("remove");
    fs::remove_file(removal.root.join(DELTA))?;
    removal.references["delta"] = Value::Null;
    removal.publish(&intent, "remove", None)?;
    removal.verify(Some(&intent))?;
    Ok(())
}

fn identities(identity: &Value) -> CheckResult<()> {
    let key = artifacts::identity_key(identity)?;
    for field in [
        "target",
        "request",
        "game",
        "apks",
        "delta",
        "translation",
        "producer",
    ] {
        let mut changed = identity.clone();
        changed[field]["changed_input"] = json!(true);
        require(artifacts::identity_key(&changed)? != key, field)?;
    }
    for field in ["producer", "translation"] {
        let group = if field == "producer" {
            &identity[field]["components"]
        } else {
            &identity[field]
        };
        for name in group
            .as_object()
            .ok_or("identity component group must be a map")?
            .keys()
        {
            let mut changed = identity.clone();
            if field == "producer" {
                changed[field]["components"][name] = json!({"size": 1, "sha256": "f".repeat(64)});
            } else {
                changed[field][name]["sha256"] = json!("f".repeat(64));
            }
            require(artifacts::identity_key(&changed)? != key, name)?;
        }
    }
    for (field, value) in [
        ("device", Value::Null),
        ("provider", json!("")),
        ("package", json!(" ")),
        ("android_user", json!(true)),
        ("android_user", json!(-1)),
    ] {
        let mut bad = identity.clone();
        bad["target"][field] = value;
        refused(artifacts::check_input(&bad), field)?;
    }
    let files = json!({"packages/1/1.db": {"size": 4, "sha256": "a".repeat(64)}});
    let installed = json!({"size": 4, "sha256": "b".repeat(64), "debuggable": false});
    let delta =
        json!({"delta.bin": {"size": 4, "sha256": "c".repeat(64)}, "staged-hashes.json": null});
    let key = artifacts::installed_state_key(identity, &files, &installed, &delta)?;
    for (mutated_files, mut_apk, mut_delta) in [
        (json!({}), installed.clone(), delta.clone()),
        (
            json!({"packages/1/1.db": {"size": 4, "sha256": "d".repeat(64)}}),
            installed.clone(),
            delta.clone(),
        ),
        (
            files.clone(),
            json!({"size": 4, "sha256": "d".repeat(64), "debuggable": false}),
            delta.clone(),
        ),
        (
            files.clone(),
            installed.clone(),
            json!({"delta.bin": null, "staged-hashes.json": null}),
        ),
    ] {
        require(
            artifacts::installed_state_key(identity, &mutated_files, &mut_apk, &mut_delta)? != key,
            "installed-state key ignored changed evidence",
        )?;
    }
    for (field, value) in [
        ("language", json!("id")),
        ("options", json!({"cycle_assets": ["measured-candidate"]})),
    ] {
        let mut changed = identity.clone();
        changed["request"][field] = value;
        require(
            artifacts::installed_state_key(&changed, &files, &installed, &delta)? != key,
            field,
        )?;
    }
    for (name, value) in identity["producer"]["components"]
        .as_object()
        .ok_or("producer components must be a map")?
    {
        let mut changed = identity.clone();
        let mut evidence = value.clone();
        if change_digest(&mut evidence) {
            changed["producer"]["components"][name] = evidence;
            require(
                artifacts::installed_state_key(&changed, &files, &installed, &delta)? != key,
                format!("installed-state key ignored producer component {name}"),
            )?;
        }
    }
    Ok(())
}

fn change_digest(value: &mut Value) -> bool {
    let Some(map) = value.as_object_mut() else {
        return false;
    };
    for field in ["sha256", "manifest_key", "manifest_sha256"] {
        if let Some(digest) = map.get_mut(field) {
            *digest = json!("d".repeat(64));
            return true;
        }
    }
    map.values_mut().any(change_digest)
}

fn tracked_paths(root: &Path) -> CheckResult<()> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["ls-files", "-z", "--", "flutter", "rust", "resources"])
        .args(["app", "tools"].into_iter().filter(|dir| root.join(dir).is_dir()))
        .output()?;
    require(
        output.status.success() && !output.stdout.is_empty(),
        "git ls-files found no source inputs",
    )?;
    let names = std::str::from_utf8(&output.stdout)?.split_terminator('\0');
    let bad: Vec<_> = names
        .filter(|name| artifacts::relative_path(&json!(name)).is_err())
        .collect();
    require(
        bad.is_empty(),
        format!("Rename these tracked files to safe ASCII paths: {bad:?}"),
    )
}

pub fn run(root: &Path) -> CheckResult<u8> {
    let data = fs::read(root.join("rust/hokace/core/fixtures/run_artifacts/vectors.json"))?;
    let data: Value = serde_json::from_slice(&data)?;
    let identity = &data["receipt"]["identity"];
    vectors(&data, &Fixture::new()?)?;
    publication(identity)?;
    mutations(identity)?;
    identities(identity)?;
    tracked_paths(root)?;
    println!("PASS Rust run artifact identities, byte mutations and all publication boundaries");
    Ok(0)
}
