//! Re-download plan measurement, binding, pinning, approval lookup, and hold-check.
//!
//! Port of `RedownloadPlans.kt`. Uses `hokace_core::mobile_snapshot::redownload` directly —
//! no Python runtime required.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::android_stores::{
    ApkIdentity, RedownloadConsentRecord, Run, RunStore, SessionJournal, StoreError, Target,
    durable_files,
    policy::{is_valid_uuid, safe_path, sha256_file, validate_game_relative_path},
    receipts,
};
use crate::mobile_snapshot::mixed::cache::Cache as MixedCache;
use crate::mobile_snapshot::redownload as core_redownload;
use crate::scan::PyError;

use super::worker_status::REDOWNLOAD_CONSENT;

const REDOWNLOAD_RECORD: &str = "redownload.json";
const RESTORE_REFUSED_RECORD: &str = "restore-refused.json";
const MAX_STAGED_BYTES: u64 = 1024 * 1024;
const DELETE_OPERATION: &str = "redownload_delete";

/// Stable consequence codes bound into every Re-download plan digest.
pub const REDOWNLOAD_CONSEQUENCES: &[&str] = &[
    "delete_listed_package_files",
    "clear_watchdog",
    "game_downloads_listed_packages",
    "translation_waits_for_download",
    "no_other_game_data_deleted",
    "login_kept",
];

/// APK binding carried by a run (`PatchCoordinator.RunApks`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunApks {
    pub recovery_id: String,
    pub root: bool,
    pub access: Option<ApkIdentity>,
}

impl RunApks {
    pub fn binding_json(&self) -> Value {
        json!({
            "recovery_id": self.recovery_id,
            "root": self.root,
            "access_sha256": self.access.as_ref().map(|a| Value::String(a.sha256.clone())).unwrap_or(Value::Null),
        })
    }
}

/// The live inputs a Re-download plan is measured from and bound to.
#[derive(Debug, Clone, Copy)]
pub struct PlanInputs<'a> {
    pub apks: &'a RunApks,
    pub engine_dir: &'a Path,
    pub run: &'a Run,
    /// The session snapshot's `manifest.json`.
    pub manifest: &'a Path,
}

/// Manages Re-download plan creation, verification, pinning, and approval queries.
pub struct RedownloadPlans {
    files_dir: PathBuf,
    pristine_dir: PathBuf,
    work_root: Option<String>,
    producer_identity: Option<Value>,
}

impl RedownloadPlans {
    pub fn new(
        files_dir: PathBuf,
        pristine_dir: PathBuf,
        work_root: Option<String>,
        producer_identity: Option<Value>,
    ) -> Self {
        Self {
            files_dir,
            pristine_dir,
            work_root,
            producer_identity,
        }
    }

    fn run_store(&self) -> Result<RunStore, StoreError> {
        match &self.work_root {
            Some(wr) => RunStore::with_work_root(&self.files_dir, wr),
            None => RunStore::new(&self.files_dir),
        }
    }

    fn producer_key(&self) -> Result<Value, StoreError> {
        match &self.producer_identity {
            Some(id) => Ok(Value::String(receipts::identity_key(id)?)),
            None => Ok(Value::Null),
        }
    }

    fn target_json(run: &Run) -> Value {
        let mut obj = run
            .target
            .to_json()
            .as_object()
            .cloned()
            .unwrap_or_default();
        obj.insert("provider".to_owned(), json!(run.provider.key()));
        Value::Object(obj)
    }

