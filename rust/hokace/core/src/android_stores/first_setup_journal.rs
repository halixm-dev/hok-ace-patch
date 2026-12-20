//! Durable journal for first-time signature-conversion setup.

use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde_json::{Map, Value};

use super::durable_files::{self, now_ms};
use super::error::StoreError;
use super::policy::{
    ApkIdentity, GAME_SIGNER_CERTIFICATE_SHA256, MAX_APK_BYTES, is_valid_sha256, is_valid_uuid,
};
use super::receipts;

const INITIALIZING: &str = ".creating-";
const MAX_JOURNAL_BYTES: usize = 16_384;
const MAX_ERROR_CHARS: usize = 4_096;

/// Lifecycle phase of a first-time signature-conversion setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirstSetupPhase {
    /// Journal initialized and published; no game mutation has occurred yet.
    Prepared,
    /// About to uninstall the existing official-signature game APK.
    UninstallIntent,
    /// About to install the normal-signed game APK.
    InstallIntent,
    /// Normal APK installed and verified; waiting for in-game downloads to finish.
    WaitingForGameUpdate,
    /// Player confirmed in-game downloads finished and game is closed; normal APK re-verified.
    Ready,
    /// Setup was cancelled and the original APK was verified as still installed.
    Cancelled,
}

impl FirstSetupPhase {
    /// All phases in lifecycle order.
    pub const ALL: [Self; 6] = [
        Self::Prepared,
        Self::UninstallIntent,
        Self::InstallIntent,
        Self::WaitingForGameUpdate,
        Self::Ready,
        Self::Cancelled,
    ];

    /// Wire string representation matching `FirstSetupPhase.name` in Kotlin.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Prepared => "PREPARED",
            Self::UninstallIntent => "UNINSTALL_INTENT",
            Self::InstallIntent => "INSTALL_INTENT",
            Self::WaitingForGameUpdate => "WAITING_FOR_GAME_UPDATE",
            Self::Ready => "READY",
            Self::Cancelled => "CANCELLED",
        }
    }
}

impl FromStr for FirstSetupPhase {
    type Err = StoreError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|phase| phase.as_str() == s)
            .ok_or_else(|| StoreError::Validation(format!("Unknown first setup phase: {s}")))
    }
}

fn validate_identity_bounds(identity: &ApkIdentity, message: &str) -> Result<(), StoreError> {
    if !(1..=MAX_APK_BYTES).contains(&identity.bytes)
        || !is_valid_sha256(&identity.sha256)
        || !is_valid_sha256(&identity.certificate_sha256)
    {
        return Err(StoreError::Validation(message.to_owned()));
    }
    Ok(())
}

/// First-install data loss is irreversible; retains its own intent and update-wait state.
#[derive(Debug, Clone)]
pub struct FirstSetupJournal {
    directory: PathBuf,
    value: Map<String, Value>,
}

impl FirstSetupJournal {
    /// Directory containing `journal.json`.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// Canonical UUID of this setup journal.
    pub fn id(&self) -> &str {
        self.value["id"].as_str().expect("validated id")
    }

    /// Current lifecycle phase.
    pub fn phase(&self) -> FirstSetupPhase {
        let phase_str = self.value["phase"].as_str().expect("validated phase");
        FirstSetupPhase::from_str(phase_str).expect("validated phase")
    }

    /// Expected normal-signed APK identity.
    pub fn normal(&self) -> ApkIdentity {
        ApkIdentity::from_json(&self.value["normal"]).expect("validated normal")
    }

    /// Original source APK identity before conversion.
    pub fn source(&self) -> ApkIdentity {
        ApkIdentity::from_json(&self.value["source"]).expect("validated source")
    }

    /// Preparation UUID bound to this setup.
    pub fn preparation(&self) -> &str {
        self.value["preparation"]
            .as_str()
            .expect("validated preparation")
    }

