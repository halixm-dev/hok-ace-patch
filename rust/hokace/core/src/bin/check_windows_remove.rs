//! Check Windows Install and Remove on local package copies without a phone or ADB.

use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs, io,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::Arc,
    time::Instant,
};

use hokace_core::{
    device_transaction::FileTransport,
    game_data_pull::LAYER,
    patch_session::{Env, OwnedRun, PACKAGE, RunStore, SystemEnv},
    pristine_delta as delta,
    pristine_layer::{check_first_delta, restore_pristine},
    pyos, run_artifacts as artifacts,
    scan::PyError,
    translation_payload::{Payload, apply_checkpoint, read_delta},
    windows_checkpoints::owned_attempt,
};
use serde_json::{Value, json};

const SUMMARY: &str = "device_patch_summary.json";
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Hashes = BTreeMap<String, String>;

fn copy_file(source: &Path, target: &Path) -> io::Result<()> {
    fs::create_dir_all(target.parent().expect("copy destination parent"))?;
    fs::copy(source, target)?;
    Ok(())
}

fn copy_tree(source: &Path, target: &Path) -> io::Result<()> {
    fs::create_dir_all(target)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let destination = target.join(entry.file_name());
        if kind.is_dir() {
            copy_tree(&entry.path(), &destination)?;
        } else if kind.is_file() {
            copy_file(&entry.path(), &destination)?;
        } else {
            return Err(io::Error::other(format!(
                "Unexpected linked or special file: {}",
                entry.path().display()
            )));
        }
    }
    Ok(())
}

fn package_hashes(root: &Path) -> Result<Hashes> {
    delta::package_files(root)?
        .into_iter()
        .map(|name| Ok((name.clone(), delta::sha256_file(&root.join(&name))?)))
        .collect()
}

struct Phone(PathBuf);

fn fixture_io(error: io::Error) -> PyError {
    PyError::new("OSError", error.to_string())
}

fn list_directories(folder: &Path, prefix: &str, found: &mut BTreeSet<String>) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            list_directories(&entry.path(), &format!("{name}/"), found)?;
            found.insert(name);
        }
    }
    Ok(())
}

fn expect_file(path: &Path, value: &Value) -> std::result::Result<(), PyError> {
    let observed = if path.exists() {
        artifacts::file_identity(path)?
    } else {
        Value::Null
    };
    if observed != *value {
        return Err(PyError::new(
            "RuntimeError",
            format!("Fixture file differs: {}", path.display()),
        ));
    }
    Ok(())
}

impl FileTransport for &Phone {
    fn inventory(&mut self, _: &str) -> std::result::Result<Value, PyError> {
        let files = artifacts::tree_manifest(&self.0, &[])?;
        let mut directories = BTreeSet::new();
        list_directories(&self.0, "", &mut directories).map_err(fixture_io)?;
        Ok(json!({"files": files, "directories": directories}))
    }

    fn write(
        &mut self,
        _: &str,
        name: &str,
        source: &Path,
        before: &Value,
        after: &Value,
    ) -> std::result::Result<(), PyError> {
        let path = self.0.join(artifacts::relative_path(&json!(name))?);
        expect_file(&path, before)?;
        copy_file(source, &path).map_err(fixture_io)?;
        expect_file(&path, after)
    }

    fn remove(&mut self, _: &str, name: &str, before: &Value) -> std::result::Result<(), PyError> {
        let path = self.0.join(artifacts::relative_path(&json!(name))?);
        expect_file(&path, before)?;
        fs::remove_file(path).map_err(fixture_io)
    }

    fn clear_temp(&mut self, _: &str, _: &str) -> std::result::Result<(), PyError> {
        Ok(())
    }

    fn directories(&mut self, _: &str, names: &[Value]) -> std::result::Result<(), PyError> {
        for name in names {
            let path = self.0.join(artifacts::relative_path(name)?);
            fs::create_dir_all(path).map_err(fixture_io)?;
        }
        Ok(())
    }
}

fn lifecycle(owner: &mut OwnedRun, state: &str) -> Result<()> {
    owner.update(json!({"lifecycle": state}).as_object().unwrap())?;
    Ok(())
}

