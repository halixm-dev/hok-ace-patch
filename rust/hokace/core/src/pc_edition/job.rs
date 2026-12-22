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
        Refusal::FileInUse { .. } => user(&["pc_file_in_use"], json!({})),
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

fn recovery_error(error: PyError) -> Error {
    match Refusal::from_py_error(&error) {
        Refusal::GameRunning { processes, .. } => {
            user(&["pc_close_game"], json!({"processes": processes.join(", ")}))
        }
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
            },
            &mut |line: String| (self.engine.log)(&line),
        )?;
        Ok(json!({"catalog": stage.catalog, "patched": stage.patched, "skipped": stage.skipped}))
    }

    fn update_mix(&self) -> Result<Option<UpdateMix>, PyError> {
        if super::title_changed(
            &self
                .game
                .join("WXQ_Data/StreamingAssets/Config/AppTitleName.txt"),
        )? {
            return Ok(None);
        }
        let receipts = super::read_install_receipt_folders(&self.receipt_root)?;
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
            let path = transaction::safe_path(&self.game, &json!(relative))?;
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
            "restore_after_update" => json!(self.restore_after_update()?),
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
            "looks_translated" => json!(
                argument["already_english"].as_u64().unwrap_or(0)
                    > argument["translated"].as_u64().unwrap_or(0)
            ),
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
    if !matches!(request.action, "status" | "install" | "restore") {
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

        let invalid = PyError::new("ValueError", "bad argument");
        assert!(matches!(engine_error(invalid, work), Error::Core(_)));
    }
}