    /// Ordinary Start (`translate`) run ID this setup was approved under, if any.
    pub fn parent_run(&self) -> Option<&str> {
        self.value.get("parent_run").and_then(Value::as_str)
    }

    /// Whether the installed normal APK has been independently verified.
    pub fn normal_verified(&self) -> bool {
        self.value["normal_verified"]
            .as_bool()
            .expect("validated normal_verified")
    }

    /// Returns a cloned JSON snapshot of the journal.
    pub fn snapshot(&self) -> Value {
        Value::Object(self.value.clone())
    }

    fn storage_path(&self) -> PathBuf {
        self.directory.join("journal.json")
    }

    fn persist(&mut self) -> Result<(), StoreError> {
        durable_files::create_directories(&self.directory)?;
        self.value.insert("updated_ms".into(), now_ms()?.into());
        let bytes = serde_json::to_vec(&Value::Object(self.value.clone()))
            .map_err(|err| StoreError::Integrity(err.to_string()))?;
        durable_files::write_atomic_verified(&self.storage_path(), &bytes)
    }

    /// Creates and atomically publishes a new `FirstSetupJournal` under `parent/<uuid>`.
    #[allow(clippy::too_many_arguments)]
    pub fn create(
        parent: &Path,
        preparation_id: &str,
        source: &ApkIdentity,
        normal: &ApkIdentity,
        access: &ApkIdentity,
        engine_id: &str,
        data_loss_confirmed: bool,
        consent_request: Option<&str>,
        parent_run: Option<&str>,
    ) -> Result<Self, StoreError> {
        validate_first_setup_create_inputs(
            preparation_id,
            source,
            normal,
            access,
            engine_id,
            data_loss_confirmed,
        )?;
        let id = durable_files::new_uuid_v4()?;
        validate_first_setup_links(consent_request, parent_run)?;

        let target = parent.join(&id);
        let staging = parent.join(format!("{INITIALIZING}{id}"));
        if target.exists() || staging.exists() {
            return Err(StoreError::Conflict(
                "First setup journal already exists".into(),
            ));
        }

        let map = build_first_setup_value(
            id,
            preparation_id,
            engine_id,
            source,
            normal,
            consent_request,
            parent_run,
        );

        let mut staged = Self {
            directory: staging.clone(),
            value: map,
        };
        // Nothing can mutate the game until the initialized directory is published and synced.
        staged.persist()?;
        fs::rename(&staging, &target)
            .map_err(|err| StoreError::Io(format!("Cannot publish first setup journal: {err}")))?;
        durable_files::sync_directory(parent)?;
        Self::load(&target)
    }

    /// Loads and validates an existing `FirstSetupJournal` from `directory`.
    pub fn load(directory: &Path) -> Result<Self, StoreError> {
        let (dir_name, obj) = read_first_setup_journal(directory)?;
        validate_first_setup_header(&obj, &dir_name)?;
        read_first_setup_identities(&obj)?;

        let phase_str = obj
            .get("phase")
            .and_then(Value::as_str)
            .ok_or_else(|| StoreError::Validation("First setup missing phase".into()))?;
        let phase = FirstSetupPhase::from_str(phase_str)?;
        let normal_verified = obj
            .get("normal_verified")
            .and_then(Value::as_bool)
            .ok_or_else(|| StoreError::Validation("First setup missing normal_verified".into()))?;

        validate_first_setup_phase_requirements(&obj, phase, normal_verified)?;

        Ok(Self {
            directory: directory.to_path_buf(),
            value: obj,
        })
    }

