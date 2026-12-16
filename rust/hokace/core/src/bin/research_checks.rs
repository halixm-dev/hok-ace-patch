//! Counterparts to the repository checks in `tools/research`.

#[path = "research_checks/lua_edits.rs"]
mod lua_edits;
#[path = "research_checks/mobile_snapshot.rs"]
mod mobile_snapshot;
#[path = "research_checks/package_mutation.rs"]
mod package_mutation;
#[path = "research_checks/pb_text.rs"]
mod pb_text;
#[path = "research_checks/pc_catalog.rs"]
mod pc_catalog;
#[path = "research_checks/references.rs"]
mod references;
#[path = "research_checks/run_artifacts.rs"]
mod run_artifacts;
#[path = "research_checks/staging_contract.rs"]
mod staging_contract;
#[path = "research_checks/ui_strings.rs"]
mod ui_strings;

use std::error::Error;
use std::path::Path;
use std::process::ExitCode;

type CheckResult<T> = Result<T, Box<dyn Error>>;

fn lines(text: &str) -> impl Iterator<Item = &str> {
    // Python str.splitlines(), including the separators outside CR/LF.
    text.split_terminator([
        '\n', '\x0b', '\x0c', '\x1c', '\x1d', '\x1e', '\u{85}', '\u{2028}', '\u{2029}',
    ])
}

fn read(path: &Path) -> std::io::Result<String> {
    Ok(universal_newlines(&std::fs::read_to_string(path)?))
}

fn universal_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let check = args.next();
    let root = args.next().unwrap_or_else(|| ".".into());
    let root = Path::new(&root);
    if args.next().is_some() {
        return usage();
    }
    let result = match check.as_deref().and_then(std::ffi::OsStr::to_str) {
        Some("check_lua_edits") => lua_edits::run(),
        Some("check_mobile_snapshot") => mobile_snapshot::run(),
        Some("check_package_mutation") => package_mutation::run(),
        Some("check_pb_text") => pb_text::run(),
        Some("check_pc_catalog") => pc_catalog::run(root),
        Some("check_references") => references::run(root),
        Some("check_run_artifacts") => run_artifacts::run(root),
        Some("check_staging_contract") => staging_contract::run(root),
        Some("check_ui_strings") => ui_strings::run(root),
        _ => return usage(),
    };
    match result {
        Ok(status) => ExitCode::from(status),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn usage() -> ExitCode {
    eprintln!(
        "Usage: research_checks <check_lua_edits|check_mobile_snapshot|check_package_mutation|check_pb_text|check_pc_catalog|check_references|check_run_artifacts|check_staging_contract|check_ui_strings> [repository-root]"
    );
    ExitCode::from(2)
}
