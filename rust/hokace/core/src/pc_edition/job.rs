//! Production host for the PC job, from saved state through catalog and transaction.

use std::{
    collections::{BTreeMap, HashMap},
    fs, io,
    path::{Path, PathBuf},
    time::{Instant, SystemTime},
};

use serde_json::{Map, Value, json};

use super::{
    engine::{self, Engine},
    workflow::{self, Failure, Host},
};
use crate::{
    facade::Refusal,
    languages,
    package_metadata::Loader,
    pc_catalog, pyos,
    scan::PyError,
    transaction,
    unity_package_installer::OfficialPackageBuilder,
};

/// Minimum free space required on the shared volume when game and work folders are on the same drive.
pub const PC_MIN_FREE_SAME_DRIVE_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// Minimum free space required on the work volume when game and work folders are on different drives.
pub const PC_MIN_FREE_WORK_CROSS_DRIVE_BYTES: u64 = 5 * 1024 * 1024 * 1024;
/// Minimum free space required on the game volume when game and work folders are on different drives.
pub const PC_MIN_FREE_GAME_CROSS_DRIVE_BYTES: u64 = 2 * 1024 * 1024 * 1024;

pub struct Request<'a> {
    pub action: &'a str,
    pub game: &'a Path,
    pub work: &'a Path,
    pub resources: &'a Path,
    pub supplement: &'a Path,
    pub version: &'a str,
    pub language: &'a str,
    pub quick: bool,
    pub cycle_assets: &'a [u64],
    pub follow_btree: bool,
}

pub enum Error {
    Core(PyError),
    User {
        keys: Vec<&'static str>,
        values: Value,
    },
}

impl From<PyError> for Error {
    fn from(error: PyError) -> Self {
        Self::Core(error)
    }
}

fn user(keys: &[&'static str], values: Value) -> Error {
    Error::User {
        keys: keys.to_vec(),
        values,
    }
}

fn engine_error(error: PyError, work: &Path) -> Error {
    match Refusal::from_py_error(&error) {
        Refusal::GameRunning { processes, .. } => {
            user(&["pc_close_game"], json!({"processes": processes.join(", ")}))
        }
        Refusal::NoRestoreBackup { .. } => user(&["pc_no_receipt", "pc_repair_advice"], json!({})),
        Refusal::FileInUse { paths, shared, .. } => file_error(&paths, shared),
        Refusal::DiskFull { .. } => user(&["pc_disk_full"], json!({"folder": work})),
        Refusal::Engine { message }
        | Refusal::DamagedDelta { message }
        | Refusal::NothingToRedownload { message }
        | Refusal::MissingCatalog { message, .. }
        | Refusal::CodecFailure { message, .. }
        | Refusal::SessionState { message, .. } => {
            user(&["pc_engine_failed"], json!({"detail": message}))
        }
        Refusal::InvalidInput { .. } => error.into(),
    }
}

/// The files a message shows, one on each line. Windows does not say which side of a move it refused.
pub fn file_lines(paths: &[PathBuf]) -> String {
    let lines: Vec<_> = paths.iter().map(|path| path.display().to_string()).collect();
    lines.join("\n")
}

/// Closing programs helps only when another program holds the file. The caller that can ask Windows
/// who does (`hokace_qtsvfs::name_holders`) replaces either key with `pc_file_in_use_by`.
fn file_error(paths: &[PathBuf], shared: bool) -> Error {
    let key = if shared || paths.is_empty() {
        "pc_file_in_use"
    } else {
        "pc_file_refused"
    };
    user(&[key], json!({"file": file_lines(paths), "paths": paths}))
}

/// The same report for a refused file that reached the caller as a plain error.
pub fn typed_file_error(error: Error) -> Error {
    match error {
        Error::Core(error) => match Refusal::from_py_error(&error) {
            Refusal::FileInUse { paths, shared, .. } => file_error(&paths, shared),
            _ => Error::Core(error),
        },
        user => user,
    }
}

fn recovery_error(error: PyError) -> Error {
    match Refusal::from_py_error(&error) {
        Refusal::GameRunning { processes, .. } => {
            user(&["pc_close_game"], json!({"processes": processes.join(", ")}))
        }
        Refusal::FileInUse { paths, shared, .. } => file_error(&paths, shared),
        other => user(&["pc_engine_failed"], json!({"detail": other.message()})),
    }
}

fn stop_check_error(error: PyError) -> Error {
    match Refusal::from_py_error(&error) {
        Refusal::GameRunning { processes, .. } => {
            user(&["pc_close_game"], json!({"processes": processes.join(", ")}))
        }
        _ => error.into(),
    }
}

#[derive(PartialEq, Eq)]
struct Stamp {
    volume: u64,
    file: u64,
    size: u64,
    modified: SystemTime,
}

fn missing<T>(result: io::Result<T>, path: &Path) -> Result<Option<T>, PyError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(pyos::os_error(&error, pyos::Call::Win, &[path])),
    }
}

fn stamp(path: &Path) -> Result<Option<Stamp>, PyError> {
    let Some(meta) = missing(fs::metadata(path), path)? else {
        return Ok(None);
    };
    if !meta.is_file() {
        return Ok(None);
    }
    #[cfg(windows)]
    let (volume, file) = {
        use std::os::windows::fs::OpenOptionsExt;
        let Some(handle) = missing(fs::OpenOptions::new().access_mode(0).open(path), path)? else {
            return Ok(None);
        };
        let info = winapi_util::file::information(&handle)
            .map_err(|error| pyos::os_error(&error, pyos::Call::Win, &[path]))?;
        (info.volume_serial_number(), info.file_index())
    };
    #[cfg(unix)]
    let (volume, file) = {
        use std::os::unix::fs::MetadataExt;
        (meta.dev(), meta.ino())
    };
    #[cfg(not(any(windows, unix)))]
    let (volume, file) = (0, 0);
    Ok(Some(Stamp {
        volume,
        file,
        size: meta.len(),
        modified: meta.modified().map_err(|error| PyError::os(&error, path))?,
    }))
}