    /// Transitions from `PREPARED` to `UNINSTALL_INTENT`.
    pub fn before_uninstall(&mut self) -> Result<(), StoreError> {
        if self.phase() != FirstSetupPhase::Prepared {
            return Err(StoreError::Conflict(
                "before_uninstall requires PREPARED phase".into(),
            ));
        }
        if !self
            .value
            .get("data_loss_confirmed")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Err(StoreError::Validation(
                "data_loss_confirmed must be true".into(),
            ));
        }
        self.value.insert(
            "phase".into(),
            Value::String(FirstSetupPhase::UninstallIntent.as_str().to_owned()),
        );
        self.value
            .insert("normal_verified".into(), Value::Bool(false));
        self.persist()
    }

    /// Transitions from `UNINSTALL_INTENT` or `INSTALL_INTENT` to `INSTALL_INTENT`.
    pub fn before_install(&mut self) -> Result<(), StoreError> {
        if !matches!(
            self.phase(),
            FirstSetupPhase::UninstallIntent | FirstSetupPhase::InstallIntent
        ) {
            return Err(StoreError::Conflict(
                "before_install requires UNINSTALL_INTENT or INSTALL_INTENT".into(),
            ));
        }
        self.value.insert(
            "phase".into(),
            Value::String(FirstSetupPhase::InstallIntent.as_str().to_owned()),
        );
        self.value
            .insert("normal_verified".into(), Value::Bool(false));
        self.persist()
    }

    /// Records that the normal APK was installed and independently verified.
    pub fn normal_installed(&mut self, verified: &ApkIdentity) -> Result<(), StoreError> {
        if !matches!(
            self.phase(),
            FirstSetupPhase::UninstallIntent
                | FirstSetupPhase::InstallIntent
                | FirstSetupPhase::WaitingForGameUpdate
        ) {
            return Err(StoreError::Conflict(
                "normal_installed requires UNINSTALL_INTENT, INSTALL_INTENT, or WAITING_FOR_GAME_UPDATE"
                    .into(),
            ));
        }
        verified.require_recovery()?;
        if *verified != self.normal() {
            return Err(StoreError::Integrity(
                "First setup installed identity differs".into(),
            ));
        }
        self.value.insert(
            "phase".into(),
            Value::String(FirstSetupPhase::WaitingForGameUpdate.as_str().to_owned()),
        );
        self.value
            .insert("normal_verified".into(), Value::Bool(true));
        self.persist()
    }

    /// Marks the in-game update complete after re-verifying the installed normal APK.
    pub fn update_finished(
        &mut self,
        confirmed: bool,
        verified: &ApkIdentity,
    ) -> Result<(), StoreError> {
        if !confirmed {
            return Err(StoreError::Validation(
                "Finish every in-game update and close the game first".into(),
            ));
        }
        if self.phase() != FirstSetupPhase::WaitingForGameUpdate || !self.normal_verified() {
            return Err(StoreError::Conflict(
                "update_finished requires WAITING_FOR_GAME_UPDATE with normal_verified".into(),
            ));
        }
        verified.require_recovery()?;
        if *verified != self.normal() {
            return Err(StoreError::Integrity(
                "Game app changed during the update".into(),
            ));
        }
        self.value.insert(
            "phase".into(),
            Value::String(FirstSetupPhase::Ready.as_str().to_owned()),
        );
        self.value
            .insert("update_finished_and_game_closed".into(), Value::Bool(true));
        self.persist()
    }

    /// Records `last_error` without clearing uninstall/install intent, unless already terminal.
    pub fn interrupted(&mut self, message: &str) -> Result<(), StoreError> {
        if matches!(
            self.phase(),
            FirstSetupPhase::Ready | FirstSetupPhase::Cancelled
        ) {
            return Ok(());
        }
        let truncated: String = message.chars().take(MAX_ERROR_CHARS).collect();
        self.value
            .insert("last_error".into(), Value::String(truncated));
        self.persist()
    }

    /// Cancels setup after verifying the original source APK is still installed.
    pub fn cancel_with_original(&mut self, verified: &ApkIdentity) -> Result<(), StoreError> {
        let phase = self.phase();
        if !matches!(
            phase,
            FirstSetupPhase::Prepared | FirstSetupPhase::UninstallIntent
        ) {
            return Err(StoreError::Conflict(
                "cancel_with_original requires PREPARED or UNINSTALL_INTENT".into(),
            ));
        }
        if *verified != self.source() {
            return Err(StoreError::Integrity(
                "Original APK identity does not match".into(),
            ));
        }
        self.value.insert(
            "data_loss_may_have_happened".into(),
            Value::Bool(phase == FirstSetupPhase::UninstallIntent),
        );
        self.value.insert(
            "phase".into(),
            Value::String(FirstSetupPhase::Cancelled.as_str().to_owned()),
        );
        self.value
            .insert("original_verified".into(), Value::Bool(true));
        self.persist()
    }

    /// Builds the structured outcome payload for this setup journal.
    pub fn result(&self) -> Result<Value, StoreError> {
        let phase = self.phase();
        if phase == FirstSetupPhase::Cancelled {
            let mut map = Map::new();
            map.insert("status".into(), Value::String("setup_cancelled".into()));
            map.insert("action".into(), Value::String("first_setup".into()));
            map.insert("setup".into(), Value::String(self.id().to_owned()));
            map.insert("translation_started".into(), Value::Bool(false));
            map.insert("fresh_consent_required".into(), Value::Bool(true));
            map.insert(
                "preparation".into(),
                Value::String(self.preparation().to_owned()),
            );
            map.insert(
                "original_verified".into(),
                Value::Bool(
                    self.value["original_verified"]
                        .as_bool()
                        .expect("validated original_verified"),
                ),
            );
            map.insert(
                "data_loss_may_have_happened".into(),
                Value::Bool(
                    self.value["data_loss_may_have_happened"]
                        .as_bool()
                        .expect("validated data_loss_may_have_happened"),
                ),
            );
            return Ok(Value::Object(map));
        }

        if !self.normal_verified()
            || !matches!(
                phase,
                FirstSetupPhase::WaitingForGameUpdate | FirstSetupPhase::Ready
            )
        {
            return Err(StoreError::Validation(
                "First setup requires independently verified normal installation".into(),
            ));
        }

        let status = if phase == FirstSetupPhase::Ready {
            "setup_ready"
        } else {
            "setup_waiting"
        };
        let mut map = Map::new();
        map.insert("status".into(), Value::String(status.into()));
        map.insert("action".into(), Value::String("first_setup".into()));
        map.insert("setup".into(), Value::String(self.id().to_owned()));
        map.insert("normal".into(), Value::String(self.normal().sha256));
        map.insert("data_loss_confirmed".into(), Value::Bool(true));
        map.insert("translation_started".into(), Value::Bool(false));
        Ok(Value::Object(map))
    }

    /// Lists all published first-setup journals under `<files_dir>/first-setups`.
    pub fn history(files_dir: &Path) -> Result<Vec<Self>, StoreError> {
        let root = files_dir.join("first-setups");
        let entries = match fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err.into()),
        };

        let mut journals = Vec::new();
        for entry in entries {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let name = entry.file_name();
            let name_str = name.to_str().ok_or_else(|| {
                StoreError::Validation("Non-UTF-8 first setup directory name".into())
            })?;
            if let Some(unpublished_id) = name_str.strip_prefix(INITIALIZING) {
                if !is_valid_uuid(unpublished_id) {
                    return Err(StoreError::Validation(
                        "Invalid unpublished first setup session".into(),
                    ));
                }
                continue;
            }
            if !is_valid_uuid(name_str) {
                return Err(StoreError::Validation("Invalid first setup session".into()));
            }
            journals.push(Self::load(&entry.path())?);
        }
        Ok(journals)
    }

    /// Lists all non-terminal (`!Ready && !Cancelled`) first-setup journals under `files_dir`.
    pub fn pending(files_dir: &Path) -> Result<Vec<Self>, StoreError> {
        Ok(Self::history(files_dir)?
            .into_iter()
            .filter(|j| {
                !matches!(
                    j.phase(),
                    FirstSetupPhase::Ready | FirstSetupPhase::Cancelled
                )
            })
            .collect())
    }

    /// Returns `true` if a `Ready` first setup exists for `run_id`.
    pub fn ready_for(files_dir: &Path, run_id: &str) -> Result<bool, StoreError> {
        Ok(Self::history(files_dir)?
            .into_iter()
            .any(|j| j.parent_run() == Some(run_id) && j.phase() == FirstSetupPhase::Ready))
    }
}

