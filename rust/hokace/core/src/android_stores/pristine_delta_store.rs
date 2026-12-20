//! Pristine delta sealing, two-phase idempotent finalization, and log description.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use super::durable_files::{self, is_symlink_or_reparse, suffix_path};
use super::error::StoreError;
use super::policy::{is_valid_sha256, safe_path, sha256_file};
use super::receipts;
use super::session_journal::SessionJournal;

const MAX_STAGED_HASHES: usize = 65_536;

/// Pristine delta directory and two-phase crash-safe finalization store.
pub struct PristineDeltaStore;

impl PristineDeltaStore {
    /// In a session: the build input's rebuilt pristine files, deleted once the build is done.
    pub const BUILD_COPY: &'static str = "pristine";
    /// In a session: the delta of the install it stages, promoted once that install is complete.
    pub const SESSION_DELTA: &'static str = "pristine-delta.bin";
    /// Beside a schema-2 build attempt, outside its immutable receipt-hashed result.
    pub const FINALIZATION_PLAN: &'static str = "finalization-plan.json";

    /// Private `pristine/` directory under `files_dir`.
    pub fn directory(files_dir: &Path) -> PathBuf {
        files_dir.join("pristine")
    }

    /// Whether a translated phone can be repatched without clearing the game's data.
    pub fn held(files_dir: &Path) -> bool {
        Self::directory(files_dir).join("delta.bin").is_file()
    }

    /// Fresh hashes (and explicit `null` absence) for the four active pristine files.
    ///
    /// Checks `<file>.bak` before `<file>` for Android API 30 `AtomicFile` compatibility.
    pub fn active_identity(files_dir: &Path) -> Result<Value, StoreError> {
        let dir = Self::directory(files_dir);
        Ok(json!({
            "delta": file_identity_or_null(&dir.join("delta.bin"))?,
            "record": file_identity_or_null(&dir.join("staged-hashes.json"))?,
            "restore_refused": file_identity_or_null(&dir.join("restore-refused.json"))?,
            "redownload": file_identity_or_null(&dir.join("redownload.json"))?,
        }))
    }

    /// Seals what finalizing `journal`'s current build will do from `plan` before any game file is written.
    pub fn seal(
        files_dir: &Path,
        journal: &mut SessionJournal,
        plan: &Value,
    ) -> Result<(), StoreError> {
        let root = journal.result_root()?;
        if root == journal.directory() {
            return Err(StoreError::Validation(
                "Only an owned build attempt can be sealed".into(),
            ));
        }
        let attempt = root
            .parent()
            .ok_or_else(|| StoreError::Validation("Missing build attempt parent".into()))?;

        let saved = journal.snapshot();
        let delta_path = root.join(Self::SESSION_DELTA);
        let hashes = validate_seal_plan(&saved, plan, &delta_path)?;

        let plan_bytes = receipts::canonical_bytes(plan)?;
        durable_files::write_atomic_verified(&attempt.join(Self::FINALIZATION_PLAN), &plan_bytes)?;

        let old = record_seal_inputs_unchanged(files_dir, &saved)?;
        let final_record = merge_staged_hashes(files_dir, hashes)?;
        commit_seal_record(
            &root,
            attempt,
            files_dir,
            old,
            &final_record,
            &plan_bytes,
            &delta_path,
            journal,
        )
    }

