//! Prepare the saved game APKs before any game change is offered (port of `ApkPreparation.kt`'s
//! `prepare` and `prepareRoot`). [`super::saved_apks`] reads and releases what this saves.

use std::{
    collections::HashSet,
    fs::{self, File},
    path::{Path, PathBuf},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use serde_json::{Value, json};

use super::{
    apk_verifier::verify_installed,
    engine::{CoordinatorEngine, CoordinatorError, CoordinatorPlatform, Outcome, require},
    saved_apks::SavedApks,
    session_cleanup::{SessionCleanup, link_targets},
    storage_budget::{free_space_label, replaced_game_apks_report, require_available_with},
    worker::{AndroidWorker, PackageMetadataProvider},
};
use crate::{
    android_stores::{
        ApkIdentity, FirstSetupJournal, GAME_SIGNER_CERTIFICATE_SHA256, MAX_APK_BYTES,
        PreparedPreparation, RecoveryStore, RootPrepared, RunStore, SessionJournal, StoreError,
        durable_files,
        policy::{sha256_file, sha256_hex},
        receipts,
        recovery_store::set_read_only,
    },
    apk_preparation::apk_manifest,
    axml,
};

const SOURCE: &str = "original.apk";

/// Called between steps: refuses once the action is stopped or the worker is lost.
pub type Proceed<'p> = &'p dyn Fn() -> Outcome<()>;

pub struct PreparationHost<'a> {
    pub files_dir: PathBuf,
    pub runs: RunStore,
    pub worker: &'a dyn AndroidWorker,
    pub metadata: &'a dyn PackageMetadataProvider,
    pub platform: &'a dyn CoordinatorPlatform,
    pub engine: &'a dyn CoordinatorEngine,
    pub report: &'a (dyn Fn(&str) + Sync),
}

pub struct ApkPreparation<'a> {
    pub(super) host: PreparationHost<'a>,
    cancelled: AtomicBool,
    /// Why the provider went away, which a cancelled preparation reports as its error.
    lost: Mutex<Option<String>>,
}