fn read_first_setup_journal(directory: &Path) -> Result<(String, Map<String, Value>), StoreError> {
    let dir_name = directory
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| StoreError::Validation("Invalid first setup directory".into()))?;
    if !is_valid_uuid(dir_name) {
        return Err(StoreError::Validation("Invalid first setup session".into()));
    }
    let path = directory.join("journal.json");
    let bytes = durable_files::read_committed(&path)?;
    if !(1..=MAX_JOURNAL_BYTES).contains(&bytes.len()) {
        return Err(StoreError::Validation(
            "First setup journal is missing or oversized".into(),
        ));
    }
    let parsed = receipts::parse(&bytes)?;
    let obj = parsed
        .as_object()
        .ok_or_else(|| StoreError::Validation("First setup journal must be an object".into()))?
        .clone();
    Ok((dir_name.to_owned(), obj))
}

fn validate_first_setup_header(obj: &Map<String, Value>, dir_name: &str) -> Result<(), StoreError> {
    let schema = obj
        .get("schema")
        .and_then(Value::as_u64)
        .ok_or_else(|| StoreError::Validation("First setup journal missing schema".into()))?;
    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| StoreError::Validation("First setup journal missing id".into()))?;
    let data_loss_confirmed = obj
        .get("data_loss_confirmed")
        .and_then(Value::as_bool)
        .ok_or_else(|| {
            StoreError::Validation("First setup journal missing data_loss_confirmed".into())
        })?;
    if schema != 1 || id != dir_name || !data_loss_confirmed {
        return Err(StoreError::Validation(
            "First setup journal header validation failed".into(),
        ));
    }

    let preparation = obj
        .get("preparation")
        .and_then(Value::as_str)
        .ok_or_else(|| StoreError::Validation("First setup journal missing preparation".into()))?;
    if !is_valid_uuid(preparation) {
        return Err(StoreError::Validation("Invalid preparation session".into()));
    }

    if let Some(cr_val) = obj.get("consent_request") {
        let cr = cr_val
            .as_str()
            .ok_or_else(|| StoreError::Validation("consent_request must be a string".into()))?;
        if !is_valid_uuid(cr) {
            return Err(StoreError::Validation("Invalid consent_request".into()));
        }
    }
    if let Some(pr_val) = obj.get("parent_run") {
        let pr = pr_val
            .as_str()
            .ok_or_else(|| StoreError::Validation("parent_run must be a string".into()))?;
        if !is_valid_uuid(pr) {
            return Err(StoreError::Validation("Invalid parent_run".into()));
        }
    }
    Ok(())
}