struct Observation {
    stamp: Option<Stamp>,
    digest: Value,
}

struct UpdateMix {
    translated: Vec<String>,
    updated: Vec<String>,
    original: BTreeMap<String, (PathBuf, Value)>,
}

type EngineObserver<'a> = dyn FnMut(&str, &Path) -> Result<(), PyError> + 'a;

struct Job<'a, L> {
    request: &'a Request<'a>,
    game: PathBuf,
    state: PathBuf,
    receipt_root: PathBuf,
    foreign_receipt_root_override: Option<PathBuf>,
    engine: Engine<'a, L>,
    observe_engine: &'a mut EngineObserver<'a>,
    observed: HashMap<String, Observation>,
}

fn files_written(receipts: &Value) -> Result<Map<String, Value>, PyError> {
    let mut files = Map::new();
    for receipt in pyos::iterate(receipts)? {
        if let Some(items) = pyos::get(&receipt, "files")? {
            for item in pyos::iterate(items)? {
                let relative = text(pyos::subscript(&item, "relative")?)?.to_owned();
                files.insert(relative, pyos::get_or_null(&item, "after")?);
            }
        }
    }
    Ok(files)
}

fn text(value: &Value) -> Result<&str, PyError> {
    value
        .as_str()
        .ok_or_else(|| PyError::new("TypeError", "Expected a string"))
}

fn object(value: &Value) -> Result<&Map<String, Value>, PyError> {
    value
        .as_object()
        .ok_or_else(|| PyError::new("TypeError", "Expected a mapping"))
}

impl<L: Loader + OfficialPackageBuilder> Job<'_, L> {
    fn matching(
        &mut self,
        files: &Map<String, Value>,
    ) -> Result<(Vec<String>, Vec<String>), PyError> {
        let (mut same, mut changed) = (Vec::new(), Vec::new());
        let mut sorted: Vec<_> = files.iter().collect();
        sorted.sort_unstable_by(|a, b| a.0.cmp(b.0));
        for (relative, expected) in sorted {
            let path = transaction::safe_path(&self.game, &json!(relative))?;
            let current = stamp(&path)?;
            if self
                .observed
                .get(relative)
                .is_none_or(|known| known.stamp != current)
            {
                let digest = if current.is_some() {
                    json!(super::file_digest(&path)?)
                } else {
                    Value::Null
                };
                self.observed.insert(
                    relative.clone(),
                    Observation {
                        stamp: current,
                        digest,
                    },
                );
            }
            if &self.observed[relative].digest == expected {
                same.push(relative.clone());
            } else {
                changed.push(relative.clone());
            }
        }
        Ok((same, changed))
    }

    fn bundled(&self) -> Result<PathBuf, Error> {
        let language = languages::get(self.request.language).map_err(PyError::value)?;
        let path = self.request.resources.join(language.catalog);
        if !pyos::is_file(&path.join("catalog.json.gz"))? {
            return Err(user(
                &["pc_catalog_missing"],
                json!({"language": self.request.language}),
            ));
        }
        Ok(path)
    }

    fn stage(&mut self, state: &Value) -> Result<Value, Error> {
        self.bundled()?;
        let mut previous = BTreeMap::new();
        if state["language"] == self.request.language {
            if let Some(patched) = state.get("patched") {
                for (asset, hash) in object(patched)? {
                    previous.insert(asset.clone(), text(hash)?.to_owned());
                }
            }
        }
        let stage = pc_catalog::build(
            &pc_catalog::BuildRequest {
                game: &self.game,
                resources: self.request.resources,
                supplement: self.request.supplement,
                work: self.request.work,
                version: self.request.version,
                language: self.request.language,
                previous: &previous,
                cycle_assets: self.request.cycle_assets,
                follow_btree: self.request.follow_btree,
                foreign_base: pyos::truthy(&state["foreign_base"]),
            },
            &mut |line: String| (self.engine.log)(&line),
        )?;
        Ok(json!({"catalog": stage.catalog, "patched": stage.patched, "skipped": stage.skipped}))
    }

    fn foreign_receipt_root(&self) -> Option<PathBuf> {
        let candidate = self
            .foreign_receipt_root_override
            .clone()
            .unwrap_or_else(|| transaction::default_receipt_root(&self.game));
        let same = pyos::normcase(&pyos::resolve(&candidate))
            == pyos::normcase(&pyos::resolve(&self.receipt_root));
        if same { None } else { Some(candidate) }
    }

    fn restore_foreign_backup(&mut self) -> Result<u64, Error> {
        let Some(foreign_root) = self.foreign_receipt_root() else {
            return Ok(0);
        };
        let plan = foreign_backup_plan_at(&self.game, &foreign_root)?;
        if plan.is_empty() {
            return Ok(0);
        }
        engine::assert_game_stopped().map_err(stop_check_error)?;
        let count = restore_foreign_backup_entries(&self.game, &plan, self.request.work)?;
        transaction::clear_watchdog_state(&self.game)?;
        self.observed.clear();
        Ok(count)
    }

    fn update_mix(&self) -> Result<Option<UpdateMix>, PyError> {
        update_mix_for(&self.game, &self.state, &self.receipt_root)
    }

    fn restore_after_update(&mut self) -> Result<bool, Error> {
        let Some(mix) = self.update_mix()? else {
            return Ok(false);
        };
        let mut sources = Vec::with_capacity(mix.translated.len());
        for relative in &mix.translated {
            let (folder, before) = &mix.original[relative];
            let Some(before_str) = before.as_str() else {
                return Err(user(&["pc_receipts_mismatch", "pc_repair_advice"], json!({})));
            };
            let source = folder.join("originals").join(relative.replace('\\', "/"));
            if super::file_digest(&source)?.as_deref() != Some(before_str) {
                return Err(user(&["pc_receipts_mismatch", "pc_repair_advice"], json!({})));
            }
            sources.push((relative.as_str(), source, before_str));
        }
        engine::assert_game_stopped().map_err(stop_check_error)?;
        (self.engine.log)(&format!(
            "PC edition: a game update replaced {} translated file(s); putting back the originals of the other {} before installing against the updated files",
            mix.updated.len(),
            mix.translated.len()
        ))?;
        for (relative, source, before_str) in sources {
            let target = transaction::safe_path(&self.game, &json!(relative))?;
            let Some(name) = target.file_name().and_then(|n| n.to_str()) else {
                return Err(PyError::value("invalid restore target").into());
            };
            let temporary = target.with_file_name(format!("{name}.hokace-restore"));
            if let Err(error) = fs::copy(&source, &temporary) {
                let _ = fs::remove_file(&temporary);
                let py_err = pyos::os_error(&error, pyos::Call::Win, &[&source, &temporary]);
                return Err(engine_error(py_err, self.request.work));
            }
            if super::file_digest(&temporary)?.as_deref() != Some(before_str) {
                let _ = fs::remove_file(&temporary);
                return Err(user(&["pc_receipts_mismatch", "pc_repair_advice"], json!({})));
            }
            pyos::replace(&temporary, &target)
                .map_err(|error| engine_error(error, self.request.work))?;
        }
        match pyos::unlink(&self.state) {
            Err(error) if error.class == "FileNotFoundError" => (),
            other => other?,
        }
        Ok(true)
    }
}