    /// Two-phase idempotent crash-safe promotion of the sealed delta and staged hashes.
    pub fn finalize(files_dir: &Path, journal: &mut SessionJournal) -> Result<(), StoreError> {
        let canonical_files = fs::canonicalize(files_dir)?;
        let saved = journal.snapshot();
        let normal_verified = saved
            .get("normal_verified")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if journal.run_id().is_none()
            || !journal.payload_verified()
            || journal.dirty_packages()
            || journal.has_mutation_intent()
            || !normal_verified
        {
            return Err(StoreError::Conflict(
                "Finalization needs a verified payload and normal APK".into(),
            ));
        }

        let root = journal.result_root()?;
        if root == journal.directory() {
            return Err(StoreError::Validation(
                "Finalization needs an owned build attempt".into(),
            ));
        }
        let attempt = root
            .parent()
            .ok_or_else(|| StoreError::Validation("Missing build attempt parent".into()))?;
        let delta = root.join(Self::SESSION_DELTA);
        let hashes = root.join("staged-hashes.json");
        let plan_file = attempt.join(Self::FINALIZATION_PLAN);
        safe_path(&canonical_files, &plan_file, false)?;

        let plan = verify_sealed_material(&saved, &delta, &hashes, &plan_file)?;

        let keep = Self::directory(&canonical_files);
        durable_files::create_directories(&keep)?;
        safe_path(&canonical_files, &keep, true)?;
        let record = keep.join("staged-hashes.json");
        let active = keep.join("delta.bin");
        let intent_file = attempt.join("finalization").join("intent.json");

        let finalization_pending = saved
            .get("finalization_pending")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let finalized = saved
            .get("finalized")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        if !finalization_pending && !finalized {
            commit_finalization_intent(
                &saved,
                &plan,
                &canonical_files,
                attempt,
                &keep,
                &record,
                &active,
                &delta,
                &intent_file,
                journal,
            )?;
        }

        let current_saved = journal.snapshot();
        if sha256_file(&intent_file)?
            != current_saved
                .get("finalization_intent")
                .and_then(Value::as_str)
                .unwrap_or("")
        {
            return Err(StoreError::Integrity("Finalization intent changed".into()));
        }
        let intent = receipts::parse(&durable_files::read_committed(&intent_file)?)?;
        if intent.get("schema").and_then(Value::as_u64) != Some(1)
            || intent.get("plan").and_then(Value::as_str)
                != current_saved
                    .get("finalization_plan")
                    .and_then(Value::as_str)
        {
            return Err(StoreError::Integrity(
                "Finalization intent mismatches plan".into(),
            ));
        }

        let sealed = current_saved
            .get("sealed_active")
            .ok_or_else(|| StoreError::Validation("Missing sealed_active".into()))?;
        if !same_canonical(&intent["old_delta"], &sealed["delta"])?
            || !same_canonical(&intent["old_record"], &sealed["record"])?
        {
            return Err(StoreError::Integrity(
                "Finalization intent mismatches sealed_active".into(),
            ));
        }

        let classification = Self::active_identity(&canonical_files)?;
        let drops_redownload = !plan["redownload_done"].is_null()
            && !sealed["redownload"].is_null()
            && same_canonical(&plan["redownload_done"], &sealed["redownload"])?;
        if !same_canonical(&classification["redownload"], &sealed["redownload"])?
            && !(drops_redownload && classification["redownload"].is_null())
        {
            return Err(StoreError::Conflict("Re-download knowledge changed".into()));
        }
        if !same_canonical(
            &classification["restore_refused"],
            &sealed["restore_refused"],
        )? && !classification["restore_refused"].is_null()
        {
            return Err(StoreError::Conflict(
                "Restore refusal knowledge changed".into(),
            ));
        }

        let final_record_file = verify_intent_backups(attempt, &intent)?;

        let active_id = file_identity_or_null(&active)?;
        let record_id = file_identity_or_null(&record)?;
        let old_pair = same_canonical(&active_id, &intent["old_delta"])?
            && same_canonical(&record_id, &intent["old_record"])?;
        let intermediate = same_canonical(&active_id, &intent["old_delta"])?
            && same_canonical(&record_id, &intent["final_record"])?;
        let final_pair = same_canonical(&active_id, &intent["final_delta"])?
            && same_canonical(&record_id, &intent["final_record"])?;

        if !(!classification["restore_refused"].is_null()
            || sealed["restore_refused"].is_null()
            || final_pair)
        {
            return Err(StoreError::Conflict(
                "Refusal deletion precedes required metadata promotion".into(),
            ));
        }

        let already_finalized = current_saved
            .get("finalized")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let still_pending = current_saved
            .get("finalization_pending")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let state_ok = if already_finalized {
            final_pair
        } else {
            old_pair || intermediate || final_pair
        };
        if !state_ok {
            return Err(StoreError::Conflict(
                "Active pristine knowledge differs from the sealed finalization states".into(),
            ));
        }
        if already_finalized && !still_pending {
            if !classification["restore_refused"].is_null() {
                return Err(StoreError::Conflict(
                    "New refusal record after finalization".into(),
                ));
            }
            return Ok(());
        }

        promote_finalized_delta(
            &saved,
            &plan,
            &keep,
            &canonical_files,
            &delta,
            &record,
            &active,
            &final_record_file,
            &intent,
            sealed,
            drops_redownload,
            journal,
        )
    }

