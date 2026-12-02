//! Check APK-only package appends with a read-only dump and a disposable staged copy.

use std::collections::HashSet;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hokace_core::{
    build_device_patch,
    catalog_supplement::Supplement,
    package_rebuild::{self, Transform},
    pyos, qts_relocate,
    scan::{self, Package, PyError},
};
use serde_json::Value;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const USAGE: &str = "Usage: check_append --game <dump> --apk <apk> [--package <id>]";

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self> {
        let path = std::env::temp_dir().join(format!("hokace-append-check-{}", pyos::random_hex()));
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

struct Pass<'a> {
    game: &'a Path,
    apk: &'a Path,
    work: PathBuf,
    output: PathBuf,
    package_ids: Vec<String>,
    log: Vec<String>,
}

impl Pass<'_> {
    fn run(&mut self, id: &str, transform: &mut Transform<'_>) -> Result<(Vec<Value>, Vec<Value>)> {
        let skip: HashSet<_> = self
            .package_ids
            .iter()
            .filter(|name| *name != id)
            .cloned()
            .collect();
        Ok(package_rebuild::add_prime_only(
            self.game,
            self.apk,
            transform,
            &self.work,
            &self.output,
            &skip,
            &mut |line| self.log.push(line),
        )?)
    }
}

fn count(entries: &[Value]) -> Result<u64> {
    entries.iter().try_fold(0u64, |count, entry| {
        Ok(count
            + entry["assets"]
                .as_u64()
                .ok_or("append report omitted asset count")?)
    })
}

fn check_existing(device: &Path, target: &Path) -> Result<Vec<String>> {
    let (device, staged) = (Package::open(device)?, Package::open(target)?);
    let original_slots = scan::build_slot_map(&device, &mut Vec::new())?;
    let staged_slots = scan::build_slot_map(&staged, &mut Vec::new())?;
    let mut changed = Vec::new();
    for &hash in device.entries.keys() {
        let before = qts_relocate::read_raw(&device, &original_slots, hash)?;
        let after = match qts_relocate::read_raw(&staged, &staged_slots, hash) {
            Ok(raw) => raw,
            Err(PyError {
                class: "KeyError", ..
            }) => None,
            Err(error) => return Err(error.into()),
        };
        if before != after || !staged.entries.contains_key(&hash) {
            changed.push(format!("{hash:016X}"));
        }
    }
    let id = device
        .package_dir
        .file_name()
        .ok_or("missing package id")?
        .to_string_lossy();
    println!(
        "package {id}: {} of {} existing assets read back unchanged",
        device.entries.len() - changed.len(),
        device.entries.len()
    );
    Ok(changed)
}

fn check(game: &Path, apk: &Path, package: Option<&str>) -> Result<bool> {
    let builtin = game.join("WXQ_Data/Package/builtin");
    if !builtin.is_dir() || !apk.is_file() {
        return Err("Expected a dumped game directory and a readable APK file".into());
    }
    let catalog_dir = Path::new("resources/catalog");
    let catalog = build_device_patch::load_catalog(
        catalog_dir,
        &Supplement::load(Path::new("resources/catalog_supplement"))?,
    )?
    .catalog;
    let mut transform = Transform::new(&catalog, catalog_dir, &[]);
    let scratch = Scratch::new()?;
    let work = scratch.0.join("work");
    let output = scratch.0.join("out");
    let indexes = package_rebuild::extract_prime(apk, None, &work.join("prime-index"), true)?;
    let mut package_ids: Vec<_> = indexes.into_keys().collect();
    package_ids.sort();
    let candidates = package.map_or_else(|| package_ids.clone(), |name| vec![name.to_owned()]);
    let mut pass = Pass {
        game,
        apk,
        work,
        output,
        package_ids,
        log: Vec::new(),
    };
    let mut selected = None;
    for id in candidates {
        let (entries, skipped) = pass.run(&id, &mut transform)?;
        if !entries.is_empty() || !skipped.is_empty() || package.is_some() {
            selected = Some((id, entries, skipped));
            break;
        }
    }
    let Some((id, entries, skipped)) = selected else {
        println!("no package of this layer has prime-only catalog content to append");
        return Ok(false);
    };
    let tail = &pass.log[pass.log.len().saturating_sub(3)..];
    println!("{}", tail.join("\n"));
    let added = count(&entries)?;
    println!(
        "package {id}: {added} assets appended, {} skipped entries",
        skipped.len()
    );
    let mut failures = Vec::new();
    if added == 0 {
        failures.push(format!("4. package {id}: the first run appended nothing"));
    }
    let (again, skipped_again) = pass.run(&id, &mut transform)?;
    if !again.is_empty() {
        failures.push(format!(
            "4. a second run appended again: {}",
            serde_json::to_string(&again)?
        ));
    }
    if count(&skipped_again)? != count(&skipped)? {
        failures.push(format!(
            "4. a second run reports other skips than the first: {}",
            serde_json::to_string(&skipped_again)?
        ));
    }
    let staged = pass.output.join(&id);
    if staged.is_dir() {
        let changed = check_existing(&builtin.join(&id), &staged)?;
        if !changed.is_empty() {
            failures.push(format!(
                "5. {} existing assets changed: {}",
                changed.len(),
                changed[..changed.len().min(10)].join(", ")
            ));
        }
    }
    for failure in &failures {
        println!("FAIL {failure}");
    }
    Ok(failures.is_empty())
}

fn run() -> Result<ExitCode> {
    let mut arguments = std::env::args_os().skip(1);
    let (mut game, mut apk, mut package) = (None, None, None);
    while let Some(flag) = arguments.next() {
        match flag.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return Ok(ExitCode::SUCCESS);
            }
            Some("--game") => game = Some(PathBuf::from(arguments.next().ok_or(USAGE)?)),
            Some("--apk") => apk = Some(PathBuf::from(arguments.next().ok_or(USAGE)?)),
            Some("--package") => {
                let id = arguments
                    .next()
                    .and_then(|arg| arg.into_string().ok())
                    .ok_or(USAGE)?;
                if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
                    return Err(USAGE.into());
                }
                package = Some(id);
            }
            _ => return Err(USAGE.into()),
        }
    }
    let passed = check(&game.ok_or(USAGE)?, &apk.ok_or(USAGE)?, package.as_deref())?;
    Ok(if passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn main() -> ExitCode {
    run().unwrap_or_else(|error| {
        eprintln!("{error}");
        ExitCode::from(if error.to_string() == USAGE { 2 } else { 1 })
    })
}