impl<L: Loader + OfficialPackageBuilder> Host for Job<'_, L> {
    type Error = Error;

    fn call(&mut self, operation: &str, argument: Value) -> Result<Value, Error> {
        let result = match operation {
            "empty_replacements" => {
                let path = self.request.work.join("replacements");
                if pyos::exists(&path)? {
                    pyos::rmtree(&path)?;
                }
                pyos::mkdir(&path, true)?;
                Value::Null
            }
            "read_state" => super::read_state(&self.state)
                .1
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or(Value::Null),
            "receipts" => json!(
                super::read_install_receipt_folders(&self.receipt_root)?
                    .into_iter()
                    .map(|(_, value)| value)
                    .collect::<Vec<_>>()
            ),
            "update_mix" => json!(self.update_mix()?.is_some()),
            "foreign_backup_available" => {
                let available = match self.foreign_receipt_root() {
                    Some(root) => !foreign_backup_plan_at(&self.game, &root)?.is_empty(),
                    None => false,
                };
                json!(available)
            }
            "restore_foreign_backup" => json!(self.restore_foreign_backup()?),
            "restore_after_update" => json!(self.restore_after_update()?),
            "missing_packages" => json!(super::missing_listed_packages(&self.game)?),
            "mismatched_packages" => json!(super::mismatched_size_packages(&self.game)?),
            "package_dirs_bytes" => {
                let pkgs: Vec<String> = argument
                    .as_array()
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|v| v.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                json!(super::package_dirs_bytes(&self.game, &pkgs))
            }
            "title_changed" => json!(super::title_changed(
                &self
                    .game
                    .join("WXQ_Data/StreamingAssets/Config/AppTitleName.txt")
            )?),
            "launcher_exe_path" => json!(
                super::read_launcher_exe_path(&self.game)
                    .map(|p| p.to_string_lossy().into_owned())
            ),
            "delete_foreign_packages" => {
                let pkgs: Vec<String> = argument
                    .get("packages")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|v| v.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                let delete_title = argument
                    .get("delete_title")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let (deleted_packages, deleted_bytes) =
                    delete_foreign_packages_at(&self.game, &pkgs, delete_title)?;
                self.observed.clear();
                json!({
                    "deleted_packages": deleted_packages,
                    "deleted_bytes": deleted_bytes,
                })
            }
            "pending" => json!(transaction::pending_recovery(&self.receipt_root)?),
            "recover" => {
                if !transaction::pending_recovery(&self.receipt_root)? {
                    return Ok(json!(false));
                }
                json!(
                    engine::recover_pending(self.engine.receipts, &self.game)
                        .map_err(recovery_error)?
                )
            }
            "classify" => {
                let state = &argument[0];
                let files = if pyos::truthy(&state["files"]) {
                    object(&state["files"])?.clone()
                } else {
                    files_written(&argument[1])?
                };
                let (same, changed) = self.matching(&files)?;
                json!(super::classify(
                    pyos::truthy(state),
                    !files.is_empty(),
                    !same.is_empty(),
                    !changed.is_empty(),
                    || super::title_changed(
                        &self
                            .game
                            .join("WXQ_Data/StreamingAssets/Config/AppTitleName.txt")
                    )
                )?)
            }
            "files_written" => Value::Object(files_written(&argument)?),
            "matching" => json!(self.matching(object(&argument)?)?),
            "stage" => self.stage(&argument)?,
            "bundled_catalog" => json!(self.bundled()?),
            "restore_catalog" => json!(self.request.resources.join(languages::ENGLISH.catalog)),
            "engine" => {
                let action = text(&argument[0])?;
                (self.observe_engine)(action, self.request.work)?;
                let result = crate::run::run(
                    action,
                    &self.game,
                    Path::new(text(&argument[1])?),
                    self.request.work,
                    &mut self.engine,
                )
                .map_err(|error| engine_error(error, self.request.work))?;
                if result.get("state").and_then(Value::as_str) == Some("error") {
                    return Err(user(
                        &["pc_engine_failed"],
                        json!({"detail": result.get("message")}),
                    ));
                }
                Value::Object(result)
            }
            "looks_translated" => {
                let already = argument["already_english"].as_u64().unwrap_or(0);
                let bridged = argument["bridged_from_english"].as_u64().unwrap_or(0);
                let foreign = argument["foreign_non_cjk"].as_u64().unwrap_or(0);
                let translated = argument["translated"].as_u64().unwrap_or(0);
                json!(already + bridged + foreign > translated.saturating_sub(bridged))
            }
            "version" => json!(self.request.version),
            "clear_state" => {
                match pyos::unlink(&self.state) {
                    Err(error) if error.class == "FileNotFoundError" => (),
                    other => other?,
                }
                Value::Null
            }
            "verify_written" => {
                let mut verified = Map::new();
                for (relative, target) in object(&argument)? {
                    let path = transaction::safe_path(&self.game, &json!(relative))?;
                    if json!(super::file_digest(&path)?) == *target {
                        verified.insert(relative.clone(), target.clone());
                    }
                }
                Value::Object(verified)
            }
            "save_state" => {
                super::write_json(
                    &self.state,
                    &pyos::dumps(&argument, pyos::Layout::Indent1Unicode),
                )?;
                Value::Null
            }
            "log" => {
                (self.engine.log)(text(&argument)?)?;
                Value::Null
            }
            _ => return Err(PyError::value("Unknown PC job operation").into()),
        };
        Ok(result)
    }
}

