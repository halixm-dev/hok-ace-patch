//! Standalone one-package mobile build, with the reference script's arguments.

use std::{
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};

use hokace_core::{
    build_mobile_patch,
    pyos::{Layout, dumps, text_bytes},
};
use serde_json::json;

const USAGE: &str = "usage: build_mobile_patch --runtime RUNTIME --game GAME --catalog CATALOG \
    --work WORK --output OUTPUT [--fit-only]";

fn parse() -> Result<Option<([PathBuf; 4], bool)>, String> {
    let mut paths: [(&str, Option<PathBuf>); 5] = [
        ("--runtime", None),
        ("--game", None),
        ("--catalog", None),
        ("--work", None),
        ("--output", None),
    ];
    let mut fit = false;
    let mut args = std::env::args().skip(1).peekable();
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "-h" | "--help" => return Ok(None),
            "--fit-only" => {
                fit = true;
                continue;
            }
            _ => {}
        }
        let (flag, inline) = argument
            .split_once('=')
            .map_or((argument.as_str(), None), |(flag, value)| {
                (flag, Some(value))
            });
        let Some((_, path)) = paths.iter_mut().find(|(known, _)| *known == flag) else {
            return Err(format!("unrecognized arguments: {argument}"));
        };
        *path = if let Some(value) = inline {
            Some(PathBuf::from(value))
        } else if args.peek().is_some_and(|value| !value.starts_with('-')) {
            args.next().map(PathBuf::from)
        } else {
            return Err(format!("argument {flag}: expected one argument"));
        };
    }
    let missing: Vec<_> = paths
        .iter()
        .filter_map(|(flag, value)| value.is_none().then_some(*flag))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "the following arguments are required: {}",
            missing.join(", ")
        ));
    }
    let [_runtime, game, catalog, work, output] =
        paths.map(|(_, path)| path.expect("required path"));
    Ok(Some(([game, catalog, work, output], fit)))
}

fn main() -> ExitCode {
    let ([game, catalog, work, output], fit) = match parse() {
        Ok(Some(args)) => args,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            eprintln!("{USAGE}\nbuild_mobile_patch: error: {error}");
            return ExitCode::from(2);
        }
    };
    match build_mobile_patch::build(&game, &catalog, &work, &output, fit) {
        Ok(summary) => {
            let report = dumps(
                &json!({"counts": summary["counts"], "stage": summary["stage_report"]}),
                Layout::Indent2,
            ) + "\n";
            match io::stdout().lock().write_all(&text_bytes(&report)) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            }
        }
        Err(error) => {
            eprintln!("{}: {}", error.class, error.message);
            ExitCode::FAILURE
        }
    }
}
