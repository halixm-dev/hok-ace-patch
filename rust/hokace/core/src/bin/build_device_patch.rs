//! `tools/build_device_patch.py`'s command line on the Rust core, with the same arguments, so
//! `rust/harness/pipeline_case.py run --command <this exe>` holds it to the pipeline app case.
//!
//!     build_device_patch --runtime <resources\runtime> --game <dir> --catalog <dir> --work <dir>
//!         --output <dir> [--fit-only] [--apk <apk>] [--builder <dir>] [--cycle-asset <hash> ...]
//!
//! The stager is the Rust `RuntimeStager`. The supplement is read beside the runtime
//! (`<runtime>\..\catalog_supplement`), where the repo keeps it. `--builder` only drops a log line:
//! with `REBUILD_PACKAGES` empty (ADR 0003) no package is laid out whole, so the builder is not ported.

use std::path::PathBuf;
use std::process::ExitCode;

use hokace_core::build_device_patch::{Options, build_patch};
use hokace_core::catalog_supplement::Supplement;
use hokace_core::extra_text::{TABLES, resolve_candidates};
use hokace_core::unity_package_installer::RuntimeStager;

const USAGE: &str = "usage: build_device_patch --runtime RUNTIME --game GAME --catalog CATALOG \
                     --work WORK --output OUTPUT [--fit-only] [--apk APK] [--builder BUILDER] \
                     [--cycle-asset HASH]";

fn usage(message: &str) -> ExitCode {
    eprintln!("{USAGE}\nbuild_device_patch: error: {message}");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let mut paths: [(&str, Option<PathBuf>); 5] = [
        ("--runtime", None),
        ("--game", None),
        ("--catalog", None),
        ("--work", None),
        ("--output", None),
    ];
    let mut options = Options::default();
    let mut cycle: Vec<String> = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => {
                (flag.to_owned(), Some(value.to_owned()))
            }
            _ => (arg.clone(), None),
        };
        if flag == "--fit-only" {
            options.fit_only_mode = true;
            continue;
        }
        let Some(value) = inline.or_else(|| args.next()) else {
            return usage(&format!("argument {flag}: expected one argument"));
        };
        match flag.as_str() {
            "--apk" => options.apk = Some(PathBuf::from(value)),
            "--builder" => options.builder_dir = Some(PathBuf::from(value)),
            "--cycle-asset" => cycle.push(value),
            _ => match paths.iter_mut().find(|(name, _)| *name == flag) {
                Some((_, slot)) => *slot = Some(PathBuf::from(value)),
                None => return usage(&format!("unrecognized arguments: {arg}")),
            },
        }
    }
    let missing: Vec<&str> = paths
        .iter()
        .filter(|(_, v)| v.is_none())
        .map(|(n, _)| *n)
        .collect();
    if !missing.is_empty() {
        return usage(&format!(
            "the following arguments are required: {}",
            missing.join(", ")
        ));
    }
    let [runtime, game, catalog, work, output] = paths.map(|(_, v)| v.unwrap());
    if !cycle.is_empty() {
        match resolve_candidates(&cycle.join(",")) {
            Ok(mut hashes) => {
                hashes.sort_unstable();
                for hash in &hashes {
                    let what = TABLES
                        .candidate_assets
                        .iter()
                        .find(|(h, _)| h == hash)
                        .map(|(_, w)| w.as_str())
                        .unwrap_or_default();
                    println!("device cycle: enabling {hash:016X} -- {what}");
                }
                options.cycle_assets = hashes;
            }
            Err(error) => {
                let known: Vec<String> = TABLES
                    .candidate_assets
                    .iter()
                    .map(|(hash, what)| format!("  {hash:016X}  {what}"))
                    .collect();
                return usage(&format!(
                    "--cycle-asset: {}\nthe measured candidates are:\n{}",
                    error.message,
                    known.join("\n")
                ));
            }
        }
    }
    let supplement_dir = runtime
        .parent()
        .map(|resources| resources.join("catalog_supplement"))
        .unwrap_or_else(|| PathBuf::from("catalog_supplement"));
    let supplement = match Supplement::load(&supplement_dir) {
        Ok(supplement) => supplement,
        Err(error) => {
            eprintln!("catalog supplement: {error}");
            return ExitCode::FAILURE;
        }
    };
    let mut stager = RuntimeStager;
    let mut log = |line: String| println!("{line}");
    match build_patch(
        &game,
        &catalog,
        &work,
        &output,
        &options,
        &supplement,
        &mut stager,
        &mut log,
    ) {
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}: {}", error.class, error.message);
            ExitCode::FAILURE
        }
    }
}