fn read_first_setup_identities(obj: &Map<String, Value>) -> Result<(), StoreError> {
    let source = ApkIdentity::from_json(
        obj.get("source")
            .ok_or_else(|| StoreError::Validation("First setup missing source".into()))?,
    )?;
    let normal = ApkIdentity::from_json(
        obj.get("normal")
            .ok_or_else(|| StoreError::Validation("First setup missing normal".into()))?,
    )?;
    normal.require_recovery()?;

    let engine_id = obj
        .get("engine_id")
        .and_then(Value::as_str)
        .ok_or_else(|| StoreError::Validation("First setup missing engine_id".into()))?;
    if !is_valid_sha256(engine_id) {
        return Err(StoreError::Validation("Invalid engine_id".into()));
    }

    validate_identity_bounds(&source, "First setup stored identities are invalid")?;
    validate_identity_bounds(&normal, "First setup stored identities are invalid")?;

    if source.debuggable || source.certificate_sha256 == GAME_SIGNER_CERTIFICATE_SHA256 {
        return Err(StoreError::Validation(
            "First setup source must be non-debuggable and non-normal-signed".into(),
        ));
    }
    if source.package != normal.package
        || source.version_code != normal.version_code
        || source.version_name != normal.version_name
    {
        return Err(StoreError::Validation(
            "First setup source and normal identities do not match".into(),
        ));
    }
    Ok(())
}

