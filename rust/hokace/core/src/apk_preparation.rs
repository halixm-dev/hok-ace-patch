//! Verified installation of the Windows workflow's retained APKs.

use std::{
    collections::HashMap,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::{
    adb_device::{AdbDevice, Runner, patch_error},
    apk_tools, axml,
    device_transaction::{FinalizationApks, durable_copy, publish},
    device_transport::{Adb, ShellTransport},
    patch_session::{ApkJournal, Env, Operation, OwnedRun, PACKAGE, SystemEnv},
    pyos,
    pyzip::ZipFile,
    run_artifacts,
    scan::{PyError, PyErrorDetail},
    windows_checkpoints::{PreparedApks, owned_attempt},
};

const MANIFEST: &str = "AndroidManifest.xml";
pub const APP_NAME: &str = "Honor of Kings: ACE";

pub mod android;

pub fn apk_manifest(path: &Path) -> Result<Vec<u8>, PyError> {
    let mut archive = ZipFile::open(path)?;
    let member = archive
        .members
        .iter()
        .rev()
        .find(|member| member.filename == MANIFEST)
        .cloned()
        .ok_or_else(|| {
            PyError::key(&format!(
                "There is no item named '{MANIFEST}' in the archive"
            ))
        })?;
    let mut bytes = Vec::new();
    archive.copy_member(&member, &mut bytes)?;
    Ok(bytes)
}

fn axml_error(error: axml::PyErr) -> PyError {
    PyError::new(error.class, error.message)
}

pub fn manifest_to_install(
    manifest: &[u8],
    log: &mut dyn FnMut(String),
) -> Result<Vec<u8>, PyError> {
    let manifest = if axml::is_debuggable(manifest).map_err(axml_error)? {
        log("The cached APK carries the debug flag; rebuilding it without it.".into());
        axml::patch(manifest, false).map_err(axml_error)?
    } else {
        manifest.to_vec()
    };
    match axml::set_label(&manifest, APP_NAME) {
        Ok(named) => {
            if named != manifest {
                log(format!("  naming the app '{APP_NAME}'"));
            }
            Ok(named)
        }
        Err(error) if matches!(error.class, "ValueError" | "UnicodeDecodeError") => {
            log(format!(
                "  leaving the app name as it is: {}",
                error.message
            ));
            Ok(manifest)
        }
        Err(error) => Err(axml_error(error)),
    }
}

/// Rewrite only the manifest. Retain incomplete outputs if rewriting or signing fails.
pub fn build_signed(
    source: &Path,
    target: &Path,
    manifest: Vec<u8>,
    key_der: &[u8],
    cert_der: &[u8],
    progress: &mut dyn FnMut(usize, usize) -> Result<(), PyError>,
) -> Result<(), PyError> {
    let unsigned = target.with_extension("unsigned");
    let state = |detail: &str| patch_error("error_run_state", &[("detail", detail)]);
    run_artifacts::safe_file(source, false).map_err(|error| state(&error.message))?;
    let parent = target
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    run_artifacts::safe_file(parent, true).map_err(|error| state(&error.message))?;
    for output in [target, unsigned.as_path()] {
        match fs::symlink_metadata(output) {
            Ok(_) => {
                return Err(state(
                    "Signing output already exists; retained for diagnosis",
                ));
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(state(&PyError::os(&error, output).message)),
        }
    }
    apk_tools::rewrite_apk_controlled(
        source,
        &unsigned,
        &HashMap::from([(MANIFEST.into(), manifest)]),
        progress,
    )?;
    apk_tools::sign_v2(&unsigned, target, key_der, cert_der)?;
    run_artifacts::sync_file(target)?;
    fs::remove_file(&unsigned).map_err(|error| PyError::os(&error, &unsigned))
}

fn identity_error(detail: &str) -> PyError {
    patch_error("error_apk_identity", &[("detail", detail)])
}

/// Pull and prepare the normal APK. The caller must handle any signer conversion separately.
pub fn prepare_normal(
    adb: &mut AdbDevice<'_, impl Runner>,
    proofs: &mut PreparedApks<'_>,
    request: NormalPreparation<'_>,
    log: &mut dyn FnMut(String),
    progress: &mut dyn FnMut(usize, usize) -> Result<(), PyError>,
) -> Result<(PathBuf, bool), PyError> {
    check_target(adb, proofs.owner)?;
    let source_identity = adb
        .installed_identity()?
        .filter(|identity| identity["debuggable"] == false)
        .ok_or_else(|| identity_error("Recover the saved normal APK before preparation"))?;
    let source = proofs.journal.apk("source")?;
    if pyos::exists(&source)? {
        return Err(patch_error(
            "error_run_pending",
            &[("detail", &proofs.journal.directory.to_string_lossy())],
        ));
    }
    publish(
        &proofs.journal.directory.join("preparation-source.json"),
        &json!({"schema":1, "run_id":proofs.owner.run_id, "target":proofs.owner.target, "source":source_identity}),
    )?;
    let cached = match request.retired {
        Some(candidate) => cached_normal(proofs, candidate, &source_identity, log)?,
        None => None,
    };
    if let Some((cached_source, _)) = &cached {
        durable_copy(cached_source, &source)?;
    } else {
        let remote = request.remote;
        if adb.shell(&format!("pm path {PACKAGE}"), true)? != format!("package:{remote}")
            || !remote.starts_with("/data/app/")
            || !remote.ends_with(".apk")
            || !remote
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"_./=+~-".contains(&byte))
            || remote.split('/').any(|part| part == "..")
        {
            return Err(identity_error("Cannot verify a single installed APK"));
        }
        adb.run(
            &["pull".as_ref(), remote.as_ref(), source.as_os_str()],
            true,
        )?;
    }
    let local = apk_tools::apk_identity(&source).map_err(|error| identity_error(&error.message))?;
    if local != source_identity || adb.installed_identity()?.as_ref() != Some(&source_identity) {
        return Err(identity_error("Source APK changed during preparation"));
    }
    let cert_path = proofs.bundle.join("key/cert.der");
    let cert = fs::read(&cert_path).map_err(|error| PyError::os(&error, &cert_path))?;
    let signer: String = Sha256::digest(&cert)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let signers = json!([signer]);
    let conversion = source_identity["signers"] != signers;
    if request.remove && conversion {
        return Err(patch_error("error_official_nothing_to_remove", &[]));
    }
    let manifest = apk_manifest(&source)?;
    let wanted = manifest_to_install(&manifest, log)?;
    let normal = proofs.journal.apk("normal")?;
    if let Some((_, cached_normal)) = cached {
        durable_copy(&cached_normal, &normal)?;
    } else if !conversion && wanted == manifest {
        durable_copy(&source, &normal)?;
    } else {
        let key_path = proofs.bundle.join("key/key.pk8");
        let key = fs::read(&key_path).map_err(|error| PyError::os(&error, &key_path))?;
        build_signed(&source, &normal, wanted.clone(), &key, &cert, progress)?;
    }
    let identity =
        apk_tools::apk_identity(&normal).map_err(|error| identity_error(&error.message))?;
    if identity["debuggable"] != false
        || identity["package"] != source_identity["package"]
        || identity["version"] != source_identity["version"]
        || identity["signers"] != signers
    {
        return Err(identity_error("Prepared normal APK identity mismatch"));
    }
    proofs.journal.update(
        proofs.owner,
        &Map::from_iter([(
            "apks".into(),
            json!({"source":source_identity, "normal":identity}),
        )]),
    )?;
    proofs.publish("normal", &wanted)?;
    Ok((normal, conversion))
}

pub struct NormalPreparation<'a> {
    pub remote: &'a str,
    pub remove: bool,
    pub retired: Option<&'a mut ApkJournal>,
}