impl<'a> ApkPreparation<'a> {
    pub fn new(host: PreparationHost<'a>) -> Self {
        Self {
            host,
            cancelled: AtomicBool::new(false),
            lost: Mutex::new(None),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn interrupted(&self, reason: &str) {
        self.lost
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert_with(|| reason.to_owned());
        self.cancel();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn lost(&self) -> Option<String> {
        self.lost
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(super) fn report(&self, line: &str) {
        (self.host.report)(line);
    }

    fn saved(&self) -> Outcome<SavedApks> {
        Ok(SavedApks::new(&self.host.files_dir)?)
    }

    fn read_apk(&self, path: &Path) -> Result<ApkIdentity, StoreError> {
        self.host.platform.read_apk(path)
    }

    fn is_installed(&self, identity: &ApkIdentity) -> bool {
        verify_installed(self.host.worker, self.host.metadata, identity).is_ok()
    }

    /// Nothing unfinished may still need the files a preparation replaces or frees.
    fn require_no_unfinished_work(&self) -> Outcome<()> {
        require(
            FirstSetupJournal::pending(&self.host.files_dir)?.is_empty(),
            "Finish or recover first-time setup before preparing more game files",
        )?;
        require(
            SessionJournal::pending(&self.host.files_dir.join("sessions"))?.is_empty(),
            "Recover the interrupted patch before preparing more game files",
        )
    }

    fn installed_bytes(&self) -> Outcome<u64> {
        let info = receipts::parse(self.host.worker.game_apk_info()?.as_bytes())?;
        info["bytes"]
            .as_u64()
            .filter(|bytes| (1..=MAX_APK_BYTES).contains(bytes))
            .ok_or_else(|| CoordinatorError::Refused("Unsupported source APK size".to_owned()))
    }

    /// Reuse saved APKs the installed game still matches, or copy the game and prepare new ones.
    pub fn prepare(&self, proceed: Proceed<'_>) -> Outcome<PreparedPreparation> {
        let saved = self.saved()?;
        let _lock = saved.lock_for_preparation()?;
        proceed()?;
        self.require_no_unfinished_work()?;
        let bytes = self.installed_bytes()?;
        // Only first setup cares about other profiles; refuse here, not after minutes of preparation.
        let installed = self.host.metadata.installed_game_meta().ok();
        if installed.is_none_or(|app| app.certificate_sha256 != GAME_SIGNER_CERTIFICATE_SHA256) {
            self.report("Checking other Android profiles for the game");
            self.host.worker.check_game_profiles()?;
        }
        self.report("Checking saved normal and access APKs");
        if let Some(prepared) = self.reuse(&saved, bytes, proceed)? {
            self.report("Reusing verified saved APKs — no new APK copies needed");
            self.share(&saved, proceed)?;
            return Ok(prepared);
        }
        self.release_abandoned(&saved);
        release_replaced_game_apks(self.host.worker, self.host.report);
        // The source, the signed normal, the unsigned access and the signed access APK at once.
        self.require_space(&saved, "APK preparation", &[bytes; 4], proceed)?;
        let prepared = self.in_new_folder(&saved, |id, directory| {
            self.prepare_into(id, directory, bytes, proceed)
        })?;
        // When the installed game already carries the stable key, the recovery copy has the source's
        // bytes: share them, or the run holds a second 2 GB copy through the snapshot.
        self.share(&saved, proceed)?;
        Ok(prepared)
    }

    fn reuse(
        &self,
        saved: &SavedApks,
        bytes: u64,
        proceed: Proceed<'_>,
    ) -> Outcome<Option<PreparedPreparation>> {
        for (id, folder) in saved.newest_first() {
            proceed()?;
            let Ok(mut prepared) = saved.load(&id, |path| self.read_apk(path)) else {
                continue;
            };
            let mut candidates = vec![prepared.normal.clone()];
            if prepared.source != prepared.normal {
                candidates.push(prepared.source.clone());
            }
            for identity in candidates {
                if identity.bytes != bytes || !self.is_installed(&identity) {
                    continue;
                }
                proceed()?;
                // Keep the historical source, and bind the next confirmation to the installed app.
                let file = folder.join("receipt.json");
                let mut receipt = receipts::parse(&durable_files::read_committed(&file)?)?;
                receipt["installed_source"] = identity.to_json();
                let receipt = receipt.to_string();
                durable_files::write_atomic(&file, receipt.as_bytes())?;
                prepared.receipt_sha256 = sha256_hex(receipt.as_bytes());
                prepared.source = identity;
                return Ok(Some(prepared));
            }
        }
        Ok(None)
    }

    /// Only a preparation creates these folders, under the lock held here, and it writes the receipt
    /// last: a folder without one is an attempt that died. Nothing a retained link points into goes.
    fn release_abandoned(&self, saved: &SavedApks) {
        let root = saved.preparations();
        let roots =
            ["recovery", "sessions", "preparations"].map(|name| self.host.files_dir.join(name));
        let Some(linked) = link_targets(&roots, &HashSet::new()) else {
            return;
        };
        let mut freed = 0;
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
                    self.report("Could not remove an unfinished earlier preparation; keeping it");
                }
            }
        }
        if freed > 0 {
            let _ = durable_files::sync_directory(&root);
            self.report(&format!(
                "Freed {} left by unfinished earlier preparations",
                free_space_label(signed(freed))
            ));
        }
    }

    /// Check `allocations` against free space, reclaiming once. Without the coordinator lock nothing
    /// may be reclaimed, so a shortage refuses at once.
    fn require_space(
        &self,
        saved: &SavedApks,
        phase: &str,
        allocations: &[u64],
        proceed: Proceed<'_>,
    ) -> Outcome<()> {
        let reclaim = || {
            let engine = self.host.platform.engine().ok();
            let engine_id = engine
                .as_deref()
                .and_then(Path::file_name)
                .and_then(|name| name.to_str());
            // No session is unfinished here, so there is no running journal to pass.
            SessionCleanup::new(
                self.host.files_dir.clone(),
                Some(self.host.runs.work_root().to_owned()),
                HashSet::new(),
            )
            .reclaim_for_shortage(None, engine_id, &mut |line| self.report(line));
            self.share_while(saved, proceed);
        };
        let allocations: Vec<_> = allocations.iter().map(|bytes| signed(*bytes)).collect();
        require_available_with(
            || self.host.platform.usable_bytes(),
            phase,
            &allocations,
            self.host.runs.owns_coordinator().then_some(reclaim),
        )?;
        Ok(())
    }

    fn share_while(&self, saved: &SavedApks, proceed: Proceed<'_>) {
        saved.share_locked(
            |path| self.read_apk(path),
            &|| proceed().is_ok(),
            &mut |line| self.report(line),
        );
    }

    fn share(&self, saved: &SavedApks, proceed: Proceed<'_>) -> Outcome<()> {
        self.share_while(saved, proceed);
        proceed()
    }

    /// Until its receipt exists nothing refers to the folder, so a failed preparation removes it.
    fn in_new_folder<T>(
        &self,
        saved: &SavedApks,
        fill: impl FnOnce(&str, &Path) -> Outcome<T>,
    ) -> Outcome<T> {
        let id = durable_files::new_uuid_v4()?;
        let root = saved.preparations();
        let directory = root.join(&id);
        require(
            fs::symlink_metadata(&directory).is_err(),
            "The preparation folder exists already",
        )?;
        durable_files::create_directories(&directory)?;
        let result = fill(&id, &directory);
        if result.is_err()
            && fs::symlink_metadata(directory.join("receipt.json")).is_err()
            && let Ok(freed) = durable_files::delete_tree(&directory)
        {
            let _ = durable_files::sync_directory(&root);
            if freed > 0 {
                self.report(&format!(
                    "Removed {} left by the failed preparation",
                    free_space_label(signed(freed))
                ));
            }
        }
        result
    }

    /// Copy the installed game app to `source` and read it back.
    fn copy_installed(
        &self,
        source: &Path,
        bytes: u64,
        proceed: Proceed<'_>,
    ) -> Outcome<ApkIdentity> {
        self.report("Copying and verifying the installed source APK");
        let mut file = File::create(source)?;
        let reply = self.host.worker.copy_game_apk(&mut file)?;
        file.sync_all()?;
        drop(file);
        let copied = receipts::parse(reply.as_bytes())?;
        require(
            copied["bytes"].as_u64() == Some(bytes)
                && fs::metadata(source)?.len() == bytes
                && copied["sha256"].as_str() == Some(sha256_file(source)?.as_str()),
            "Source APK transport changed",
        )?;
        proceed()?;
        Ok(self.read_apk(source)?)
    }

    fn prepare_into(
        &self,
        id: &str,
        directory: &Path,
        bytes: u64,
        proceed: Proceed<'_>,
    ) -> Outcome<PreparedPreparation> {
        let source_file = directory.join(SOURCE);
        let source = self.copy_installed(&source_file, bytes, proceed)?;
        require(
            !source.debuggable,
            "A debug access APK cannot become source/recovery material",
        )?;
        let apks = directory.join("apks");
        let (engine_id, built) = self.build_apks(&source_file, &apks, proceed)?;
        proceed()?;
        let (normal_file, access_file) = (apks.join("normal.apk"), apks.join("access.apk"));
        let normal = self.read_apk(&normal_file)?;
        normal.require_recovery()?;
        let access = self.read_apk(&access_file)?;
        let differences = differences(&source, &normal, &access, &normal_file, &access_file);
        if !differences.is_empty() {
            return Err(CoordinatorError::Refused(format!(
                "Prepared APK version/signer/debug identity differs: {}",
                differences.join("; ")
            )));
        }
        require(
            built["normal"]["sha256"] == normal.sha256.as_str()
                && built["access"]["sha256"] == access.sha256.as_str(),
            "Prepared APK hash differs",
        )?;
        RecoveryStore::new(&self.host.files_dir).adopt(&normal_file, |path| self.read_apk(path))?;
        set_read_only(&access_file)?;
        set_read_only(&source_file)?;
        let receipt = json!({
            "schema": 1, "source": source.to_json(), "normal": normal.to_json(),
            "access": access.to_json(), "engine_id": engine_id,
            "label_warning": built["label_warning"],
        })
        .to_string();
        durable_files::sync_directory(&apks)?;
        durable_files::write_atomic(&directory.join("receipt.json"), receipt.as_bytes())?;
        // The recovery store now owns the verified normal APK. The source goes once the installed game
        // is the stable-key build (`SavedApks::release_unneeded`).
        fs::remove_file(&normal_file)?;
        Ok(PreparedPreparation {
            id: id.to_owned(),
            directory: directory.to_owned(),
            receipt_sha256: sha256_hex(receipt.as_bytes()),
            source,
            normal,
            access,
            engine_id,
        })
    }

    /// Build the normal and access APKs of `source`. Returns the engine folder's name and the result.
    pub(super) fn build_apks(
        &self,
        source: &Path,
        destination: &Path,
        proceed: Proceed<'_>,
    ) -> Outcome<(String, Value)> {
        let engine = self.host.platform.engine()?;
        self.host.engine.preflight(&engine)?;
        proceed()?;
        self.report("Preparing normal and access APKs using the stable game key");
        let built = self
            .host
            .engine
            .prepare_game_apks(&engine, source, destination)?;
        let name = engine.file_name().unwrap_or_default().to_string_lossy();
        Ok((name.into_owned(), built))
    }

    /// Root's preparation (ADR 0007): only a copy of the installed game app. Root installs no APK. Only
    /// the newest root copy is kept; shell preparations stay, because a phone may switch providers.
    pub fn prepare_root(&self, proceed: Proceed<'_>) -> Outcome<RootPrepared> {
        let saved = self.saved()?;
        let _lock = saved.lock_for_preparation()?;
        proceed()?;
        self.require_no_unfinished_work()?;
        let bytes = self.installed_bytes()?;
        self.report("Checking the saved copy of the game app");
        let root = saved.preparations();
        let folders: Vec<_> = saved
            .newest_first()
            .into_iter()
            .filter(|(_, folder)| {
                durable_files::read_committed(&folder.join("receipt.json"))
                    .and_then(|bytes| receipts::parse(&bytes))
                    .is_ok_and(|receipt| receipt["root"] == true)
            })
            .collect();
        let mut kept: Option<(String, RootPrepared)> = None;
        for (id, _) in &folders {
            proceed()?;
            if let Ok(found) = saved.load_root(id, |path| self.read_apk(path))
                && found.installed.bytes == bytes
                && self.is_installed(&found.installed)
            {
                kept = Some((id.clone(), found));
                break;
            }
        }
        // A root copy the installed game no longer matches is never read again.
        for (id, folder) in &folders {
            if kept.as_ref().is_some_and(|(kept, _)| kept == id) {
                continue;
            }
            let removed = durable_files::delete_tree(folder)
                .and_then(|_| durable_files::sync_directory(&root));
            if removed.is_err() {
                self.report("Could not remove an older copy of the game app; keeping it");
            }
        }
        if let Some((_, kept)) = kept {
            self.report("Reusing the verified saved copy of the game app");
            return Ok(kept);
        }
        self.require_space(&saved, "game app copy", &[bytes], proceed)?;
        self.in_new_folder(&saved, |_, directory| {
            let source = directory.join(SOURCE);
            let installed = self.copy_installed(&source, bytes, proceed)?;
            set_read_only(&source)?;
            let receipt = json!({"schema": 1, "root": true, "source": installed.to_json()});
            durable_files::write_atomic(
                &directory.join("receipt.json"),
                receipt.to_string().as_bytes(),
            )?;
            Ok(RootPrepared {
                directory: directory.to_owned(),
                installed,
            })
        })
    }
}

pub(super) fn signed(bytes: u64) -> i64 {
    i64::try_from(bytes).unwrap_or(i64::MAX)
}

/// The home app holds every game APK an install replaced until it restarts. Never fails the caller.
pub(super) fn release_replaced_game_apks(worker: &dyn AndroidWorker, report: &dyn Fn(&str)) {
    let freed = worker
        .release_replaced_game_apks()
        .ok()
        .and_then(|reply| serde_json::from_str::<Value>(&reply).ok())
        .and_then(|reply| reply["freed_bytes"].as_i64())
        .unwrap_or(0);
    if let Some(line) = replaced_game_apks_report(freed) {
        report(&line);
    }
}

/// Every field that differs, by name: a bare "differs" on one Android 15 phone left the cause unknown.
fn differences(
    source: &ApkIdentity,
    normal: &ApkIdentity,
    access: &ApkIdentity,
    normal_file: &Path,
    access_file: &Path,
) -> Vec<String> {
    let mut found = Vec::new();
    if !access.debuggable {
        found.push(format!(
            "access not debuggable per Android (its manifest declares debuggable: {}; normal \
             manifest: {})",
            declared_debuggable(access_file),
            declared_debuggable(normal_file)
        ));
    }
    if access.certificate_sha256 != normal.certificate_sha256 {
        let short = |digest: &str| digest.chars().take(16).collect::<String>();
        found.push(format!(
            "signer access {} vs normal {}",
            short(&access.certificate_sha256),
            short(&normal.certificate_sha256)
        ));
    }
    if access.version_code != source.version_code || normal.version_code != source.version_code {
        found.push(format!(
            "versionCode source {}, normal {}, access {}",
            source.version_code, normal.version_code, access.version_code
        ));
    }
    if access.version_name != source.version_name || normal.version_name != source.version_name {
        found.push(format!(
            "versionName source {}, normal {}, access {}",
            source.version_name, normal.version_name, access.version_name
        ));
    }
    found
}

/// The manifest's own debug flag, read by the engine's parser; Android's view is [`ApkIdentity`].
fn declared_debuggable(apk: &Path) -> String {
    let declared = apk_manifest(apk)
        .ok()
        .and_then(|manifest| axml::is_debuggable(&manifest).ok());
    declared.map_or_else(|| "unknown".to_owned(), |flag| flag.to_string())
}