    /// Log lines for `build_snapshot`'s `pristine` report.
    pub fn describe(pristine: &Value) -> Vec<String> {
        let mode = pristine.get("mode").and_then(Value::as_str).unwrap_or("");
        if mode == "removed" {
            let rebuilt = pristine.get("rebuilt").and_then(Value::as_i64).unwrap_or(0);
            let mut lines = vec![format!("Restoring {rebuilt} original game files")];
            if let Some(restored) = assets_restored(pristine) {
                lines.push(restored);
            }
            return lines;
        }
        if mode != "rebuilt" {
            let stale = pristine.get("stale").and_then(Value::as_i64).unwrap_or(0);
            return vec![if stale > 0 {
                format!(
                    "The kept pristine delta no longer matches {stale} file(s); built from the game files as they are"
                )
            } else {
                "No pristine delta for this phone: built from the game files as they are".into()
            }];
        }
        let rebuilt = pristine.get("rebuilt").and_then(Value::as_i64).unwrap_or(0);
        let mut lines = vec![format!("Rebuilt {rebuilt} files from the pristine delta")];
        if let Some(replaced) = pristine.get("replaced").and_then(Value::as_array)
            && !replaced.is_empty()
        {
            lines.push(format!(
                "{} file(s) the game update replaced hold none of this patcher's translation; built from them as the update left them",
                replaced.len()
            ));
        }
        if let Some(restored) = pristine.get("restored").and_then(Value::as_array)
            && !restored.is_empty()
        {
            lines.push(format!(
                "{} file(s) this build leaves untranslated go back to their original bytes",
                restored.len()
            ));
        }
        if let Some(restored_assets) = assets_restored(pristine) {
            lines.push(restored_assets);
        }
        lines
    }
}

fn validate_seal_plan<'a>(
    saved: &Value,
    plan: &'a Value,
    delta_path: &Path,
) -> Result<&'a [Value], StoreError> {
    let remove = saved
        .get("remove")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let plan_obj = plan
        .as_object()
        .ok_or_else(|| StoreError::Validation("Finalization plan must be an object".into()))?;
    if plan_obj.get("schema").and_then(Value::as_u64) != Some(1)
        || plan_obj.get("remove").and_then(Value::as_bool) != Some(remove)
    {
        return Err(StoreError::Validation(
            "Finalization plan differs from the run".into(),
        ));
    }
    let delta_sha = sha256_file(delta_path)?;
    if plan_obj.get("delta_sha256").and_then(Value::as_str) != Some(delta_sha.as_str()) {
        return Err(StoreError::Validation(
            "Finalization plan delta differs".into(),
        ));
    }
    let hashes = plan_obj
        .get("staged_hashes")
        .and_then(Value::as_array)
        .ok_or_else(|| StoreError::Validation("Missing staged_hashes".into()))?;
    if hashes.len() > MAX_STAGED_HASHES {
        return Err(StoreError::Validation("Too many staged_hashes".into()));
    }
    for item in hashes {
        let h = item
            .as_str()
            .filter(|s| is_valid_sha256(s))
            .ok_or_else(|| StoreError::Validation("Invalid staged hash".into()))?;
        let _ = h;
    }
    if remove && !hashes.is_empty() {
        return Err(StoreError::Validation(
            "Remove records no translated bytes".into(),
        ));
    }
    if !plan_obj
        .get("redownload_done")
        .is_some_and(|v| v.is_null() || v.is_object())
    {
        return Err(StoreError::Validation("Invalid Re-download claim".into()));
    }
    Ok(hashes)
}

fn record_seal_inputs_unchanged(files_dir: &Path, saved: &Value) -> Result<Value, StoreError> {
    let old = PristineDeltaStore::active_identity(files_dir)?;
    if let Some(inputs) = saved
        .get("build_identity")
        .and_then(Value::as_object)
        .and_then(|bi| bi.get("delta"))
        .and_then(Value::as_object)
        .and_then(|d| d.get("files"))
        .and_then(Value::as_object)
    {
        for (file, field) in [
            ("delta.bin", "delta"),
            ("staged-hashes.json", "record"),
            ("restore-refused.json", "restore_refused"),
            ("redownload.json", "redownload"),
        ] {
            let expected = inputs
                .get(file)
                .ok_or_else(|| StoreError::Validation(format!("Missing delta input {file}")))?;
            if !same_canonical(expected, &old[field])? {
                return Err(StoreError::Conflict(format!(
                    "Finalization input changed after build: {file}"
                )));
            }
        }
    }
    Ok(old)
}