/// Retire an incomplete generation only after proving no file work was started
/// and the phone still has its expected non-debuggable APK.
pub fn retire_preparation(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
) -> Result<ApkJournal, PyError> {
    check_target(adb, owner)?;
    let journal = ApkJournal::new(owner, false)?;
    let record = owner.record.as_ref().expect("owned run");
    let setup = &journal.record["setup"];
    let state = |detail: &str| patch_error("error_run_state", &[("detail", detail)]);
    if journal.record["installs"]
        .as_object()
        .expect("validated installs")
        .values()
        .any(|item| item["role"] != "normal" || item["outcome"] != "verified")
        || record["children"].get("data_session").is_some()
        || (!setup.is_null() && setup["phase"] != "ready")
        || (setup.is_null()
            && record["retry"]
                .as_object()
                .expect("validated retries")
                .iter()
                .any(|(key, value)| {
                    key.starts_with("uninstall_") && value["attempts"].as_u64().unwrap_or(0) > 0
                }))
    {
        return Err(state("Incomplete preparation has mutation evidence"));
    }
    let pinned = run_artifacts::read_record(&journal.directory.join("preparation-source.json"))?;
    if !pinned
        .as_object()
        .is_some_and(|fields| fields.len() == 4 && fields.contains_key("source"))
        || pinned["schema"] != 1
        || pinned["run_id"] != owner.run_id
        || pinned["target"] != owner.target
    {
        return Err(state("Missing exact preparation source"));
    }
    let expected = if setup.is_null() {
        &pinned["source"]
    } else {
        &journal.record["apks"]["normal"]
    };
    if adb
        .installed_identity()?
        .as_ref()
        .filter(|actual| actual["debuggable"] == false)
        != Some(expected)
    {
        return Err(identity_error("Preparation source changed"));
    }
    if owner.winding_down() {
        return Err(patch_error("error_cancelled", &[]));
    }
    let mut children = record["children"]
        .as_object()
        .expect("validated children")
        .clone();
    let old = children.remove("apk_session").expect("owned APK journal");
    children.insert(
        format!("retired_apk_{}", old.as_str().expect("validated child")),
        old,
    );
    owner.update(&Map::from_iter([
        ("children".into(), json!(children)),
        ("lifecycle".into(), json!("preparing")),
    ]))?;
    Ok(journal)
}