fn validate_first_setup_phase_requirements(
    obj: &Map<String, Value>,
    phase: FirstSetupPhase,
    normal_verified: bool,
) -> Result<(), StoreError> {
    match phase {
        FirstSetupPhase::Ready => {
            let finished = obj
                .get("update_finished_and_game_closed")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !normal_verified || !finished {
                return Err(StoreError::Validation(
                    "READY first setup requires normal_verified and update_finished_and_game_closed"
                        .into(),
                ));
            }
        }
        FirstSetupPhase::Cancelled => {
            let original_verified = obj
                .get("original_verified")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let has_data_loss_flag = obj
                .get("data_loss_may_have_happened")
                .and_then(Value::as_bool)
                .is_some();
            if normal_verified || !original_verified || !has_data_loss_flag {
                return Err(StoreError::Validation(
                    "CANCELLED first setup requires original_verified and data_loss_may_have_happened"
                        .into(),
                ));
            }
        }
        FirstSetupPhase::WaitingForGameUpdate => {
            if !normal_verified {
                return Err(StoreError::Validation(
                    "WAITING_FOR_GAME_UPDATE requires normal_verified".into(),
                ));
            }
        }
        FirstSetupPhase::Prepared
        | FirstSetupPhase::UninstallIntent
        | FirstSetupPhase::InstallIntent => {
            if normal_verified {
                return Err(StoreError::Validation(
                    "Pre-install phase cannot have normal_verified".into(),
                ));
            }
        }
    }
    Ok(())
}

fn validate_first_setup_create_inputs(
    preparation_id: &str,
    source: &ApkIdentity,
    normal: &ApkIdentity,
    access: &ApkIdentity,
    engine_id: &str,
    data_loss_confirmed: bool,
) -> Result<(), StoreError> {
    if !data_loss_confirmed {
        return Err(StoreError::Validation(
            "First setup requires explicit data-loss consent".into(),
        ));
    }
    let requires_signature_conversion = source.certificate_sha256 != GAME_SIGNER_CERTIFICATE_SHA256;
    if !requires_signature_conversion || source.debuggable {
        return Err(StoreError::Validation(
            "Converted or debug games cannot enter first setup".into(),
        ));
    }
    normal.require_recovery()?;
    for identity in [source, normal, access] {
        validate_identity_bounds(identity, "First setup identities are invalid")?;
    }
    if source.package != normal.package
        || source.version_code != normal.version_code
        || source.version_name != normal.version_name
    {
        return Err(StoreError::Validation(
            "Source and normal APK identities do not match".into(),
        ));
    }
    if !access.debuggable
        || access.package != normal.package
        || access.certificate_sha256 != normal.certificate_sha256
        || access.version_code != normal.version_code
        || access.version_name != normal.version_name
    {
        return Err(StoreError::Validation(
            "Access APK identity does not match normal APK".into(),
        ));
    }
    if !is_valid_uuid(preparation_id) {
        return Err(StoreError::Validation("Invalid preparation session".into()));
    }
    if !is_valid_sha256(engine_id) {
        return Err(StoreError::Validation("Invalid engine_id".into()));
    }
    Ok(())
}

fn validate_first_setup_links(
    consent_request: Option<&str>,
    parent_run: Option<&str>,
) -> Result<(), StoreError> {
    if let Some(cr) = consent_request
        && !is_valid_uuid(cr)
    {
        return Err(StoreError::Validation(
            "Invalid consent_request session".into(),
        ));
    }
    if let Some(pr) = parent_run
        && !is_valid_uuid(pr)
    {
        return Err(StoreError::Validation("Invalid parent_run session".into()));
    }
    Ok(())
}