fn action(
    store: &Arc<RunStore>,
    work: &Path,
    phone: &Phone,
    staged: Option<&Path>,
) -> Result<Vec<String>> {
    let remove = staged.is_none();
    let summary = staged
        .map(|path| -> Result<Value> {
            Ok(serde_json::from_slice(&fs::read(path.join(SUMMARY))?)?)
        })
        .transpose()?;
    let language = summary
        .as_ref()
        .and_then(|value| value["language"].as_str())
        .unwrap_or("en");
    let target = json!({"serial":"fixture", "android_user":0, "package":PACKAGE});
    let mut owner = OwnedRun::new(store, work, &target, None)?;
    owner.authorize(if remove { "remove" } else { "translate" }, language)?;
    lifecycle(&mut owner, "preparing")?;
    let child = SystemEnv.uuid4();
    owner.update(
        json!({"children": {"data_session":child}})
            .as_object()
            .unwrap(),
    )?;
    let session = owner.root.join("sessions").join(child);
    let recovery = session.join("recovery");
    copy_tree(&phone.0, &recovery)?;
    copy_tree(&recovery.join("packages"), &session.join(LAYER))?;
    let mut connected = phone;
    let mut snapshot = connected.inventory("")?;
    snapshot["target"] = target;
    fs::write(
        session.join("recovery-manifest.json"),
        artifacts::canonical_bytes(&snapshot)?,
    )?;
    lifecycle(&mut owner, "snapshot")?;
    let info = json!({"check":"windows remove"});
    let keep = owner.root.join("pristine");
    let restored = restore_pristine(&owner, &session, &keep, &info, &mut |_| ())?;
    let attempt = owned_attempt(&mut owner, &session, "build")?;
    let mut input = None;
    let (summary, rebuilt) = if let Some((staged, summary)) = staged.zip(summary) {
        if restored.rebuilt.is_none() || !restored.replaced.is_empty() {
            let _ = check_first_delta(&summary, &restored.replaced, &mut |_| ())?;
        }
        let payload = attempt.join("payload");
        fs::create_dir(&payload)?;
        for name in delta::package_files(staged)? {
            copy_file(&staged.join(&name), &payload.join(&name))?;
        }
        input = Some(payload);
        (summary, restored.rebuilt.unwrap_or_default())
    } else {
        let rebuilt = restored.rebuilt.ok_or("No pristine record for Remove")?;
        (json!({"packages":[], "removed":rebuilt}), rebuilt)
    };
    let root = Payload {
        owner: &owner,
        session: &session,
        attempt: &attempt,
        keep: &keep,
        info: info.clone(),
        remove,
    }
    .publish(&summary, input.as_deref(), &rebuilt, None, &mut |_| ())?;
    lifecycle(&mut owner, "staged")?;
    lifecycle(&mut owner, "applying")?;
    let mut tx = apply_checkpoint(&mut owner, phone, &session, &root, &keep, remove, info)?;
    tx.finalize(&keep, |_| Ok(()))?;
    drop(tx);
    lifecycle(&mut owner, "payload_verified")?;
    lifecycle(&mut owner, "normal_verified")?;
    lifecycle(&mut owner, "finalized")?;
    Ok(rebuilt)
}

