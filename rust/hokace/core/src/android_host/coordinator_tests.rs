//! Whole actions through `AutomaticFlow`, `run_worker` and both coordinators, on the fake worker.
//!
//! [`World`] stands in for the phone and the app. Only the translation itself is faked: snapshots,
//! checkpoints, receipts, the pristine delta, Re-download plans and every journal are the real ones.

use std::{
    collections::VecDeque,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicI64, AtomicU64, Ordering},
    },
};

use flate2::{Compression, write::GzEncoder};
use serde_json::{Value, json};

use super::{
    AndroidWorker, AutomaticFlow, Choices, CoordinatorEngine, CoordinatorHost, CoordinatorPlatform,
    FakeAndroidWorker, FlowEnd, FlowStep, InstalledPackageMeta, Moment, NativeEngine,
    PatchCoordinator, ProviderState, SavedApks, UPDATE_STUCK, WorkerAction, WorkerError, WorkerHost,
    WorkerRequest, WorkerSignal, run_worker,
};
use crate::{
    android_stores::{
        ApkIdentity, EmergencyRestoreStore, FirstSetupPhase, GAME_PACKAGE,
        GAME_SIGNER_CERTIFICATE_SHA256, PatchPhase, PreparedPreparation, RedownloadState,
        RootPrepared, Run, RunStore, SessionJournal, ShellProvider, StoreError, Target,
        boundary_fixtures::temp_dir,
        policy::{sha256_file, sha256_hex},
    },
    mobile_snapshot::build_checkpoint::{self, Host, IdentityEvidence, Inputs, Request},
    pristine_delta, run_artifacts,
    scan::PyError,
};

const PREPARATION: &str = "bd2b4fb7-e4f4-4d00-ab5d-224cbc14c0f6";
const OFFICIAL_CERTIFICATE: &str =
    "e44a43437caa93b05aa0dc30551c9fce4386e4401529575388aee68274f66822";
const PACKAGE: &str = "packages/1/1.db";
const INFO: &str = "packages/1/1.info";
const VERSION: &[u8] = br#"{"version":"1.9.0.1"}"#;
/// The game's global index. It is no package, so planning a Re-download does not open it.
const UNTOUCHED: &str = "packages/builtin/Globalindex/GlobalIndexPrime.data";
const BROKEN_LIST: &str = "Watchdog/BrokenList.db";
const PRISTINE: &[u8] = b"zh: the package text the game downloaded";
const PLENTY: i64 = 64 * 1024 * 1024 * 1024;

fn translated(language: &str) -> Vec<u8> {
    let mut bytes = PRISTINE.to_vec();
    bytes[..2].copy_from_slice(language.as_bytes());
    bytes
}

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

type Hook = Box<dyn FnOnce() + Send>;
type SnapshotHook = Box<dyn FnOnce(&Path) + Send>;

/// The real engine, except that "translating" replaces the language tag of package 1.
#[derive(Default)]
struct FakeEngine {
    native: NativeEngine,
    builds: AtomicU64,
    during_build: Mutex<Option<Hook>>,
    during_build_snapshot: Mutex<Option<SnapshotHook>>,
    during_prepare: Mutex<Option<Hook>>,
    during_preflight: Mutex<Option<Hook>>,
    extra_staged: Mutex<Vec<(String, Vec<u8>)>>,
}

struct Stage<'a> {
    request: &'a Request<'a>,
    local_time: &'a mut dyn FnMut() -> Result<String, PyError>,
    extra_staged: Vec<(String, Vec<u8>)>,
}

fn io_error(error: std::io::Error) -> PyError {
    PyError::new("OSError", error.to_string())
}

impl Host for Stage<'_> {
    type Error = PyError;

    fn damaged_delta(&self, error: PyError, _cause: PyError) -> PyError {
        error
    }

    fn stage(&mut self, scratch: &Path, _: &Value, _: &Value) -> Result<Value, PyError> {
        let snapshot = scratch.join("snapshot");
        if snapshot.join(BROKEN_LIST).is_file() {
            return Err(PyError::new(
                "PatchError",
                format!("Package 1: {UPDATE_STUCK}"),
            ));
        }
        let live = fs::read(snapshot.join(PACKAGE)).map_err(io_error)?;
        let remove = self.request.remove;
        let staged = if remove {
            PRISTINE.to_vec()
        } else {
            translated(self.request.language)
        };
        let (original, out) = (scratch.join("original"), scratch.join("out"));
        for (folder, bytes) in [(&original, PRISTINE), (&out, &staged)] {
            fs::create_dir_all(folder.join("1")).map_err(io_error)?;
            fs::write(folder.join("1/1.db"), bytes).map_err(io_error)?;
        }
        let mut hashes_map = serde_json::Map::new();
        hashes_map.insert("1/1.db".to_owned(), json!(sha256_hex(&staged)));
        for (rel, bytes) in &self.extra_staged {
            let dest = out.join(rel);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(io_error)?;
            }
            fs::write(&dest, bytes).map_err(io_error)?;
            hashes_map.insert(rel.clone(), json!(sha256_hex(bytes)));
        }
        let hashes = Value::Object(hashes_map);
        fs::write(scratch.join("staged-hashes.json"), hashes.to_string()).map_err(io_error)?;
        let time = (self.local_time)()?;
        let mut delta =
            pristine_delta::make(&original, &out, Some(json!({"created": time})), false)?;
        if remove {
            delta.files.clear();
        }
        pristine_delta::write(&delta, &scratch.join("pristine-delta.bin"))?;
        let restored = if live == PRISTINE {
            json!([])
        } else {
            json!(["1/1.db"])
        };
        let mut summary = json!({
            "packages": [{"mode": "full", "stage_report": {"replacement_count": 3}}],
            "pristine": {"restored": restored},
        });
        if remove {
            summary["packages"] = json!([]);
            summary["removed"] = json!(["1/1.db"]);
        }
        Ok(summary)
    }

    fn elapsed(&mut self) -> Result<f64, PyError> {
        Ok(0.5)
    }
}

impl CoordinatorEngine for FakeEngine {
    fn mixed_cache(&self) -> &crate::mobile_snapshot::mixed::cache::Cache {
        self.native.mixed_cache()
    }

    fn preflight(&self, _: &Path) -> Result<(), PyError> {
        if let Some(hook) = self.during_preflight.lock().unwrap().take() {
            hook();
        }
        Ok(())
    }

    /// The fake APKs tell their role by their ZIP comment.
    fn prepare_game_apks(
        &self,
        _: &Path,
        source: &Path,
        destination: &Path,
    ) -> Result<Value, PyError> {
        let source = fs::read(source).map_err(io_error)?;
        let prefix = if source.windows(3).any(|label| label == b"s2-") {
            "s2-"
        } else {
            ""
        };
        fs::create_dir(destination).map_err(io_error)?;
        let mut built = json!({"label_warning": null});
        for role in ["normal", "access"] {
            let (bytes, identity) = apk(&format!("{prefix}{role}"), "", false);
            fs::write(destination.join(format!("{role}.apk")), bytes).map_err(io_error)?;
            built[role] = json!({"bytes": identity.bytes, "sha256": identity.sha256});
        }
        if let Some(hook) = self.during_prepare.lock().unwrap().take() {
            hook();
        }
        Ok(built)
    }

    fn keep_delta(&self, result: &Path, keep: &Path) -> Result<Value, PyError> {
        self.native.keep_delta(result, keep)
    }

    fn unpack(&self, stream: &mut dyn Read, to: &Path, budget: u64) -> Result<Value, PyError> {
        self.native.unpack(stream, to, budget)
    }

    fn parse_hash_stream(&self, stream: &mut dyn Read, budget: u64) -> Result<Value, PyError> {
        self.native.parse_hash_stream(stream, budget)
    }

    fn unpack_metadata(
        &self,
        stream: &mut dyn Read,
        destination: &Path,
        full_manifest: &Value,
        budget: u64,
    ) -> Result<Value, PyError> {
        self.native
            .unpack_metadata(stream, destination, full_manifest, budget)
    }

    fn select_snapshot_files(
        &self,
        snapshot: &Path,
        manifest: &Value,
        engine: &Path,
        language: &str,
        apk: &Path,
        keep: Option<&Path>,
        session: Option<&Path>,
        scratch: &Path,
    ) -> Result<Value, PyError> {
        self.native.select_snapshot_files(
            snapshot, manifest, engine, language, apk, keep, session, scratch,
        )
    }

    fn unpack_selected_files(
        &self,
        stream: &mut dyn Read,
        destination: &Path,
        selection: &std::collections::BTreeSet<String>,
        budget: u64,
    ) -> Result<Value, PyError> {
        self.native
            .unpack_selected_files(stream, destination, selection, budget)
    }

    fn reuse_snapshot_shards(
        &self,
        retired: &Path,
        destination: &Path,
        selection: &std::collections::BTreeSet<String>,
    ) -> Result<Value, PyError> {
        self.native
            .reuse_snapshot_shards(retired, destination, selection)
    }

    fn snapshot_checkpoint(
        &self,
        snapshot: &Path,
        identity: &Value,
        run_id: &str,
        publish: bool,
    ) -> Result<(), PyError> {
        self.native
            .snapshot_checkpoint(snapshot, identity, run_id, publish)
    }

    fn begin_snapshot_attempt(&self, session: &Path, run_id: &str) -> Result<Value, PyError> {
        self.native.begin_snapshot_attempt(session, run_id)
    }

    fn reset_attempt(
        &self,
        session: &Path,
        run_id: &str,
        attempt: &str,
        stage: &str,
    ) -> Result<(), PyError> {
        self.native.reset_attempt(session, run_id, attempt, stage)
    }

    fn measure_identity(
        &self,
        inputs: &Inputs<'_>,
        evidence: &IdentityEvidence<'_>,
    ) -> Result<Value, PyError> {
        self.native.measure_identity(inputs, evidence)
    }

    fn inspect(&self, inputs: &Inputs<'_>, attempt: &str) -> Result<Value, PyError> {
        self.native.inspect(inputs, attempt)
    }

    fn removal_bytes(&self, session: &Path, keep: &Path) -> Result<i128, PyError> {
        self.native.removal_bytes(session, keep)
    }

    fn estimate(&self, _: &Inputs<'_>, _: &str) -> Result<Value, PyError> {
        Ok(json!({"schema": 2, "estimate_only": true, "additional_bytes": 4096}))
    }

    fn build(
        &self,
        request: &Request<'_>,
        local_time: &mut dyn FnMut() -> Result<String, PyError>,
    ) -> Result<Value, PyError> {
        self.builds.fetch_add(1, Ordering::SeqCst);
        if let Some(hook) = self.during_build.lock().unwrap().take() {
            hook();
        }
        if let Some(hook) = self.during_build_snapshot.lock().unwrap().take() {
            let snap = request.inputs.session.join("snapshot");
            hook(&snap);
        }
        build_checkpoint::build(
            request,
            &mut Stage {
                request,
                local_time,
                extra_staged: self.extra_staged.lock().unwrap().clone(),
            },
        )
    }

    fn finalization_plan(&self, result: &Path, remove: bool) -> Result<Value, PyError> {
        self.native.finalization_plan(result, remove)
    }

    fn result_counts(&self, summary: &Value) -> Result<Value, PyError> {
        self.native.result_counts(summary)
    }

    fn copy_completed(
        &self,
        inputs: &Inputs<'_>,
        prior: &Path,
        digest: &str,
    ) -> Result<Value, PyError> {
        self.native.copy_completed(inputs, prior, digest)
    }

    fn keep_redownload(&self, session: &Path, keep: &Path, plan: &Path) -> Result<Value, PyError> {
        self.native.keep_redownload(session, keep, plan)
    }
}