fn build_first_setup_value(
    id: String,
    preparation_id: &str,
    engine_id: &str,
    source: &ApkIdentity,
    normal: &ApkIdentity,
    consent_request: Option<&str>,
    parent_run: Option<&str>,
) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("schema".into(), 1_u64.into());
    map.insert("id".into(), Value::String(id));
    map.insert(
        "preparation".into(),
        Value::String(preparation_id.to_owned()),
    );
    map.insert("engine_id".into(), Value::String(engine_id.to_owned()));
    map.insert("source".into(), source.to_json());
    map.insert("normal".into(), normal.to_json());
    if let Some(cr) = consent_request {
        map.insert("consent_request".into(), Value::String(cr.to_owned()));
    }
    if let Some(pr) = parent_run {
        map.insert("parent_run".into(), Value::String(pr.to_owned()));
    }
    map.insert("data_loss_confirmed".into(), Value::Bool(true));
    map.insert("normal_verified".into(), Value::Bool(false));
    map.insert(
        "phase".into(),
        Value::String(FirstSetupPhase::Prepared.as_str().to_owned()),
    );
    map
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;
    use crate::android_stores::durable_files::delete_tree;
    use crate::android_stores::policy::GAME_PACKAGE;

    const PREP_ID: &str = "00000000-0000-4000-8000-000000000010";
    const CONSENT_ID: &str = "00000000-0000-4000-8000-000000000020";
    const RUN_ID: &str = "00000000-0000-4000-8000-000000000030";

    fn temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    fn source_apk() -> ApkIdentity {
        ApkIdentity {
            bytes: 1_000_000,
            sha256: "1".repeat(64),
            package: GAME_PACKAGE.into(),
            version_code: 100,
            version_name: "1.0.0".into(),
            certificate_sha256: "2".repeat(64),
            debuggable: false,
        }
    }

    fn normal_apk() -> ApkIdentity {
        ApkIdentity {
            bytes: 1_000_100,
            sha256: "3".repeat(64),
            package: GAME_PACKAGE.into(),
            version_code: 100,
            version_name: "1.0.0".into(),
            certificate_sha256: GAME_SIGNER_CERTIFICATE_SHA256.into(),
            debuggable: false,
        }
    }

    fn access_apk() -> ApkIdentity {
        ApkIdentity {
            bytes: 1_000_200,
            sha256: "4".repeat(64),
            package: GAME_PACKAGE.into(),
            version_code: 100,
            version_name: "1.0.0".into(),
            certificate_sha256: GAME_SIGNER_CERTIFICATE_SHA256.into(),
            debuggable: true,
        }
    }

    fn engine_id() -> String {
        "e".repeat(64)
    }

    #[test]
    fn full_lifecycle_to_ready_and_result() {
        let root = temp_dir("first-setup-ready");
        let setups_dir = root.join("first-setups");
        fs::create_dir_all(&setups_dir).expect("mkdir");

        let mut journal = FirstSetupJournal::create(
            &setups_dir,
            PREP_ID,
            &source_apk(),
            &normal_apk(),
            &access_apk(),
            &engine_id(),
            true,
            Some(CONSENT_ID),
            Some(RUN_ID),
        )
        .expect("create");

        assert_eq!(journal.phase(), FirstSetupPhase::Prepared);
        assert!(!journal.normal_verified());
        assert_eq!(journal.parent_run(), Some(RUN_ID));
        assert_eq!(FirstSetupJournal::pending(&root).expect("pending").len(), 1);
        assert!(!FirstSetupJournal::ready_for(&root, RUN_ID).expect("ready_for"));

        journal.before_uninstall().expect("before_uninstall");
        assert_eq!(journal.phase(), FirstSetupPhase::UninstallIntent);

        journal.before_install().expect("before_install");
        assert_eq!(journal.phase(), FirstSetupPhase::InstallIntent);

        journal.interrupted("transient error").expect("interrupted");
        assert_eq!(journal.phase(), FirstSetupPhase::InstallIntent);

        journal
            .normal_installed(&normal_apk())
            .expect("normal_installed");
        assert_eq!(journal.phase(), FirstSetupPhase::WaitingForGameUpdate);
        assert!(journal.normal_verified());
        let waiting_res = journal.result().expect("waiting result");
        assert_eq!(waiting_res["status"], "setup_waiting");

        journal
            .update_finished(true, &normal_apk())
            .expect("update_finished");
        assert_eq!(journal.phase(), FirstSetupPhase::Ready);
        let ready_res = journal.result().expect("ready result");
        assert_eq!(ready_res["status"], "setup_ready");
        assert!(
            FirstSetupJournal::pending(&root)
                .expect("pending")
                .is_empty()
        );
        assert!(FirstSetupJournal::ready_for(&root, RUN_ID).expect("ready_for"));

        // Interrupted after Ready is a no-op and preserves the earlier last_error.
        journal.interrupted("ignored").expect("interrupted ready");
        let reloaded = FirstSetupJournal::load(journal.directory()).expect("reload");
        assert_eq!(reloaded.phase(), FirstSetupPhase::Ready);
        assert_eq!(
            reloaded.snapshot().get("last_error").and_then(Value::as_str),
            Some("transient error")
        );

        let _ = delete_tree(&root);
    }

    #[test]
    fn cancel_with_original_tracks_data_loss_may_have_happened() {
        let root = temp_dir("first-setup-cancel");
        let setups_dir = root.join("first-setups");
        fs::create_dir_all(&setups_dir).expect("mkdir");

        let mut journal = FirstSetupJournal::create(
            &setups_dir,
            PREP_ID,
            &source_apk(),
            &normal_apk(),
            &access_apk(),
            &engine_id(),
            true,
            None,
            None,
        )
        .expect("create");
        assert!(journal.parent_run().is_none());
        journal.before_uninstall().expect("before_uninstall");
        journal
            .cancel_with_original(&source_apk())
            .expect("cancel_with_original");

        assert_eq!(journal.phase(), FirstSetupPhase::Cancelled);
        let res = journal.result().expect("cancelled result");
        assert_eq!(res["status"], "setup_cancelled");
        assert_eq!(res["fresh_consent_required"], true);
        assert_eq!(res["original_verified"], true);
        assert_eq!(res["data_loss_may_have_happened"], true);
        assert!(
            FirstSetupJournal::pending(&root)
                .expect("pending")
                .is_empty()
        );

        let _ = delete_tree(&root);
    }

    #[test]
    fn unpublished_creating_dir_is_ignored_by_history() {
        let root = temp_dir("first-setup-creating");
        let setups_dir = root.join("first-setups");
        let creating_dir = setups_dir.join(format!("{INITIALIZING}{PREP_ID}"));
        fs::create_dir_all(&creating_dir).expect("mkdir creating");
        assert!(
            FirstSetupJournal::history(&root)
                .expect("history")
                .is_empty()
        );
        let _ = delete_tree(&root);
    }

    #[test]
    fn load_rejects_inconsistent_phase_and_flags() {
        let root = temp_dir("first-setup-invalid");
        let setups_dir = root.join("first-setups");
        fs::create_dir_all(&setups_dir).expect("mkdir");

        let journal = FirstSetupJournal::create(
            &setups_dir,
            PREP_ID,
            &source_apk(),
            &normal_apk(),
            &access_apk(),
            &engine_id(),
            true,
            None,
            None,
        )
        .expect("create");

        let json_path = journal.directory().join("journal.json");
        let mut corrupt = journal.snapshot();
        corrupt["normal_verified"] = Value::Bool(true);
        fs::write(&json_path, serde_json::to_vec(&corrupt).expect("json")).expect("write");

        let err = FirstSetupJournal::load(journal.directory())
            .expect_err("PREPARED with normal_verified=true must fail");
        assert!(matches!(err, StoreError::Validation(_)));

        let _ = delete_tree(&root);
    }
}