fn merge_staged_hashes(files_dir: &Path, hashes: &[Value]) -> Result<Vec<u8>, StoreError> {
    let mut all = BTreeSet::new();
    let kept_record = PristineDeltaStore::directory(files_dir).join("staged-hashes.json");
    if is_present(&kept_record) {
        let prior = receipts::parse(&durable_files::read_committed(&kept_record)?)?;
        if prior.get("schema").and_then(Value::as_u64) != Some(1) {
            return Err(StoreError::Validation(
                "Invalid staged-hashes schema".into(),
            ));
        }
        let entries = prior
            .get("sha256")
            .and_then(Value::as_array)
            .ok_or_else(|| StoreError::Validation("Missing sha256 array".into()))?;
        if entries.len() > MAX_STAGED_HASHES {
            return Err(StoreError::Validation(
                "Too many prior staged hashes".into(),
            ));
        }
        for entry in entries {
            let s = entry
                .as_str()
                .ok_or_else(|| StoreError::Validation("Invalid prior staged hash".into()))?;
            all.insert(s.to_owned());
        }
    }
    for item in hashes {
        all.insert(item.as_str().expect("validated").to_owned());
    }
    if all.len() > MAX_STAGED_HASHES || !all.iter().all(|h| is_valid_sha256(h)) {
        return Err(StoreError::Validation(
            "Merged staged hashes invalid".into(),
        ));
    }

    receipts::canonical_bytes(&json!({
        "schema": 1,
        "sha256": all.into_iter().collect::<Vec<String>>(),
    }))
}

#[allow(clippy::too_many_arguments)]
fn commit_seal_record(
    root: &Path,
    attempt: &Path,
    files_dir: &Path,
    old: Value,
    final_record: &[u8],
    plan_bytes: &[u8],
    delta_path: &Path,
    journal: &mut SessionJournal,
) -> Result<(), StoreError> {
    if !same_canonical(&old, &PristineDeltaStore::active_identity(files_dir)?)? {
        return Err(StoreError::Conflict(
            "Active pristine knowledge changed while sealing".into(),
        ));
    }
    durable_files::write_atomic_verified(&attempt.join("sealed-final-record.json"), final_record)?;

    let mut updates = Map::new();
    updates.insert(
        "sealed_delta".into(),
        Value::String(sha256_file(delta_path)?),
    );
    updates.insert(
        "sealed_hashes".into(),
        Value::String(sha256_file(&root.join("staged-hashes.json"))?),
    );
    updates.insert("sealed_active".into(), old);
    updates.insert(
        "sealed_record".into(),
        Value::String(receipts::digest(final_record)),
    );
    updates.insert(
        "finalization_plan".into(),
        Value::String(receipts::digest(plan_bytes)),
    );
    journal.record(&updates)
}

fn verify_sealed_material(
    saved: &Value,
    delta: &Path,
    hashes: &Path,
    plan_file: &Path,
) -> Result<Value, StoreError> {
    let plan_bytes = durable_files::read_committed(plan_file)?;
    if receipts::digest(&plan_bytes)
        != saved
            .get("finalization_plan")
            .and_then(Value::as_str)
            .unwrap_or("")
        || sha256_file(delta)?
            != saved
                .get("sealed_delta")
                .and_then(Value::as_str)
                .unwrap_or("")
        || sha256_file(hashes)?
            != saved
                .get("sealed_hashes")
                .and_then(Value::as_str)
                .unwrap_or("")
    {
        return Err(StoreError::Integrity(
            "Finalization material changed".into(),
        ));
    }

    let plan = receipts::parse(&plan_bytes)?;
    let remove = saved
        .get("remove")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if plan.get("remove").and_then(Value::as_bool) != Some(remove)
        || plan.get("delta_sha256").and_then(Value::as_str)
            != saved.get("sealed_delta").and_then(Value::as_str)
    {
        return Err(StoreError::Integrity(
            "Finalization plan mismatches sealed delta".into(),
        ));
    }
    Ok(plan)
}

