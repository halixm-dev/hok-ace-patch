//! Verify pristine-delta recovery offline, with optional builds from real game data.

#[path = "check_pristine_delta/real.rs"]
mod real;
#[path = "check_pristine_delta/synthetic.rs"]
mod synthetic;

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hokace_core::{pristine_delta as delta, pyos};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const USAGE: &str =
    "Usage: check_pristine_delta [--game <pristine dump> --apk <apk> --work <scratch>]";

struct Scratch(PathBuf);

impl Scratch {
    fn new(parent: &Path) -> Result<Self> {
        let path = parent.join(format!("hokace-pristine-check-{}", pyos::random_hex()));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            eprintln!("Could not remove {}: {error}", self.0.display());
        }
    }
}

fn require(condition: bool, message: impl Into<String>) -> Result<()> {
    if !condition {
        return Err(message.into().into());
    }
    Ok(())
}

fn write(path: &Path, data: &[u8]) -> Result<()> {
    fs::create_dir_all(path.parent().ok_or("missing output parent")?)?;
    fs::write(path, data)?;
    Ok(())
}

fn rebuild(
    source: &Path,
    record: &delta::Delta,
    target: &Path,
    fallback: Option<&delta::Delta>,
) -> Result<delta::RebuildReport> {
    Ok(delta::rebuild(
        source,
        record,
        target,
        fallback,
        &mut |_| {},
    )?)
}

fn run() -> Result<ExitCode> {
    let mut args = std::env::args_os().skip(1);
    let [mut game, mut apk, mut work] = [None, None, None];
    while let Some(flag) = args.next() {
        let slot = match flag.to_str() {
            Some("--help" | "-h") => {
                println!("{USAGE}");
                return Ok(ExitCode::SUCCESS);
            }
            Some("--game") => &mut game,
            Some("--apk") => &mut apk,
            Some("--work") => &mut work,
            _ => return Err(USAGE.into()),
        };
        *slot = Some(PathBuf::from(args.next().ok_or(USAGE)?));
    }
    match (game, apk, work) {
        (None, None, None) => {
            synthetic::run()?;
            Ok(ExitCode::SUCCESS)
        }
        (Some(game), Some(apk), Some(work)) => {
            synthetic::run()?;
            Ok(if real::run(&game, &apk, &work)? {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        _ => Err(USAGE.into()),
    }
}

fn main() -> ExitCode {
    run().unwrap_or_else(|error| {
        eprintln!("{error}");
        ExitCode::from(if error.to_string() == USAGE { 2 } else { 1 })
    })
}