    /// Measure the exact Re-download scope from `journal`'s verified snapshot into a fresh plan
    /// folder and bind it with canonical `plan.json` (`RedownloadPlans.planRedownload`).
    pub fn plan_redownload(
        &self,
        journal: &SessionJournal,
        inputs: PlanInputs<'_>,
        cache: &MixedCache,
    ) -> Result<(String, Value), StoreError> {
        let PlanInputs {
            apks,
            engine_dir,
            run,
            manifest,
        } = inputs;
        let parent = journal.directory().join("redownload-plans");
        durable_files::create_directories(&parent)?;
        let base = fs::canonicalize(&self.files_dir)?;
        safe_path(&base, &parent, true)?;

        let id = durable_files::new_uuid_v4()?;
        let folder = parent.join(&id);
        let mut measured_mixed = None;
        let (summary, snapshot) = core_redownload::plan(
            engine_dir,
            journal.directory(),
            &self.pristine_dir,
            Some(&folder),
            cache,
            &mut measured_mixed,
            |err: PyError, _cause: PyError| StoreError::from(err),
        )?;
        let measured = core_redownload::review(
            &summary,
            &snapshot,
            &self.pristine_dir,
            |err: PyError, _cause: PyError| StoreError::from(err),
        )?;

        let engine_id = engine_dir
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| StoreError::Validation("Invalid engine directory".to_owned()))?;
        let plan = json!({
            "schema": 1,
            "kind": "redownload",
            "run_id": run.id,
            "session_id": journal.id(),
            "authorization_key": run.authorization_key,
            "action": run.action,
            "target": Self::target_json(run),
            "snapshot_manifest_sha256": sha256_file(manifest)?,
            "engine_id": engine_id,
            "producer_key": self.producer_key()?,
            "apks": apks.binding_json(),
            "delta": measured.get("delta").cloned().unwrap_or(Value::Null),
            "records": measured.get("records").cloned().unwrap_or(Value::Null),
            "packages": measured.get("packages").cloned().unwrap_or(Value::Null),
            "files": measured.get("files").cloned().unwrap_or(Value::Null),
            "watchdog": {
                "change": "clear",
                "files": measured.get("watchdog").cloned().unwrap_or(Value::Null),
            },
            "consequences": REDOWNLOAD_CONSEQUENCES,
        });

