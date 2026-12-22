//! The saved game APKs under `preparations/` and `recovery/` (file half of `ApkPreparation.kt`).
//!
//! Preparing new APKs is not here: it streams the installed app from the phone. This module reads,
//! shares and releases what earlier preparations saved.

use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, OpenOptions, TryLockError},
    path::{Path, PathBuf},
};

use super::storage_budget::free_space_label;
use crate::android_stores::{
    ApkIdentity, EmergencyRestoreStore, FirstSetupJournal, PatchPhase, PatchRequestStore,
    PreparedPreparation, RecoveryStore, RootPrepared, RunStore, SessionJournal, StoreError,
    durable_files,
    policy::{is_valid_sha256, sha256_file, sha256_hex},
};

const BUSY: &str = "An APK preparation is running";

fn integrity(message: &str) -> StoreError {
    StoreError::Integrity(message.to_owned())
}

fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|found| found.file_type().is_symlink())
}

fn folders(root: &Path) -> Vec<PathBuf> {
    let mut found: Vec<_> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    found.sort();
    found
}

/// Device and file number: two paths with the same pair already share their bytes.
#[cfg(unix)]
fn file_number(path: &Path) -> std::io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let found = fs::metadata(path)?;
    Ok((found.dev(), found.ino()))
}

#[cfg(windows)]
fn file_number(path: &Path) -> std::io::Result<(u64, u64)> {
    let found = winapi_util::file::information(File::open(path)?)?;
    Ok((found.volume_serial_number(), found.file_index()))
}

#[cfg(unix)]
fn read_only(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|found| found.permissions().mode() & 0o222 == 0)
}

#[cfg(windows)]
fn read_only(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|found| found.permissions().readonly())
}

/// Android's SELinux policy may deny hard links, so the copy then becomes a link to the retained file.
fn link(retained: &Path, shared: &Path) -> std::io::Result<()> {
    let hard = fs::hard_link(retained, shared);
    #[cfg(unix)]
    if hard.is_err() {
        return std::os::unix::fs::symlink(fs::canonicalize(retained)?, shared);
    }
    hard
}

pub struct SavedApks {
    files_dir: PathBuf,
}

impl SavedApks {
    pub fn new(files_dir: &Path) -> Result<Self, StoreError> {
        Ok(Self {
            files_dir: fs::canonicalize(files_dir)?,
        })
    }

    pub fn preparations(&self) -> PathBuf {
        self.files_dir.join("preparations")
    }

    /// Every preparation that finished, as its id and folder.
    pub fn newest_first(&self) -> Vec<(String, PathBuf)> {
        let mut found: Vec<_> = folders(&self.preparations())
            .into_iter()
            .filter(|folder| {
                folder.is_dir() && !is_link(folder) && folder.join("receipt.json").is_file()
            })
            .filter_map(|folder| {
                let changed = fs::metadata(&folder).ok()?.modified().ok()?;
                let id = folder.file_name()?.to_str()?.to_owned();
                Some((changed, id, folder))
            })
            .collect();
        found.sort_by_key(|(changed, _, _)| std::cmp::Reverse(*changed));
        found
            .into_iter()
            .map(|(_, id, folder)| (id, folder))
            .collect()
    }

    /// Hold `preparation.lock` while new APKs are prepared.
    pub fn lock_for_preparation(&self) -> Result<File, StoreError> {
        self.lock()?
            .ok_or_else(|| StoreError::LockBusy("Another APK preparation is running".to_owned()))
    }

