//! Drive the standalone PC workflow in both language orders on a private game copy.

use std::{
    collections::BTreeMap,
    env, fs, io,
    path::{Path, PathBuf},
    process::ExitCode,
};

use hokace_core::{pc_edition, pc_edition::job, pyos, scan::PyError, transaction};
use hokace_qtsvfs::DllLoader;
use serde_json::{Value, json};

const BUILTIN: &str = "WXQ_Data/Package/builtin";
const MANIFEST: &str = "LocalFileList.json";

type CheckResult<T> = Result<T, Box<dyn std::error::Error>>;

fn regular_entries(folder: &Path) -> io::Result<Vec<fs::DirEntry>> {
    fs::read_dir(folder)?
        .map(|entry| {
            let entry = entry?;
            let kind = entry.file_type()?;
            #[cfg(windows)]
            let reparse = {
                use std::os::windows::fs::MetadataExt;
                entry.metadata()?.file_attributes() & 0x400 != 0
            };
            #[cfg(not(windows))]
            let reparse = false;
            if reparse || !(kind.is_dir() || kind.is_file()) {
                return Err(io::Error::other(format!(
                    "Unsupported file type: {}",
                    entry.path().display()
                )));
            }
            Ok(entry)
        })
        .collect()
}

fn copy_game(source: &Path, target: &Path) -> io::Result<()> {
    fs::create_dir(target)?;
    for entry in regular_entries(source)? {
        let destination = target.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_game(&entry.path(), &destination)?;
        } else {
            fs::copy(entry.path(), destination)?;
        }
    }
    Ok(())
}

fn inventory(
    root: &Path,
    folder: &Path,
    hashes: &mut BTreeMap<PathBuf, String>,
) -> CheckResult<()> {
    for entry in regular_entries(folder)? {
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            inventory(root, &path, hashes)?;
        } else {
            hashes.insert(
                path.strip_prefix(root)?.to_owned(),
                pyos::sha256_file(&path)?,
            );
        }
    }
    Ok(())
}

fn packages(game: &Path) -> CheckResult<BTreeMap<PathBuf, String>> {
    let mut hashes = BTreeMap::new();
    inventory(game, &game.join(BUILTIN), &mut hashes)?;
    Ok(hashes)
}