fn cached_normal(
    proofs: &PreparedApks<'_>,
    candidate: &mut ApkJournal,
    source_identity: &Value,
    log: &mut dyn FnMut(String),
) -> Result<Option<(PathBuf, PathBuf)>, PyError> {
    let Some(id) = candidate
        .directory
        .file_name()
        .and_then(|name| name.to_str())
    else {
        return Ok(None);
    };
    let children = &proofs.owner.record.as_ref().expect("owned run")["children"];
    if children[format!("retired_apk_{id}")] != id
        || candidate.directory != proofs.owner.root.join("sessions").join(id)
        || candidate.path != candidate.directory.join("apk-journal.json")
    {
        return Ok(None);
    }
    let verified = (|| {
        candidate.record = candidate.load(proofs.owner)?;
        if candidate.record["apks"].get("source") != Some(source_identity) {
            return Ok(None);
        }
        let source = candidate.apk("source")?;
        let manifest = manifest_to_install(&apk_manifest(&source)?, log)?;
        let normal = PreparedApks {
            owner: proofs.owner,
            journal: candidate,
            producer: proofs.producer,
            bundle: proofs.bundle,
        }
        .verify("normal", &manifest)?;
        Ok(Some((source, normal)))
    })();
    match verified {
        Err(error)
            if install_failure(&error)
                || matches!(
                    error.class,
                    "ArtifactError"
                        | "SessionError"
                        | "BadZipFile"
                        | "ValueError"
                        | "UnicodeDecodeError"
                ) =>
        {
            Ok(None)
        }
        result => result,
    }
}

