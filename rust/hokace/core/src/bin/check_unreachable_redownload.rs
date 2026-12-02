//! Offline Re-download checks against synthetic snapshot and package files.

use std::error::Error;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use hokace_core::mobile_snapshot::{self, build_checkpoint, mixed, redownload, translation};
use hokace_core::qts_relocate::Shard;
use hokace_core::run_artifacts;
use hokace_core::scan::{self, Package, PyError};
use serde_json::{Value, json};

type Check<T> = Result<T, Box<dyn Error>>;
const ASSET: u64 = 0x0111_F587_2C9B_2275;
const RUN_ID: &str = "91e93575-6767-45f6-8144-80bfa64ece0f";
const PLAN: &str = "redownload-plans/first";

struct PlanError {
    error: PyError,
    cause: Option<PyError>,
}

impl From<PyError> for PlanError {
    fn from(error: PyError) -> Self {
        Self { error, cause: None }
    }
}

fn exception(error: &PyError) -> Value {
    json!({"class": error.class, "message": error.message})
}

fn plan(root: &Path) -> Check<Value> {
    let engine = root.join("engine");
    let keep = root.join("keep");
    let session = root.join("session");
    let target = session.join(PLAN);
    let before = mobile_snapshot::verify_snapshot(&session.join("snapshot"))?;
    let kept = run_artifacts::tree_manifest(&keep, &[])?;
    let result = redownload::plan(
        &engine,
        &session,
        &keep,
        Some(&target),
        &mixed::cache::Cache::default(),
        &mut None,
        |error, cause| PlanError {
            error,
            cause: Some(cause),
        },
    );
    let report = match result {
        Ok((summary, manifest)) => {
            if manifest != before {
                return Err("Re-download returned a different source manifest".into());
            }
            let review = redownload::review(&summary, &manifest, &keep, |error, _| error)?;
            let hashes = run_artifacts::read_record(&target.join("staged-hashes.json"))?;
            let published =
                run_artifacts::read_record(&target.join("out/device_patch_summary.json"))?;
            if summary != published {
                return Err("Re-download returned a different summary than it published".into());
            }
            json!({"review": review, "summary": summary, "hashes": hashes})
        }
        Err(PlanError { error, cause }) => {
            if target.join("staged-hashes.json").exists() || target.join("out").exists() {
                return Err("A refused Re-download published a partial plan".into());
            }
            json!({"error": exception(&error), "cause": cause.as_ref().map(exception)})
        }
    };
    if mobile_snapshot::verify_snapshot(&session.join("snapshot"))? != before
        || run_artifacts::tree_manifest(&keep, &[])? != kept
    {
        return Err("Re-download changed its source snapshot or kept files".into());
    }
    for entry in fs::read_dir(session)? {
        if entry?
            .file_name()
            .to_string_lossy()
            .starts_with("redownload-inspection-")
        {
            return Err("Re-download left an inspection copy".into());
        }
    }
    Ok(report)
}

fn stage(root: &Path, package: &str) -> Check<Value> {
    let session = root.join("session");
    let source = session.join("snapshot/packages/15");
    let package_index = Package::open(&source)?;
    let slots = scan::stock_slot_map(&package_index)?;
    let slot = &slots
        .get(&ASSET)
        .and_then(|chunks| chunks.get(&0))
        .ok_or("Missing texture slot in fixture")?
        .slot;

    // Use an owned attempt, with only the last staging operation from the failed build.
    let attempts = session.join("build-attempts");
    fs::create_dir(&attempts)?;
    let attempt = run_artifacts::create_attempt(&attempts, RUN_ID, "staged")?;
    let scratch = attempt.join("scratch");
    fs::create_dir(&scratch)?;
    translation::own(&scratch)?;
    let output = scratch.join("out").join(package);
    fs::create_dir_all(&output)?;
    let path = output.join(format!("{package}_0.db"));
    fs::copy(source.join("15_0.db"), &path)?;
    let mut shard = Shard::open(&path)?;
    let error = shard
        .relocate(slot, b"fixture texture", 15, None)
        .err()
        .ok_or("The broken slot unexpectedly relocated")?;
    if error.class != "UnreachableSlot" || fs::read(&path)? != fs::read(source.join("15_0.db"))? {
        return Err(format!("Unexpected staged relocation result: {error}").into());
    }
    let name = attempt
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("Invalid attempt name")?;
    Ok(json!({"attempt": name, "error": exception(&error)}))
}

fn run() -> Check<Value> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let usage = "Usage: check_unreachable_redownload <extract|stage|reset|plan> <fixture-root> [15|21|attempt-id]";
    let [operation, root, tail @ ..] = args.as_slice() else {
        return Err(usage.into());
    };
    let root = Path::new(root).canonicalize()?;
    // Match the checkpoint owner path representation on Windows.
    let root = hokace_core::pyos::resolve(&root);
    match (operation.to_str(), tail) {
        (Some("extract"), []) => Ok(mobile_snapshot::extract_snapshot_file(
            &root.join("snapshot.tar"),
            &root.join("session/snapshot"),
            8 * 1024 * 1024,
        )?),
        (Some("stage"), [package]) => match package.to_str() {
            Some(package @ ("15" | "21")) => stage(&root, package),
            _ => Err(usage.into()),
        },
        (Some("reset"), [attempt]) => {
            let attempt = attempt.to_str().ok_or(usage)?;
            build_checkpoint::reset_attempt(&root.join("session"), RUN_ID, attempt, "staged")?;
            Ok(Value::Null)
        }
        (Some("plan"), []) => plan(&root),
        _ => Err(usage.into()),
    }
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
