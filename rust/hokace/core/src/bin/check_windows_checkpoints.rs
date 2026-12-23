//! Offline Windows checkpoint and continuation scenarios.

#[path = "check_windows_checkpoints/cases.rs"]
mod cases;
#[path = "check_windows_checkpoints/fixture.rs"]
mod fixture;
#[path = "check_windows_checkpoints/in_process.rs"]
mod in_process;
#[path = "windows_test_support/mod.rs"]
mod windows_test_support;

use std::{env, path::Path, process::ExitCode};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let result = match args.as_slice() {
        [mode] if mode == "--self-check" => in_process::self_check(),
        [case, root, inputs, bundle, python, harness] => fixture::Fixture::new(
            Path::new(root),
            Path::new(inputs),
            Path::new(bundle),
            Path::new(python),
            Path::new(harness),
            case == "remove_reopen_reuses_stage_and_retires_delta",
            case == "changed_engine_keeps_snapshot_but_rebuilds_stage",
        )
        .and_then(|mut fixture| cases::exercise(&case.to_string_lossy(), &mut fixture)),
        _ => Err("Usage: check_windows_checkpoints <case> <new-work-dir> <inputs> <resources> <python> <fixture-harness>".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