/// Prepare access from the pinned normal APK and publish its preparation proof.
pub fn prepare_access(
    proofs: &mut PreparedApks<'_>,
    progress: &mut dyn FnMut(usize, usize) -> Result<(), PyError>,
) -> Result<PathBuf, PyError> {
    let normal = verify_prepared(proofs.owner, proofs.journal, "normal")?;
    let manifest = axml::patch(&apk_manifest(&normal)?, true).map_err(axml_error)?;
    let target = proofs.journal.apk("access")?;
    if proofs.journal.record["apks"].get("access").is_some() {
        proofs.verify("access", &manifest).map_err(|_| {
            patch_error(
                "error_run_pending",
                &[("detail", &proofs.journal.directory.to_string_lossy())],
            )
        })?;
        return verify_prepared(proofs.owner, proofs.journal, "access");
    }
    let read = |name: &str| {
        let path = proofs.bundle.join(name);
        fs::read(&path).map_err(|error| PyError::os(&error, &path))
    };
    build_signed(
        &normal,
        &target,
        manifest.clone(),
        &read("key/key.pk8")?,
        &read("key/cert.der")?,
        progress,
    )?;
    let identity =
        apk_tools::apk_identity(&target).map_err(|error| identity_error(&error.message))?;
    let expected = &proofs.journal.record["apks"]["normal"];
    if identity["debuggable"] != true
        || ["package", "version", "signers"]
            .iter()
            .any(|&key| identity[key] != expected[key])
    {
        return Err(identity_error("Access APK identity mismatch"));
    }
    let mut apks = proofs.journal.record["apks"].clone();
    apks["access"] = identity;
    proofs
        .journal
        .update(proofs.owner, &Map::from_iter([("apks".into(), apks)]))?;
    proofs.publish("access", &manifest)?;
    verify_prepared(proofs.owner, proofs.journal, "access")
}

pub fn verify_prepared(
    owner: &OwnedRun,
    journal: &mut ApkJournal,
    role: &str,
) -> Result<PathBuf, PyError> {
    journal.record = journal.load(owner)?;
    let path = journal.apk(role)?;
    let identity =
        apk_tools::apk_identity(&path).map_err(|error| identity_error(&error.message))?;
    if journal.record["apks"].get(role) != Some(&identity) {
        return Err(identity_error(&path.to_string_lossy()));
    }
    Ok(path)
}

fn access_plan(owner: &OwnedRun, journal: &ApkJournal) -> Result<Option<Value>, PyError> {
    let path = journal.directory.join("access-plan.json");
    if !pyos::exists(&path)? {
        return Ok(None);
    }
    let plan = run_artifacts::read_record(&path)?;
    let scope = plan["scope"].as_str().unwrap_or_default();
    let cycle = plan["cycle"].as_u64().unwrap_or_default();
    if !plan.as_object().is_some_and(|map| map.len() == 7)
        || plan["schema"] != 1
        || plan["run_id"] != owner.run_id
        || plan["target"] != owner.target
        || scope.len() != 32
        || !scope
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        || !(1..=2).contains(&cycle)
        || plan["access"] != format!("access_{scope}_{cycle}")
        || plan["normal"] != format!("normal_{scope}_{cycle}")
    {
        return Err(patch_error(
            "error_run_state",
            &[("detail", "Invalid saved access cycle")],
        ));
    }
    Ok(Some(plan))
}

fn install_outcome(
    owner: &OwnedRun,
    journal: &mut ApkJournal,
    key: &str,
    role: &str,
    expected: &Value,
    outcome: &str,
) -> Result<(), PyError> {
    let mut installs = journal.record["installs"]
        .as_object()
        .expect("validated installs")
        .clone();
    installs.insert(
        key.into(),
        json!({"role":role, "expected":expected, "outcome":outcome}),
    );
    journal.update(
        owner,
        &Map::from_iter([("installs".into(), Value::Object(installs))]),
    )
}

fn install_failure(error: &PyError) -> bool {
    matches!(error.class, "PatchError" | "OSError")
        || matches!(error.detail.as_deref(), Some(PyErrorDetail::Os { .. }))
}

/// Whether the phone itself refused the install, so only the player can clear the cause.
pub(crate) fn phone_refusal(error: &PyError) -> bool {
    matches!(
        error.detail.as_deref(),
        Some(PyErrorDetail::PatchKey { key, .. })
            if matches!(key.as_str(), "error_install_blocked" | "error_play_protect_blocked")
    )
}