fn same_volume(a: &Path, b: &Path) -> Option<bool> {
    #[cfg(windows)]
    {
        super::windows_host::same_volume(a, b)
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let nearest = |mut p: &Path| -> Option<u64> {
            while !p.exists() {
                let parent = p.parent()?;
                if parent == p {
                    break;
                }
                p = parent;
            }
            fs::metadata(p).ok().map(|m| m.dev())
        };
        match (nearest(a), nearest(b)) {
            (Some(da), Some(db)) => Some(da == db),
            _ => None,
        }
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = (a, b);
        None
    }
}

fn preflight_free_space_with(
    action: &str,
    game: &Path,
    work: &Path,
    same_vol: impl Fn(&Path, &Path) -> Option<bool>,
    free_bytes: impl Fn(&Path) -> Option<u64>,
) -> Result<(), Error> {
    if action != "install" {
        return Ok(());
    }
    let same = same_vol(game, work).unwrap_or(false);
    if same {
        if let Some(free) = free_bytes(work)
            && free < PC_MIN_FREE_SAME_DRIVE_BYTES
        {
            return Err(user(&["pc_disk_full"], json!({"folder": work})));
        }
    } else {
        if let Some(free) = free_bytes(work)
            && free < PC_MIN_FREE_WORK_CROSS_DRIVE_BYTES
        {
            return Err(user(&["pc_disk_full"], json!({"folder": work})));
        }
        if let Some(free) = free_bytes(game)
            && free < PC_MIN_FREE_GAME_CROSS_DRIVE_BYTES
        {
            return Err(user(&["pc_disk_full"], json!({"folder": game})));
        }
    }
    Ok(())
}

/// Run a PC job using the native host. Progress logging is its only caller callback.
pub fn run<L: Loader + OfficialPackageBuilder>(
    request: &Request<'_>,
    loader: L,
    log: &mut dyn FnMut(&str) -> Result<(), PyError>,
) -> Result<Value, Error> {
    run_with_engine_observer(request, loader, log, &mut |_, _| Ok(()))
}