        self.require_plan_scope(&folder, &plan, manifest)?;
        let bytes = receipts::canonical_bytes(&plan)?;
        durable_files::write_atomic_verified(&folder.join("plan.json"), &bytes)?;
        Ok((id, plan))
    }

    /// Validate that `plan`'s files match `folder/staged-hashes.json` and `manifest`, and its
    /// Watchdog files match `manifest`.
    pub fn require_plan_scope(
        &self,
        folder: &Path,
        plan: &Value,
        manifest: &Path,
    ) -> Result<(), StoreError> {
        let manifest_val = receipts::parse(&fs::read(manifest)?)?;
        let entries = manifest_val
            .get("files")
            .and_then(Value::as_object)
            .ok_or_else(|| StoreError::Integrity("Manifest missing files".to_owned()))?;
        let files = plan
            .get("files")
            .and_then(Value::as_object)
            .ok_or_else(|| StoreError::Integrity("Plan missing files".to_owned()))?;
        if files.is_empty() || files.len() > 8192 {
            return Err(StoreError::Integrity(
                "Unsupported Re-download file count".to_owned(),
            ));
        }

        let staged_file = folder.join("staged-hashes.json");
        let base = fs::canonicalize(&self.files_dir)?;
        safe_path(&base, &staged_file, false)?;
        let staged_len = fs::metadata(&staged_file)?.len();
        if staged_len == 0 || staged_len > MAX_STAGED_BYTES {
            return Err(StoreError::Integrity(
                "Invalid Re-download staged list".to_owned(),
            ));
        }
        let staged_val = receipts::parse(&fs::read(&staged_file)?)?;
        let staged = staged_val
            .as_object()
            .ok_or_else(|| StoreError::Integrity("Invalid staged-hashes.json".to_owned()))?;

        let staged_keys: BTreeSet<String> = staged.keys().map(|k| format!("packages/{k}")).collect();
        let file_keys: BTreeSet<String> = files.keys().cloned().collect();
        if staged_keys != file_keys {
            return Err(StoreError::Integrity(
                "The Re-download staged list differs from its plan".to_owned(),
            ));
        }

        let mut owners = BTreeSet::new();
        for (name, staged_hash_val) in staged {
            let relative = format!("packages/{name}");
            validate_game_relative_path(&relative, true)?;
            let staged_hash = staged_hash_val.as_str().unwrap_or("");
            let entry = &files[&relative];
            let live = entries.get(&relative).ok_or_else(|| {
                StoreError::Integrity(format!(
                    "The Re-download plan differs from the snapshot: {name}"
                ))
            })?;
            let entry_sha = entry.get("sha256").and_then(Value::as_str).unwrap_or("");
            let live_sha = live.get("sha256").and_then(Value::as_str).unwrap_or("");
            if staged_hash != entry_sha
                || entry_sha != live_sha
                || entry.get("bytes") != live.get("bytes")
            {
                return Err(StoreError::Integrity(format!(
                    "The Re-download plan differs from the snapshot: {name}"
                )));
            }
            if let Some((pkg, _)) = name.split_once('/') {
                owners.insert(pkg.to_owned());
            } else {
                owners.insert(name.clone());
            }
        }

        let packages_obj = plan
            .get("packages")
            .and_then(Value::as_object)
            .ok_or_else(|| StoreError::Integrity("Plan missing packages".to_owned()))?;
        let packages: BTreeSet<String> = packages_obj.keys().cloned().collect();
        if packages.is_empty()
            || packages.len() > 1024
            || !packages
                .iter()
                .all(|p| !p.is_empty() && p.len() <= 20 && p.bytes().all(|b| b.is_ascii_digit()))
            || packages != owners
        {
            return Err(StoreError::Integrity(
                "Unsupported Re-download packages".to_owned(),
            ));
        }

        let watchdog = plan
            .get("watchdog")
            .and_then(|w| w.get("files"))
            .and_then(Value::as_object)
            .ok_or_else(|| StoreError::Integrity("Plan missing watchdog.files".to_owned()))?;
        let expected_wd: BTreeSet<String> = entries
            .keys()
            .filter(|k| k.starts_with("Watchdog/"))
            .cloned()
            .collect();
        let actual_wd: BTreeSet<String> = watchdog.keys().cloned().collect();
        if actual_wd != expected_wd
            || !expected_wd.iter().all(|k| {
                watchdog[k].get("sha256") == entries[k].get("sha256")
            })
        {
            return Err(StoreError::Integrity(
                "The Re-download Watchdog differs from the snapshot".to_owned(),
            ));
        }
        Ok(())
    }

    /// Read and verify the pinned plan named by `journal`.
    pub fn saved_plan(&self, journal: &SessionJournal) -> Result<Option<(String, Value)>, StoreError> {
        let saved = journal.snapshot();
        let Some(id) = saved
            .get("redownload_plan")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            return Ok(None);
        };
        if !is_valid_uuid(id) {
            return Err(StoreError::Validation(format!(
                "Invalid redownload plan id: {id}"
            )));
        }
        let plan_root = journal
            .redownload_plan_root()?
            .ok_or_else(|| StoreError::Integrity("Missing redownload plan root".to_owned()))?;
        let file = plan_root.join("plan.json");
        let base = fs::canonicalize(&self.files_dir)?;
        safe_path(&base, &file, false)?;
        let plan = receipts::parse(&durable_files::read_committed(&file)?)?;
        let expected_digest = saved
            .get("redownload_plan_sha256")
            .and_then(Value::as_str)
            .unwrap_or("");
        if receipts::identity_key(&plan)? != expected_digest {
            return Err(StoreError::Integrity(
                "The saved Re-download plan changed".to_owned(),
            ));
        }
        if plan.get("run_id").and_then(Value::as_str) != journal.run_id()
            || plan.get("session_id").and_then(Value::as_str) != Some(journal.id())
            || plan.get("authorization_key").and_then(Value::as_str) != journal.authorization_key()
        {
            return Err(StoreError::Integrity(
                "The Re-download plan belongs to another action".to_owned(),
            ));
        }
        Ok(Some((id.to_owned(), plan)))
    }

    /// Pin `plan` in the journal first, then offer it in `RunStore` (approving automatically
    /// unless the loop guard holds it back).
    pub fn pin_redownload(
        &self,
        journal: &mut SessionJournal,
        run: &Run,
        local_target: &Target,
        id: &str,
        plan: &Value,
        waiting: bool,
    ) -> Result<(), StoreError> {
        let mut updates = Map::new();
        updates.insert("redownload_plan".to_owned(), json!(id));
        updates.insert(
            "redownload_plan_sha256".to_owned(),
            json!(receipts::identity_key(plan)?),
        );
        updates.insert("build_attempt".to_owned(), json!(""));
        if waiting {
            updates.insert("waiting_reason".to_owned(), json!(REDOWNLOAD_CONSENT));
        }
        journal.record(&updates)?;
        self.offer_redownload(run, local_target, id, plan)
    }

    pub fn offer_redownload(
        &self,
        run: &Run,
        local_target: &Target,
        id: &str,
        plan: &Value,
    ) -> Result<(), StoreError> {
        let files = plan
            .get("files")
            .and_then(Value::as_object)
            .ok_or_else(|| StoreError::Validation("Plan missing files".to_owned()))?;
        let bytes: u64 = files
            .values()
            .filter_map(|v| v.get("bytes").and_then(Value::as_u64))
            .sum();
        let mut packages: Vec<String> = plan
            .get("packages")
            .and_then(Value::as_object)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default();
        packages.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
        let digest = receipts::identity_key(plan)?;
        self.run_store()?.propose_redownload(
            &run.id,
            local_target,
            id,
            &digest,
            files.len() as u64,
            packages,
            bytes,
            true,
        )?;
        Ok(())
    }

    /// Return the run record's approval of `plan`, or `None` when held back for user review.
    pub fn approved_plan(
        &self,
        run: &Run,
        plan: &Value,
    ) -> Result<Option<RedownloadConsentRecord>, StoreError> {
        let digest = receipts::identity_key(plan)?;
        let loaded = self.run_store()?.load(&run.id)?;
        Ok(loaded
            .redownload
            .filter(|rd| rd.is_approved() && rd.plan_sha256 == digest))
    }

    /// Explain why the loop guard held `plan` back for user review.
    pub fn held_back_message(&self, run: &Run, plan: &Value) -> Result<String, StoreError> {
        let saved = self.run_store()?.load(&run.id)?;
        let mut again: Vec<String> = plan
            .get("packages")
            .and_then(Value::as_object)
            .map(|m| {
                m.keys()
                    .filter(|p| saved.redownloaded_packages.contains(p))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        again.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
        let delete_attempts = saved
            .attempts
            .get(DELETE_OPERATION)
            .and_then(Value::as_u64)
            .unwrap_or(0);
        Ok(if !again.is_empty() {
            format!(
                "Package {} is still damaged after its Re-download in this run; it is not deleted again without your review",
                again.join(", ")
            )
        } else if delete_attempts >= 2 {
            "The Re-download was interrupted twice; it is not deleted again without your review"
                .to_owned()
        } else {
            "The Re-download waits for your review; nothing was deleted".to_owned()
        })
    }

    /// Check whether a pinned, approved `plan` still matches the live evidence.
    pub fn pinned_plan_holds(
        &self,
        journal: &SessionJournal,
        plan: &Value,
        inputs: PlanInputs<'_>,
        deleting: bool,
    ) -> bool {
        let PlanInputs {
            apks,
            engine_dir,
            run,
            manifest,
        } = inputs;
        let check = (|| -> Result<bool, StoreError> {
            let engine_id = engine_dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("");
            let bound = plan.get("action").and_then(Value::as_str) == Some(run.action.as_str())
                && receipts::canonical(&plan["target"])?
                    == receipts::canonical(&Self::target_json(run))?
                && plan.get("snapshot_manifest_sha256").and_then(Value::as_str)
                    == Some(sha256_file(manifest)?.as_str())
                && plan.get("engine_id").and_then(Value::as_str) == Some(engine_id)
                && receipts::canonical(&plan["producer_key"])?
                    == receipts::canonical(&self.producer_key()?)?
                && receipts::canonical(&plan["apks"])?
                    == receipts::canonical(&apks.binding_json())?
                && receipts::canonical(&plan["consequences"])?
                    == receipts::canonical(&json!(REDOWNLOAD_CONSEQUENCES))?;
            if !bound {
                return Ok(false);
            }
            let Some(plan_root) = journal.redownload_plan_root()? else {
                return Ok(false);
            };
            self.require_plan_scope(&plan_root, plan, manifest)?;
            let evidence = core_redownload::evidence(&self.pristine_dir, |err, _cause| {
                StoreError::from(err)
            })?;
            let ev_delta = evidence.get("delta").unwrap_or(&Value::Null);
            let plan_delta = plan.get("delta").unwrap_or(&Value::Null);
            if receipts::canonical(ev_delta)? != receipts::canonical(plan_delta)? {
                return Ok(false);
            }
            let records = receipts::canonical(&evidence["records"])?;
            if records == receipts::canonical(&plan["records"])? {
                return Ok(true);
            }
            let snap = journal.snapshot();
            let Some(kept) = snap.get("redownload_kept").and_then(Value::as_object) else {
                return Ok(false);
            };
            let plan_digest = receipts::identity_key(plan)?;
            let expected_kept = json!({
                REDOWNLOAD_RECORD: kept.get("record").cloned().unwrap_or(Value::Null),
                RESTORE_REFUSED_RECORD: Value::Null,
            });
            Ok(deleting
                && kept.get("plan_sha256").and_then(Value::as_str) == Some(plan_digest.as_str())
                && records == receipts::canonical(&expected_kept)?)
        })();
        check.unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::{Compression, write::GzEncoder};

    use super::*;
    use crate::android_stores::boundary_fixtures::{
        FIXTURE_WORK_ROOT, copy_dir_recursive, fixtures_root, temp_dir,
    };
    use crate::android_stores::policy::sha256_hex;
    use crate::android_stores::{ApprovalSource, RedownloadState};
    use crate::pristine_delta::STAGED_HASHES_NAME;

    /// The run and session recorded by the Kotlin app in boundary `07b-redownload-approved`.
    const RUN_ID: &str = "680cc2db-e27e-4de1-9bda-41ff744147f0";
    const PACKAGE: &[u8] = b"translated-package-1-bytes";
    const PACKAGE_FILE: &str = "packages/1/1.db";
    const WATCHDOG_FILE: &str = "Watchdog/BrokenList.db";

    /// A `BrokenList.db` in which the game gave up on one asset of package 1.
    fn broken_list() -> Vec<u8> {
        let mut payload = vec![0u8; 68];
        payload[0..4].copy_from_slice(&8u32.to_le_bytes());
        payload[4..8].copy_from_slice(&61u32.to_le_bytes());
        payload[16..24].copy_from_slice(&0x0Au64.to_le_bytes());
        payload[64..68].copy_from_slice(&1u32.to_le_bytes());
        payload.push(b'1');
        let mut data = Vec::new();
        data.extend(0u32.to_le_bytes());
        data.extend(u32::MAX.to_le_bytes());
        data.extend((payload.len() as u32).to_le_bytes());
        data.extend([0u8; 8]);
        data.extend(payload);
        data
    }

    /// The recorded run on a copy, with a snapshot whose package 1 needs a Re-download.
    struct Fixture {
        files: PathBuf,
        pristine: PathBuf,
        engine: PathBuf,
        manifest: PathBuf,
        plans: RedownloadPlans,
        store: RunStore,
        journal: SessionJournal,
        run: Run,
        apks: RunApks,
    }

    impl Fixture {
        fn new(prefix: &str) -> Self {
            let files = temp_dir(prefix);
            copy_dir_recursive(
                &fixtures_root().join("boundaries/07b-redownload-approved/files"),
                &files,
            );

            let session = files.join("sessions").join(RUN_ID);
            let snapshot = session.join("snapshot");
            fs::remove_dir_all(&snapshot).unwrap();
            fs::create_dir_all(snapshot.join("packages/1")).unwrap();
            fs::create_dir_all(snapshot.join("Watchdog")).unwrap();
            let watchdog = broken_list();
            fs::write(snapshot.join(PACKAGE_FILE), PACKAGE).unwrap();
            fs::write(snapshot.join(WATCHDOG_FILE), &watchdog).unwrap();
            let manifest = snapshot.join("manifest.json");
            let listed = json!({
                "schema": 1,
                "directories": ["packages", "packages/1", "Watchdog"],
                "files": {
                    PACKAGE_FILE: {"sha256": sha256_hex(PACKAGE), "bytes": PACKAGE.len()},
                    WATCHDOG_FILE: {"sha256": sha256_hex(&watchdog), "bytes": watchdog.len()},
                },
            });
            fs::write(&manifest, listed.to_string()).unwrap();

            // The patcher staged package 1 in an earlier run, so its broken assets are ours.
            let pristine = files.join("pristine");
            fs::create_dir_all(&pristine).unwrap();
            fs::write(
                pristine.join(STAGED_HASHES_NAME),
                json!({"sha256": [sha256_hex(PACKAGE)]}).to_string(),
            )
            .unwrap();

            let engine = files.join("engine").join("a".repeat(64));
            for catalog in ["catalog", "catalog_id"] {
                let folder = engine.join(catalog);
                fs::create_dir_all(&folder).unwrap();
                let file = fs::File::create(folder.join("catalog.json.gz")).unwrap();
                let mut gz = GzEncoder::new(file, Compression::fast());
                let empty = json!({"schema": 1, "unique": {}, "contextual": [],
                                   "table_hashes": [], "graphics": []});
                gz.write_all(empty.to_string().as_bytes()).unwrap();
                gz.finish().unwrap();
            }

            let store = RunStore::with_work_root(&files, FIXTURE_WORK_ROOT).unwrap();
            let run = store.load(RUN_ID).unwrap();
            let journal = SessionJournal::load(&session).unwrap();
            let apks = RunApks {
                recovery_id: journal.recovery_id().to_owned(),
                root: false,
                access: None,
            };
            let plans = RedownloadPlans::new(
                files.clone(),
                pristine.clone(),
                Some(FIXTURE_WORK_ROOT.to_owned()),
                Some(json!({"producer": "fixture"})),
            );
            Self {
                files,
                pristine,
                engine,
                manifest,
                plans,
                store,
                journal,
                run,
                apks,
            }
        }

        fn inputs(&self) -> PlanInputs<'_> {
            PlanInputs {
                apks: &self.apks,
                engine_dir: &self.engine,
                run: &self.run,
                manifest: &self.manifest,
            }
        }

        fn plan(&self) -> (String, Value) {
            self.plans
                .plan_redownload(&self.journal, self.inputs(), &MixedCache::default())
                .expect("plan")
        }

        fn folder(&self, id: &str) -> PathBuf {
            self.journal.directory().join("redownload-plans").join(id)
        }

        fn pin(&mut self, id: &str, plan: &Value, waiting: bool) {
            let target = self.run.target.clone();
            let (store, plans, run, journal) =
                (&self.store, &self.plans, &self.run, &mut self.journal);
            store
                .coordinator(|| plans.pin_redownload(journal, run, &target, id, plan, waiting))
                .expect("pin");
        }

        fn progress(&self, plan: &Value, state: RedownloadState) {
            let digest = receipts::identity_key(plan).unwrap();
            self.store
                .coordinator(|| {
                    self.store
                        .redownload_progress(RUN_ID, &self.run.target, &digest, state)
                })
                .expect("progress");
        }

        fn holds(&self, plan: &Value, deleting: bool) -> bool {
            self.plans
                .pinned_plan_holds(&self.journal, plan, self.inputs(), deleting)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = durable_files::delete_tree(&self.files);
        }
    }

    #[test]
    fn planning_binds_the_exact_measured_scope() {
        let fx = Fixture::new("redownload-plan");
        let (id, plan) = fx.plan();

        assert_eq!(
            plan["files"],
            json!({PACKAGE_FILE: {"sha256": sha256_hex(PACKAGE), "bytes": PACKAGE.len()}})
        );
        let packages = plan["packages"].as_object().unwrap();
        assert_eq!(packages.keys().collect::<Vec<_>>(), ["1"]);
        let watchdog = broken_list();
        assert_eq!(
            plan["watchdog"],
            json!({"change": "clear", "files": {
                WATCHDOG_FILE: {"sha256": sha256_hex(&watchdog), "bytes": watchdog.len()},
            }})
        );
        assert_eq!(
            plan["records"],
            json!({REDOWNLOAD_RECORD: null, RESTORE_REFUSED_RECORD: null})
        );
        assert_eq!(plan["delta"]["present"], json!(false));
        assert_eq!(plan["run_id"], json!(RUN_ID));
        assert_eq!(plan["session_id"], json!(fx.journal.id()));
        assert_eq!(plan["engine_id"], json!("a".repeat(64)));
        assert_eq!(plan["target"]["provider"], json!(fx.run.provider.key()));
        assert_eq!(plan["apks"], fx.apks.binding_json());
        assert_eq!(plan["consequences"], json!(REDOWNLOAD_CONSEQUENCES));
        assert_eq!(
            fs::read(fx.folder(&id).join("plan.json")).unwrap(),
            receipts::canonical_bytes(&plan).unwrap()
        );
    }

    #[test]
    fn a_pinned_plan_is_approved_once_and_reads_back() {
        let mut fx = Fixture::new("redownload-pin");
        let (id, plan) = fx.plan();
        assert!(fx.plans.approved_plan(&fx.run, &plan).unwrap().is_none());

        fx.pin(&id, &plan, true);
        assert_eq!(fx.journal.waiting_reason(), Some(REDOWNLOAD_CONSENT));
        assert_eq!(
            fx.plans.saved_plan(&fx.journal).unwrap(),
            Some((id.clone(), plan.clone()))
        );
        let approved = fx.plans.approved_plan(&fx.run, &plan).unwrap().unwrap();
        assert_eq!(approved.plan_id, id);
        assert_eq!(approved.packages, ["1"]);
        assert_eq!((approved.files, approved.bytes), (1, PACKAGE.len() as u64));
        assert_eq!(
            approved.approval.unwrap().source,
            ApprovalSource::Automatic
        );

        let mut other = plan.clone();
        other["consequences"] = json!([]);
        assert!(fx.plans.approved_plan(&fx.run, &other).unwrap().is_none());

        fs::write(
            fx.folder(&id).join("plan.json"),
            receipts::canonical_bytes(&other).unwrap(),
        )
        .unwrap();
        let error = fx.plans.saved_plan(&fx.journal).unwrap_err().to_string();
        assert!(error.contains("saved Re-download plan changed"), "{error}");
    }

    #[test]
    fn scope_refuses_a_plan_that_differs_from_its_staged_list_or_snapshot() {
        let fx = Fixture::new("redownload-scope");
        let (id, plan) = fx.plan();
        let folder = fx.folder(&id);
        let refusal = |plan: &Value| {
            fx.plans
                .require_plan_scope(&folder, plan, &fx.manifest)
                .unwrap_err()
                .to_string()
        };
        fx.plans
            .require_plan_scope(&folder, &plan, &fx.manifest)
            .expect("the measured plan");

        let mut changed = plan.clone();
        changed["files"] = json!({});
        assert!(refusal(&changed).contains("file count"));

        let mut changed = plan.clone();
        changed["files"]["packages/1/1_0.db"] = plan["files"][PACKAGE_FILE].clone();
        assert!(refusal(&changed).contains("staged list differs"));

        let mut changed = plan.clone();
        changed["files"][PACKAGE_FILE]["bytes"] = json!(1);
        assert!(refusal(&changed).contains("differs from the snapshot"));

        let mut changed = plan.clone();
        changed["packages"]["2"] = json!("not in the files");
        assert!(refusal(&changed).contains("Unsupported Re-download packages"));

        let mut changed = plan.clone();
        changed["watchdog"]["files"] = json!({});
        assert!(refusal(&changed).contains("Watchdog differs"));

        fs::write(folder.join("staged-hashes.json"), b"").unwrap();
        assert!(refusal(&plan).contains("Invalid Re-download staged list"));
    }

    #[test]
    fn a_pinned_plan_holds_only_for_the_inputs_it_was_measured_from() {
        let mut fx = Fixture::new("redownload-holds");
        let (id, plan) = fx.plan();
        assert!(!fx.holds(&plan, false), "another plan is still pinned");
        fx.pin(&id, &plan, false);
        assert!(fx.holds(&plan, false));

        let apks = RunApks {
            root: true,
            ..fx.apks.clone()
        };
        let engine = fx.engine.with_file_name("b".repeat(64));
        let mut run = fx.run.clone();
        run.action = "remove".to_owned();
        let manifest = fx.files.join("other-manifest.json");
        fs::write(&manifest, b"{}").unwrap();
        let same = fx.inputs();
        for (changed, inputs) in [
            ("apks", PlanInputs { apks: &apks, ..same }),
            (
                "engine",
                PlanInputs {
                    engine_dir: &engine,
                    ..same
                },
            ),
            ("run", PlanInputs { run: &run, ..same }),
            (
                "manifest",
                PlanInputs {
                    manifest: &manifest,
                    ..same
                },
            ),
        ] {
            assert!(
                !fx.plans
                    .pinned_plan_holds(&fx.journal, &plan, inputs, false),
                "{changed}"
            );
        }
    }

    /// `delta` covers `redownload.json` too, here as in the Kotlin app, so the exception for this
    /// plan's own record never applies: an interrupted deletion measures a new plan.
    #[test]
    fn a_record_kept_after_planning_releases_the_pinned_plan() {
        let mut fx = Fixture::new("redownload-kept");
        let (id, plan) = fx.plan();
        fx.pin(&id, &plan, false);
        let kept = core_redownload::remember(
            fx.journal.directory(),
            &fx.pristine,
            Some(&fx.folder(&id)),
        )
        .unwrap();
        let digest = receipts::identity_key(&plan).unwrap();
        let updates = Map::from_iter([(
            "redownload_kept".to_owned(),
            json!({"plan_sha256": digest, "record": kept["record"]}),
        )]);
        fx.journal.record(&updates).unwrap();

        assert!(!fx.holds(&plan, false));
        assert!(!fx.holds(&plan, true));
        let (_, again) = fx.plan();
        assert_eq!(again["records"][REDOWNLOAD_RECORD], kept["record"]);
    }

    #[test]
    fn the_loop_guard_holds_back_a_package_that_is_damaged_again() {
        let mut fx = Fixture::new("redownload-again");
        let (id, plan) = fx.plan();
        assert_eq!(
            fx.plans.held_back_message(&fx.run, &plan).unwrap(),
            "The Re-download waits for your review; nothing was deleted"
        );
        fx.pin(&id, &plan, false);
        fx.progress(&plan, RedownloadState::Deleting);
        fx.progress(&plan, RedownloadState::Deleted);

        let (id, plan) = fx.plan();
        fx.pin(&id, &plan, true);
        assert!(fx.plans.approved_plan(&fx.run, &plan).unwrap().is_none());
        let message = fx.plans.held_back_message(&fx.run, &plan).unwrap();
        assert!(message.starts_with("Package 1 is still damaged"), "{message}");
    }

    #[test]
    fn the_loop_guard_holds_back_a_twice_interrupted_deletion() {
        let mut fx = Fixture::new("redownload-interrupted");
        let (id, plan) = fx.plan();
        fx.pin(&id, &plan, false);
        for _ in 0..2 {
            fx.store
                .begin_attempt(RUN_ID, &fx.run.target, DELETE_OPERATION)
                .unwrap();
        }

        fx.apks.root = true;
        let (id, plan) = fx.plan();
        fx.pin(&id, &plan, true);
        assert!(fx.plans.approved_plan(&fx.run, &plan).unwrap().is_none());
        let message = fx.plans.held_back_message(&fx.run, &plan).unwrap();
        assert!(message.contains("interrupted twice"), "{message}");
    }
}
