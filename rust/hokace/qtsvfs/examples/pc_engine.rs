//! Exercise the standalone PC engine and run PC jobs on disposable copies.

use std::{env, path::PathBuf, process::ExitCode};

use hokace_core::{
    pc_edition::{engine::Engine, job},
    run,
};
use hokace_qtsvfs::DllLoader;

fn main() -> ExitCode {
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    if let [
        command,
        action,
        game,
        resources,
        work,
        supplement,
        version,
        language,
        mode,
    ] = arguments.as_slice()
        && command == "job"
    {
        let Some(action @ ("status" | "install" | "restore")) = action.to_str() else {
            return usage();
        };
        let (Some(version), Some(language), Some(mode @ ("quick" | "full"))) =
            (version.to_str(), language.to_str(), mode.to_str())
        else {
            return usage();
        };
        let request = job::Request {
            action,
            game: game.as_ref(),
            work: work.as_ref(),
            resources: resources.as_ref(),
            supplement: supplement.as_ref(),
            version,
            language,
            quick: mode == "quick",
            cycle_assets: &[],
            follow_btree: false,
        };
        return run_job(&request);
    }
    let [action, game, catalog, work, supplement] = arguments.as_slice() else {
        return usage();
    };
    let Some(action @ ("status" | "stage")) = action.to_str() else {
        return usage();
    };
    let game = PathBuf::from(game);
    let catalog = PathBuf::from(catalog);
    let work = PathBuf::from(work);
    let supplement = PathBuf::from(supplement);
    let mut host = Engine {
        loader: DllLoader,
        receipts: &work.join("pc").join("receipts"),
        supplement: &supplement,
        follow_btree: false,
        log: &mut |line| {
            eprintln!("{line}");
            Ok(())
        },
    };
    match run::run(action, &game, &catalog, &work, &mut host) {
        Ok(report) => {
            println!("{}", serde_json::Value::Object(report));
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{}: {}", error.class, error.message);
            ExitCode::FAILURE
        }
    }
}

fn run_job(request: &job::Request<'_>) -> ExitCode {
    match job::run(request, DllLoader, &mut |line| {
        eprintln!("{line}");
        Ok(())
    }) {
        Ok(report) => {
            println!("{report}");
            ExitCode::SUCCESS
        }
        Err(job::Error::Core(error)) => {
            eprintln!("{}: {}", error.class, error.message);
            ExitCode::FAILURE
        }
        Err(job::Error::User { keys, values }) => {
            eprintln!("{}", serde_json::json!({"keys": keys, "values": values}));
            ExitCode::FAILURE
        }
    }
}

fn usage() -> ExitCode {
    eprintln!("Usage: pc_engine status|stage <game> <catalog> <work> <supplement>");
    eprintln!(
        "       pc_engine job status|install|restore <game-copy> <resources> <work> \
         <supplement> <version> <language> quick|full"
    );
    ExitCode::from(2)
}