/// Save the install intent before dispatch and resolve a lost reply by auditing the live APK.
pub fn install_prepared(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
    journal: &mut ApkJournal,
    role: &str,
    operation: &str,
    safety_recovery: bool,
) -> Result<(), PyError> {
    if !matches!(role, "access" | "normal") || !owner.holds_locks() {
        return Err(identity_error("Missing owned APK install"));
    }
    check_target(adb, owner)?;
    let path = verify_prepared(owner, journal, role)?;
    let plan = access_plan(owner, journal)?;
    let operation = if role == "normal" && operation != "setup_normal" {
        plan.as_ref()
            .and_then(|plan| plan["normal"].as_str())
            .unwrap_or(operation)
    } else {
        operation
    };
    let key = format!("apk_{operation}");
    let expected = journal.record["apks"][role].clone();
    let previous = journal.record["installs"].get(&key);
    if previous.is_some_and(|previous| previous["expected"] != expected) {
        return Err(identity_error("Install intent identity changed"));
    }
    let observed = adb.installed_identity()?;
    if observed.as_ref() == Some(&expected) {
        install_outcome(owner, journal, &key, role, &expected, "verified")?;
        return owner.complete_observed(&key);
    }
    if observed.as_ref().map_or(
        journal.record["setup"]["phase"] != "install_intent" || role != "normal",
        |actual| {
            !journal.record["apks"]
                .as_object()
                .expect("validated APKs")
                .values()
                .any(|saved| saved == actual)
        },
    ) {
        return Err(identity_error(
            "Installed APK is outside the saved operation",
        ));
    }
    if previous.is_some_and(|previous| previous["outcome"] == "verified") {
        return Err(identity_error(
            "A verified installation was externally replaced",
        ));
    }
    owner.attempt(
        &Operation {
            key: key.clone(),
            safety: role == "normal" || safety_recovery,
            destructive: false,
        },
        false,
        Some("install_unconfirmed"),
        |owner, _| {
            install_outcome(owner, journal, &key, role, &expected, "intent")?;
            let result = (|| {
                if let Err(error) = adb.install(&path) {
                    if !install_failure(&error)
                        || adb.installed_identity()?.as_ref() != Some(&expected)
                    {
                        return Err(error);
                    }
                }
                if adb.installed_identity()?.as_ref() != Some(&expected) {
                    return Err(identity_error("Installed APK differs from prepared bytes"));
                }
                install_outcome(owner, journal, &key, role, &expected, "verified")
            })();
            match result {
                Err(error) if install_failure(&error) => {
                    owner.update(&Map::from_iter([("lifecycle".into(), json!("attention"))]))?;
                    install_outcome(owner, journal, &key, role, &expected, "attention")?;
                    // Keep the cause. `continue_run` does not retry it on its own: a retry would
                    // only replace it with the used-up attempt budget.
                    if phone_refusal(&error) {
                        return Err(error);
                    }
                    let error_key = if role == "normal" {
                        "error_normal_recovery"
                    } else {
                        "error_apk_identity"
                    };
                    Err(patch_error(
                        error_key,
                        &[("detail", &path.to_string_lossy())],
                    ))
                }
                result => result,
            }
        },
    )
}

fn check_target(adb: &impl Adb, owner: &OwnedRun) -> Result<(), PyError> {
    if owner.target["serial"] != adb.serial()
        || owner.target["android_user"] != adb.android_user()
        || owner.target["package"] != PACKAGE
    {
        return Err(identity_error("APK install target changed"));
    }
    Ok(())
}