#[test]
fn selective_snapshot_stores_only_metadata_and_selected_shards() {
    let world = World::new("selective-snapshot");
    let root = world.worker.state.lock().unwrap().game_data_root.clone();
    // Package 1 has a shard (selected as base_package); package 999 has an unselected shard.
    fs::write(root.join("packages/1/1_0.db"), b"pkg1-shard-bytes").unwrap();
    fs::create_dir_all(root.join("packages/999")).unwrap();
    fs::write(root.join("packages/999/999.db"), b"pkg999-index").unwrap();
    fs::write(root.join("packages/999/999_0.db"), b"pkg999-huge-unselected-shard").unwrap();

    let checked = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = checked.clone();
    world.during_build_snapshot(move |snapshot| {
        let manifest: Value =
            serde_json::from_slice(&fs::read(snapshot.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(manifest["schema"], 2);
        assert!(snapshot.join("packages/1/1_0.db").is_file());
        assert!(snapshot.join("packages/999/999.db").is_file());
        assert!(!snapshot.join("packages/999/999_0.db").exists());
        // Full manifest still records the unselected shard for full live validation.
        assert!(manifest["files"].get("packages/999/999_0.db").is_some());
        let verified = crate::mobile_snapshot::verify_snapshot(snapshot).unwrap();
        assert_eq!(verified["schema"], 2);
        let mat = crate::mobile_snapshot::materialized_packages(&verified).unwrap();
        assert!(mat.contains("1"));
        assert!(!mat.contains("999"));
        flag.store(true, Ordering::SeqCst);
    });

    world.translate("en");
    assert!(checked.load(Ordering::SeqCst));

    let session = world
        .files
        .join("sessions")
        .join(world.result()["session"].as_str().unwrap());
    let snapshot = session.join("snapshot");
    let manifest: Value =
        serde_json::from_slice(&fs::read(snapshot.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["schema"], 2);
    // Post-completion auto-cleanup removes materialized shard files while keeping manifest.json.
    assert!(!snapshot.join("packages/1/1_0.db").exists());
}

#[test]
fn selective_snapshot_failure_between_phases_resets_attempt_and_recovers() {
    let world = World::new("selective-crash");
    let root = world.worker.state.lock().unwrap().game_data_root.clone();
    fs::write(root.join("packages/1/1_0.db"), b"pkg1-shard-bytes").unwrap();
    world.worker.inject_error(
        "snapshot_game_files",
        WorkerError::Disconnected("lost worker during shard copy".to_owned()),
    );

    let checked = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = checked.clone();
    world.during_build_snapshot(move |snapshot| {
        assert!(snapshot.join("manifest.json").is_file());
        assert!(snapshot.join("packages/1/1_0.db").is_file());
        flag.store(true, Ordering::SeqCst);
    });

    let first = world.start("en");
    assert_eq!(first, FlowStep::End(FlowEnd::Result), "{}", world.trace());
    assert!(checked.load(Ordering::SeqCst));
    let session = world
        .files
        .join("sessions")
        .join(world.result()["session"].as_str().unwrap());
    let shard_calls = world
        .worker
        .calls()
        .iter()
        .filter(|c| c.as_str() == "snapshot_game_files")
        .count();
    assert_eq!(shard_calls, 2);
    assert!(session.join("snapshot/manifest.json").is_file());
    assert!(!session.join("snapshot/packages/1/1_0.db").exists());
}

#[test]
fn selective_snapshot_live_change_after_hash_fails_validation() {
    let world = World::new("selective-tamper");
    let root = world.worker.state.lock().unwrap().game_data_root.clone();
    fs::create_dir_all(root.join("packages/999")).unwrap();
    fs::write(root.join("packages/999/999.db"), b"pkg999-index").unwrap();
    fs::write(root.join("packages/999/999_0.db"), b"pkg999-original").unwrap();

    let mut hash_buf = Vec::new();
    world
        .worker
        .hash_game_snapshot(&mut hash_buf, crate::mobile_snapshot::MAX_HASH_STREAM_BYTES)
        .unwrap();
    let parsed =
        crate::mobile_snapshot::parse_hash_stream(std::io::Cursor::new(hash_buf), 1024 * 1024)
            .unwrap();
    let mut meta_buf = Vec::new();
    world
        .worker
        .snapshot_game_metadata(&mut meta_buf, 64 * 1024 * 1024)
        .unwrap();
    let dest = world.files.join("tamper-snap");
    crate::mobile_snapshot::extract_metadata_stream(
        std::io::Cursor::new(meta_buf),
        &dest,
        &parsed["manifest"],
        64 * 1024 * 1024,
    )
    .unwrap();

    // Mutate unselected shard on live layer after hash.
    fs::write(root.join("packages/999/999_0.db"), b"pkg999-mutated").unwrap();
    let err = world
        .worker
        .validate_game_snapshot(&dest.join("manifest.json"))
        .unwrap_err();
    assert!(
        err.message().contains("Game file changed: packages/999/999_0.db"),
        "{err:?}"
    );
}

/// A ZIP with an empty manifest, whose comment tells the apps apart.
fn apk(label: &str, certificate: &str, debuggable: bool) -> (Vec<u8>, ApkIdentity) {
    const NAME: &[u8] = b"AndroidManifest.xml";
    // The local header, the central one and the end record. Every size, offset and checksum left is zero.
    let mut bytes = b"PK\x03\x04\x14\0".to_vec();
    bytes.extend([0; 20]);
    bytes.extend([NAME.len() as u8, 0, 0, 0]);
    bytes.extend(NAME);
    let central = bytes.len() as u32;
    bytes.extend(b"PK\x01\x02\x14\0\x14\0");
    bytes.extend([0; 20]);
    bytes.extend([NAME.len() as u8, 0]);
    bytes.extend([0; 16]);
    bytes.extend(NAME);
    let size = bytes.len() as u32 - central;
    bytes.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
    bytes.extend(size.to_le_bytes());
    bytes.extend(central.to_le_bytes());
    bytes.extend((label.len() as u16).to_le_bytes());
    bytes.extend(label.as_bytes());
    let identity = ApkIdentity {
        bytes: bytes.len() as u64,
        sha256: sha256_hex(&bytes),
        package: GAME_PACKAGE.to_owned(),
        version_code: 1_090_001,
        version_name: "1.9.0.1".to_owned(),
        certificate_sha256: certificate.to_owned(),
        debuggable,
    };
    (bytes, identity)
}

struct FakePlatform {
    files: PathBuf,
    engine: PathBuf,
    apks: Vec<ApkIdentity>,
    usable: AtomicI64,
    producer: Value,
    target: Target,
}

impl CoordinatorPlatform for FakePlatform {
    fn engine(&self) -> Result<PathBuf, StoreError> {
        Ok(self.engine.clone())
    }

    fn producer_identity(&self) -> Option<Value> {
        Some(self.producer.clone())
    }

    fn local_target(&self) -> Result<Target, StoreError> {
        Ok(self.target.clone())
    }

    fn read_apk(&self, path: &Path) -> Result<ApkIdentity, StoreError> {
        let digest = sha256_file(path)?;
        self.apks
            .iter()
            .find(|identity| identity.sha256 == digest)
            .cloned()
            .ok_or_else(|| StoreError::Integrity("Unknown APK".to_owned()))
    }

    fn usable_bytes(&self) -> i64 {
        self.usable.load(Ordering::SeqCst)
    }

    fn local_time(&self) -> Result<String, StoreError> {
        Ok("2026-12-16T19:00:00".to_owned())
    }

    fn load_prepared(&self, id: &str) -> Result<PreparedPreparation, StoreError> {
        SavedApks::new(&self.files)?.load(id, |path| self.read_apk(path))
    }

    fn load_root(&self, id: &str) -> Result<RootPrepared, StoreError> {
        SavedApks::new(&self.files)?.load_root(id, |path| self.read_apk(path))
    }

    fn release_unneeded(
        &self,
        keep: &ApkIdentity,
        in_use: Option<&Path>,
        report: &mut dyn FnMut(&str),
    ) -> Result<(), StoreError> {
        SavedApks::new(&self.files)?.release_unneeded(keep, in_use, report)
    }

    fn remove_saved(&self, _: &ApkIdentity, _: &mut dyn FnMut(&str)) -> Result<bool, StoreError> {
        Ok(true)
    }

    fn share_duplicates(&self, report: &mut dyn FnMut(&str)) -> Result<(), StoreError> {
        report("Sharing identical saved APKs");
        Ok(())
    }
}

fn target() -> Target {
    Target {
        device: "fake-phone".to_owned(),
        android_user: 0,
        package: GAME_PACKAGE.to_owned(),
    }
}

/// One phone with the app installed. The game holds two packages and one Watchdog file.
struct World {
    files: PathBuf,
    game: PathBuf,
    worker: FakeAndroidWorker,
    platform: FakePlatform,
    engine: FakeEngine,
    official: ApkIdentity,
    normal: ApkIdentity,
    provider: ShellProvider,
    reports: Mutex<Vec<String>>,
    signals: Signals,
    clock: AtomicU64,
}

type Signals = Arc<Mutex<VecDeque<WorkerSignal>>>;

/// Send `signal` and return once the action took it: the second copy is read only after the first one
/// was applied, and changes nothing.
fn send(signals: &Signals, signal: WorkerSignal) {
    signals.lock().unwrap().extend([signal, signal]);
    while !signals.lock().unwrap().is_empty() {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

impl World {
    /// The normal APK is installed already: first setup ran before.
    fn new(prefix: &str) -> Self {
        let root = temp_dir(prefix);
        let (files, game) = (root.join("files"), root.join("game"));
        fs::create_dir_all(&files).unwrap();
        for (name, bytes) in [
            (PACKAGE, PRISTINE),
            (INFO, VERSION),
            (UNTOUCHED, b"shared".as_slice()),
            ("Watchdog/State.db", b"state".as_slice()),
        ] {
            let path = game.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }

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
        let files_key =
            run_artifacts::identity_key(&run_artifacts::tree_manifest(&engine, &[]).unwrap())
                .unwrap();
        let producer = json!({
            "schema": run_artifacts::SCHEMA, "complete": true, "kind": "android",
            "components": {
                "installed_apks": {"base.apk": {"size": 7, "sha256": "b".repeat(64)}},
                "engine": {"manifest_sha256": "a".repeat(64), "files_key": files_key},
                "native": {"lib.so": {"size": 7, "sha256": "c".repeat(64)}},
                "abi": ["arm64-v8a"],
            },
        });

        let worker = FakeAndroidWorker::new(game.clone());
        let (official_bytes, official) = apk("official", OFFICIAL_CERTIFICATE, false);
        let (normal_bytes, normal) = apk("normal", GAME_SIGNER_CERTIFICATE_SHA256, false);
        let (access_bytes, access) = apk("access", GAME_SIGNER_CERTIFICATE_SHA256, true);
        let s2 = [
            ("s2-official", OFFICIAL_CERTIFICATE, false),
            ("s2-normal", GAME_SIGNER_CERTIFICATE_SHA256, false),
            ("s2-access", GAME_SIGNER_CERTIFICATE_SHA256, true),
        ]
        .map(|(label, certificate, debuggable)| {
            let (bytes, mut identity) = apk(label, certificate, debuggable);
            identity.version_code += 1;
            identity.version_name = "2.0.1".to_owned();
            fs::write(root.join(format!("{label}.apk")), bytes).unwrap();
            identity
        });
        for identity in [&official, &normal, &access].into_iter().chain(&s2) {
            worker.register_apk(&identity.sha256, meta(identity));
        }
        let recovery = files.join("recovery").join(&normal.sha256);
        let prepared = files.join("preparations").join(PREPARATION);
        fs::create_dir_all(&recovery).unwrap();
        fs::create_dir_all(prepared.join("apks")).unwrap();
        fs::write(recovery.join("normal.apk"), &normal_bytes).unwrap();
        fs::write(recovery.join("identity.json"), normal.to_json().to_string()).unwrap();
        fs::write(prepared.join("apks/access.apk"), &access_bytes).unwrap();
        fs::write(prepared.join("original.apk"), &normal_bytes).unwrap();
        fs::write(root.join("official.apk"), &official_bytes).unwrap();
        fs::write(root.join("normal.apk"), &normal_bytes).unwrap();
        let world = Self {
            platform: FakePlatform {
                files: files.clone(),
                engine,
                apks: [
                    vec![official.clone(), normal.clone(), access.clone()],
                    s2.to_vec(),
                ]
                .concat(),
                usable: AtomicI64::new(PLENTY),
                producer,
                target: target(),
            },
            files,
            game,
            worker,
            engine: FakeEngine::default(),
            official,
            normal,
            provider: ShellProvider::Shizuku,
            reports: Mutex::default(),
            signals: Signals::default(),
            clock: AtomicU64::new(0),
        };
        world.write_receipt(&world.normal, &access);
        world
            .worker
            .set_installed_apk(root.join("normal.apk"), meta(&world.normal));
        world
    }

    /// The phone still has the official game.
    fn with_official_game(prefix: &str) -> Self {
        let world = Self::new(prefix);
        let file = world.files.parent().unwrap().join("official.apk");
        let prepared = world.files.join("preparations").join(PREPARATION);
        fs::copy(&file, prepared.join("original.apk")).unwrap();
        world.write_receipt(&world.official, &world.platform.apks[2]);
        world.worker.set_installed_apk(file, meta(&world.official));
        world
    }

    fn with_root(prefix: &str) -> Self {
        let mut world = Self::new(prefix);
        world.provider = ShellProvider::Root;
        let receipt = json!({"schema": 1, "root": true, "source": world.normal.to_json()});
        let path = world.files.join("preparations").join(PREPARATION);
        fs::write(path.join("receipt.json"), receipt.to_string()).unwrap();
        world
    }

    fn write_receipt(&self, source: &ApkIdentity, access: &ApkIdentity) {
        let receipt = json!({
            "schema": 1, "source": source.to_json(), "normal": self.normal.to_json(),
            "access": access.to_json(), "engine_id": "a".repeat(64),
        });
        let path = self.files.join("preparations").join(PREPARATION);
        fs::write(path.join("receipt.json"), receipt.to_string()).unwrap();
    }

    fn runs(&self) -> RunStore {
        RunStore::new(&self.files).unwrap()
    }

    fn flow(&self, language: &str) -> AutomaticFlow<'_> {
        let choices = Choices {
            language: language.to_owned(),
            provider: self.provider,
        };
        AutomaticFlow::new(self.files.clone(), self.runs(), &self.platform, choices).unwrap()
    }

    fn now(&self) -> Moment {
        Moment {
            provider: ProviderState::Ready,
            worker_running: false,
            elapsed_ms: self.clock.fetch_add(1000, Ordering::SeqCst),
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.files.parent().unwrap().join(name)
    }

    /// Forget every saved APK, as after a fresh install of the patcher.
    fn without_saved_apks(self) -> Self {
        for name in ["preparations", "recovery"] {
            fs::remove_dir_all(self.files.join(name)).unwrap();
        }
        self
    }

    fn preparations(&self) -> usize {
        let folder = fs::read_dir(self.files.join("preparations"));
        folder.map_or(0, Iterator::count)
    }

    /// The worker service: run one action and return the record it saved.
    fn work(&self, action: &WorkerAction) -> Value {
        self.serve(&WorkerRequest {
            action: action.clone(),
            flow: "no flow".to_owned(),
        })
    }

    fn serve(&self, request: &WorkerRequest) -> Value {
        let host = WorkerHost {
            files_dir: &self.files,
            worker: &self.worker,
            metadata: &self.worker,
            platform: &self.platform,
            engine: &self.engine,
            s2_release: &self.platform.apks[3],
            provider: self.provider,
            connect: &|provider| {
                assert_eq!(provider, self.provider);
                Ok(())
            },
            signal: &|| self.signals.lock().unwrap().pop_front(),
            report: &|line| self.reports.lock().unwrap().push(line.to_owned()),
        };
        run_worker(&host, request).unwrap()
    }

    /// The app: carry out each step until the flow needs the player or ends.
    fn drive(&self, flow: &mut AutomaticFlow<'_>, mut step: FlowStep) -> FlowStep {
        for _ in 0..12 {
            let FlowStep::Start(request) = step else {
                return step;
            };
            self.serve(&request);
            step = flow.advance(self.now()).unwrap();
        }
        panic!(
            "The flow did not settle: {:?}",
            self.reports.lock().unwrap()
        );
    }

    fn start(&self, language: &str) -> FlowStep {
        let mut flow = self.flow(language);
        let step = flow.start(self.now()).unwrap();
        self.drive(&mut flow, step)
    }

    fn translate(&self, language: &str) {
        let end = self.start(language);
        assert_eq!(end, FlowStep::End(FlowEnd::Result), "{}", self.trace());
        assert_eq!(self.result()["status"], "complete", "{}", self.trace());
        assert_eq!(self.live(PACKAGE), translated(language));
        self.assert_consistent();
    }

    fn trace(&self) -> String {
        format!("{}\n{:#?}", self.result(), self.reports.lock().unwrap())
    }

    fn result(&self) -> Value {
        serde_json::from_slice(&fs::read(self.files.join("worker-state.json")).unwrap()).unwrap()
    }

    fn live(&self, name: &str) -> Vec<u8> {
        fs::read(self.game.join(name)).unwrap()
    }

    fn reported(&self, line: &str) -> bool {
        self.reports
            .lock()
            .unwrap()
            .iter()
            .any(|report| report.contains(line))
    }

    fn installed(&self) -> String {
        let info: Value = serde_json::from_str(&self.worker.game_apk_info().unwrap()).unwrap();
        info["sha256"].as_str().unwrap().to_owned()
    }

    fn run(&self) -> Run {
        let mut pending = self.runs().pending().unwrap();
        assert_eq!(pending.len(), 1, "{}", self.trace());
        pending.pop().unwrap()
    }

    /// Nothing is mid-change: no unfinished session, and the normal game app is installed.
    fn assert_consistent(&self) {
        let pending = SessionJournal::pending(&self.files.join("sessions")).unwrap();
        assert!(pending.is_empty(), "{}", self.trace());
        assert_eq!(self.installed(), self.normal.sha256);
        assert_eq!(self.live(UNTOUCHED), b"shared");
    }

    fn during_build(&self, hook: impl FnOnce() + Send + 'static) {
        *self.engine.during_build.lock().unwrap() = Some(Box::new(hook));
    }

    fn during_build_snapshot(&self, hook: impl FnOnce(&Path) + Send + 'static) {
        *self.engine.during_build_snapshot.lock().unwrap() = Some(Box::new(hook));
    }

    /// Send `signal` while the new APKs are being prepared.
    fn during_prepare(&self, signal: WorkerSignal) {
        let signals = self.signals.clone();
        let hook = Box::new(move || send(&signals, signal));
        *self.engine.during_prepare.lock().unwrap() = Some(hook);
    }

    fn during_preflight(&self, hook: impl FnOnce() + Send + 'static) {
        *self.engine.during_preflight.lock().unwrap() = Some(Box::new(hook));
    }
}

fn meta(identity: &ApkIdentity) -> InstalledPackageMeta {
    InstalledPackageMeta {
        package_name: identity.package.clone(),
        version_code: identity.version_code as i64,
        version_name: identity.version_name.clone(),
        certificate_sha256: identity.certificate_sha256.clone(),
        debuggable: identity.debuggable,
    }
}

#[test]
fn translate_switch_and_remove_end_with_the_original_files() {
    let world = World::new("coordinator-switch");
    world.translate("en");
    assert_eq!(world.result()["counts"]["text_tables"], 3);
    assert!(
        world.files.join("pristine").join("delta.bin").is_file(),
        "{}",
        world.trace()
    );
    world.translate("id");
    assert!(world.runs().pending().unwrap().is_empty());

    let mut flow = world.flow("id");
    let step = flow.remove(world.now()).unwrap();
    let end = world.drive(&mut flow, step);
    assert_eq!(end, FlowStep::End(FlowEnd::Result), "{}", world.trace());
    let result = world.result();
    assert_eq!(result["status"], "complete", "{}", world.trace());
    assert_eq!(result["action"], "remove");
    assert_eq!(result["removed"], 1);
    assert_eq!(world.live(PACKAGE), PRISTINE);
    world.assert_consistent();
    assert!(!world.files.join("pristine").join("delta.bin").exists());
    assert_eq!(world.engine.builds.load(Ordering::SeqCst), 3);
}

#[test]
fn the_same_translation_again_auto_cleans_and_reuses_saved_apks() {
    let world = World::new("coordinator-auto-clean");
    world.translate("en");
    let first_session = world
        .files
        .join("sessions")
        .join(world.result()["session"].as_str().unwrap());
    assert!(!first_session.join("completion-receipt.json").exists());
    assert!(!first_session.join("build-attempts").exists());
    assert!(first_session.join("snapshot/manifest.json").is_file());

    // With keep_newest = false auto-cleanup on completion, a second identical patch rebuilds
    // while still reusing the prepared saved APKs (no new APK copy/preparation).
    world.translate("en");
    assert!(
        world.reported("Reusing verified saved APKs — no new APK copies needed"),
        "{}",
        world.trace()
    );
    assert_eq!(world.engine.builds.load(Ordering::SeqCst), 2);
}

#[test]
fn a_failed_write_rolls_back_and_the_one_retry_reuses_the_build() {
    let world = World::new("coordinator-retry");
    world.worker.inject_error(
        "write_game_file",
        WorkerError::Refusal("The game file could not be written".to_owned()),
    );
    world.translate("en");
    assert!(world.reported("Restoring the original game files"));
    assert!(world.reported("Reusing the verified build from the interrupted run"));
    assert_eq!(world.engine.builds.load(Ordering::SeqCst), 1);
}

#[test]
fn a_lost_provider_mid_write_is_recovered_before_the_action_continues() {
    let world = World::new("coordinator-lost");
    let worker = world.worker.clone();
    world.worker.inject_error(
        "write_game_file",
        WorkerError::Disconnected("Shizuku disconnected".to_owned()),
    );
    world.during_build(move || worker.set_alive(false));
    let end = world.start("en");
    assert!(
        matches!(end, FlowStep::End(FlowEnd::Failed(_))),
        "{end:?} {}",
        world.trace()
    );
    assert_eq!(world.result()["status"], "recovery_required");
    assert_eq!(world.live(PACKAGE), PRISTINE);

    // The player starts Shizuku and taps Start. The write still fails once, and is rolled back.
    world.worker.set_alive(true);
    world.translate("en");
    assert!(world.reported("Restoring the original game files"));
}

#[test]
fn stop_during_the_build_leaves_the_game_unchanged_and_closes_the_action() {
    let world = World::new("coordinator-stop");
    let runs = world.runs();
    world.during_build(move || {
        let run = runs.pending().unwrap().pop().unwrap();
        runs.stop(&run.id, &target()).unwrap();
    });
    let end = world.start("en");
    assert_eq!(end, FlowStep::End(FlowEnd::Result), "{}", world.trace());
    assert_eq!(world.result()["status"], "stopped_consistent");
    assert_eq!(world.live(PACKAGE), PRISTINE);
    world.assert_consistent();
    assert!(world.runs().pending().unwrap().is_empty());
}

#[test]
fn stop_after_claim_before_the_journal_closes_the_stopped_action() {
    let world = World::new("coordinator-stop-before-journal");
    let mut flow = world.flow("en");
    let FlowStep::Start(prepare) = flow.start(world.now()).unwrap() else {
        panic!("no preparation request");
    };
    assert_eq!(world.serve(&prepare)["status"], "prepared");
    let FlowStep::Start(patch) = flow.advance(world.now()).unwrap() else {
        panic!("no patch request");
    };

    // Stop arrives after dispatch claimed the run, but before it created its session journal.
    let runs = world.runs();
    world.during_preflight(move || {
        let run = runs.pending().unwrap().pop().unwrap();
        runs.stop(&run.id, &target()).unwrap();
    });
    let failed = world.serve(&patch);
    assert_eq!(failed["status"], "error", "{}", world.trace());
    assert_eq!(
        failed["error"],
        "Patch cancelled; restoring verified originals"
    );
    let run = world.run();
    assert_eq!(run.lifecycle, "claimed");
    assert!(run.stop_requested);
    assert!(!world.files.join("sessions").join(&run.session_id).exists());
    assert_eq!(world.live(PACKAGE), PRISTINE);
    assert_eq!(world.installed(), world.normal.sha256);

    // Reopening the recovery flow closes the stopped action instead of leaving it stuck.
    let mut recovery = world.flow("en");
    assert_eq!(
        recovery.recover(world.now()).unwrap(),
        FlowStep::End(FlowEnd::StoppedSafely)
    );
    assert!(world.runs().pending().unwrap().is_empty());
    assert_eq!(world.live(PACKAGE), PRISTINE);
    assert_eq!(world.installed(), world.normal.sha256);
}

#[test]
fn an_idle_stop_closes_the_saved_action_without_device_work() {
    let world = World::new("coordinator-idle-stop");
    let mut flow = world.flow("en");
    assert!(matches!(
        flow.start(world.now()).unwrap(),
        FlowStep::Start(_)
    ));
    flow.end();
    let (step, saved) = flow.stop(world.now()).unwrap();
    assert!(saved);
    assert_eq!(step, FlowStep::End(FlowEnd::StoppedSafely));
    assert!(world.runs().pending().unwrap().is_empty());
    assert!(world.worker.calls().is_empty());
    assert!(!flow.active());
}

#[test]
fn a_stopped_action_that_cannot_be_closed_starts_no_work_and_stays_saved() {
    let mut world = World::new("coordinator-stop-kept");
    world.flow("en").start(world.now()).unwrap();
    let run = world.run();
    world.runs().stop(&run.id, &target()).unwrap();
    // Saved on another phone: closing it here refuses.
    world.platform.target.device = "another-phone".to_owned();
    let step = world.flow("en").start(world.now()).unwrap();
    assert_eq!(step, FlowStep::End(FlowEnd::StopNotClosed));
    assert_eq!(world.run().id, run.id);
    assert!(world.worker.calls().is_empty());
}

#[test]
fn a_storage_wait_keeps_the_action_and_resumes_when_space_is_free() {
    let world = World::new("coordinator-storage");
    world.platform.usable.store(1, Ordering::SeqCst);
    let end = world.start("en");
    assert_eq!(end, FlowStep::End(FlowEnd::Waiting), "{}", world.trace());
    assert_eq!(world.result()["reason"], "storage");
    assert!(world.reported("Sharing identical saved APKs"));
    assert_eq!(world.run().waiting.as_deref(), Some("storage"));

    let mut flow = world.flow("en");
    let mut later = world.now();
    assert_eq!(flow.resume_storage_wait(later).unwrap(), FlowStep::Wait);
    world.platform.usable.store(PLENTY, Ordering::SeqCst);
    assert_eq!(
        flow.resume_storage_wait(later).unwrap(),
        FlowStep::Wait,
        "polls once in five seconds"
    );
    later.elapsed_ms += 5_000;
    let step = flow.resume_storage_wait(later).unwrap();
    let end = world.drive(&mut flow, step);
    assert_eq!(end, FlowStep::End(FlowEnd::Result), "{}", world.trace());
    assert_eq!(world.live(PACKAGE), translated("en"));
    world.assert_consistent();
}

#[test]
fn free_up_space_during_a_storage_wait_keeps_the_action_for_try_again() {
    let world = World::new("coordinator-storage-freed");
    world.platform.usable.store(1, Ordering::SeqCst);
    world.start("en");
    let waited = world.result();
    let freed = world.work(&WorkerAction::FreeSpace {
        remove_saved_apks: true,
    });
    assert_eq!(freed["status"], "space_freed", "{freed}");
    assert_eq!(freed["storage_wait"], true);
    // The waiting run keeps its log, and is not named as this action's own.
    assert_eq!(freed["paused_run"], waited["run"]);
    assert_eq!(freed["run"], Value::Null);
    let last = waited["messages"].as_array().unwrap().last().unwrap();
    assert!(freed["messages"].as_array().unwrap().contains(last));
    assert!(world.reported("Kept the saved game apps: the saved action still needs them"));

    // Its record replaced the one that named the space needed, so only the player continues.
    world.platform.usable.store(PLENTY, Ordering::SeqCst);
    let later = world.now();
    let step = world.flow("en").resume_storage_wait(later).unwrap();
    assert_eq!(step, FlowStep::Wait);
    world.translate("en");
}

#[test]
fn free_up_space_after_a_stopped_storage_wait_has_its_own_log() {
    let world = World::new("coordinator-storage-stopped");
    world.platform.usable.store(1, Ordering::SeqCst);
    world.start("en");
    let waited = world.result();
    assert_eq!(waited["reason"], "storage", "{waited}");
    let mut flow = world.flow("en");
    let (step, saved) = flow.stop(world.now()).unwrap();
    assert!(saved);
    world.drive(&mut flow, step);
    // Without a worker the Stop leaves the record of the wait on disk.
    assert_eq!(world.result()["run"], waited["run"]);

    let freed = world.work(&WorkerAction::FreeSpace {
        remove_saved_apks: false,
    });
    assert_eq!(freed["status"], "space_freed", "{freed}");
    assert_eq!(freed["paused_run"], Value::Null);
    let last = waited["messages"].as_array().unwrap().last().unwrap();
    assert!(!freed["messages"].as_array().unwrap().contains(last));
}

#[test]
fn free_up_space_refuses_an_open_action_and_runs_without_one() {
    let world = World::new("coordinator-free-space");
    world.translate("en");
    let action = WorkerAction::FreeSpace {
        remove_saved_apks: true,
    };
    let freed = world.work(&action);
    assert_eq!(freed["status"], "space_freed", "{freed}");
    assert_eq!(freed["removed_saved_apks"], true);

    let mut flow = world.flow("id");
    flow.start(world.now()).unwrap();
    let refused = world.work(&action);
    assert_eq!(refused["status"], "error");
    assert_eq!(
        refused["error"],
        "Stop or finish the authorized action before freeing space"
    );
}

#[test]
fn a_flow_launched_free_up_space_ends_with_its_result() {
    let world = World::new("coordinator-flow-free-result");
    let mut flow = world.flow("en");
    let action = WorkerAction::FreeSpace {
        remove_saved_apks: false,
    };
    let FlowStep::Start(request) = flow.launch(action, world.now()).unwrap() else {
        panic!("free_space should start a worker");
    };
    let freed = world.serve(&request);
    assert_eq!(freed["status"], "space_freed");
    assert_eq!(freed["flow"], request.flow.as_str());
    assert_eq!(
        flow.advance(world.now()).unwrap(),
        FlowStep::End(FlowEnd::Result)
    );
    assert!(!flow.active());
    assert!(!flow.stopping());
}

#[test]
fn stop_safely_closes_a_finished_free_up_space_flow_without_waiting_for_a_tick() {
    let world = World::new("coordinator-flow-free-stop");
    let mut flow = world.flow("en");
    let action = WorkerAction::FreeSpace {
        remove_saved_apks: true,
    };
    let FlowStep::Start(request) = flow.launch(action, world.now()).unwrap() else {
        panic!("free_space should start a worker");
    };
    assert_eq!(world.serve(&request)["status"], "space_freed");
    let (step, saved) = flow.stop(world.now()).unwrap();
    assert!(saved);
    assert_eq!(step, FlowStep::End(FlowEnd::Result));
    assert!(!flow.active());
    assert!(!flow.stopping());
}

#[test]
fn damaged_files_are_deleted_then_translated_once_the_game_downloads_them() {
    let world = World::new("coordinator-redownload");
    world.translate("en");
    fs::create_dir_all(world.game.join("Watchdog")).unwrap();
    fs::write(world.game.join(BROKEN_LIST), broken_list()).unwrap();

    let end = world.start("id");
    assert_eq!(end, FlowStep::End(FlowEnd::Waiting), "{}", world.trace());
    let run = world.run();
    let consent = run.redownload.clone().unwrap();
    assert_eq!(consent.state, RedownloadState::Deleted, "{}", world.trace());
    assert!(!world.game.join(PACKAGE).exists());
    world.assert_consistent();

    let waited = world.result();
    assert_eq!(waited["status"], "waiting");

    // Start again before the download finished: the flow asks for it and starts no worker.
    let calls = world.worker.calls().len();
    assert_eq!(world.start("id"), FlowStep::End(FlowEnd::Waiting));
    assert_eq!(world.worker.calls().len(), calls);

    fs::create_dir_all(world.game.join("packages/1")).unwrap();
    fs::write(world.game.join(PACKAGE), PRISTINE).unwrap();
    fs::write(world.game.join(INFO), VERSION).unwrap();
    let _ = fs::remove_file(world.game.join(BROKEN_LIST));
    world
        .runs()
        .confirm_redownload_downloads(&run.id, &target())
        .unwrap();
    world.translate("id");

    // One run: its log and its working time go on after the wait.
    let done = world.result();
    let worked = |record: &Value| record["worked_ms"].as_u64().expect("the time worked");
    assert!(worked(&done) >= worked(&waited));
    let last = waited["messages"].as_array().unwrap().last().unwrap();
    assert!(
        done["messages"].as_array().unwrap().contains(last),
        "{}",
        world.trace()
    );
}

#[test]
fn an_interrupted_deletion_puts_the_files_back_before_it_deletes_again() {
    let world = World::new("coordinator-deletion");
    world.translate("en");
    fs::create_dir_all(world.game.join("Watchdog")).unwrap();
    fs::write(world.game.join(BROKEN_LIST), broken_list()).unwrap();
    // The first file is already gone when the second deletion fails.
    let deletes_info =
        |call: &&String| call.starts_with("delete_game_file") && call.ends_with(INFO);
    world.worker.inject_error(
        INFO,
        WorkerError::Refusal("The game file could not be deleted".to_owned()),
    );
    let end = world.start("id");
    assert_eq!(end, FlowStep::End(FlowEnd::Waiting), "{}", world.trace());
    assert_eq!(world.worker.calls().iter().filter(deletes_info).count(), 2);
    assert!(
        world.reported("Restoring the original game files"),
        "{}",
        world.trace()
    );
    let consent = world.run().redownload.unwrap();
    assert_eq!(consent.state, RedownloadState::Deleted, "{}", world.trace());
    assert!(!world.game.join(PACKAGE).exists());
    assert!(!world.game.join(INFO).exists());
    world.assert_consistent();
}

#[test]
fn stop_with_unfinished_recovery_recovers_before_it_closes_the_action() {
    let world = World::new("coordinator-stop-recovery");
    let worker = world.worker.clone();
    world.during_build(move || worker.set_alive(false));
    let end = world.start("en");
    assert!(matches!(end, FlowStep::End(FlowEnd::Failed(_))), "{end:?}");
    assert_eq!(world.result()["status"], "recovery_required");

    world.worker.set_alive(true);
    let mut flow = world.flow("en");
    let (step, saved) = flow.stop(world.now()).unwrap();
    assert!(saved);
    assert!(
        matches!(
            &step,
            FlowStep::Start(request) if matches!(request.action, WorkerAction::Recover { .. })
        ),
        "{step:?}"
    );
    let end = world.drive(&mut flow, step);
    assert_eq!(
        end,
        FlowStep::End(FlowEnd::StoppedSafely),
        "{}",
        world.trace()
    );
    assert!(world.runs().pending().unwrap().is_empty());
    assert_eq!(world.live(PACKAGE), PRISTINE);
    world.assert_consistent();
}

#[test]
fn a_game_update_during_the_build_waits_for_its_downloads() {
    let world = World::new("coordinator-update");
    let package = world.game.join(UNTOUCHED);
    let changed = package.clone();
    world.during_build(move || fs::write(changed, b"a newer file").unwrap());
    let end = world.start("en");
    assert_eq!(end, FlowStep::End(FlowEnd::Waiting), "{}", world.trace());
    assert_eq!(world.run().source_downloads.as_deref(), Some("required"));
    assert_eq!(world.live(PACKAGE), PRISTINE);

    fs::write(package, b"shared").unwrap();
    let id = world.run().id;
    world
        .runs()
        .confirm_source_downloads(&id, &target())
        .unwrap();
    world.translate("en");
}

#[test]
fn first_setup_asks_for_consent_installs_and_then_translates() {
    let world = World::with_official_game("coordinator-setup");
    let mut flow = world.flow("en");
    let step = flow.start(world.now()).unwrap();
    let FlowStep::ConfirmFirstSetup { preparation, run } = world.drive(&mut flow, step) else {
        panic!("{}", world.trace());
    };
    assert_eq!(world.installed(), world.official.sha256);

    let step = flow
        .confirm_first_setup(&preparation, &run, world.now())
        .unwrap();
    let step = world.drive(&mut flow, step);
    let FlowStep::ConfirmSetupUpdate { setup } = step else {
        panic!("{step:?} {}", world.trace());
    };
    assert_eq!(world.installed(), world.normal.sha256);
    let folder = world.files.join("first-setups").join(&setup);
    let journal = crate::android_stores::FirstSetupJournal::load(&folder).unwrap();
    assert_eq!(journal.phase(), FirstSetupPhase::WaitingForGameUpdate);

    let step = flow.confirm_setup_update(&setup, world.now()).unwrap();
    let end = world.drive(&mut flow, step);
    assert_eq!(end, FlowStep::End(FlowEnd::Result), "{}", world.trace());
    assert_eq!(world.live(PACKAGE), translated("en"));
    world.assert_consistent();
}

#[test]
fn a_failed_first_setup_install_restores_the_game_app_itself() {
    let world = World::with_official_game("coordinator-setup-retry");
    world.worker.inject_error(
        "install_first_setup_game",
        WorkerError::Refusal("Installer refused".to_owned()),
    );
    let mut flow = world.flow("en");
    let step = flow.start(world.now()).unwrap();
    let FlowStep::ConfirmFirstSetup { preparation, run } = world.drive(&mut flow, step) else {
        panic!("{}", world.trace());
    };
    let step = flow
        .confirm_first_setup(&preparation, &run, world.now())
        .unwrap();
    let step = world.drive(&mut flow, step);
    assert!(
        matches!(step, FlowStep::ConfirmSetupUpdate { .. }),
        "{step:?} {}",
        world.trace()
    );
    assert_eq!(world.result()["automatic_recovery"], true);
    assert_eq!(world.installed(), world.normal.sha256);
}

#[test]
fn removing_from_the_official_game_has_nothing_to_do() {
    let world = World::with_official_game("coordinator-nothing");
    let mut flow = world.flow("en");
    let step = flow.remove(world.now()).unwrap();
    assert_eq!(
        world.drive(&mut flow, step),
        FlowStep::End(FlowEnd::NothingToRemove)
    );
    assert_eq!(world.installed(), world.official.sha256);
}

#[test]
fn an_emergency_restore_is_verified_first_and_recovery_starts_nothing_else() {
    let world = World::new("coordinator-emergency");
    let emergency = EmergencyRestoreStore::new(world.files.clone());
    emergency.begin(&world.normal.sha256).unwrap();
    let mut flow = world.flow("en");
    let step = flow.recover(world.now()).unwrap();
    assert!(
        matches!(
            &step,
            FlowStep::Start(request) if matches!(request.action, WorkerAction::Verify { .. })
        ),
        "{step:?}"
    );
    let end = world.drive(&mut flow, step);
    assert_eq!(end, FlowStep::End(FlowEnd::NothingLeftToRecover));
    assert_eq!(world.result()["status"], "verified", "{}", world.trace());
    emergency.require_resolved().unwrap();
    assert!(world.runs().pending().unwrap().is_empty());
}

#[test]
fn root_translates_without_replacing_the_game_app() {
    let world = World::with_root("coordinator-root");
    world.translate("en");
    assert_eq!(world.result()["root"], true);
    let calls = world.worker.calls();
    assert!(
        !calls
            .iter()
            .any(|call| call.starts_with("replace_game_apk"))
    );
}

/// Android may share identical saved APKs with a symlink when hard links are refused.
#[cfg(unix)]
#[test]
fn root_translates_when_the_saved_game_app_is_a_shared_symlink() {
    let world = World::with_root("coordinator-root-shared");
    let original = world
        .files
        .join("preparations")
        .join(PREPARATION)
        .join("original.apk");
    let retained = world
        .files
        .join("recovery")
        .join(&world.normal.sha256)
        .join("normal.apk");
    fs::remove_file(&original).unwrap();
    std::os::unix::fs::symlink(&retained, &original).unwrap();
    world.translate("en");
    assert_eq!(world.result()["root"], true);
    assert!(
        !world
            .worker
            .calls()
            .iter()
            .any(|call| call.starts_with("replace_game_apk"))
    );
}

#[test]
fn a_failed_final_install_finishes_forward() {
    let world = World::new("coordinator-forward");
    // The payload is verified by then, so recovery keeps it and only reinstalls the normal app.
    let worker = world.worker.clone();
    world.during_build(move || {
        worker.inject_error(
            "replace_game_apk",
            WorkerError::Disconnected("Shizuku disconnected".to_owned()),
        );
    });
    world.translate("en");
    assert_eq!(world.engine.builds.load(Ordering::SeqCst), 1);
    assert!(world.reported("recovered after interrupted final installation"));
    let history = SessionJournal::history(&world.files.join("sessions")).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].phase(), PatchPhase::Complete);
}

/// The stop card's *Try installation again* is `recover`: it installs again, then goes on.
#[test]
fn recover_after_a_blocked_install_installs_again_and_finishes_the_patch() {
    // Blocked before the access app, then before the normal app goes back.
    for after_build in [false, true] {
        let world = World::new("coordinator-blocked-install");
        if after_build {
            let worker = world.worker.clone();
            world.during_build(move || worker.set_installs_blocked(true));
        } else {
            world.worker.set_installs_blocked(true);
        }
        let end = world.start("en");
        assert!(
            matches!(end, FlowStep::End(FlowEnd::Failed(_))),
            "{end:?} {}",
            world.trace()
        );
        let error = world.result()["error"].as_str().unwrap().to_owned();
        assert!(error.contains("INSTALL_FAILED_USER_RESTRICTED"), "{error}");

        // Still blocked: the same card, and nothing is lost.
        let mut flow = world.flow("en");
        let step = flow.recover(world.now()).unwrap();
        let end = world.drive(&mut flow, step);
        assert!(matches!(end, FlowStep::End(FlowEnd::Failed(_))), "{end:?}");

        world.worker.set_installs_blocked(false);
        let mut flow = world.flow("en");
        let step = flow.recover(world.now()).unwrap();
        let end = world.drive(&mut flow, step);
        assert_eq!(end, FlowStep::End(FlowEnd::Result), "{}", world.trace());
        assert_eq!(world.result()["status"], "complete", "{}", world.trace());
        assert_eq!(world.live(PACKAGE), translated("en"));
        assert_eq!(world.engine.builds.load(Ordering::SeqCst), 1);
        world.assert_consistent();
    }
}

#[test]
fn a_first_translation_prepares_the_apks_and_the_next_reuses_them() {
    let world = World::new("preparation-fresh").without_saved_apks();
    // An attempt that died before its receipt.
    let abandoned = world.files.join("preparations").join(PREPARATION);
    fs::create_dir_all(&abandoned).unwrap();
    fs::write(abandoned.join("original.apk"), "half a copy").unwrap();

    world.translate("en");
    assert!(world.reported("left by unfinished earlier preparations"));
    assert_eq!(world.preparations(), 1);
    let id = SavedApks::new(&world.files)
        .unwrap()
        .newest_first()
        .remove(0)
        .0;
    let prepared = world.platform.load_prepared(&id).unwrap();
    assert_eq!(prepared.source, world.normal);
    assert!(!prepared.directory.join("apks/normal.apk").exists());
    assert!(!world.reported("Reusing verified saved APKs"));

    world.translate("id");
    assert!(world.reported("Reusing verified saved APKs"));
    assert_eq!(world.preparations(), 1);
}

#[test]
fn a_failed_preparation_leaves_nothing_behind() {
    let world = World::new("preparation-failed").without_saved_apks();
    world.worker.inject_error(
        "copy_game_apk",
        WorkerError::Refusal("The game app could not be read".to_owned()),
    );
    let mut flow = world.flow("en");
    let FlowStep::Start(request) = flow.start(world.now()).unwrap() else {
        panic!("no work");
    };
    let failed = world.serve(&request);
    assert_eq!(failed["status"], "error", "{}", world.trace());
    assert_eq!(failed["error"], "The game app could not be read");
    assert_eq!(world.preparations(), 0);

    // The flow's one retry prepares them.
    let step = flow.advance(world.now()).unwrap();
    let end = world.drive(&mut flow, step);
    assert_eq!(end, FlowStep::End(FlowEnd::Result), "{}", world.trace());
    world.assert_consistent();
}

#[test]
fn a_shortage_before_the_copy_waits_for_space() {
    let world = World::new("preparation-storage").without_saved_apks();
    world.platform.usable.store(1, Ordering::SeqCst);
    let end = world.start("en");
    assert_eq!(end, FlowStep::End(FlowEnd::Waiting), "{}", world.trace());
    assert_eq!(world.result()["reason"], "storage");
    assert_eq!(world.result()["action"], "prepare");
    assert_eq!(world.run().waiting.as_deref(), Some("storage"));
    assert_eq!(world.preparations(), 0);
}

#[test]
fn a_provider_lost_during_preparation_is_named_and_changes_nothing() {
    let world = World::new("preparation-lost").without_saved_apks();
    world.during_prepare(WorkerSignal::WorkerLost);
    let mut flow = world.flow("en");
    let FlowStep::Start(request) = flow.start(world.now()).unwrap() else {
        panic!("no work");
    };
    let lost = world.serve(&request);
    assert_eq!(lost["status"], "cancelled", "{}", world.trace());
    assert_eq!(lost["error"], "Shizuku disconnected");
    assert_eq!(world.preparations(), 0);
    assert!(world.run().may_continue());
    world.assert_consistent();
}

#[test]
fn stop_from_the_notification_is_saved_before_the_preparation_ends() {
    let world = World::new("preparation-stop").without_saved_apks();
    world.during_prepare(WorkerSignal::Stop);
    let mut flow = world.flow("en");
    let FlowStep::Start(request) = flow.start(world.now()).unwrap() else {
        panic!("no work");
    };
    let stopped = world.serve(&request);
    assert_eq!(stopped["status"], "cancelled", "{}", world.trace());
    assert!(world.reported("Stopping safely"));
    let id = stopped["run"].as_str().unwrap();
    assert!(world.runs().load(id).unwrap().stop_requested);
    assert_eq!(world.preparations(), 0);

    // The same request again: the Stop was saved first, so nothing starts.
    let calls = world.worker.calls().len();
    let again = world.serve(&request);
    assert_eq!(again["status"], "cancelled");
    assert_eq!(again["error"], "Stopped before work started");
    assert_eq!(world.worker.calls().len(), calls);
}

#[test]
fn a_foreground_timeout_ends_in_recovery_and_the_action_can_continue() {
    let world = World::new("service-timeout");
    let signals = world.signals.clone();
    world.during_build(move || send(&signals, WorkerSignal::TimedOut));
    let mut flow = world.flow("en");
    let mut step = flow.start(world.now()).unwrap();
    let mut last = Value::Null;
    while let FlowStep::Start(request) = step {
        last = world.serve(&request);
        if last["action"] != "prepare" {
            break;
        }
        step = flow.advance(world.now()).unwrap();
    }
    assert_eq!(last["status"], "recovery_required", "{}", world.trace());
    assert_eq!(world.result()["status"], "recovery_required");
    assert_eq!(world.live(PACKAGE), PRISTINE);
    world.translate("en");
}

#[test]
fn a_request_that_differs_from_its_saved_start_connects_nothing() {
    let world = World::new("service-dispatch");
    world.flow("en").start(world.now()).unwrap();
    let run = world.run().id;
    let refused = world.work(&WorkerAction::Remove { request: run });
    assert_eq!(refused["status"], "recovery_required");
    assert_eq!(refused["error"], "Dispatch differs from saved Start");
    assert!(world.worker.calls().is_empty());
}

#[test]
fn the_record_keeps_the_log_and_the_step() {
    let world = World::new("service-record");
    world.translate("en");
    let result = world.result();
    let messages = result["messages"].as_array().unwrap();
    assert!(messages.len() <= 40);
    let line = |text: &str| {
        messages
            .iter()
            .any(|line| line.as_str().unwrap().contains(text))
    };
    // The lines of the preparation stay in the log of the patch that follows it.
    assert!(
        line("19:00:00  Reusing verified saved APKs"),
        "{messages:#?}"
    );
    assert!(result["updated_ms"].as_u64().unwrap() > 0);
    assert!(result["run"].is_string());
}

#[test]
fn root_copies_the_game_app_once_and_drops_an_outdated_copy() {
    let mut world = World::new("preparation-root").without_saved_apks();
    world.provider = ShellProvider::Root;
    world.translate("en");
    assert_eq!(world.preparations(), 1);
    world.translate("id");
    assert!(world.reported("Reusing the verified saved copy of the game app"));
    assert_eq!(world.preparations(), 1);

    let newer = &world.platform.apks[4];
    let file = world.file("s2-normal.apk");
    world.worker.set_installed_apk(file, meta(newer));
    let mut flow = world.flow("en");
    let FlowStep::Start(request) = flow.start(world.now()).unwrap() else {
        panic!("no work");
    };
    let prepared = world.serve(&request);
    assert_eq!(prepared["status"], "prepared", "{}", world.trace());
    assert_eq!(prepared["normal"], newer.sha256.as_str());
    assert_eq!(world.preparations(), 1);
}

#[test]
fn the_s2_download_is_installed_then_waits_for_the_games_own_downloads() {
    let world = World::new("s2-update");
    let download = world.file("s2-official.apk");
    world.worker.state.lock().unwrap().s2_update = Some(download);
    let end = world.start("en");
    assert_eq!(end, FlowStep::End(FlowEnd::Waiting), "{}", world.trace());
    assert_eq!(world.result()["reason"], "source_download_required");
    let updated = world.platform.apks[4].clone();
    assert_eq!(world.installed(), updated.sha256);
    assert_eq!(world.run().source_downloads.as_deref(), Some("required"));
    assert!(world.files.join("s2-update.json").is_file());
    assert!(!world.files.join("s2-update-staging").exists());

    let id = world.run().id;
    world
        .runs()
        .confirm_source_downloads(&id, &target())
        .unwrap();
    let end = world.start("en");
    assert_eq!(end, FlowStep::End(FlowEnd::Result), "{}", world.trace());
    assert_eq!(world.live(PACKAGE), translated("en"));
    assert_eq!(world.installed(), updated.sha256);
    assert!(!world.files.join("s2-update.json").exists());
}

#[test]
fn an_s2_install_whose_answer_was_lost_is_found_again() {
    let world = World::new("s2-lost-answer");
    let updated = world.platform.apks[4].clone();
    fs::write(
        world.files.join("s2-update.json"),
        updated.to_json().to_string(),
    )
    .unwrap();
    let file = world.file("s2-normal.apk");
    world.worker.set_installed_apk(file, meta(&updated));
    let end = world.start("en");
    assert_eq!(end, FlowStep::End(FlowEnd::Waiting), "{}", world.trace());
    assert_eq!(world.result()["reason"], "source_download_required");
    let installs = |call: &String| call.starts_with("replace_game_apk");
    assert!(!world.worker.calls().iter().any(installs));
}

#[test]
fn stale_applied_verification_proof_is_cleared_on_dispatch_and_recovery() {
    let world = World::new("proof-clear");
    let report = |_: &str| {};
    let coordinator = PatchCoordinator::new(CoordinatorHost {
        files_dir: world.files.clone(),
        runs: world.runs(),
        worker: &world.worker,
        metadata: &world.worker,
        platform: &world.platform,
        engine: &world.engine,
        report: &report,
    })
    .unwrap();
    let session = world.files.join("sessions/proof-session");
    let stale = json!({"schema": 1, "files": {}});

    coordinator.set_applied_verification_for_test(session.clone(), stale.clone());
    assert!(coordinator.has_applied_verification_for_test());
    let _ = coordinator.dispatch("not-json", "translate", ShellProvider::Shizuku);
    assert!(!coordinator.has_applied_verification_for_test());

    coordinator.set_applied_verification_for_test(session.clone(), stale.clone());
    let _ = coordinator.recover("not-a-uuid", true);
    assert!(!coordinator.has_applied_verification_for_test());

    fs::create_dir_all(world.files.join("sessions")).unwrap();
    let mut journal = SessionJournal::create(
        &world.files.join("sessions"),
        &world.normal.sha256,
        &"a".repeat(64),
        None,
        Some("00000000-0000-4000-8000-000000000001"),
        Some(&"b".repeat(64)),
    )
    .unwrap();
    let mut updates = serde_json::Map::new();
    updates.insert("normal_verified".to_owned(), json!(true));
    journal
        .outcome(PatchPhase::Cancelled, Some(&updates))
        .unwrap();
    coordinator.set_applied_verification_for_test(session, stale);
    assert!(coordinator.recover_locked_for_test(&mut journal).is_err());
    assert!(!coordinator.has_applied_verification_for_test());
}

#[test]
fn apply_validates_live_layer_once() {
    let world = World::new("apply-single-validate");
    world.translate("en");
    let calls = world.worker.calls();
    let apply_force_stops: Vec<usize> = calls
        .iter()
        .enumerate()
        .filter_map(|(i, c)| (c == "force_stop_game").then_some(i))
        .collect();
    let last_force_stop = *apply_force_stops.last().expect("force_stop_game");
    let first_write = calls
        .iter()
        .position(|c| c.starts_with("write_game_file:"))
        .expect("write_game_file");
    let apply_validations = calls[last_force_stop..first_write]
        .iter()
        .filter(|c| c.starts_with("validate_game_snapshot:"))
        .count();
    assert_eq!(apply_validations, 1, "calls: {calls:#?}");
}

#[test]
fn unmaterialized_target_triggers_forced_redownload_then_fresh_snapshot_patches() {
    let world = World::new("forced-redownload-e2e");
    let root = world.worker.state.lock().unwrap().game_data_root.clone();
    fs::create_dir_all(root.join("packages/999")).unwrap();
    fs::write(root.join("packages/999/999.db"), b"pkg999-index").unwrap();
    fs::write(root.join("packages/999/999_0.db"), b"pkg999-unmaterialized-shard").unwrap();

    world
        .engine
        .extra_staged
        .lock()
        .unwrap()
        .push(("999/999_0.db".to_owned(), b"pkg999-patched".to_vec()));

    let end = world.start("en");
    assert_eq!(end, FlowStep::End(FlowEnd::Waiting), "{}", world.trace());
    let res = world.result();
    assert_eq!(res["reason"], "source_download_required");
    assert_eq!(res["launch_allowed"], true);
    assert_eq!(res["forced_redownload"]["stage"], "deleted");
    assert_eq!(res["forced_redownload"]["packages"], json!(["999"]));
    assert_eq!(world.installed(), world.normal.sha256);

    assert!(
        !world
            .worker
            .calls()
            .iter()
            .any(|c| c.starts_with("write_game_file:")),
        "calls: {:#?}",
        world.worker.calls()
    );
    assert!(!root.join("packages/999/999.db").exists());
    assert!(!root.join("packages/999/999_0.db").exists());
    let watchdog = root.join("Watchdog");
    assert!(watchdog.is_dir());
    assert_eq!(fs::read_dir(&watchdog).unwrap().count(), 0);
    assert_eq!(world.live(PACKAGE), PRISTINE);

    // Simulate game re-downloading the cleared package and Watchdog.
    fs::create_dir_all(root.join("packages/999")).unwrap();
    fs::write(root.join("packages/999/999.db"), b"pkg999-index").unwrap();
    fs::write(root.join("packages/999/999_0.db"), b"pkg999-unmaterialized-shard").unwrap();
    fs::create_dir_all(root.join("Watchdog")).unwrap();
    fs::write(root.join("Watchdog/keep.db"), b"fresh-wd").unwrap();
    world.engine.extra_staged.lock().unwrap().clear();

    let run_id = world.run().id;
    world
        .runs()
        .confirm_source_downloads(&run_id, &target())
        .unwrap();

    let end2 = world.start("en");
    assert_eq!(end2, FlowStep::End(FlowEnd::Result), "{}", world.trace());
    assert_eq!(world.live(PACKAGE), translated("en"));
    assert_eq!(world.installed(), world.normal.sha256);

    let session_dir = world
        .files
        .join("sessions")
        .join(world.result()["session"].as_str().unwrap());
    let journal = SessionJournal::load(&session_dir).unwrap();
    assert!(journal.forced_redownload().is_none());
    let manifest: Value =
        serde_json::from_slice(&fs::read(session_dir.join("snapshot/manifest.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["schema"], 2);
}

#[test]
fn selective_schema2_snapshot_supports_end_to_end_remove_with_unselected_package() {
    let world = World::new("selective-remove-e2e");
    let root = world.worker.state.lock().unwrap().game_data_root.clone();
    fs::create_dir_all(root.join("packages/999")).unwrap();
    fs::write(root.join("packages/999/999.db"), b"pkg999-index").unwrap();
    fs::write(root.join("packages/999/999_0.db"), b"pkg999-unselected-shard").unwrap();

    world.translate("en");
    let session_dir = world
        .files
        .join("sessions")
        .join(world.result()["session"].as_str().unwrap());
    let manifest: Value =
        serde_json::from_slice(&fs::read(session_dir.join("snapshot/manifest.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["schema"], 2);
    let stored = manifest["stored"].as_array().unwrap();
    assert!(stored.iter().any(|v| v == "packages/999/999.db"));
    assert!(!stored.iter().any(|v| v == "packages/999/999_0.db"));

    let mut flow = world.flow("en");
    let step = flow.remove(world.now()).unwrap();
    let end = world.drive(&mut flow, step);
    assert_eq!(end, FlowStep::End(FlowEnd::Result), "{}", world.trace());
    let result = world.result();
    assert_eq!(result["status"], "complete", "{}", world.trace());
    assert_eq!(result["action"], "remove");
    assert_eq!(world.live(PACKAGE), PRISTINE);
    assert_eq!(
        fs::read(root.join("packages/999/999_0.db")).unwrap(),
        b"pkg999-unselected-shard"
    );
    world.assert_consistent();
}

#[test]
fn forced_redownload_crash_before_run_update_reconciles_and_retries() {
    let world = World::new("forced-redownload-crash-cut");
    let root = world.worker.state.lock().unwrap().game_data_root.clone();
    fs::create_dir_all(root.join("packages/999")).unwrap();
    fs::write(root.join("packages/999/999.db"), b"pkg999-index").unwrap();
    fs::write(root.join("packages/999/999_0.db"), b"pkg999-unmaterialized-shard").unwrap();
    world
        .engine
        .extra_staged
        .lock()
        .unwrap()
        .push(("999/999_0.db".to_owned(), b"pkg999-patched".to_vec()));

    let end = world.start("en");
    assert_eq!(end, FlowStep::End(FlowEnd::Waiting), "{}", world.trace());
    assert_eq!(world.result()["reason"], "source_download_required");
    assert_eq!(world.result()["forced_redownload"]["stage"], "deleted");

    let run_id = world.run().id;
    let run_path = world.files.join("runs").join(format!("{run_id}.json"));
    let mut val: Value = serde_json::from_slice(&fs::read(&run_path).unwrap()).unwrap();
    let obj = val.as_object_mut().unwrap();
    obj.remove("source_download");
    obj.remove("record_sha256");
    let checksum = crate::android_stores::receipts::identity_key(&Value::Object(obj.clone())).unwrap();
    obj.insert("record_sha256".to_owned(), Value::String(checksum));
    let bytes = crate::android_stores::receipts::canonical_bytes(&val).unwrap();
    fs::write(&run_path, bytes).unwrap();
    assert_eq!(world.run().source_downloads, None);

    let end_reconcile = world.start("en");
    assert_eq!(
        end_reconcile,
        FlowStep::End(FlowEnd::Waiting),
        "{}",
        world.trace()
    );
    assert_eq!(world.result()["reason"], "source_download_required");
    assert_eq!(world.run().source_downloads.as_deref(), Some("required"));

    fs::create_dir_all(root.join("packages/999")).unwrap();
    fs::write(root.join("packages/999/999.db"), b"pkg999-index").unwrap();
    fs::write(root.join("packages/999/999_0.db"), b"pkg999-unmaterialized-shard").unwrap();
    fs::create_dir_all(root.join("Watchdog")).unwrap();
    fs::write(root.join("Watchdog/keep.db"), b"fresh-wd").unwrap();
    world.engine.extra_staged.lock().unwrap().clear();

    world
        .runs()
        .confirm_source_downloads(&run_id, &target())
        .unwrap();
    let end_retry = world.start("en");
    assert_eq!(
        end_retry,
        FlowStep::End(FlowEnd::Result),
        "{}",
        world.trace()
    );
    assert_eq!(world.live(PACKAGE), translated("en"));
    assert_eq!(world.installed(), world.normal.sha256);
}

#[test]
fn redownload_snapshot2_reuses_unchanged_shard_and_streams_only_changed_shard() {
    let world = World::new("redownload-reuse-partial");
    let root = world.worker.state.lock().unwrap().game_data_root.clone();
    fs::write(root.join("packages/1/1_0.db"), b"pkg1-shard0-unchanged").unwrap();
    fs::write(root.join("packages/1/1_1.db"), b"pkg1-shard1-v1").unwrap();

    world.translate("en");
    fs::create_dir_all(world.game.join("Watchdog")).unwrap();
    fs::write(world.game.join(BROKEN_LIST), broken_list()).unwrap();

    let end = world.start("id");
    assert_eq!(end, FlowStep::End(FlowEnd::Waiting), "{}", world.trace());
    let run = world.run();
    assert_eq!(
        run.redownload.as_ref().unwrap().state,
        RedownloadState::Deleted
    );
    let selections_before = world.worker.snapshot_file_selections();
    assert_eq!(
        selections_before.last().unwrap(),
        &vec!["packages/1/1_0.db".to_owned(), "packages/1/1_1.db".to_owned()]
    );

    // Game re-downloads package 1: 1_0.db is unchanged, 1_1.db changed.
    fs::create_dir_all(world.game.join("packages/1")).unwrap();
    fs::write(world.game.join(PACKAGE), PRISTINE).unwrap();
    fs::write(world.game.join(INFO), VERSION).unwrap();
    fs::write(world.game.join("packages/1/1_0.db"), b"pkg1-shard0-unchanged").unwrap();
    fs::write(world.game.join("packages/1/1_1.db"), b"pkg1-shard1-v2-changed").unwrap();
    let _ = fs::remove_file(world.game.join(BROKEN_LIST));
    world
        .runs()
        .confirm_redownload_downloads(&run.id, &target())
        .unwrap();

    let checked = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = checked.clone();
    world.during_build_snapshot(move |snapshot| {
        let verified = crate::mobile_snapshot::verify_snapshot(snapshot).unwrap();
        assert_eq!(verified["schema"], 2);
        assert_eq!(
            fs::read(snapshot.join("packages/1/1_0.db")).unwrap(),
            b"pkg1-shard0-unchanged"
        );
        assert_eq!(
            fs::read(snapshot.join("packages/1/1_1.db")).unwrap(),
            b"pkg1-shard1-v2-changed"
        );
        flag.store(true, Ordering::SeqCst);
    });

    world.translate("id");
    assert!(checked.load(Ordering::SeqCst));

    let selections_after = world.worker.snapshot_file_selections();
    assert_eq!(selections_after.len(), selections_before.len() + 1);
    assert_eq!(
        selections_after.last().unwrap(),
        &vec!["packages/1/1_1.db".to_owned()],
        "snapshot #2 should stream only the changed shard"
    );

    assert_eq!(world.live(PACKAGE), translated("id"));
    assert_eq!(world.installed(), world.normal.sha256);
}

#[test]
fn forced_redownload_snapshot2_reuses_all_selected_shards_without_streaming_files() {
    let world = World::new("forced-redownload-reuse-all");
    let root = world.worker.state.lock().unwrap().game_data_root.clone();
    fs::write(root.join("packages/1/1_0.db"), b"pkg1-shard0-unchanged").unwrap();
    fs::create_dir_all(root.join("packages/999")).unwrap();
    fs::write(root.join("packages/999/999.db"), b"pkg999-index").unwrap();
    fs::write(root.join("packages/999/999_0.db"), b"pkg999-unmaterialized-shard").unwrap();
    world
        .engine
        .extra_staged
        .lock()
        .unwrap()
        .push(("999/999_0.db".to_owned(), b"pkg999-patched".to_vec()));

    let end = world.start("en");
    assert_eq!(end, FlowStep::End(FlowEnd::Waiting), "{}", world.trace());
    assert_eq!(world.result()["reason"], "source_download_required");

    let calls_before = world.worker.calls();
    let shard_calls_before = calls_before
        .iter()
        .filter(|c| c.as_str() == "snapshot_game_files")
        .count();
    let validate_calls_before = calls_before
        .iter()
        .filter(|c| c.starts_with("validate_game_snapshot"))
        .count();
    assert_eq!(shard_calls_before, 1);

    // Game re-downloads cleared package 999 and Watchdog; package 1 shard is unchanged.
    fs::create_dir_all(root.join("packages/999")).unwrap();
    fs::write(root.join("packages/999/999.db"), b"pkg999-index").unwrap();
    fs::write(root.join("packages/999/999_0.db"), b"pkg999-unmaterialized-shard").unwrap();
    fs::create_dir_all(root.join("Watchdog")).unwrap();
    fs::write(root.join("Watchdog/keep.db"), b"fresh-wd").unwrap();
    world.engine.extra_staged.lock().unwrap().clear();

    let run_id = world.run().id;
    world
        .runs()
        .confirm_source_downloads(&run_id, &target())
        .unwrap();

    let checked = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = checked.clone();
    world.during_build_snapshot(move |snapshot| {
        let verified = crate::mobile_snapshot::verify_snapshot(snapshot).unwrap();
        assert_eq!(verified["schema"], 2);
        flag.store(true, Ordering::SeqCst);
    });

    let end2 = world.start("en");
    assert_eq!(end2, FlowStep::End(FlowEnd::Result), "{}", world.trace());
    assert!(checked.load(Ordering::SeqCst));

    let calls_after = world.worker.calls();
    let shard_calls_after = calls_after
        .iter()
        .filter(|c| c.as_str() == "snapshot_game_files")
        .count();
    let validate_calls_after = calls_after
        .iter()
        .filter(|c| c.starts_with("validate_game_snapshot"))
        .count();
    assert_eq!(
        shard_calls_after, shard_calls_before,
        "all selected shards were reused; snapshot_game_files should not be called again"
    );
    assert!(
        validate_calls_after > validate_calls_before,
        "validate_game_snapshot must still run on snapshot #2"
    );
    assert_eq!(world.live(PACKAGE), translated("en"));
    assert_eq!(world.installed(), world.normal.sha256);
}

#[test]
fn interrupted_snapshot2_keeps_retired_snapshot_and_retry_reuses_unchanged_shard() {
    let world = World::new("snapshot2-interrupted-reuse");
    let root = world.worker.state.lock().unwrap().game_data_root.clone();
    fs::write(root.join("packages/1/1_0.db"), b"pkg1-shard0-unchanged").unwrap();
    fs::write(root.join("packages/1/1_1.db"), b"pkg1-shard1-v1").unwrap();
    fs::create_dir_all(root.join("packages/999")).unwrap();
    fs::write(root.join("packages/999/999.db"), b"pkg999-index").unwrap();
    fs::write(root.join("packages/999/999_0.db"), b"pkg999-unmaterialized-shard").unwrap();
    world
        .engine
        .extra_staged
        .lock()
        .unwrap()
        .push(("999/999_0.db".to_owned(), b"pkg999-patched".to_vec()));

    let end = world.start("en");
    assert_eq!(end, FlowStep::End(FlowEnd::Waiting), "{}", world.trace());
    let session_id = world.result()["session"].as_str().unwrap().to_owned();

    // Re-download package 999 and update 1_1.db while keeping 1_0.db unchanged.
    fs::create_dir_all(root.join("packages/999")).unwrap();
    fs::write(root.join("packages/999/999.db"), b"pkg999-index").unwrap();
    fs::write(root.join("packages/999/999_0.db"), b"pkg999-unmaterialized-shard").unwrap();
    fs::create_dir_all(root.join("Watchdog")).unwrap();
    fs::write(root.join("Watchdog/keep.db"), b"fresh-wd").unwrap();
    fs::write(root.join("packages/1/1_1.db"), b"pkg1-shard1-v2-changed").unwrap();
    world.engine.extra_staged.lock().unwrap().clear();

    let run_id = world.run().id;
    world
        .runs()
        .confirm_source_downloads(&run_id, &target())
        .unwrap();

    // Inject failure during snapshot #2's remaining-shard stream. Serve one request directly so
    // the flow's automatic retry does not hide the interrupted attempt.
    world.worker.inject_error(
        "snapshot_game_files",
        WorkerError::Disconnected("lost worker during remaining shard stream".to_owned()),
    );
    let mut flow = world.flow("en");
    let FlowStep::Start(request) = flow.start(world.now()).unwrap() else {
        panic!("no work: {}", world.trace());
    };
    let failed = world.serve(&request);
    assert!(
        matches!(
            failed["status"].as_str(),
            Some("error" | "recovery_required")
        ),
        "{failed} {}",
        world.trace()
    );

    // The retired snapshot stays intact after the failed attempt.
    let session_dir = world.files.join("sessions").join(&session_id);
    let journal = SessionJournal::load(&session_dir).unwrap();
    let retired_ids = crate::android_stores::RetiredSnapshots::releasable(&journal.snapshot());
    assert!(!retired_ids.is_empty());
    let retired_dir = session_dir
        .join("snapshot-attempts")
        .join(retired_ids.last().unwrap())
        .join("retired");
    assert_eq!(
        fs::read(retired_dir.join("packages/1/1_0.db")).unwrap(),
        b"pkg1-shard0-unchanged"
    );
    assert_eq!(
        fs::read(retired_dir.join("packages/1/1_1.db")).unwrap(),
        b"pkg1-shard1-v1"
    );

    // Retry should reset the failed attempt, keep retired snapshot intact, and reuse 1_0.db.
    let checked = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = checked.clone();
    world.during_build_snapshot(move |snapshot| {
        let verified = crate::mobile_snapshot::verify_snapshot(snapshot).unwrap();
        assert_eq!(verified["schema"], 2);
        assert_eq!(
            fs::read(snapshot.join("packages/1/1_0.db")).unwrap(),
            b"pkg1-shard0-unchanged"
        );
        flag.store(true, Ordering::SeqCst);
    });

    let end_ok = world.start("en");
    assert_eq!(end_ok, FlowStep::End(FlowEnd::Result), "{}", world.trace());
    assert!(checked.load(Ordering::SeqCst));
    assert_eq!(world.live(PACKAGE), translated("en"));
    assert_eq!(world.installed(), world.normal.sha256);

    let selections = world.worker.snapshot_file_selections();
    // Call 1: snapshot #1 (both shards); Call 2 (retry): snapshot #2 (only changed 1_1.db).
    assert_eq!(
        selections.last().unwrap(),
        &vec!["packages/1/1_1.db".to_owned()]
    );
}

#[test]
fn retired_snapshot_absent_gracefully_falls_back_to_streaming_all_selected_shards() {
    let world = World::new("retired-absent-fallback");
    let root = world.worker.state.lock().unwrap().game_data_root.clone();
    fs::write(root.join("packages/1/1_0.db"), b"pkg1-shard0-unchanged").unwrap();
    fs::create_dir_all(root.join("packages/999")).unwrap();
    fs::write(root.join("packages/999/999.db"), b"pkg999-index").unwrap();
    fs::write(root.join("packages/999/999_0.db"), b"pkg999-unmaterialized-shard").unwrap();
    world
        .engine
        .extra_staged
        .lock()
        .unwrap()
        .push(("999/999_0.db".to_owned(), b"pkg999-patched".to_vec()));

    let end = world.start("en");
    assert_eq!(end, FlowStep::End(FlowEnd::Waiting), "{}", world.trace());
    let session_id = world.result()["session"].as_str().unwrap().to_owned();

    fs::create_dir_all(root.join("packages/999")).unwrap();
    fs::write(root.join("packages/999/999.db"), b"pkg999-index").unwrap();
    fs::write(root.join("packages/999/999_0.db"), b"pkg999-unmaterialized-shard").unwrap();
    fs::create_dir_all(root.join("Watchdog")).unwrap();
    fs::write(root.join("Watchdog/keep.db"), b"fresh-wd").unwrap();
    world.engine.extra_staged.lock().unwrap().clear();

    let run_id = world.run().id;
    world
        .runs()
        .confirm_source_downloads(&run_id, &target())
        .unwrap();

    // Interrupt right after retirement (during hash_game_snapshot) so snapshot #1 is retired.
    // Serve one request directly so the flow's automatic retry does not hide the interruption.
    world.worker.inject_error(
        "hash_game_snapshot",
        WorkerError::Disconnected("interrupted after retire".to_owned()),
    );
    let mut flow = world.flow("en");
    let FlowStep::Start(request) = flow.start(world.now()).unwrap() else {
        panic!("no work: {}", world.trace());
    };
    let failed = world.serve(&request);
    assert!(
        matches!(
            failed["status"].as_str(),
            Some("error" | "recovery_required")
        ),
        "{failed} {}",
        world.trace()
    );

    // Simulate shortage reclaim deleting the retired snapshot directory.
    let session_dir = world.files.join("sessions").join(&session_id);
    let journal = SessionJournal::load(&session_dir).unwrap();
    let retired_ids = crate::android_stores::RetiredSnapshots::releasable(&journal.snapshot());
    assert!(!retired_ids.is_empty());
    for id in &retired_ids {
        let retired_dir = session_dir
            .join("snapshot-attempts")
            .join(id)
            .join("retired");
        assert!(retired_dir.is_dir());
        fs::remove_dir_all(&retired_dir).unwrap();
    }

    let end_ok = world.start("en");
    assert_eq!(end_ok, FlowStep::End(FlowEnd::Result), "{}", world.trace());
    assert_eq!(world.live(PACKAGE), translated("en"));
    assert_eq!(world.installed(), world.normal.sha256);

    let selections = world.worker.snapshot_file_selections();
    assert_eq!(selections.len(), 2);
    assert_eq!(selections[1], vec!["packages/1/1_0.db".to_owned()]);
}

#[test]
fn another_s2_download_is_never_installed() {
    let world = World::new("s2-other");
    let other = world.file("official.apk");
    world.worker.state.lock().unwrap().s2_update = Some(other);
    let end = world.start("en");
    assert!(matches!(end, FlowStep::End(FlowEnd::Failed(_))), "{end:?}");
    assert_eq!(
        world.result()["error"],
        "The downloaded S2 APK does not match the verified Tencent update"
    );
    assert_eq!(world.installed(), world.normal.sha256);
    assert!(!world.files.join("s2-update.json").exists());
}

#[test]
fn post_completion_auto_cleanup_reclaims_bulk_and_keeps_switch_material() {
    let world = World::new("auto-cleanup-shell");
    let root = world.worker.state.lock().unwrap().game_data_root.clone();
    fs::write(root.join("packages/1/1_0.db"), b"pkg1-shard-bytes").unwrap();
    let stale_engine = world.files.join("engine").join("0".repeat(64));
    fs::create_dir_all(&stale_engine).unwrap();
    fs::write(stale_engine.join("old.bin"), b"stale-engine").unwrap();

    world.translate("en");
    let session_id = world.result()["session"].as_str().unwrap().to_owned();
    let session = world.files.join("sessions").join(&session_id);
    assert!(session.join("journal.json").is_file());
    assert!(session.join("snapshot/manifest.json").is_file());
    assert!(!session.join("snapshot/packages/1/1_0.db").exists());
    assert!(!session.join("build-attempts").exists());
    assert!(!stale_engine.exists(), "stale engine folder should be removed");
    assert!(world.files.join("pristine").is_dir());
    assert!(world.files.join("recovery").join(&world.normal.sha256).join("normal.apk").is_file());

    let preps: Vec<_> = fs::read_dir(world.files.join("preparations"))
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    assert_eq!(preps.len(), 1);
    assert!(preps[0].join("apks/access.apk").is_file());
    assert!(
        !preps[0].join("original.apk").exists(),
        "original.apk should be removed after completion"
    );

    // Language switch (EN -> ID) and removal still work using pristine/ and access.apk.
    world.translate("id");
    assert_eq!(world.live(PACKAGE), translated("id"));
    assert!(world.reported("Reusing verified saved APKs — no new APK copies needed"));

    let mut flow = world.flow("id");
    let step = flow.remove(world.now()).unwrap();
    let end = world.drive(&mut flow, step);
    assert_eq!(end, FlowStep::End(FlowEnd::Result), "{}", world.trace());
    let removed = world.result();
    assert_eq!(removed["status"], "complete", "{removed}");
    assert_eq!(world.live(PACKAGE), PRISTINE);
}

#[test]
fn free_space_noop_skips_copy_game_apk_and_root_skips_release_replaced() {
    let mut world = World::new("free-space-fast-noop");
    world.translate("en");
    let copy_before = world
        .worker
        .calls()
        .iter()
        .filter(|c| c.as_str() == "copy_game_apk")
        .count();
    let freed = world.work(&WorkerAction::FreeSpace {
        remove_saved_apks: false,
    });
    assert_eq!(freed["status"], "space_freed", "{freed}");
    let copy_after = world
        .worker
        .calls()
        .iter()
        .filter(|c| c.as_str() == "copy_game_apk")
        .count();
    assert_eq!(
        copy_after, copy_before,
        "idle free_space(false) with no original.apk or stale versions must not stream copy_game_apk"
    );

    // Root free_space must never call release_replaced_game_apks.
    world.provider = ShellProvider::Root;
    let release_before = world
        .worker
        .calls()
        .iter()
        .filter(|c| c.as_str() == "release_replaced_game_apks")
        .count();
    let root_freed = world.work(&WorkerAction::FreeSpace {
        remove_saved_apks: false,
    });
    assert_eq!(root_freed["status"], "space_freed", "{root_freed}");
    let release_after = world
        .worker
        .calls()
        .iter()
        .filter(|c| c.as_str() == "release_replaced_game_apks")
        .count();
    assert_eq!(
        release_after, release_before,
        "Root free_space must not call release_replaced_game_apks"
    );
}

#[test]
fn free_idle_removes_stale_engines_and_abandoned_preparations() {
    let world = World::new("free-idle-stale-engine");
    world.translate("en");
    let stale_engine = world.files.join("engine").join("0".repeat(64));
    fs::create_dir_all(&stale_engine).unwrap();
    fs::write(stale_engine.join("old.bin"), b"stale-engine").unwrap();
    let abandoned = world
        .files
        .join("preparations")
        .join("11111111-1111-4111-8111-111111111111");
    fs::create_dir_all(&abandoned).unwrap();
    fs::write(abandoned.join("partial.apk"), b"partial").unwrap();

    let freed = world.work(&WorkerAction::FreeSpace {
        remove_saved_apks: false,
    });
    assert_eq!(freed["status"], "space_freed", "{freed}");
    assert!(!stale_engine.exists(), "stale engine folder must be removed");
    assert!(!abandoned.exists(), "abandoned preparation must be removed");
    assert!(
        world.platform.engine.is_dir(),
        "current engine folder must stay"
    );
}

#[test]
fn root_run_completes_without_calling_release_replaced_game_apks() {
    let world = World::with_root("auto-cleanup-root");
    let release_before = world
        .worker
        .calls()
        .iter()
        .filter(|c| c.as_str() == "release_replaced_game_apks")
        .count();
    world.translate("en");
    let release_after = world
        .worker
        .calls()
        .iter()
        .filter(|c| c.as_str() == "release_replaced_game_apks")
        .count();
    assert_eq!(
        release_after, release_before,
        "Root run must not call release_replaced_game_apks"
    );
    let session_id = world.result()["session"].as_str().unwrap().to_owned();
    let session = world.files.join("sessions").join(&session_id);
    assert!(session.join("journal.json").is_file());
    assert!(!session.join("build-attempts").exists());
    // Root never deletes recovery/ or its current-version saved copy during post-completion cleanup.
    assert!(
        world
            .files
            .join("recovery")
            .join(&world.normal.sha256)
            .join("normal.apk")
            .is_file()
    );
    assert!(
        world
            .files
            .join("preparations")
            .join(PREPARATION)
            .join("original.apk")
            .is_file()
    );
}