    /// `None` while another preparation holds `preparation.lock`.
    fn lock(&self) -> Result<Option<File>, StoreError> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.files_dir.join("preparation.lock"))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }

    /// Re-read one shell preparation and every APK it names.
    pub fn load(
        &self,
        id: &str,
        read_apk: impl Fn(&Path) -> Result<ApkIdentity, StoreError>,
    ) -> Result<PreparedPreparation, StoreError> {
        let receipt = PatchRequestStore::new(self.files_dir.clone())?.load_receipt(id)?;
        let (Some(normal), Some(access), Some(engine_id)) =
            (receipt.normal, receipt.access, receipt.engine_id)
        else {
            return Err(integrity("Not a shell preparation"));
        };
        let original = receipt.source;
        if original.debuggable {
            return Err(integrity("A debug APK cannot be a saved source"));
        }
        if original.package != normal.package
            || original.version_code != normal.version_code
            || original.version_name != normal.version_name
        {
            return Err(integrity("Source and recovery versions differ"));
        }
        // The APK content is verified below; a snapshot or translation update must not rebuild it.
        if !is_valid_sha256(&engine_id) {
            return Err(integrity("Invalid preparation provenance"));
        }
        if RecoveryStore::new(&self.files_dir).verify(&normal.sha256, &read_apk)? != normal {
            return Err(integrity("Saved normal game APK changed"));
        }
        if !access.debuggable
            || access.certificate_sha256 != normal.certificate_sha256
            || access.version_code != normal.version_code
            || access.version_name != normal.version_name
        {
            return Err(integrity("Saved access APK does not match its normal APK"));
        }
        let directory = self.preparations().join(id);
        if read_apk(&directory.join("apks").join("access.apk"))? != access {
            return Err(integrity("Saved access APK changed"));
        }
        let source = receipt.installed_source.unwrap_or_else(|| original.clone());
        if source != original && source != normal {
            return Err(integrity("Cached installed source is unrelated"));
        }
        let bytes = durable_files::read_committed(&directory.join("receipt.json"))?;
        Ok(PreparedPreparation {
            id: id.to_owned(),
            directory,
            receipt_sha256: sha256_hex(&bytes),
            source,
            normal,
            access,
            engine_id,
        })
    }

    /// Re-read one Root preparation: only a copy of the installed game app.
    pub fn load_root(
        &self,
        id: &str,
        read_apk: impl Fn(&Path) -> Result<ApkIdentity, StoreError>,
    ) -> Result<RootPrepared, StoreError> {
        let receipt = PatchRequestStore::new(self.files_dir.clone())?.load_receipt(id)?;
        if !receipt.root {
            return Err(integrity("Not a root preparation"));
        }
        let prepared = RootPrepared {
            directory: self.preparations().join(id),
            installed: receipt.source,
        };
        if read_apk(&prepared.apk())? != prepared.installed {
            return Err(integrity("Saved game app copy changed"));
        }
        Ok(prepared)
    }

    /// Cheap pre-check: whether `preparations/` contains any releasable shell `original.apk` or
    /// any folder made for a game version other than `(version_code, version_name)`. Avoids
    /// hashing ~2.4 GB APKs on no-op `free_space(false)` calls. Root preparations keep their
    /// current-version `original.apk` as their sole saved copy.
    pub fn has_unneeded_candidates(&self, version_code: u64, version_name: &str) -> bool {
        let Ok(requests) = PatchRequestStore::new(self.files_dir.clone()) else {
            return true;
        };
        for folder in folders(&self.preparations()) {
            if !folder.is_dir() || is_link(&folder) || !folder.join("receipt.json").is_file() {
                continue;
            }
            let id = folder
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let Ok(receipt) = requests.load_receipt(&id) else {
                continue;
            };
            if receipt.root {
                continue;
            }
            if fs::symlink_metadata(folder.join("original.apk")).is_ok() {
                return true;
            }
            if receipt.normal.is_some_and(|normal| {
                normal.version_code != version_code || normal.version_name != version_name
            }) {
                return true;
            }
        }
        false
    }

    /// Remove unfinished preparation folders without `receipt.json` when no retained link points
    /// into them. Holds the preparation lock so an active preparation is never disturbed.
    pub fn release_abandoned(&self, report: &mut dyn FnMut(&str)) {
        let Ok(Some(_lock)) = self.lock() else {
            return;
        };
        let root = self.preparations();
        let roots = ["recovery", "sessions", "preparations"].map(|name| self.files_dir.join(name));
        let Some(linked) = super::session_cleanup::link_targets(&roots, &HashSet::new()) else {
            return;
        };
        let mut freed = 0u64;
        for folder in fs::read_dir(&root).into_iter().flatten().flatten() {
            let path = folder.path();
            let plain = folder.file_type().is_ok_and(|kind| kind.is_dir());
            let Ok(canonical) = fs::canonicalize(&path) else {
                continue;
            };
            if !plain
                || fs::symlink_metadata(path.join("receipt.json")).is_ok()
                || linked.iter().any(|target| target.starts_with(&canonical))
            {
                continue;
            }
            match durable_files::delete_tree(&path) {
                Ok(bytes) => freed += bytes,
                Err(_) => {
                    report("Could not remove an unfinished earlier preparation; keeping it");
                }
            }
        }
        if freed > 0 {
            let _ = durable_files::sync_directory(&root);
            report(&format!(
                "Freed {} left by unfinished earlier preparations",
                label(freed)
            ));
        }
    }

    /// Free saved APKs that `installed`, verified as the installed normal build, can no longer use:
    /// each saved official source, and each preparation for another game version.
    ///
    /// `in_use` is the preparation a run is using. Nothing happens while a preparation runs, a folder
    /// whose receipt will not read stays, and nothing a retained APK path links to is deleted.
    pub fn release_unneeded(
        &self,
        installed: &ApkIdentity,
        in_use: Option<&Path>,
        report: &mut dyn FnMut(&str),
    ) -> Result<(), StoreError> {
        installed.require_recovery()?;
        let Some(_lock) = self.lock()? else {
            return Ok(());
        };
        let root = self.preparations();
        let in_use = in_use.map(fs::canonicalize).transpose()?;
        let completed = self.completion_sources();
        let requests = PatchRequestStore::new(self.files_dir.clone())?;
        let found: Vec<_> = folders(&root)
            .into_iter()
            .filter(|folder| {
                folder.is_dir() && !is_link(folder) && folder.join("receipt.json").is_file()
            })
            .collect();
        let used = |folder: &Path| in_use.is_some() && fs::canonicalize(folder).ok() == in_use;
        let name = |folder: &Path| {
            let name = folder.file_name().unwrap_or_default();
            name.to_string_lossy().into_owned()
        };
        let stale: HashSet<_> = found
            .iter()
            .filter(|folder| {
                !used(folder)
                    && requests
                        .load_receipt(&name(folder))
                        .ok()
                        .and_then(|receipt| receipt.normal)
                        .is_some_and(|normal| {
                            normal.version_code != installed.version_code
                                || normal.version_name != installed.version_name
                        })
            })
            .cloned()
            .collect();
        let retained = ["recovery", "sessions"]
            .iter()
            .flat_map(|root| folders(&self.files_dir.join(root)))
            .chain(found.iter().filter(|f| !stale.contains(*f)).cloned());
        let linked: Vec<_> = retained
            .flat_map(|folder| {
                ["normal.apk", "access.apk", "apks/access.apk"].map(|name| folder.join(name))
            })
            .filter(|path| is_link(path))
            .filter_map(|path| fs::canonicalize(path).ok())
            .collect();
        let protects = |path: &Path| {
            fs::canonicalize(path)
                .is_ok_and(|target| linked.iter().any(|link| link.starts_with(&target)))
        };
        let (mut sources, mut versions) = (0, 0);
        for folder in &found {
            if stale.contains(folder) && !protects(folder) {
                let removed = durable_files::delete_tree(folder).and_then(|bytes| {
                    versions += bytes;
                    durable_files::sync_directory(&root)
                });
                if removed.is_err() {
                    report("Could not remove saved APKs of an older game version; keeping them");
                }
                continue;
            }
            let source = folder.join("original.apk");
            let is_root = requests
                .load_receipt(&name(folder))
                .ok()
                .is_some_and(|receipt| receipt.root);
            if is_root
                || used(folder)
                || completed.contains(&name(folder))
                || fs::symlink_metadata(&source).is_err()
                || protects(&source)
            {
                continue;
            }
            let removed = durable_files::delete_tree(&source).and_then(|bytes| {
                sources += bytes;
                durable_files::sync_directory(folder)
            });
            if removed.is_err() {
                report("Could not remove a saved original game APK; keeping it");
            }
        }
        if sources > 0 {
            report(&format!(
                "Freed {}: removed the saved original game APK, which the installed game no longer needs",
                label(sources)
            ));
        }
        if versions > 0 {
            report(&format!(
                "Freed {}: removed saved APKs made for an older game version",
                label(versions)
            ));
        }
        Ok(())
    }

    /// Reusing a completed output needs the real original source, so those preparations keep theirs.
    fn completion_sources(&self) -> HashSet<String> {
        let Ok(runs) = RunStore::new(&self.files_dir) else {
            return HashSet::new();
        };
        folders(&self.files_dir.join("sessions"))
            .into_iter()
            .filter(|session| session.join("completion-receipt.json").is_file())
            .filter_map(|session| {
                let journal = SessionJournal::load(&session).ok()?;
                let run = runs.load(journal.run_id()?).ok()?;
                let complete = run.lifecycle == "complete"
                    && journal.phase() == PatchPhase::Complete
                    && !run.stop_requested;
                let id = run.preparation?["id"].as_str()?.to_owned();
                complete.then_some(id)
            })
            .collect()
    }

    /// Free up space's opt-in: remove every preparation and saved normal APK. The caller verified the
    /// installed game as `installed` and holds the coordinator lock. Returns whether everything went.
    pub fn remove_saved(
        &self,
        installed: &ApkIdentity,
        report: &mut dyn FnMut(&str),
    ) -> Result<bool, StoreError> {
        installed.require_recovery()?;
        let Some(_lock) = self.lock()? else {
            return Err(StoreError::LockBusy(BUSY.to_owned()));
        };
        if !SessionJournal::pending(&self.files_dir.join("sessions"))?.is_empty() {
            return Err(StoreError::Conflict(
                "Recover the interrupted patch before removing the saved game apps".to_owned(),
            ));
        }
        if !FirstSetupJournal::pending(&self.files_dir)?.is_empty() {
            return Err(StoreError::Conflict(
                "Finish or recover first-time setup before removing the saved game apps".to_owned(),
            ));
        }
        EmergencyRestoreStore::new(self.files_dir.clone()).require_resolved()?;
        let (mut freed, mut complete) = (0, true);
        for name in ["preparations", "recovery"] {
            let root = self.files_dir.join(name);
            for folder in folders(&root) {
                match durable_files::delete_tree(&folder) {
                    Ok(bytes) => freed += bytes,
                    Err(_) => complete = false,
                }
            }
            if root.is_dir() {
                let _ = durable_files::sync_directory(&root);
            }
        }
        if freed > 0 {
            report(&format!(
                "Freed {}: removed the saved game apps; the next patch prepares them again",
                label(freed)
            ));
        }
        if !complete {
            report("Could not remove some saved game apps; keeping them");
        }
        Ok(complete)
    }

    /// On a measured shortage, let byte-identical saved APKs share one file. Every path and recovery
    /// receipt stays valid. Skipped while a preparation runs.
    pub fn share_duplicates(
        &self,
        read_apk: impl Fn(&Path) -> Result<ApkIdentity, StoreError>,
        report: &mut dyn FnMut(&str),
    ) -> Result<(), StoreError> {
        if let Some(_lock) = self.lock()? {
            self.share_locked(read_apk, &|| true, report);
        }
        Ok(())
    }

    /// [`Self::share_duplicates`] for a preparation that holds the lock already. It ends early once
    /// `proceed` says no.
    pub fn share_locked(
        &self,
        read_apk: impl Fn(&Path) -> Result<ApkIdentity, StoreError>,
        proceed: &dyn Fn() -> bool,
        report: &mut dyn FnMut(&str),
    ) {
        let mut saved = Vec::new();
        for root in ["recovery", "preparations"] {
            apks_under(&self.files_dir.join(root), &mut saved);
        }
        // Pre-filter by byte length and distinct (dev, ino) so non-duplicate ~2.4 GB APKs are
        // never SHA-256 hashed or parsed via JNI.
        let mut buckets: HashMap<u64, Vec<(PathBuf, Option<(u64, u64)>)>> = HashMap::new();
        for file in saved.into_iter().filter(|file| read_only(file)) {
            let Ok(meta) = fs::metadata(&file) else {
                continue;
            };
            let id = file_number(&file).ok();
            buckets.entry(meta.len()).or_default().push((file, id));
        }
        let mut retained: HashMap<String, PathBuf> = HashMap::new();
        let mut reclaimed = 0;
        for candidates in buckets.into_values() {
            if candidates.len() < 2 {
                continue;
            }
            let distinct_inodes: HashSet<(u64, u64)> =
                candidates.iter().filter_map(|(_, id)| *id).collect();
            let has_unknown = candidates.iter().any(|(_, id)| id.is_none());
            if !has_unknown && distinct_inodes.len() < 2 {
                continue;
            }
            for (file, _) in candidates {
                if !proceed() {
                    break;
                }
                let Ok(identity) = read_apk(&file) else {
                    continue;
                };
                let Some(kept) = retained.get(&identity.sha256) else {
                    retained.insert(identity.sha256, file);
                    continue;
                };
                match share(kept, &file, &identity.sha256) {
                    Ok(freed) => reclaimed += freed,
                    Err(_) => report("Could not share a duplicate APK; keeping its saved copy"),
                }
            }
        }
        if reclaimed > 0 {
            report(&format!(
                "Freed {} by sharing identical saved APKs. Recovery copies kept.",
                label(reclaimed)
            ));
        }
    }
}