/// Reconcile a saved first-install intent without dispatching another uninstall.
pub fn recover_first_setup(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
    journal: &mut ApkJournal,
    available_space: impl FnOnce(&Path) -> Option<u64>,
) -> Result<(), PyError> {
    check_target(adb, owner)?;
    journal.record = journal.load(owner)?;
    let mut setup = journal.record["setup"].clone();
    let state = |detail: &str| patch_error("error_run_state", &[("detail", detail)]);
    if setup.is_null() {
        return Err(state("No first setup intent"));
    }
    verify_prepared(owner, journal, "normal")?;
    let phase = setup["phase"].as_str().expect("validated setup");
    let observed = adb.installed_identity()?;
    if observed.as_ref() == Some(&setup["source"]) {
        set_lifecycle(owner, "attention")?;
        return Err(patch_error("error_setup_consent", &[]));
    }
    if phase == "prepared" {
        return Err(state("Setup has no uninstall intent"));
    }
    if observed
        .as_ref()
        .is_some_and(|identity| *identity != setup["normal"])
    {
        set_lifecycle(owner, "attention")?;
        return Err(identity_error("An unrelated APK is installed"));
    }
    if phase == "ready" && observed.is_some() {
        return Ok(());
    }
    if observed.is_none() {
        if !matches!(phase, "uninstall_intent" | "install_intent") {
            return Err(identity_error(
                "Game absence is outside the saved setup install gap",
            ));
        }
        let needed = setup["normal"]["size"]
            .as_u64()
            .expect("validated APK size")
            .saturating_add(64 * 1024 * 1024);
        if available_space(&journal.directory).is_none_or(|free| free < needed) {
            return Err(patch_error(
                "error_setup_space",
                &[("path", &journal.directory.to_string_lossy())],
            ));
        }
        setup["phase"] = json!("install_intent");
        journal.update(owner, &Map::from_iter([("setup".into(), setup.clone())]))?;
    }
    install_prepared(adb, owner, journal, "normal", "setup_normal", true)?;
    let consent = setup["consent"].as_str().expect("validated consent");
    let mut consents = owner.record.as_ref().expect("owned run")["consents"].clone();
    consents[consent]["consumed"] = json!("normal_verified");
    owner.update(&Map::from_iter([("consents".into(), consents)]))?;
    setup["phase"] = json!("waiting_update");
    journal.update(owner, &Map::from_iter([("setup".into(), setup)]))?;
    set_lifecycle(owner, "waiting")
}

/// Obtain approval for the exact APK pair and dispatch the uninstall once.
/// A subsequent caller must take the recovery path if the setup record exists.
pub fn convert_installed_source(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
    journal: &mut ApkJournal,
    approve: impl FnOnce(&Value) -> Result<bool, PyError>,
    available_space: impl FnOnce(&Path) -> Option<u64>,
) -> Result<(), PyError> {
    check_target(adb, owner)?;
    verify_prepared(owner, journal, "normal")?;
    let state = |detail: &str| patch_error("error_run_state", &[("detail", detail)]);
    let existing_uninstall = owner.record.as_ref().expect("owned run")["retry"]
        .as_object()
        .expect("validated retries")
        .keys()
        .any(|key| key.starts_with("uninstall_"));
    if !journal.record["setup"].is_null() || existing_uninstall {
        return Err(state("First setup already has a saved intent"));
    }
    let source = verify_prepared(owner, journal, "source")?;
    let source_identity = journal.record["apks"]["source"].clone();
    let normal = journal.record["apks"]["normal"].clone();
    if source_identity["signers"] == normal["signers"] {
        return Err(identity_error(
            "Signer conversion requires different signers",
        ));
    }
    let plan = json!({
        "source": source_identity, "normal": normal,
        "consequence": "delete_local_game_data_scan_login"
    });
    if !approve(&plan)? {
        return Err(patch_error("error_cancelled", &[]));
    }
    let consent = SystemEnv.uuid4();
    let mut approval = plan.clone();
    approval["id"] = json!(consent);
    approval["approved_at"] = json!(SystemEnv.now());
    approval["plan_digest"] = json!(run_artifacts::identity_key(&plan)?);
    approval["consumed"] = json!("approved");
    let mut consents = owner.record.as_ref().expect("owned run")["consents"].clone();
    consents[&consent] = approval;
    owner.update(&Map::from_iter([("consents".into(), consents.clone())]))?;
    let mut setup = plan;
    setup["consent"] = json!(consent);
    setup["phase"] = json!("prepared");
    journal.update(owner, &Map::from_iter([("setup".into(), setup.clone())]))?;
    if adb.installed_identity()?.as_ref() != Some(&source_identity) {
        return Err(identity_error("Game changed after setup approval"));
    }
    verify_prepared(owner, journal, "normal")?;
    run_artifacts::safe_file(&source, false)?;
    owner.begin_attempt(&format!("uninstall_{consent}"), true, false)?;
    consents[&consent]["consumed"] = json!("uninstall_intent");
    owner.update(&Map::from_iter([("consents".into(), consents)]))?;
    setup["phase"] = json!("uninstall_intent");
    journal.update(owner, &Map::from_iter([("setup".into(), setup)]))?;
    let sent = adb.run(&["uninstall".as_ref(), PACKAGE.as_ref()], false);
    recover_first_setup(adb, owner, journal, available_space)?;
    sent.map(|_| ())
}