#[allow(clippy::too_many_arguments)]
fn commit_finalization_intent(
    saved: &Value,
    plan: &Value,
    canonical_files: &Path,
    attempt: &Path,
    keep: &Path,
    record: &Path,
    active: &Path,
    delta: &Path,
    intent_file: &Path,
    journal: &mut SessionJournal,
) -> Result<(), StoreError> {
    let sealed_active = saved
        .get("sealed_active")
        .ok_or_else(|| StoreError::Validation("Missing sealed_active".into()))?;
    if !same_canonical(
        &PristineDeltaStore::active_identity(canonical_files)?,
        sealed_active,
    )? {
        return Err(StoreError::Conflict(
            "Active pristine knowledge changed after staging".into(),
        ));
    }
    let previous = attempt.join("finalization");
    durable_files::create_directories(&previous)?;
    for old in [active, record] {
        let name = old
            .file_name()
            .and_then(|n| n.to_str())
            .expect("known file name");
        let backup = previous.join(format!("previous-{name}"));
        if is_present(old) {
            let bak = suffix_path(old, ".bak");
            let committed = if bak.exists() { &bak } else { old };
            safe_path(keep, committed, false)?;
            if backup.exists() {
                if !same_canonical(
                    &file_identity_or_null(&backup)?,
                    &file_identity_or_null(old)?,
                )? {
                    return Err(StoreError::Integrity(
                        "Previous finalization backup differs".into(),
                    ));
                }
            } else {
                durable_files::write_atomic_verified(
                    &backup,
                    &durable_files::read_committed(old)?,
                )?;
            }
        } else if backup.exists() {
            return Err(StoreError::Integrity(
                "Unexpected previous finalization backup".into(),
            ));
        }
    }

    let mut all = BTreeSet::new();
    if is_present(record) {
        let prior = receipts::parse(&durable_files::read_committed(record)?)?;
        if prior.get("schema").and_then(Value::as_u64) != Some(1) {
            return Err(StoreError::Validation(
                "Invalid staged-hashes schema".into(),
            ));
        }
        let entries = prior
            .get("sha256")
            .and_then(Value::as_array)
            .ok_or_else(|| StoreError::Validation("Missing sha256 array".into()))?;
        if entries.len() > MAX_STAGED_HASHES {
            return Err(StoreError::Validation(
                "Too many prior staged hashes".into(),
            ));
        }
        for entry in entries {
            let s = entry
                .as_str()
                .ok_or_else(|| StoreError::Validation("Invalid prior staged hash".into()))?;
            all.insert(s.to_owned());
        }
    }
    let added = plan
        .get("staged_hashes")
        .and_then(Value::as_array)
        .ok_or_else(|| StoreError::Validation("Missing staged_hashes".into()))?;
    for entry in added {
        let s = entry
            .as_str()
            .ok_or_else(|| StoreError::Validation("Invalid staged hash".into()))?;
        all.insert(s.to_owned());
    }
    if all.len() > MAX_STAGED_HASHES || !all.iter().all(|h| is_valid_sha256(h)) {
        return Err(StoreError::Validation(
            "Merged staged hashes invalid".into(),
        ));
    }
    let final_record = receipts::canonical_bytes(&json!({
        "schema": 1,
        "sha256": all.into_iter().collect::<Vec<String>>(),
    }))?;
    let sealed_record = saved
        .get("sealed_record")
        .and_then(Value::as_str)
        .unwrap_or("");
    if receipts::digest(&final_record) != sealed_record
        || receipts::digest(&durable_files::read_committed(
            &attempt.join("sealed-final-record.json"),
        )?) != sealed_record
    {
        return Err(StoreError::Integrity(
            "Final record digest differs from sealed_record".into(),
        ));
    }

    let remove = saved
        .get("remove")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let files_count = plan.get("files").and_then(Value::as_u64).unwrap_or(0);
    let final_delta = if remove || files_count == 0 {
        Value::Null
    } else {
        file_identity_or_null(delta)?
    };
    let intent = json!({
        "schema": 1,
        "plan": saved["finalization_plan"],
        "old_delta": file_identity_or_null(active)?,
        "old_record": file_identity_or_null(record)?,
        "final_delta": final_delta,
        "final_record": {
            "size": final_record.len(),
            "sha256": receipts::digest(&final_record),
        },
    });
    if intent_file.exists() {
        let existing = receipts::parse(&durable_files::read_committed(intent_file)?)?;
        if receipts::canonical_bytes(&existing)? != receipts::canonical_bytes(&intent)? {
            return Err(StoreError::Integrity(
                "Uncommitted finalization intent differs".into(),
            ));
        }
    } else {
        durable_files::write_atomic_verified(intent_file, &receipts::canonical_bytes(&intent)?)?;
    }
    durable_files::write_atomic_verified(
        &previous.join("final-staged-hashes.json"),
        &final_record,
    )?;

    let mut updates = Map::new();
    updates.insert("finalization_pending".into(), Value::Bool(true));
    updates.insert("finalized".into(), Value::Bool(false));
    updates.insert(
        "finalization_intent".into(),
        Value::String(sha256_file(intent_file)?),
    );
    journal.record(&updates)
}