fn label(bytes: u64) -> String {
    free_space_label(i64::try_from(bytes).unwrap_or(i64::MAX))
}

/// Regular `.apk` files only: a link already shares its bytes.
fn apks_under(folder: &Path, found: &mut Vec<PathBuf>) {
    for path in folders(folder) {
        let Ok(kind) = fs::symlink_metadata(&path).map(|found| found.file_type()) else {
            continue;
        };
        if kind.is_dir() {
            apks_under(&path, found);
        } else if kind.is_file() && path.extension().is_some_and(|name| name == "apk") {
            found.push(path);
        }
    }
}

/// Replace `file` by a link to `kept`, checked before the swap. Returns the bytes this frees.
fn share(kept: &Path, file: &Path, sha256: &str) -> Result<u64, StoreError> {
    let (left, right) = (file_number(kept)?, file_number(file)?);
    if left.0 != right.0 || left.1 == right.1 {
        return Ok(0);
    }
    let parent = file.parent().ok_or_else(|| integrity("Invalid APK path"))?;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let temporary = parent.join(format!("{name}.dedupe-{}", durable_files::new_uuid_v4()?));
    let swapped = (|| {
        link(kept, &temporary)?;
        durable_files::sync_directory(parent)?;
        if sha256_file(&temporary)? != sha256 {
            return Err(integrity("Shared APK hash differs"));
        }
        let freed = match durable_files::link_count(file)? {
            1 => fs::metadata(file)?.len(),
            _ => 0,
        };
        fs::rename(&temporary, file)?;
        durable_files::sync_directory(parent)?;
        Ok(freed)
    })();
    if swapped.is_err() && fs::symlink_metadata(&temporary).is_ok() {
        let _ = fs::remove_file(&temporary);
    }
    swapped
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::android_stores::{
        GAME_PACKAGE, GAME_SIGNER_CERTIFICATE_SHA256, boundary_fixtures::temp_dir,
    };

    const OLD: &str = "bd2b4fb7-e4f4-4d00-ab5d-224cbc14c0f6";
    const NOW: &str = "1049965b-5d49-4b2e-94d1-fe596dd18ffb";

    /// Each fake APK is `<version code> <kind>`.
    fn read(path: &Path) -> Result<ApkIdentity, StoreError> {
        let bytes = fs::read(path)?;
        let text = String::from_utf8(bytes.clone()).unwrap();
        let (version, kind) = text.split_once(' ').unwrap();
        Ok(ApkIdentity {
            bytes: bytes.len() as u64,
            sha256: sha256_hex(&bytes),
            package: GAME_PACKAGE.to_owned(),
            version_code: version.parse().unwrap(),
            version_name: version.to_owned(),
            certificate_sha256: if kind == "official" {
                "e".repeat(64)
            } else {
                GAME_SIGNER_CERTIFICATE_SHA256.to_owned()
            },
            debuggable: kind == "access",
        })
    }

    fn put(path: &Path, text: &str) -> ApkIdentity {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
        let mut permissions = fs::metadata(path).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(path, permissions).unwrap();
        read(path).unwrap()
    }

    fn prepare(files: &Path, id: &str, version: u64) -> ApkIdentity {
        let folder = files.join("preparations").join(id);
        let source = put(&folder.join("original.apk"), &format!("{version} official"));
        let access = put(
            &folder.join("apks/access.apk"),
            &format!("{version} access"),
        );
        let text = format!("{version} normal");
        let recovery = files.join("recovery").join(sha256_hex(text.as_bytes()));
        let normal = put(&recovery.join("normal.apk"), &text);
        fs::write(recovery.join("identity.json"), normal.to_json().to_string()).unwrap();
        let receipt = json!({
            "schema": 1, "source": source.to_json(), "normal": normal.to_json(),
            "access": access.to_json(), "engine_id": "a".repeat(64), "label_warning": false,
        });
        fs::write(folder.join("receipt.json"), receipt.to_string()).unwrap();
        normal
    }

    #[test]
    fn a_preparation_loads_only_while_its_apks_are_unchanged() {
        let files = temp_dir("saved-load");
        let normal = prepare(&files, NOW, 2);
        let saved = SavedApks::new(&files).unwrap();
        let loaded = saved.load(NOW, read).unwrap();
        assert_eq!(loaded.normal, normal);
        assert!(loaded.requires_signature_conversion());
        assert!(saved.load_root(NOW, read).is_err());

        let access = loaded.access_file();
        fs::remove_file(&access).unwrap();
        put(&access, "3 access");
        let changed = saved.load(NOW, read).unwrap_err();
        assert!(changed.to_string().contains("Saved access APK changed"));
    }

    #[test]
    fn a_root_preparation_is_one_checked_copy() {
        let files = temp_dir("saved-root");
        let folder = files.join("preparations").join(NOW);
        let installed = put(&folder.join("original.apk"), "2 official");
        let receipt = json!({"schema": 1, "root": true, "source": installed.to_json()});
        fs::write(folder.join("receipt.json"), receipt.to_string()).unwrap();
        let saved = SavedApks::new(&files).unwrap();
        assert_eq!(saved.load_root(NOW, read).unwrap().installed, installed);
        assert!(saved.load(NOW, read).is_err());
    }

    #[test]
    fn only_sources_and_other_versions_are_released() {
        let files = temp_dir("saved-release");
        prepare(&files, OLD, 1);
        let installed = prepare(&files, NOW, 2);
        let saved = SavedApks::new(&files).unwrap();
        let (old, now) = (
            files.join("preparations").join(OLD),
            files.join("preparations").join(NOW),
        );
        let mut lines = Vec::new();
        let mut report = |line: &str| lines.push(line.to_owned());

        // A running preparation holds the lock: nothing goes.
        let lock = saved.lock().unwrap().unwrap();
        saved
            .release_unneeded(&installed, None, &mut report)
            .unwrap();
        assert!(old.is_dir());
        drop(lock);

        // The folder in use keeps even its source.
        saved
            .release_unneeded(&installed, Some(&now), &mut report)
            .unwrap();
        assert!(!old.exists());
        assert!(now.join("original.apk").is_file());

        saved
            .release_unneeded(&installed, None, &mut report)
            .unwrap();
        assert!(!now.join("original.apk").exists());
        assert!(now.join("apks/access.apk").is_file());
        assert_eq!(fs::read_dir(files.join("recovery")).unwrap().count(), 2);
        assert_eq!(lines.len(), 2, "{lines:?}");

        let access = read(&now.join("apks/access.apk")).unwrap();
        assert!(saved.release_unneeded(&access, None, &mut |_| ()).is_err());
    }

    #[test]
    fn removing_the_saved_apps_waits_for_a_running_preparation() {
        let files = temp_dir("saved-remove");
        let installed = prepare(&files, NOW, 2);
        let saved = SavedApks::new(&files).unwrap();
        let lock = saved.lock().unwrap().unwrap();
        assert!(matches!(
            saved.remove_saved(&installed, &mut |_| ()),
            Err(StoreError::LockBusy(_))
        ));
        drop(lock);
        assert!(saved.remove_saved(&installed, &mut |_| ()).unwrap());
        for root in ["preparations", "recovery"] {
            assert_eq!(fs::read_dir(files.join(root)).unwrap().count(), 0);
        }
    }

    #[test]
    fn identical_apks_share_one_file_once() {
        let files = temp_dir("saved-share");
        prepare(&files, NOW, 2);
        // The installed game was the normal build already, so its source has the same bytes.
        let source = files.join("preparations").join(NOW).join("original.apk");
        fs::remove_file(&source).unwrap();
        let normal = put(&source, "2 normal");
        let recovery = files
            .join("recovery")
            .join(&normal.sha256)
            .join("normal.apk");
        assert_ne!(
            file_number(&source).unwrap(),
            file_number(&recovery).unwrap()
        );

        let saved = SavedApks::new(&files).unwrap();
        let mut lines = Vec::new();
        for _ in 0..2 {
            saved
                .share_duplicates(read, &mut |line| lines.push(line.to_owned()))
                .unwrap();
        }
        assert_eq!(read(&source).unwrap(), normal);
        assert_eq!(read(&recovery).unwrap(), normal);
        assert_eq!(fs::read_dir(source.parent().unwrap()).unwrap().count(), 3);
        // Windows refuses to rename over a read-only file, so there both copies must survive.
        let shared = file_number(&source).unwrap() == file_number(&recovery).unwrap();
        assert_eq!(shared, cfg!(unix));
        if shared {
            assert_eq!(lines.len(), 1, "{lines:?}");
            assert!(lines[0].starts_with("Freed <1 MB by sharing"), "{lines:?}");
        }
    }

    #[test]
    fn share_duplicates_skips_hashing_distinct_size_apks() {
        let files = temp_dir("saved-distinct-sizes");
        let saved = SavedApks::new(&files).unwrap();
        let a = files.join("recovery").join("a".repeat(64)).join("normal.apk");
        let b = files.join("preparations").join(NOW).join("original.apk");
        let c = files.join("preparations").join(NOW).join("apks/access.apk");
        for (path, body) in [
            (&a, "1 short"),
            (&b, "1 medium-length-body"),
            (&c, "1 much-longer-different-size-body"),
        ] {
            put(path, body);
            let mut perms = fs::metadata(path).unwrap().permissions();
            perms.set_readonly(true);
            fs::set_permissions(path, perms).unwrap();
        }
        let reads = std::sync::atomic::AtomicUsize::new(0);
        saved
            .share_duplicates(
                |path| {
                    reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    read(path)
                },
                &mut |_| (),
            )
            .unwrap();
        assert_eq!(reads.load(std::sync::atomic::Ordering::SeqCst), 0);
    }
}