/// Acknowledge the in-game download, then verify the normal APK before resuming patch work.
pub fn finish_setup_update(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
    journal: &mut ApkJournal,
    wait_for_user: impl FnOnce() -> Result<(), PyError>,
) -> Result<(), PyError> {
    check_target(adb, owner)?;
    journal.record = journal.load(owner)?;
    let mut setup = journal.record["setup"].clone();
    if setup["phase"] != "waiting_update" {
        return Err(patch_error(
            "error_run_state",
            &[("detail", "Setup is not waiting for game downloads")],
        ));
    }
    wait_for_user()?;
    if adb.installed_identity()?.as_ref() != Some(&setup["normal"]) {
        return Err(identity_error("Normal game changed during setup downloads"));
    }
    adb.shell(&format!("am force-stop {PACKAGE}"), true)?;
    setup["phase"] = json!("ready");
    journal.update(owner, &Map::from_iter([("setup".into(), setup)]))?;
    set_lifecycle(owner, "preparing")
}

fn set_lifecycle(owner: &mut OwnedRun, lifecycle: &str) -> Result<(), PyError> {
    owner.update(&Map::from_iter([("lifecycle".into(), json!(lifecycle))]))?;
    Ok(())
}

fn select_access_plan(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
    journal: &mut ApkJournal,
    operation: Option<&str>,
) -> Result<Value, PyError> {
    let observed = adb.installed_identity()?;
    let mut plan = access_plan(owner, journal)?;
    if let Some(saved) = &plan {
        let access = saved["access"].as_str().expect("validated plan");
        let normal = saved["normal"].as_str().expect("validated plan");
        let installs = &journal.record["installs"];
        if observed.as_ref() != journal.record["apks"].get("access")
            && installs[format!("apk_{access}")]["outcome"] == "verified"
        {
            if installs.get(format!("apk_{normal}")).is_none() {
                return Err(identity_error("Access was externally replaced"));
            }
            install_prepared(adb, owner, journal, "normal", normal, true)?;
            plan = None;
        }
    }
    let plan = match plan {
        Some(plan) => plan,
        None => {
            let children = &owner.record.as_ref().expect("owned run")["children"];
            let binding = json!({
                "operation": operation.unwrap_or("ordinary_work"),
                "session": operation.map(|_| &children["data_session"]),
                "apk_session": children["apk_session"],
            });
            let identity = run_artifacts::identity_key(&binding)?;
            let scope = &identity[..32];
            let cycle = owner.begin_attempt(
                &format!("access_cycles_{scope}"),
                false,
                operation.is_some(),
            )?;
            let plan = json!({
                "schema": 1, "run_id": owner.run_id, "target": owner.target,
                "scope": scope, "cycle": cycle,
                "access": format!("access_{scope}_{cycle}"),
                "normal": format!("normal_{scope}_{cycle}"),
            });
            publish(&journal.directory.join("access-plan.json"), &plan)?;
            plan
        }
    };
    Ok(plan)
}