fn verify_intent_backups(attempt: &Path, intent: &Value) -> Result<PathBuf, StoreError> {
    for (name, key) in [
        ("delta.bin", "old_delta"),
        ("staged-hashes.json", "old_record"),
    ] {
        let backup_id = file_identity_or_null(
            &attempt
                .join("finalization")
                .join(format!("previous-{name}")),
        )?;
        if !same_canonical(&backup_id, &intent[key])? {
            return Err(StoreError::Integrity("Finalization backup changed".into()));
        }
    }
    let final_record_file = attempt
        .join("finalization")
        .join("final-staged-hashes.json");
    if !same_canonical(
        &file_identity_or_null(&final_record_file)?,
        &intent["final_record"],
    )? {
        return Err(StoreError::Integrity(
            "Final staged-hash record changed".into(),
        ));
    }
    Ok(final_record_file)
}

#[allow(clippy::too_many_arguments)]
fn promote_finalized_delta(
    saved: &Value,
    plan: &Value,
    keep: &Path,
    canonical_files: &Path,
    delta: &Path,
    record: &Path,
    active: &Path,
    final_record_file: &Path,
    intent: &Value,
    sealed: &Value,
    drops_redownload: bool,
    journal: &mut SessionJournal,
) -> Result<(), StoreError> {
    durable_files::write_atomic_verified(
        record,
        &durable_files::read_committed(final_record_file)?,
    )?;
    let remove = saved
        .get("remove")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let files_count = plan.get("files").and_then(Value::as_u64).unwrap_or(0);
    if remove || files_count == 0 {
        delete_if_present(keep, active)?;
    } else {
        durable_files::write_atomic_verified(active, &fs::read(delta)?)?;
    }
    if !same_canonical(&file_identity_or_null(active)?, &intent["final_delta"])?
        || !same_canonical(&file_identity_or_null(record)?, &intent["final_record"])?
    {
        return Err(StoreError::Integrity(
            "Kept pristine delta read-back differs".into(),
        ));
    }

    let refused = keep.join("restore-refused.json");
    let refused_id = file_identity_or_null(&refused)?;
    if !same_canonical(&refused_id, &sealed["restore_refused"])? && !refused_id.is_null() {
        return Err(StoreError::Conflict(
            "Restore refusal knowledge changed".into(),
        ));
    }
    delete_if_present(keep, &refused)?;
    if !PristineDeltaStore::active_identity(canonical_files)?["restore_refused"].is_null() {
        return Err(StoreError::Integrity(
            "restore-refused.json remained after deletion".into(),
        ));
    }

    if drops_redownload {
        let marker = keep.join("redownload.json");
        let marker_id = file_identity_or_null(&marker)?;
        if !same_canonical(&marker_id, &sealed["redownload"])? && !marker_id.is_null() {
            return Err(StoreError::Conflict("Re-download knowledge changed".into()));
        }
        delete_if_present(keep, &marker)?;
        if !PristineDeltaStore::active_identity(canonical_files)?["redownload"].is_null() {
            return Err(StoreError::Integrity(
                "redownload.json remained after deletion".into(),
            ));
        }
    }

    let mut done = Map::new();
    done.insert("finalized".into(), Value::Bool(true));
    done.insert("finalization_pending".into(), Value::Bool(false));
    journal.record(&done)
}

fn assets_restored(pristine: &Value) -> Option<String> {
    let packages = pristine.get("assets_restored").and_then(Value::as_array)?;
    if packages.is_empty() {
        return None;
    }
    let names: Vec<&str> = packages.iter().map(|v| v.as_str().unwrap_or("")).collect();
    Some(format!(
        "Wrote the original bytes back into package {}, which a game update kept partly translated",
        names.join(", ")
    ))
}