/// Report each engine call immediately before it starts. Used by the offline PC checker.
pub fn run_with_engine_observer<L: Loader + OfficialPackageBuilder>(
    request: &Request<'_>,
    loader: L,
    log: &mut dyn FnMut(&str) -> Result<(), PyError>,
    observe_engine: &mut EngineObserver<'_>,
) -> Result<Value, Error> {
    if !matches!(request.action, "status" | "install" | "restore" | "clean_foreign") {
        return Err(PyError::value("unknown PC workflow action").into());
    }
    languages::get(request.language).map_err(PyError::value)?;
    let game = super::resolve_game_root(request.game)
        .ok()
        .flatten()
        .ok_or_else(|| user(&["pc_game_folder_invalid"], json!({"path": request.game})))?;
    engine::assert_game_stopped().map_err(stop_check_error)?;
    preflight_free_space_with(
        request.action,
        &game,
        request.work,
        same_volume,
        crate::patcher_core::free_space_bytes,
    )?;
    let started = Instant::now();
    let pc = request.work.join("pc");
    let receipts = pc.join("receipts");
    let root = engine::receipt_root(&receipts, &game);
    let state = pc
        .join(super::game_id(&game.to_string_lossy()))
        .join("state.json");
    let mut host = Job {
        game,
        state,
        request,
        receipt_root: root,
        foreign_receipt_root_override: None,
        observed: HashMap::new(),
        observe_engine,
        engine: Engine {
            loader,
            receipts: &receipts,
            supplement: request.supplement,
            follow_btree: request.follow_btree,
            log,
        },
    };
    let result = match request.action {
        "status" => workflow::check(&mut host, request.quick),
        "install" => workflow::install(&mut host, request.language),
        "clean_foreign" => workflow::clean_foreign(&mut host),
        _ => workflow::restore(&mut host),
    };
    if request.action != "status" {
        let _ = pyos::rmtree(&request.work.join("staged"));
    }
    let mut report = match result {
        Ok(report) => report,
        Err(Failure::Host(error)) => return Err(error),
        Err(Failure::Repair(key)) => return Err(user(&[key, "pc_repair_advice"], json!({}))),
        Err(Failure::Install(detail)) => {
            return Err(user(&["pc_engine_failed"], json!({"detail": detail})));
        }
    };
    report["seconds"] = json!((started.elapsed().as_secs_f64() * 10.0).round() / 10.0);
    if !request.cycle_assets.is_empty() {
        let mut hashes = request.cycle_assets.to_vec();
        hashes.sort_unstable();
        hashes.dedup();
        report["cycle_assets"] = json!(
            hashes
                .into_iter()
                .map(|hash| format!("{hash:016X}"))
                .collect::<Vec<_>>()
        );
    }
    Ok(report)
}

fn foreign_backup_plan_at(
    game: &Path,
    foreign_root: &Path,
) -> Result<Vec<(String, Option<(PathBuf, String)>)>, PyError> {
    if !foreign_root.exists() {
        return Ok(Vec::new());
    }
    let receipts = super::read_install_receipt_folders(foreign_root)?;
    let mut earliest: BTreeMap<String, (PathBuf, Value)> = BTreeMap::new();
    let mut latest: BTreeMap<String, Value> = BTreeMap::new();
    for (folder, receipt) in receipts {
        if let Some(items) = pyos::get(&receipt, "files")? {
            for item in pyos::iterate(items)? {
                let relative = text(pyos::subscript(&item, "relative")?)?.to_owned();
                earliest
                    .entry(relative.clone())
                    .or_insert((folder.clone(), pyos::get_or_null(&item, "before")?));
                latest.insert(relative, pyos::get_or_null(&item, "after")?);
            }
        }
    }
    let mut plan = Vec::new();
    for (relative, after) in latest {
        let Some((folder, before)) = earliest.get(&relative) else {
            continue;
        };
        if before == &after {
            continue;
        }
        let live = transaction::safe_path(game, &json!(relative))?;
        let current = json!(super::file_digest(&live)?);
        if current != after {
            continue;
        }
        if let Some(before_sha) = before.as_str() {
            let source = folder.join("originals").join(relative.replace('\\', "/"));
            if super::file_digest(&source)?.as_deref() == Some(before_sha) {
                plan.push((relative, Some((source, before_sha.to_owned()))));
            }
        } else if before.is_null() {
            plan.push((relative, None));
        }
    }
    Ok(plan)
}

fn restore_foreign_backup_entries(
    game: &Path,
    plan: &[(String, Option<(PathBuf, String)>)],
    work: &Path,
) -> Result<u64, Error> {
    for (relative, action) in plan {
        let target = transaction::safe_path(game, &json!(relative))?;
        match action {
            Some((source, before_sha)) => {
                let Some(name) = target.file_name().and_then(|n| n.to_str()) else {
                    return Err(PyError::value("invalid restore target").into());
                };
                let temporary = target.with_file_name(format!("{name}.hokace-restore"));
                if let Err(error) = fs::copy(source, &temporary) {
                    let _ = fs::remove_file(&temporary);
                    let py_err = pyos::os_error(&error, pyos::Call::Win, &[source, &temporary]);
                    return Err(engine_error(py_err, work));
                }
                if super::file_digest(&temporary)?.as_deref() != Some(before_sha.as_str()) {
                    let _ = fs::remove_file(&temporary);
                    return Err(user(&["pc_receipts_mismatch", "pc_repair_advice"], json!({})));
                }
                pyos::replace(&temporary, &target)
                    .map_err(|error| engine_error(error, work))?;
            }
            None => match pyos::unlink(&target) {
                Err(error) if error.class == "FileNotFoundError" => (),
                other => other?,
            },
        }
    }
    Ok(plan.len() as u64)
}

fn update_mix_for(
    game: &Path,
    state_path: &Path,
    receipt_root: &Path,
) -> Result<Option<UpdateMix>, PyError> {
    let saved_state = super::read_state(state_path)
        .1
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .unwrap_or(Value::Null);
    let foreign_base = pyos::truthy(&saved_state["foreign_base"]);
    if !foreign_base
        && super::title_changed(
            &game.join("WXQ_Data/StreamingAssets/Config/AppTitleName.txt"),
        )?
    {
        return Ok(None);
    }
    let receipts = super::read_install_receipt_folders(receipt_root)?;
    let mut original: BTreeMap<String, (PathBuf, Value)> = BTreeMap::new();
    let mut written: BTreeMap<String, Value> = BTreeMap::new();
    for (folder, receipt) in receipts {
        if let Some(items) = pyos::get(&receipt, "files")? {
            for item in pyos::iterate(items)? {
                let relative = text(pyos::subscript(&item, "relative")?)?.to_owned();
                original
                    .entry(relative.clone())
                    .or_insert((folder.clone(), pyos::get_or_null(&item, "before")?));
                written.insert(relative, pyos::get_or_null(&item, "after")?);
            }
        }
    }
    let (mut translated, mut updated) = (Vec::new(), Vec::new());
    for (relative, after) in written {
        let path = transaction::safe_path(game, &json!(relative))?;
        let digest = json!(super::file_digest(&path)?);
        if digest == after {
            translated.push(relative);
        } else if digest != original[&relative].1 {
            updated.push(relative);
        }
    }
    if translated.is_empty() || updated.is_empty() {
        return Ok(None);
    }
    Ok(Some(UpdateMix {
        translated,
        updated,
        original,
    }))
}