fn launcher_list(game: &Path, original: &[u8]) -> CheckResult<()> {
    let data = fs::read(game.join(MANIFEST))?;
    if data != original {
        return Err(format!("{MANIFEST} changed").into());
    }
    let entries =
        serde_json::from_slice::<Vec<Value>>(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data))?;
    for entry in entries {
        let path = transaction::safe_path(game, &entry["file"])?;
        let expected = entry["file_size"]
            .as_u64()
            .or_else(|| entry["file_size"].as_str()?.trim().parse().ok())
            .ok_or("Invalid launcher file size")?;
        match fs::metadata(&path) {
            Ok(metadata) if metadata.is_file() && metadata.len() != expected => {
                return Err(format!(
                    "{}: {} bytes, listed {expected}",
                    path.display(),
                    metadata.len()
                )
                .into());
            }
            Ok(_) => (),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn expect(report: &Value, state: &str, language: Option<&str>) -> CheckResult<()> {
    if report["state"] != state || language.is_some_and(|language| report["language"] != language) {
        return Err(format!("Expected {state} {language:?}, got {report}").into());
    }
    Ok(())
}

fn check(source: &Path, work: &Path, orders: &str) -> CheckResult<()> {
    let orders: Vec<_> = orders
        .split(',')
        .map(|order| match order.split_once(':') {
            Some(pair @ (("en", "id") | ("id", "en"))) => Ok(pair),
            _ => Err("Use en:id or id:en"),
        })
        .collect::<Result<_, _>>()?;
    let source = pc_edition::resolve_game_root(source)?.ok_or("Invalid PC game folder")?;
    let parent = fs::canonicalize(
        work.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;
    let work = pyos::resolve(&parent).join(work.file_name().ok_or("Missing work directory name")?);
    if pyos::is_relative_to(&work, &source) {
        return Err("The work directory must be outside the source game".into());
    }
    let version = fs::read_to_string("VERSION")?;
    let resources = Path::new("resources");
    let supplement = resources.join("catalog_supplement");
    fs::create_dir(&work)?;
    let game = work.join("game");
    copy_game(&source, &game)?;
    let original = fs::read(game.join(MANIFEST))?;
    launcher_list(&game, &original)?;
    let pristine = packages(&game)?;
    let job = |action, language| -> CheckResult<(Value, Vec<String>)> {
        let request = job::Request {
            action,
            language,
            game: &game,
            work: &work,
            resources,
            supplement: &supplement,
            version: version.trim(),
            quick: action == "status",
            cycle_assets: &[],
            follow_btree: false,
        };
        let mut calls = Vec::new();
        let report = job::run_with_engine_observer(
            &request,
            DllLoader,
            &mut |line| {
                println!("    {line}");
                Ok(())
            },
            &mut |engine_action, work| {
                calls.push(engine_action.to_owned());
                if matches!(engine_action, "install" | "status") {
                    let path = work.join("replacements");
                    let mut entries = fs::read_dir(&path).map_err(|error| {
                        PyError::new("OSError", format!("{}: {error}", path.display()))
                    })?;
                    if entries.next().is_some() {
                        return Err(PyError::new(
                            "RuntimeError",
                            "Replacements is not empty at engine start",
                        ));
                    }
                }
                Ok(())
            },
        )
        .map_err(|error| match error {
            job::Error::Core(error) => error.to_string(),
            job::Error::User { keys, values } => {
                json!({"keys": keys, "values": values}).to_string()
            }
        })?;
        println!("{action} {language}: {}, engine {calls:?}", report["state"]);
        Ok((report, calls))
    };
    expect(&job("status", "en")?.0, "not_installed", None)?;
    for (first, second) in orders {
        let installed = |language| -> CheckResult<()> {
            launcher_list(&game, &original)?;
            expect(&job("status", language)?.0, "installed", Some(language))
        };
        println!("Order {first} then {second}");
        job("install", first)?;
        installed(first)?;
        let before = packages(&game)?;
        job("install", first)?;
        if packages(&game)? != before {
            return Err(format!("Repeat install {first} changed package files").into());
        }
        launcher_list(&game, &original)?;
        let (_, calls) = job("install", second)?;
        if calls.first().map(String::as_str) != Some("restore")
            || !calls.iter().any(|call| call == "install")
        {
            return Err(format!(
                "Switch {first} to {second}: expected restore then install, got {calls:?}"
            )
            .into());
        }
        installed(second)?;
        job("restore", second)?;
        let restored = packages(&game)?;
        if restored != pristine {
            let changed: Vec<_> = pristine
                .keys()
                .chain(restored.keys())
                .filter(|path| pristine.get(*path) != restored.get(*path))
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .take(5)
                .collect();
            return Err(format!(
                "Restore after {first} then {second} changed package files: {changed:?}"
            )
            .into());
        }
        launcher_list(&game, &original)?;
        expect(&job("status", first)?.0, "not_installed", None)?;
    }
    println!("OK ({} package files restored)", pristine.len());
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let (game, work, orders) = match args.as_slice() {
        [g, game, w, work] if g == "--game" && w == "--work" => (game, work, Some("en:id,id:en")),
        [g, game, w, work, o, orders] if g == "--game" && w == "--work" && o == "--orders" => {
            (game, work, orders.to_str())
        }
        _ => {
            eprintln!(
                "Run from the repo root: check_pc_install --game <pristine-source> --work <new-directory> [--orders en:id,id:en]"
            );
            return ExitCode::from(2);
        }
    };
    match orders
        .ok_or_else(|| "Invalid order list".into())
        .and_then(|orders| check(Path::new(game), Path::new(work), orders))
    {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("FAIL {error}");
            ExitCode::FAILURE
        }
    }
}
