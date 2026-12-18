//! Upgrade the converted game with the S2 APK the game itself downloaded (port of `S2Update.kt`).

use std::{
    fs::{self, File},
    path::PathBuf,
};

use super::{
    apk_verifier::{verify_installed, verify_manifest_only_source},
    engine::{CoordinatorError, Outcome, require},
    preparation::{ApkPreparation, Proceed, signed},
    storage_budget::require_available_with,
};
use crate::android_stores::{
    ApkIdentity, EmergencyRestoreStore, FirstSetupJournal, GAME_PACKAGE,
    GAME_SIGNER_CERTIFICATE_SHA256, Run, SessionJournal, Target, durable_files, receipts,
};

/// The measured Tencent download. `PrivilegedDeviceService.copyS2Update` names the same file.
pub fn tencent_release() -> ApkIdentity {
    ApkIdentity {
        bytes: 273_924_625,
        sha256: "57e773bd8f729023c9face1cf00690bc01d1fe51fa8659d8a7dcfe1555fbe7a2".to_owned(),
        package: GAME_PACKAGE.to_owned(),
        version_code: 856_397,
        version_name: "2.0.1".to_owned(),
        certificate_sha256: "7e3d6745d847a0fb00c2a2d5e1fedd71541b9ed3892cf98eb619b11a051f9b0c"
            .to_owned(),
        debuggable: false,
    }
}

pub struct S2Update<'a> {
    preparation: &'a ApkPreparation<'a>,
    /// The download this build may install: [`tencent_release`].
    release: &'a ApkIdentity,
    target: &'a Target,
    /// The re-signed APK an install was committed to, kept until the game's downloads are confirmed.
    intent: PathBuf,
    staging: PathBuf,
}

impl<'a> S2Update<'a> {
    pub fn new(
        preparation: &'a ApkPreparation<'a>,
        release: &'a ApkIdentity,
        target: &'a Target,
    ) -> Self {
        let files_dir = &preparation.host.files_dir;
        Self {
            intent: files_dir.join("s2-update.json"),
            staging: files_dir.join("s2-update-staging"),
            preparation,
            release,
            target,
        }
    }

    fn intended(&self) -> bool {
        self.intent.is_file() || self.intent_backup().is_file()
    }

    fn intent_backup(&self) -> PathBuf {
        self.intent.with_extension("json.bak")
    }

    /// Install a finished S2 download for `run`, with the coordinator lock held. `true` means the action
    /// waits until the player confirms that the game finished its own downloads.
    pub fn wait_for_downloads(&self, run: &Run, proceed: Proceed<'_>) -> Outcome<bool> {
        let host = &self.preparation.host;
        let installed = match host.metadata.installed_game_meta() {
            Ok(installed) => installed,
            // An interrupted update must not be forgotten because Android did not answer.
            Err(error) if self.intended() => return Err(error.into()),
            Err(_) => return Ok(false),
        };
        let version = signed(self.release.version_code);
        if installed.certificate_sha256 != GAME_SIGNER_CERTIFICATE_SHA256
            || installed.version_code > version
        {
            return Ok(false);
        }
        let updated = installed.version_code == version;
        if updated && !self.intended() {
            return Ok(false);
        }
        if !updated && (run.action != "translate" || !host.worker.copy_s2_update(None)?) {
            return Ok(false);
        }
        require(
            !installed.debuggable,
            "Restore the normal game app before recovering the S2 update",
        )?;
        require(
            FirstSetupJournal::pending(&host.files_dir)?.is_empty()
                && SessionJournal::pending(&host.files_dir.join("sessions"))?.is_empty(),
            "Finish game recovery before installing the S2 update",
        )?;
        EmergencyRestoreStore::new(host.files_dir.clone()).require_resolved()?;
        proceed()?;
        let expected = if updated {
            self.clean_staging();
            let saved = durable_files::read_committed(&self.intent)?;
            ApkIdentity::from_json(&receipts::parse(&saved)?)?
        } else {
            host.runs.begin_attempt(&run.id, self.target, "s2_update")?;
            let installed = self.install(proceed);
            self.clean_staging();
            installed?
        };
        expected.require_recovery()?;
        require(
            expected.version_code == self.release.version_code
                && expected.version_name == self.release.version_name,
            "The saved S2 update is another version",
        )?;
        verify_installed(host.worker, host.metadata, &expected)?;
        if host
            .runs
            .source_downloads_confirmed(&run.id, &expected.sha256)?
        {
            for file in [&self.intent, &self.intent_backup()] {
                if fs::symlink_metadata(file).is_ok() {
                    fs::remove_file(file)?;
                }
            }
            durable_files::sync_directory(&host.files_dir)?;
            host.runs.consume_source_downloads(&run.id, self.target)?;
            return Ok(false);
        }
        proceed()?;
        host.runs
            .require_source_downloads(&run.id, self.target, &expected.sha256)?;
        Ok(true)
    }

    fn install(&self, proceed: Proceed<'_>) -> Outcome<ApkIdentity> {
        let host = &self.preparation.host;
        durable_files::delete_tree(&self.staging)?;
        require_available_with(
            || host.platform.usable_bytes(),
            "APK preparation",
            &[signed(self.release.bytes); 4],
            None::<fn()>,
        )?;
        durable_files::create_directories(&self.staging)?;
        let source = self.staging.join("download.apk");
        self.preparation.report("Checking the downloaded S2 APK");
        host.worker.force_stop_game()?;
        let mut file = File::create(&source)?;
        require(
            host.worker.copy_s2_update(Some(&mut file))?,
            "The S2 APK download disappeared. Download it in the game again.",
        )?;
        file.sync_all()?;
        drop(file);
        require(
            host.platform.read_apk(&source)? == *self.release,
            "The downloaded S2 APK does not match the verified Tencent update",
        )?;
        proceed()?;
        let output = self.staging.join("apks");
        let (_, built) = self.preparation.build_apks(&source, &output, proceed)?;
        let normal = output.join("normal.apk");
        let identity = host.platform.read_apk(&normal)?;
        identity.require_recovery()?;
        require(
            identity.version_code == self.release.version_code
                && identity.version_name == self.release.version_name
                && built["normal"]["sha256"] == identity.sha256.as_str(),
            "Re-signed S2 APK differs",
        )?;
        verify_manifest_only_source(&source, &normal).map_err(CoordinatorError::Refused)?;
        proceed()?;
        // Commit the intended bytes before Android can replace the package. After a restart those bytes
        // are verified and the download question shows, even when the install answer was missed.
        durable_files::write_atomic(&self.intent, identity.to_json().to_string().as_bytes())?;
        proceed()?;
        self.preparation
            .report("Installing the S2 update while keeping your game data");
        host.worker.replace_game_apk(&normal, identity.bytes)?;
        Ok(identity)
    }

    fn clean_staging(&self) {
        if durable_files::delete_tree(&self.staging).is_err() {
            self.preparation
                .report("Could not remove temporary S2 APK files");
        }
    }
}
