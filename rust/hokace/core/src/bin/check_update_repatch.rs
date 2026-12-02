//! Compare Windows and Android repatch decisions on prepared update scenarios.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

use hokace_core::{
    mobile_snapshot::{mixed, translation},
    pristine_delta::{self as delta, DELTA_NAME, Delta},
    pyos,
    scan::PyError,
};
use serde_json::{Map, Value, json};

type Check<T> = Result<T, Box<dyn std::error::Error>>;

const SCENARIOS: &[&str] = &[
    "no-update",
    "merge-over-patched",
    "replaced",
    "partial-repair",
    "full-repair",
    "index-still-staged",
    "package-removed",
    "shard-missing",
];
const ANDROID: &[&str] = &[
    "no-update",
    "replaced",
    "full-repair",
    "package-removed",
    "merge-over-patched",
    "partial-repair",
];

fn windows(layer: &Path, saved: &Delta, output: &Path) -> Check<Value> {
    let report = delta::rebuild(layer, saved, output, None, &mut |_| ())?;
    let (accepted, restorable, refused) = if report.complete() {
        (Vec::new(), Default::default(), Default::default())
    } else {
        delta::accept_replaced(layer, saved, &report, None)?
    };
    let mut hashes = Map::new();
    for name in &report.rebuilt {
        let file = output.join(name);
        if file.is_file() {
            hashes.insert(name.clone(), json!(delta::sha256_file(&file)?));
        }
    }
    Ok(json!({
        "rebuilt": report.rebuilt, "pristine": report.pristine,
        "unmatched": report.unmatched.into_iter().map(|(name, status)| (name, json!(status)))
            .collect::<Map<_, _>>(),
        "accepted": accepted, "refused": restorable.into_iter().chain(refused)
            .map(|(name, reason)| (name, json!(reason))).collect::<Map<_, _>>(),
        "hashes": hashes,
    }))
}

fn android(layer: &Path, keep: &Path, saved: &Delta, session: &Path) -> Check<Value> {
    fn link_snapshot(
        source: &Path,
        prefix: &str,
        snapshot: &Path,
        files: &mut Map<String, Value>,
        directories: &mut Vec<String>,
    ) -> Check<()> {
        fs::create_dir_all(snapshot.join(prefix))?;
        directories.push(prefix.to_owned());
        for item in fs::read_dir(source)? {
            let item = item?;
            let name = item.file_name();
            let name = name.to_str().ok_or("Invalid fixture file name")?;
            let path = format!("{prefix}/{name}");
            let kind = item.file_type()?;
            if kind.is_dir() {
                link_snapshot(&item.path(), &path, snapshot, files, directories)?;
            } else if kind.is_file() {
                let source = item.path();
                fs::hard_link(&source, snapshot.join(&path))?;
                files.insert(
                    path,
                    json!({"bytes":item.metadata()?.len(), "sha256":delta::sha256_file(&source)?}),
                );
            } else {
                return Err(
                    format!("Unexpected entry in fixture: {}", item.path().display()).into(),
                );
            }
        }
        Ok(())
    }

    let snapshot = session.join("snapshot");
    let packages = session.join("snapshot/packages");
    let copy = session.join("pristine");
    let mut files = Map::new();
    let mut directories = Vec::new();
    link_snapshot(layer, "packages", &snapshot, &mut files, &mut directories)?;
    let manifest = json!({"schema": 1, "files": files, "directories": directories});
    match translation::restore::<PyError>(
        session,
        keep,
        &manifest,
        |error, _| error,
        |translated, report| {
            let decision = mixed::decide(&packages, &copy, saved, report, &[])?;
            decision.confirm(translated, report)?;
            Ok((decision.accepted, decision.taken))
        },
    ) {
        Ok((result, _)) => {
            for (name, expected) in result["sha256"].as_object().expect("restored hashes") {
                if expected.as_str() != Some(delta::sha256_file(&copy.join(name))?.as_str()) {
                    return Err(format!("Restored bytes differ from the report for {name}").into());
                }
            }
            Ok(json!({"ok": result}))
        }
        Err(error) if error.class == "PatchError" => Ok(json!({"error": error.message})),
        Err(error) => Err(error.into()),
    }
}

fn run(fixture: &Path, work: &Path) -> Check<Value> {
    let fixture = pyos::resolve(fixture);
    let work = pyos::resolve(work);
    if pyos::is_relative_to(&work, &fixture) || pyos::is_relative_to(&fixture, &work) {
        return Err("The work directory must be separate from the fixture".into());
    }
    fs::create_dir_all(&work)?;
    if fs::read_dir(&work)?.next().is_some() {
        return Err("The work directory must be empty".into());
    }
    let keep = fixture.join("keep");
    let saved = delta::read(&keep.join(DELTA_NAME))?;
    let scenarios = fixture.join("scenarios");
    let mut windows_results = Map::new();
    for &name in SCENARIOS {
        windows_results.insert(
            name.into(),
            windows(
                &scenarios.join(name),
                &saved,
                &work.join("windows").join(name),
            )?,
        );
    }
    let legacy = Delta {
        files: saved.files.clone(),
        info: saved.info.clone(),
        assets: None,
        bodies: None,
    };
    windows_results.insert(
        "legacy-delta".into(),
        windows(
            &scenarios.join("replaced"),
            &legacy,
            &work.join("windows/legacy-delta"),
        )?,
    );
    let mut android_results = Map::new();
    for &name in ANDROID {
        android_results.insert(
            name.into(),
            android(
                &scenarios.join(name),
                &keep,
                &saved,
                &work.join("android").join(name),
            )?,
        );
    }
    Ok(json!({"windows": windows_results, "android": android_results}))
}

fn main() -> ExitCode {
    let args: Vec<PathBuf> = env::args_os().skip(1).map(PathBuf::from).collect();
    let [fixture, work] = args.as_slice() else {
        eprintln!("Usage: check_update_repatch <prepared-fixture-dir> <empty-work-dir>");
        return ExitCode::FAILURE;
    };
    match run(fixture, work) {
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