/// Install temporary access for ordinary work using the persisted cycle.
pub fn ensure_access_for_work(
    adb: &mut AdbDevice<'_, impl Runner>,
    owner: &mut OwnedRun,
    journal: &mut ApkJournal,
    bundle: &Path,
    producer: Option<&Value>,
    progress: &mut dyn FnMut(usize, usize) -> Result<(), PyError>,
) -> Result<(), PyError> {
    check_target(adb, owner)?;
    let normal = verify_prepared(owner, journal, "normal")?;
    let plan = select_access_plan(adb, owner, journal, None)?;
    let mut proofs = PreparedApks {
        owner,
        journal,
        producer,
        bundle,
    };
    if proofs.journal.record["apks"].get("access").is_none() {
        prepare_access(&mut proofs, progress)?;
    } else {
        let manifest = axml::patch(&apk_manifest(&normal)?, true).map_err(axml_error)?;
        if let Err(error) = proofs.verify("access", &manifest) {
            if error.class != "ArtifactError" {
                return Err(error);
            }
            let expected = journal.record["apks"]["access"].clone();
            let record = owner.record.as_ref().expect("owned run");
            let session = record["children"]["data_session"]
                .as_str()
                .map(|child| owner.root.join("sessions").join(child))
                .unwrap_or_else(|| journal.directory.clone());
            let key = format!(
                "regenerate_{}_{}",
                plan["scope"].as_str().expect("validated plan"),
                plan["cycle"]
            );
            owner.attempt(
                &Operation {
                    key,
                    safety: false,
                    destructive: false,
                },
                true,
                None,
                |owner, _| {
                    let target = owned_attempt(owner, &session, "prepared")?.join("access.apk");
                    let load = |name: &str| {
                        let path = bundle.join(name);
                        fs::read(&path).map_err(|error| PyError::os(&error, &path))
                    };
                    build_signed(
                        &normal,
                        &target,
                        manifest,
                        &load("key/key.pk8")?,
                        &load("key/cert.der")?,
                        progress,
                    )?;
                    if apk_tools::apk_identity(&target)? != expected {
                        return Err(identity_error(
                            "Fresh preparation changed; saved APKs remain pinned",
                        ));
                    }
                    verify_prepared(owner, journal, "access")?;
                    Ok(())
                },
            )?;
        }
    }
    adb.shell(&format!("am force-stop {PACKAGE}"), true)?;
    install_prepared(
        adb,
        owner,
        journal,
        "access",
        plan["access"].as_str().expect("validated plan"),
        false,
    )
}

/// Recover with the APK pair retained by this run.
pub struct RecoveryApks;

impl<R: Runner> FinalizationApks<ShellTransport<&mut AdbDevice<'_, R>>> for RecoveryApks {
    fn installed_identity(
        &mut self,
        transport: &mut ShellTransport<&mut AdbDevice<'_, R>>,
    ) -> Result<Option<Value>, PyError> {
        transport.adb.installed_identity()
    }

    fn ensure_access(
        &mut self,
        owner: &mut OwnedRun,
        transport: &mut ShellTransport<&mut AdbDevice<'_, R>>,
        operation: &str,
    ) -> Result<(), PyError> {
        let adb = &mut *transport.adb;
        check_target(adb, owner)?;
        let mut journal = ApkJournal::new(owner, false)?;
        verify_prepared(owner, &mut journal, "normal")?;
        verify_prepared(owner, &mut journal, "access")?;
        let plan = select_access_plan(adb, owner, &mut journal, Some(operation))?;
        adb.shell(&format!("am force-stop {PACKAGE}"), true)?;
        let access = plan["access"].as_str().expect("validated plan");
        install_prepared(adb, owner, &mut journal, "access", access, true)
    }

    fn ensure_normal(
        &mut self,
        owner: &mut OwnedRun,
        transport: &mut ShellTransport<&mut AdbDevice<'_, R>>,
        operation: &str,
    ) -> Result<(), PyError> {
        let mut journal = ApkJournal::new(owner, false)?;
        install_prepared(
            transport.adb,
            owner,
            &mut journal,
            "normal",
            operation,
            true,
        )
    }
}