fn check(pristine: &Path, staged: &Path, work: &Path) -> Result<Value> {
    let names = delta::package_files(staged)?;
    let packages: BTreeSet<_> = names
        .iter()
        .filter_map(|name| name.split_once('/').map(|(id, _)| id))
        .collect();
    if packages.is_empty() {
        return Err("The build has no staged packages".into());
    }
    let phone = Phone(work.join("phone"));
    fs::create_dir_all(phone.0.join("Watchdog"))?;
    for id in &packages {
        copy_tree(&pristine.join(id), &phone.0.join("packages").join(id))?;
    }
    let root = phone.0.join("packages");
    let before = package_hashes(&root)?;
    let store = Arc::new(RunStore::new(
        &work.join("fixture-state"),
        Arc::new(SystemEnv),
    )?);
    let started = Instant::now();
    action(&store, work, &phone, Some(staged))?;
    let installed = package_hashes(&root)?;
    let changed: Vec<_> = installed
        .iter()
        .filter(|(name, hash)| before.get(*name) != Some(*hash))
        .map(|(name, _)| name.clone())
        .collect();
    if changed.is_empty() {
        return Err("Install changed no file".into());
    }
    for name in &names {
        if installed.get(name) != Some(&delta::sha256_file(&staged.join(name))?) {
            return Err(format!("Installed bytes differ from the stage: {name}").into());
        }
    }
    let installed_at = Instant::now();
    let mut removed = action(&store, work, &phone, None)?;
    removed.sort_unstable();
    if package_hashes(&root)? != before {
        return Err("Package bytes differ from pristine after Remove".into());
    }
    if removed != changed {
        return Err(format!(
            "Removed files differ from the Install changes: {removed:?} vs {changed:?}"
        )
        .into());
    }
    let keep = work.join("pristine");
    if read_delta(&keep, delta::DELTA_NAME)?.is_some()
        || read_delta(&keep, hokace_core::translation_payload::PENDING_DELTA)?.is_some()
    {
        return Err("A pristine delta remains after Remove".into());
    }
    Ok(
        json!({"packages": packages.len(), "files": before.len(), "changed": changed.len(),
        "removed": removed.len(), "install_s": installed_at.duration_since(started).as_secs_f64().round(),
        "remove_s": installed_at.elapsed().as_secs_f64().round()}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_files(root: &Path, files: &[(&str, &[u8])]) -> io::Result<()> {
        for (name, bytes) in files {
            let path = root.join(name);
            fs::create_dir_all(path.parent().expect("fixture file parent"))?;
            fs::write(path, bytes)?;
        }
        Ok(())
    }

    fn stage(path: &Path, language: &str, files: &[(&str, &[u8])]) -> Result<()> {
        write_files(path, files)?;
        let summary = json!({"counts":{"tables":2}, "text_skipped":[], "language":language,
            "packages":[{"package_id":"1", "mode":"full", "stage_report":{"replacement_count":2}}]});
        fs::write(path.join(SUMMARY), serde_json::to_vec(&summary)?)?;
        Ok(())
    }

    #[test]
    fn switches_languages_and_reinstalls_after_remove() -> Result<()> {
        let dir = std::env::temp_dir().join(SystemEnv.uuid4());
        fs::create_dir(&dir)?;
        let fixture = Fixture(pyos::resolve(&dir));
        let work = &fixture.0;
        let phone = Phone(work.join("phone"));
        let packages = phone.0.join("packages");
        let store = Arc::new(RunStore::new(
            &work.join("fixture-state"),
            Arc::new(SystemEnv),
        )?);
        let table = "1/1_0.db";
        let texture = "15/15_0.db";
        let raw = (0..=255_u8).cycle().take(131_072).collect::<Vec<_>>();
        let image = b"texture".repeat(900);
        write_files(
            &packages,
            &[
                (table, &raw),
                ("1/1.db", &b"index".repeat(400)),
                (texture, &image),
            ],
        )?;
        let pristine = package_hashes(&packages)?;
        let english = work.join("en");
        let indonesian = work.join("id");
        let en_table = [b"EN".repeat(100), raw[200..].to_vec(), b"added".to_vec()].concat();
        let en_image = [&image[..], b"x"].concat();
        let id_table = [b"ID".repeat(300), raw[600..].to_vec()].concat();
        stage(&english, "en", &[(table, &en_table), (texture, &en_image)])?;
        stage(&indonesian, "id", &[(table, &id_table)])?;

        assert!(action(&store, work, &phone, Some(&english))?.is_empty());
        let installed_en = package_hashes(&packages)?;
        assert_eq!(fs::read(packages.join(table))?, en_table);
        assert_eq!(fs::read(packages.join(texture))?, en_image);
        let keep = work.join("pristine");
        assert!(read_delta(&keep, delta::DELTA_NAME)?.is_some());

        let mut rebuilt = action(&store, work, &phone, Some(&indonesian))?;
        rebuilt.sort_unstable();
        assert_eq!(rebuilt, [table, texture]);
        assert_eq!(fs::read(packages.join(table))?, id_table);
        assert_eq!(fs::read(packages.join(texture))?, image);
        let installed_id = package_hashes(&packages)?;

        assert_eq!(action(&store, work, &phone, Some(&english))?, [table]);
        assert_eq!(package_hashes(&packages)?, installed_en);
        let mut removed = action(&store, work, &phone, None)?;
        removed.sort_unstable();
        assert_eq!(removed, [table, texture]);
        assert_eq!(package_hashes(&packages)?, pristine);
        assert!(read_delta(&keep, delta::DELTA_NAME)?.is_none());
        assert!(read_delta(&keep, hokace_core::translation_payload::PENDING_DELTA)?.is_none());

        let fresh = work.join("fresh");
        fs::create_dir(&fresh)?;
        let fresh_store = Arc::new(RunStore::new(
            &fresh.join("fixture-state"),
            Arc::new(SystemEnv),
        )?);
        let error = action(&fresh_store, &fresh, &phone, None).unwrap_err();
        assert_eq!(error.to_string(), "No pristine record for Remove");
        assert_eq!(package_hashes(&packages)?, pristine);
        assert!(action(&store, work, &phone, Some(&indonesian))?.is_empty());
        assert_eq!(package_hashes(&packages)?, installed_id);

        let newer_table = [&raw[..], b"v2"].concat();
        let newer_image = [&image[..], b"v2"].concat();
        let newer_index = [b"index".repeat(400), b"v2".to_vec()].concat();
        write_files(
            &packages,
            &[
                (table, &newer_table),
                ("1/1.db", &newer_index),
                (texture, &newer_image),
            ],
        )?;
        let newer = package_hashes(&packages)?;
        let staged_update = work.join("en-new");
        let translated_update = [b"EN".as_slice(), &newer_table[2..]].concat();
        stage(&staged_update, "en", &[(table, &translated_update)])?;
        assert!(action(&store, work, &phone, Some(&staged_update))?.is_empty());
        assert_eq!(fs::read(packages.join(table))?, translated_update);
        assert_eq!(action(&store, work, &phone, None)?, [table]);
        assert_eq!(package_hashes(&packages)?, newer);
        Ok(())
    }
}

fn run() -> Result<bool> {
    let usage = "Usage: check_windows_remove --pristine <builtin-dir> --staged <build-output> [--staged <second-output>] --work <empty-dir>";
    let mut args = env::args_os().skip(1);
    let (mut pristine, mut outputs, mut work) = (None, Vec::new(), None);
    while let Some(flag) = args.next() {
        match flag.to_str() {
            Some("--pristine") if pristine.is_none() => pristine = args.next().map(PathBuf::from),
            Some("--staged") => outputs.push(args.next().map(PathBuf::from).ok_or(usage)?),
            Some("--work") if work.is_none() => work = args.next().map(PathBuf::from),
            _ => return Err(usage.into()),
        }
    }
    let (Some(pristine), Some(work)) = (pristine, work) else {
        return Err(usage.into());
    };
    if outputs.is_empty() {
        return Err(usage.into());
    }
    let work = pyos::resolve(&work);
    let pristine = pyos::resolve(&pristine);
    let outputs: Vec<_> = outputs.iter().map(|path| pyos::resolve(path)).collect();
    if std::iter::once(&pristine)
        .chain(&outputs)
        .any(|input| pyos::is_relative_to(&work, input) || pyos::is_relative_to(input, &work))
    {
        return Err("The work directory must be separate from the inputs".into());
    }
    fs::create_dir_all(&work)?;
    if fs::read_dir(&work)?.next().is_some() {
        return Err("--work must be empty or absent".into());
    }
    let mut passed = true;
    for (index, staged) in outputs.iter().enumerate() {
        let folder = work.join(index.to_string());
        fs::create_dir(&folder)?;
        match check(&pristine, staged, &folder) {
            Ok(result) => {
                fs::remove_dir_all(&folder)?;
                println!("PASS {} {result}", staged.display());
            }
            Err(error) => {
                passed = false;
                eprintln!("FAIL {} {error}", staged.display());
            }
        }
    }
    Ok(passed)
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