fn reject_ancestors_symlinks(path: &Path) -> Result<(), StoreError> {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut current: Option<&Path> = Some(&abs);
    while let Some(cur) = current {
        if let Ok(meta) = fs::symlink_metadata(cur)
            && is_symlink_or_reparse(&meta)
        {
            return Err(StoreError::Validation(format!(
                "Refusing to operate on symbolic link: {}",
                cur.display()
            )));
        }
        current = cur.parent();
    }
    Ok(())
}

fn is_present(file: &Path) -> bool {
    file.exists() || suffix_path(file, ".bak").exists()
}

fn file_identity_or_null(file: &Path) -> Result<Value, StoreError> {
    reject_ancestors_symlinks(file)?;
    let bak = suffix_path(file, ".bak");
    if let Ok(meta) = fs::symlink_metadata(&bak) {
        if is_symlink_or_reparse(&meta) {
            return Err(StoreError::Validation(format!(
                "Refusing to read symbolic link: {}",
                bak.display()
            )));
        }
        return receipts::file_identity(&bak);
    }
    if file.exists() {
        return receipts::file_identity(file);
    }
    Ok(Value::Null)
}

fn same_canonical(left: &Value, right: &Value) -> Result<bool, StoreError> {
    Ok(receipts::canonical_bytes(left)? == receipts::canonical_bytes(right)?)
}