fn delete_foreign_packages_at(
    game: &Path,
    packages: &[String],
    delete_title: bool,
) -> Result<(Vec<String>, u64), Error> {
    engine::assert_game_stopped().map_err(stop_check_error)?;
    for pkg in packages {
        if !pyos::is_ascii_decimal(pkg) {
            return Err(PyError::value(format!("invalid package id: {pkg}")).into());
        }
    }
    let mut deleted_packages = Vec::new();
    let mut deleted_bytes = 0u64;
    for pkg in packages {
        let relative = format!("WXQ_Data/Package/builtin/{pkg}");
        let dir = transaction::safe_path(game, &json!(relative))?;
        if dir.exists() {
            let (_, bytes) = crate::build_device_patch::tree_size(&dir);
            pyos::rmtree(&dir)?;
            deleted_packages.push(pkg.clone());
            deleted_bytes = deleted_bytes.saturating_add(bytes);
        }
    }
    if delete_title {
        let title_path = transaction::safe_path(
            game,
            &json!("WXQ_Data/StreamingAssets/Config/AppTitleName.txt"),
        )?;
        match pyos::unlink(&title_path) {
            Ok(()) => {}
            Err(error) if error.class == "FileNotFoundError" => {}
            Err(error) => return Err(error.into()),
        }
    }
    transaction::clear_watchdog_state(game)?;
    Ok((deleted_packages, deleted_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::PyErrorDetail;

    #[test]
    fn preflight_free_space_same_and_cross_drive_thresholds() {
        let game = Path::new("D:/Game");
        let work = Path::new("C:/Work");
        let gib = 1024 * 1024 * 1024u64;

        // Same drive: pass at 4 GiB, fail below 4 GiB reporting work folder.
        assert!(preflight_free_space_with(
            "install",
            game,
            work,
            |_, _| Some(true),
            |_| Some(4 * gib),
        )
        .is_ok());

        match preflight_free_space_with(
            "install",
            game,
            work,
            |_, _| Some(true),
            |_| Some(4 * gib - 1),
        ) {
            Err(Error::User { keys, values }) => {
                assert_eq!(keys, vec!["pc_disk_full"]);
                assert_eq!(values, json!({"folder": work}));
            }
            other => panic!("expected pc_disk_full on work, got {:?}", other.is_ok()),
        }

        // Cross drive: work short (< 5 GiB) fails reporting work folder.
        match preflight_free_space_with(
            "install",
            game,
            work,
            |_, _| Some(false),
            |p| Some(if p == work { 5 * gib - 1 } else { 10 * gib }),
        ) {
            Err(Error::User { keys, values }) => {
                assert_eq!(keys, vec!["pc_disk_full"]);
                assert_eq!(values, json!({"folder": work}));
            }
            other => panic!("expected pc_disk_full on work, got {:?}", other.is_ok()),
        }

        // Cross drive: work ok (>= 5 GiB), game short (< 2 GiB) fails reporting game folder.
        match preflight_free_space_with(
            "install",
            game,
            work,
            |_, _| Some(false),
            |p| Some(if p == work { 5 * gib } else { 2 * gib - 1 }),
        ) {
            Err(Error::User { keys, values }) => {
                assert_eq!(keys, vec!["pc_disk_full"]);
                assert_eq!(values, json!({"folder": game}));
            }
            other => panic!("expected pc_disk_full on game, got {:?}", other.is_ok()),
        }

        // Cross drive: both pass at thresholds.
        assert!(preflight_free_space_with(
            "install",
            game,
            work,
            |_, _| Some(false),
            |p| Some(if p == work { 5 * gib } else { 2 * gib }),
        )
        .is_ok());

        // Non-install actions are never blocked even with 0 bytes free.
        assert!(preflight_free_space_with(
            "status",
            game,
            work,
            |_, _| Some(true),
            |_| Some(0),
        )
        .is_ok());
        assert!(preflight_free_space_with(
            "restore",
            game,
            work,
            |_, _| Some(false),
            |_| Some(0),
        )
        .is_ok());
    }

    #[test]
    fn engine_error_routes_on_typed_refusal_variants() {
        let work = Path::new("C:/work");
        let running = PyError::new("RuntimeError", "non-matching message").with_detail(
            PyErrorDetail::Refusal(Refusal::GameRunning {
                processes: vec!["WXQ.exe".to_owned()],
                message: "non-matching message".to_owned(),
            }),
        );
        match engine_error(running, work) {
            Error::User { keys, values } => {
                assert_eq!(keys, vec!["pc_close_game"]);
                assert_eq!(values, json!({"processes": "WXQ.exe"}));
            }
            Error::Core(_) => panic!("expected user error"),
        }

        let no_backup = PyError::new("RuntimeError", "localized restore message").with_detail(
            PyErrorDetail::Refusal(Refusal::NoRestoreBackup {
                message: "localized restore message".to_owned(),
            }),
        );
        match engine_error(no_backup, work) {
            Error::User { keys, .. } => {
                assert_eq!(keys, vec!["pc_no_receipt", "pc_repair_advice"]);
            }
            Error::Core(_) => panic!("expected user error"),
        }

        let game_file = Path::new("C:/game/1.db");
        for (code, key) in [(32, "pc_file_in_use"), (5, "pc_file_refused")] {
            let refused = || {
                pyos::os_error(
                    &io::Error::from_raw_os_error(code),
                    pyos::Call::Win,
                    &[game_file],
                )
            };
            for error in [
                engine_error(refused(), work),
                recovery_error(refused()),
                typed_file_error(refused().into()),
                engine_error(
                    PyError::os(&io::Error::from_raw_os_error(code), game_file),
                    work,
                ),
            ] {
                match error {
                    Error::User { keys, values } if cfg!(windows) => {
                        assert_eq!(keys, vec![key]);
                        assert_eq!(values["file"], json!("C:/game/1.db"));
                    }
                    Error::Core(_) if cfg!(windows) => panic!("expected user error"),
                    _ => (),
                }
            }
        }

        let both = [PathBuf::from("C:/game/1.tmp"), PathBuf::from("C:/game/1.db")];
        match file_error(&both, true) {
            Error::User { values, .. } => {
                assert_eq!(values["file"], json!("C:/game/1.tmp\nC:/game/1.db"));
            }
            Error::Core(error) => panic!("{error}"),
        }

        let invalid = PyError::new("ValueError", "bad argument");
        assert!(matches!(engine_error(invalid, work), Error::Core(_)));
    }

    #[test]
    fn foreign_backup_recovery_full_and_partial_leaves_receipts_untouched() {
        let base = std::env::temp_dir().join(format!(
            "hokace-foreign-backup-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let game = base.join("game");
        let work = base.join("work");
        let foreign_root = base.join("cpdd_receipts");
        let folder = foreign_root.join("20260101_000000_000001");
        fs::create_dir_all(game.join("WXQ_Data")).unwrap();
        fs::create_dir_all(&work).unwrap();
        fs::create_dir_all(folder.join("originals/WXQ_Data")).unwrap();

        let orig_a = b"pristine-cn-a";
        let orig_b = b"pristine-cn-b";
        let patched_a = b"foreign-en-a";
        let patched_b = b"foreign-en-b";
        let created_c = b"foreign-extra-c";

        fs::write(folder.join("originals/WXQ_Data/a.db"), orig_a).unwrap();
        fs::write(folder.join("originals/WXQ_Data/b.db"), orig_b).unwrap();
        let sha_orig_a = super::super::file_digest(&folder.join("originals/WXQ_Data/a.db"))
            .unwrap()
            .unwrap();
        let sha_orig_b = super::super::file_digest(&folder.join("originals/WXQ_Data/b.db"))
            .unwrap()
            .unwrap();

        fs::write(game.join("WXQ_Data/a.db"), patched_a).unwrap();
        fs::write(game.join("WXQ_Data/b.db"), patched_b).unwrap();
        fs::write(game.join("WXQ_Data/c.db"), created_c).unwrap();
        let sha_patched_a = super::super::file_digest(&game.join("WXQ_Data/a.db"))
            .unwrap()
            .unwrap();
        let sha_patched_b = super::super::file_digest(&game.join("WXQ_Data/b.db"))
            .unwrap()
            .unwrap();
        let sha_created_c = super::super::file_digest(&game.join("WXQ_Data/c.db"))
            .unwrap()
            .unwrap();

        let receipt = json!({
            "schema": 1,
            "action": "install",
            "state": "complete",
            "files": [
                {"relative": "WXQ_Data/a.db", "before": sha_orig_a, "after": sha_patched_a},
                {"relative": "WXQ_Data/b.db", "before": sha_orig_b, "after": sha_patched_b},
                {"relative": "WXQ_Data/c.db", "before": null, "after": sha_created_c},
            ]
        });
        let receipt_path = folder.join("receipt.json");
        let receipt_text = serde_json::to_string_pretty(&receipt).unwrap();
        fs::write(&receipt_path, &receipt_text).unwrap();

        // Full recovery: all 3 entries restored; foreign receipt dir untouched
        let plan = foreign_backup_plan_at(&game, &foreign_root).unwrap();
        assert_eq!(plan.len(), 3);
        let restored = restore_foreign_backup_entries(&game, &plan, &work)
            .ok()
            .expect("full foreign backup restore should succeed");
        assert_eq!(restored, 3);
        assert_eq!(fs::read(game.join("WXQ_Data/a.db")).unwrap(), orig_a);
        assert_eq!(fs::read(game.join("WXQ_Data/b.db")).unwrap(), orig_b);
        assert!(!game.join("WXQ_Data/c.db").exists());
        assert_eq!(fs::read_to_string(&receipt_path).unwrap(), receipt_text);
        assert!(folder.join("originals/WXQ_Data/a.db").exists());

        // Partial recovery after simulated game update: b.db updated by launcher, a.db still foreign
        let updated_b = b"official-game-update-b";
        fs::write(game.join("WXQ_Data/a.db"), patched_a).unwrap();
        fs::write(game.join("WXQ_Data/b.db"), updated_b).unwrap();
        let partial_plan = foreign_backup_plan_at(&game, &foreign_root).unwrap();
        assert_eq!(partial_plan.len(), 1);
        assert_eq!(partial_plan[0].0, "WXQ_Data/a.db");
        let partial_restored =
            restore_foreign_backup_entries(&game, &partial_plan, &work)
                .ok()
                .expect("partial foreign backup restore should succeed");
        assert_eq!(partial_restored, 1);
        assert_eq!(fs::read(game.join("WXQ_Data/a.db")).unwrap(), orig_a);
        assert_eq!(fs::read(game.join("WXQ_Data/b.db")).unwrap(), updated_b);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn update_mix_allows_modified_title_when_foreign_base_is_true() {
        let base = std::env::temp_dir().join(format!(
            "hokace-update-mix-foreign-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let game = base.join("game");
        let receipt_root = base.join("receipts");
        let folder = receipt_root.join("20260101_000000_000001");
        let state_path = base.join("state.json");
        fs::create_dir_all(game.join("WXQ_Data/StreamingAssets/Config")).unwrap();
        fs::create_dir_all(&folder).unwrap();

        // Foreign patch modified AppTitleName.txt
        fs::write(
            game.join("WXQ_Data/StreamingAssets/Config/AppTitleName.txt"),
            "Honor of Kings: World (Foreign EN)",
        )
        .unwrap();

        fs::write(game.join("WXQ_Data/a.db"), b"our-patched-a").unwrap();
        fs::write(game.join("WXQ_Data/b.db"), b"new-game-update-b").unwrap();
        let sha_after_a = super::super::file_digest(&game.join("WXQ_Data/a.db"))
            .unwrap()
            .unwrap();
        let receipt = json!({
            "schema": 1,
            "action": "install",
            "state": "complete",
            "files": [
                {"relative": "WXQ_Data/a.db", "before": "orig-a", "after": sha_after_a},
                {"relative": "WXQ_Data/b.db", "before": "orig-b", "after": "our-patched-b"},
            ]
        });
        fs::write(
            folder.join("receipt.json"),
            serde_json::to_string_pretty(&receipt).unwrap(),
        )
        .unwrap();

        // With foreign_base: false, modified AppTitleName.txt suppresses update_mix
        fs::write(&state_path, r#"{"schema": 1, "foreign_base": false}"#).unwrap();
        assert!(update_mix_for(&game, &state_path, &receipt_root).unwrap().is_none());

        // With foreign_base: true, update_mix detects translated a.db + updated b.db
        fs::write(&state_path, r#"{"schema": 1, "foreign_base": true}"#).unwrap();
        let mix = update_mix_for(&game, &state_path, &receipt_root)
            .unwrap()
            .expect("expected UpdateMix when foreign_base is true");
        assert_eq!(mix.translated, vec!["WXQ_Data/a.db"]);
        assert_eq!(mix.updated, vec!["WXQ_Data/b.db"]);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn foreign_package_helpers_and_delete_preserve_pristine_and_manifest() {
        let base = std::env::temp_dir().join(format!(
            "hokace-foreign-clean-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let game = base.join("game");
        let launcher_dir = base.join("launcher");
        fs::create_dir_all(&launcher_dir).unwrap();
        let launcher_exe = launcher_dir.join("Launcher.exe");
        fs::write(&launcher_exe, b"MZ").unwrap();
        fs::create_dir_all(&game).unwrap();
        fs::write(
            game.join("launcherConfig.json"),
            serde_json::to_string(&json!({
                "launcherExePath": launcher_exe.to_string_lossy()
            }))
            .unwrap(),
        )
        .unwrap();

        let builtin = game.join("WXQ_Data/Package/builtin");
        fs::create_dir_all(builtin.join("1")).unwrap();
        fs::create_dir_all(builtin.join("2")).unwrap();
        fs::write(builtin.join("1/1.db"), b"12345").unwrap();
        fs::write(builtin.join("2/2.db"), b"1234").unwrap();

        let cfg = game.join("WXQ_Data/StreamingAssets/Config");
        fs::create_dir_all(&cfg).unwrap();
        fs::write(cfg.join("AppTitleName.txt"), "Foreign EN Title").unwrap();

        let manifest = json!([
            {"file": "WXQ_Data/Package/builtin/1/1.db", "file_size": 5},
            {"file": "WXQ_Data/Package/builtin/2/2.db", "file_size": 10},
            {"file": "WXQ_Data/Package/builtin/3/3.db", "file_size": 8}
        ]);
        let manifest_path = game.join("LocalFileList.json");
        fs::write(&manifest_path, serde_json::to_string(&manifest).unwrap()).unwrap();

        let launcher = super::super::read_launcher_exe_path(&game).unwrap();
        assert!(launcher.ends_with("Launcher.exe"));
        assert_eq!(
            super::super::missing_listed_packages(&game).unwrap(),
            vec!["3"]
        );
        assert_eq!(
            super::super::mismatched_size_packages(&game).unwrap(),
            vec!["2"]
        );
        assert_eq!(
            super::super::package_dirs_bytes(&game, &["1".into(), "2".into()]),
            9
        );

        // Path traversal must be rejected
        assert!(delete_foreign_packages_at(&game, &["../evil".into()], false).is_err());

        // Deleting only package 2 + modified title preserves package 1 and LocalFileList.json
        let (deleted_packages, deleted_bytes) =
            delete_foreign_packages_at(&game, &["2".into()], true)
                .ok()
                .expect("delete_foreign_packages_at should succeed");
        assert_eq!(deleted_packages, vec!["2"]);
        assert_eq!(deleted_bytes, 4);
        assert!(!builtin.join("2").exists());
        assert!(!cfg.join("AppTitleName.txt").exists());
        assert!(builtin.join("1/1.db").is_file());
        assert!(manifest_path.is_file());

        let _ = fs::remove_dir_all(&base);
    }
}