fn delete_if_present(keep: &Path, file: &Path) -> Result<(), StoreError> {
    let bak = suffix_path(file, ".bak");
    for candidate in [file, &bak] {
        if candidate.exists() {
            safe_path(keep, candidate, false)?;
            fs::remove_file(candidate)?;
            durable_files::sync_directory(keep)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use serde_json::{Map, json};

    use super::*;
    use crate::android_stores::policy::sha256_hex;
    use crate::android_stores::session_journal::{MutationOperation, PatchPhase};

    fn temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("mkdir");
        dir.canonicalize().unwrap_or(dir)
    }

    fn setup_journal_with_attempt(
        files_dir: &Path,
        run_id: &str,
        attempt_id: &str,
    ) -> SessionJournal {
        let sessions = files_dir.join("sessions");
        durable_files::create_directories(&sessions).expect("mkdir sessions");
        let sha_a = "a".repeat(64);
        let sha_b = "b".repeat(64);
        let auth_key = "c".repeat(64);
        let mut journal = SessionJournal::create(
            &sessions,
            &sha_a,
            &sha_b,
            None,
            Some(run_id),
            Some(&auth_key),
        )
        .expect("create journal");

        let result_dir = journal
            .directory()
            .join("build-attempts")
            .join(attempt_id)
            .join("result");
        durable_files::create_directories(&result_dir).expect("mkdir result");

        let delta_bytes = b"delta-payload-v2";
        fs::write(
            result_dir.join(PristineDeltaStore::SESSION_DELTA),
            delta_bytes,
        )
        .expect("write delta");
        fs::write(result_dir.join("staged-hashes.json"), b"{\"schema\":1}").expect("write hashes");

        let mut rec = Map::new();
        rec.insert("build_attempt".into(), json!(attempt_id));
        journal.record(&rec).expect("record attempt");
        journal
    }

    #[test]
    fn active_identity_prefers_bak_and_reports_absent_as_null() {
        let root = temp_dir("pristine-active-id");
        let keep = PristineDeltaStore::directory(&root);
        durable_files::create_directories(&keep).expect("mkdir keep");

        let empty = PristineDeltaStore::active_identity(&root).expect("active empty");
        assert!(empty["delta"].is_null());
        assert!(empty["record"].is_null());
        assert!(empty["restore_refused"].is_null());
        assert!(empty["redownload"].is_null());

        fs::write(keep.join("delta.bin"), b"live").expect("write live");
        fs::write(keep.join("delta.bin.bak"), b"committed-bak").expect("write bak");
        let with_bak = PristineDeltaStore::active_identity(&root).expect("active bak");
        assert_eq!(with_bak["delta"]["sha256"], sha256_hex(b"committed-bak"));
        assert_eq!(with_bak["delta"]["size"], 13);

        let _ = durable_files::delete_tree(&root);
    }

    #[test]
    fn seal_and_finalize_are_idempotent_and_clean_up_markers() {
        let root = temp_dir("pristine-seal-finalize");
        let keep = PristineDeltaStore::directory(&root);
        durable_files::create_directories(&keep).expect("mkdir keep");

        let old_hash = "1".repeat(64);
        let new_hash = "2".repeat(64);
        let prior_hashes = receipts::canonical_bytes(&json!({
            "schema": 1,
            "sha256": [old_hash],
        }))
        .expect("canon");
        durable_files::write_atomic_verified(&keep.join("delta.bin"), b"old-delta")
            .expect("write old delta");
        durable_files::write_atomic_verified(&keep.join("staged-hashes.json"), &prior_hashes)
            .expect("write old hashes");
        durable_files::write_atomic_verified(&keep.join("restore-refused.json"), b"{}")
            .expect("write refused");
        let redownload_bytes = b"{\"packages\":[\"1\"]}";
        durable_files::write_atomic_verified(&keep.join("redownload.json"), redownload_bytes)
            .expect("write redownload");

        let run_id = "00000000-0000-4000-8000-000000000021";
        let attempt_id = "00000000-0000-4000-8000-000000000022";
        let mut journal = setup_journal_with_attempt(&root, run_id, attempt_id);

        let delta_sha = sha256_hex(b"delta-payload-v2");
        let plan = json!({
            "schema": 1,
            "remove": false,
            "files": 1,
            "delta_sha256": delta_sha,
            "staged_hashes": [new_hash],
            "redownload_done": {
                "size": redownload_bytes.len(),
                "sha256": sha256_hex(redownload_bytes),
            },
        });

        PristineDeltaStore::seal(&root, &mut journal, &plan).expect("seal");
        assert!(journal.snapshot()["sealed_record"].is_string());

        // Advance journal to payload verified + normal_verified = true
        journal
            .intent(
                MutationOperation::WriteFile,
                json!({"path": "packages/1/1.db"}),
            )
            .expect("intent");
        journal
            .file_committed("packages/1/1.db")
            .expect("committed");
        let mut verified = Map::new();
        verified.insert("packages_dirty".into(), json!(false));
        verified.insert("patch_payload_verified".into(), json!(true));
        verified.insert("normal_verified".into(), json!(true));
        journal
            .outcome(PatchPhase::Restoring, Some(&verified))
            .expect("record verified");

        PristineDeltaStore::finalize(&root, &mut journal).expect("finalize 1");
        // Second call must be idempotent.
        PristineDeltaStore::finalize(&root, &mut journal).expect("finalize 2");

        assert!(journal.snapshot()["finalized"].as_bool().unwrap_or(false));
        assert!(!keep.join("restore-refused.json").exists());
        assert!(!keep.join("redownload.json").exists());
        assert_eq!(
            fs::read(keep.join("delta.bin")).expect("read delta"),
            b"delta-payload-v2"
        );
        let merged = receipts::parse(&fs::read(keep.join("staged-hashes.json")).expect("read"))
            .expect("parse merged");
        assert_eq!(merged["sha256"], json!([old_hash, new_hash]));

        // Journal can now transition to COMPLETE
        journal
            .outcome(PatchPhase::Restoring, None)
            .expect("restoring");
        let mut complete = Map::new();
        complete.insert("normal_verified".into(), json!(true));
        journal
            .outcome(PatchPhase::Complete, Some(&complete))
            .expect("complete");

        let _ = durable_files::delete_tree(&root);
    }

    #[test]
    fn describe_formats_all_modes() {
        let removed = json!({
            "mode": "removed",
            "rebuilt": 5,
            "assets_restored": ["1", "2"],
        });
        assert_eq!(
            PristineDeltaStore::describe(&removed),
            vec![
                "Restoring 5 original game files",
                "Wrote the original bytes back into package 1, 2, which a game update kept partly translated",
            ]
        );

        let stale = json!({"mode": "plain", "stale": 3});
        assert_eq!(
            PristineDeltaStore::describe(&stale),
            vec![
                "The kept pristine delta no longer matches 3 file(s); built from the game files as they are"
            ]
        );

        let no_delta = json!({"mode": "plain", "stale": 0});
        assert_eq!(
            PristineDeltaStore::describe(&no_delta),
            vec!["No pristine delta for this phone: built from the game files as they are"]
        );

        let rebuilt = json!({
            "mode": "rebuilt",
            "rebuilt": 12,
            "replaced": ["a"],
            "restored": ["b", "c"],
        });
        assert_eq!(
            PristineDeltaStore::describe(&rebuilt),
            vec![
                "Rebuilt 12 files from the pristine delta",
                "1 file(s) the game update replaced hold none of this patcher's translation; built from them as the update left them",
                "2 file(s) this build leaves untranslated go back to their original bytes",
            ]
        );
    }
}
