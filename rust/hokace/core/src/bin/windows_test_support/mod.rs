//! Shared offline synthetic-APK fixture builder for `check_windows_*` binaries.
//!
//! Kept under `src/bin/` and included via `#[path = "windows_test_support/mod.rs"]` so it stays
//! strictly outside the shipped `hokace_core` library.

#![allow(dead_code)]

pub mod fake_adb;

use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use hokace_core::{
    apk_preparation::APP_NAME,
    apk_tools::{self, SigningKeyPair},
    axml,
    patch_session::PACKAGE,
    pyos,
    scan::PyError,
};
use sha2::{Digest, Sha256};

const DEFAULT_GAME_DATA: &[u8] = b"fixture game code and prime data";
const LOCAL_FILE_HEADER: u32 = 0x0403_4B50;
const CENTRAL_DIR_HEADER: u32 = 0x0201_4B50;
const EOCD_SIGNATURE: &[u8; 4] = b"PK\x05\x06";

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn os_err(error: &std::io::Error, path: &Path) -> PyError {
    PyError::new("OSError", format!("{error}: {}", path.display()))
}

/// Disposable canonicalized temporary directory removed on drop.
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Create a unique temporary directory under the canonicalized system temp root so Windows 8.3
/// short paths (`RUNNER~1`) never trip `RunStore::exact_root`.
pub fn resolved_temp_dir(prefix: &str) -> TempDir {
    let base = pyos::resolve(&std::env::temp_dir());
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = base.join(format!("{prefix}-{}-{nanos}-{seq}", std::process::id()));
    fs::create_dir_all(&path).expect("create temp directory");
    TempDir {
        path: pyos::resolve(&path),
    }
}

/// How [`build_synthetic_apk`] signs its output archive.
pub enum SigningMode<'a> {
    /// Sign with the shipped patcher key/cert in `<resources_dir>/key/{key.pk8,cert.der}`.
    Patcher,
    /// Sign with a distinct deterministic synthetic certificate derived from the given tag.
    Alternate(&'a str),
    /// Leave the ZIP archive unsigned.
    Unsigned,
}

/// Build the minimal binary `AndroidManifest.xml` matching `tools/research/check_windows_recovery.py`.
pub fn build_manifest(package_name: &str, version_code: u32, debuggable: bool) -> Vec<u8> {
    let strings: Vec<String> = [
        "label",
        "debuggable",
        "versionCode",
        axml::ANDROID_NS,
        "manifest",
        "application",
        "package",
        package_name,
        "Fixture Game",
        "android",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let no = axml::NO_INDEX;

    let node = |kind: u16, extension: &[u8]| -> Vec<u8> {
        let mut out = Vec::with_capacity(16 + extension.len());
        out.extend_from_slice(&kind.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(&((16 + extension.len()) as u32).to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&no.to_le_bytes());
        out.extend_from_slice(extension);
        out
    };

    let attribute = |ns: u32, name: u32, kind: u8, value: u32| -> [u8; 20] {
        let mut out = [0u8; 20];
        out[0..4].copy_from_slice(&ns.to_le_bytes());
        out[4..8].copy_from_slice(&name.to_le_bytes());
        out[8..12].copy_from_slice(&no.to_le_bytes());
        out[12..14].copy_from_slice(&8u16.to_le_bytes());
        out[14] = 0;
        out[15] = kind;
        out[16..20].copy_from_slice(&value.to_le_bytes());
        out
    };

    let element = |name: u32, attrs: &[[u8; 20]]| -> Vec<u8> {
        let mut ext = Vec::with_capacity(20 + attrs.len() * 20);
        ext.extend_from_slice(&no.to_le_bytes());
        ext.extend_from_slice(&name.to_le_bytes());
        ext.extend_from_slice(&20u16.to_le_bytes());
        ext.extend_from_slice(&20u16.to_le_bytes());
        ext.extend_from_slice(&(attrs.len() as u16).to_le_bytes());
        ext.extend_from_slice(&0u16.to_le_bytes());
        ext.extend_from_slice(&0u16.to_le_bytes());
        ext.extend_from_slice(&0u16.to_le_bytes());
        for attr in attrs {
            ext.extend_from_slice(attr);
        }
        node(axml::RES_XML_START_ELEMENT, &ext)
    };

    let pair = |a: u32, b: u32| -> [u8; 8] {
        let mut out = [0u8; 8];
        out[0..4].copy_from_slice(&a.to_le_bytes());
        out[4..8].copy_from_slice(&b.to_le_bytes());
        out
    };

    let mut res_map = Vec::with_capacity(20);
    res_map.extend_from_slice(&axml::RES_XML_RESOURCE_MAP.to_le_bytes());
    res_map.extend_from_slice(&8u16.to_le_bytes());
    res_map.extend_from_slice(&20u32.to_le_bytes());
    res_map.extend_from_slice(&axml::LABEL_RES_ID.to_le_bytes());
    res_map.extend_from_slice(&axml::DEBUGGABLE_RES_ID.to_le_bytes());
    res_map.extend_from_slice(&0x0101_021Bu32.to_le_bytes()); // versionCode

    let debug_value = if debuggable { 0xFFFF_FFFF } else { 0 };
    let mut body = Vec::new();
    body.extend_from_slice(
        &axml::build_string_pool(&strings, axml::UTF8_FLAG).expect("valid string pool"),
    );
    body.extend_from_slice(&res_map);
    body.extend_from_slice(&node(axml::RES_XML_START_NAMESPACE, &pair(9, 3)));
    body.extend_from_slice(&element(
        4,
        &[
            attribute(3, 2, 0x10, version_code),
            attribute(no, 6, axml::TYPE_STRING, 7),
        ],
    ));
    body.extend_from_slice(&element(
        5,
        &[
            attribute(3, 0, axml::TYPE_STRING, 8),
            attribute(3, 1, axml::TYPE_INT_BOOLEAN, debug_value),
        ],
    ));
    body.extend_from_slice(&node(axml::RES_XML_END_ELEMENT, &pair(no, 5)));
    body.extend_from_slice(&node(axml::RES_XML_END_ELEMENT, &pair(no, 4)));
    body.extend_from_slice(&node(axml::RES_XML_END_NAMESPACE, &pair(9, 3)));

    let mut manifest = Vec::with_capacity(8 + body.len());
    manifest.extend_from_slice(&axml::RES_XML.to_le_bytes());
    manifest.extend_from_slice(&8u16.to_le_bytes());
    manifest.extend_from_slice(&((body.len() + 8) as u32).to_le_bytes());
    manifest.extend_from_slice(&body);
    manifest
}

fn write_stored_zip(dest: &Path, entries: &[(&str, &[u8])]) -> Result<(), PyError> {
    let mut out = BufWriter::new(File::create(dest).map_err(|e| os_err(&e, dest))?);
    let mut central = Vec::new();
    let mut offset = 0u32;
    for &(name, data) in entries {
        let name_bytes = name.as_bytes();
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let crc_sum = crc.sum();
        let size = data.len() as u32;
        let name_len = name_bytes.len() as u16;

        let mut local = Vec::with_capacity(30 + name_bytes.len());
        local.extend_from_slice(&LOCAL_FILE_HEADER.to_le_bytes());
        local.extend_from_slice(&20u16.to_le_bytes()); // version needed
        local.extend_from_slice(&0u16.to_le_bytes()); // flags
        local.extend_from_slice(&0u16.to_le_bytes()); // method: stored
        local.extend_from_slice(&0u16.to_le_bytes()); // mod time
        local.extend_from_slice(&0u16.to_le_bytes()); // mod date
        local.extend_from_slice(&crc_sum.to_le_bytes());
        local.extend_from_slice(&size.to_le_bytes());
        local.extend_from_slice(&size.to_le_bytes());
        local.extend_from_slice(&name_len.to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes()); // extra len
        local.extend_from_slice(name_bytes);
        out.write_all(&local).map_err(|e| os_err(&e, dest))?;
        out.write_all(data).map_err(|e| os_err(&e, dest))?;

        central.extend_from_slice(&CENTRAL_DIR_HEADER.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0u16.to_le_bytes()); // flags
        central.extend_from_slice(&0u16.to_le_bytes()); // method: stored
        central.extend_from_slice(&0u16.to_le_bytes()); // mod time
        central.extend_from_slice(&0u16.to_le_bytes()); // mod date
        central.extend_from_slice(&crc_sum.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attr
        central.extend_from_slice(&0u32.to_le_bytes()); // external attr
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);

        offset += local.len() as u32 + size;
    }
    out.write_all(&central).map_err(|e| os_err(&e, dest))?;

    let count = entries.len() as u16;
    let mut eocd = Vec::with_capacity(22);
    eocd.extend_from_slice(EOCD_SIGNATURE);
    eocd.extend_from_slice(&0u16.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes());
    eocd.extend_from_slice(&count.to_le_bytes());
    eocd.extend_from_slice(&count.to_le_bytes());
    eocd.extend_from_slice(&(central.len() as u32).to_le_bytes());
    eocd.extend_from_slice(&offset.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes());
    out.write_all(&eocd).map_err(|e| os_err(&e, dest))?;
    out.flush().map_err(|e| os_err(&e, dest))?;
    Ok(())
}

/// Deterministic synthetic DER-framed certificate bytes unique per `tag` and distinct from
/// `resources/key/cert.der`.
fn synthetic_alternate_cert(tag: &str) -> Vec<u8> {
    let mut payload = b"hokace-synthetic-cert:".to_vec();
    payload.extend_from_slice(tag.as_bytes());
    payload.extend_from_slice(&Sha256::digest(tag.as_bytes()));
    let mut cert = Vec::with_capacity(2 + payload.len());
    cert.push(0x30); // ASN.1 SEQUENCE
    assert!(payload.len() < 0x80);
    cert.push(payload.len() as u8);
    cert.extend_from_slice(&payload);
    cert
}

/// Build a synthetic APK at `dest` with a valid binary `AndroidManifest.xml`, default
/// `assets/game.dat`, any `extra_entries` (which may override `AndroidManifest.xml` or
/// `assets/game.dat`), and optional v2 RSA signing.
pub fn build_synthetic_apk(
    dest: &Path,
    package_name: &str,
    version_code: u32,
    debuggable: bool,
    signing_mode: SigningMode<'_>,
    resources_dir: &Path,
    extra_entries: &[(&str, &[u8])],
) -> Result<(), PyError> {
    let manifest = build_manifest(package_name, version_code, debuggable);
    let has_manifest = extra_entries
        .iter()
        .any(|(name, _)| *name == "AndroidManifest.xml");
    let has_game_dat = extra_entries
        .iter()
        .any(|(name, _)| *name == "assets/game.dat");

    let mut entries: Vec<(&str, &[u8])> = Vec::with_capacity(extra_entries.len() + 2);
    if !has_manifest {
        entries.push(("AndroidManifest.xml", &manifest));
    }
    if !has_game_dat {
        entries.push(("assets/game.dat", DEFAULT_GAME_DATA));
    }
    entries.extend_from_slice(extra_entries);

    match signing_mode {
        SigningMode::Unsigned => write_stored_zip(dest, &entries),
        SigningMode::Patcher => {
            let unsigned = dest.with_extension("unsigned");
            write_stored_zip(&unsigned, &entries)?;
            let key_path = resources_dir.join("key/key.pk8");
            let cert_path = resources_dir.join("key/cert.der");
            let key = fs::read(&key_path).map_err(|e| os_err(&e, &key_path))?;
            let cert = fs::read(&cert_path).map_err(|e| os_err(&e, &cert_path))?;
            let result = apk_tools::sign_v2(&unsigned, dest, &key, &cert);
            let _ = fs::remove_file(&unsigned);
            result
        }
        SigningMode::Alternate(tag) => {
            let unsigned = dest.with_extension("unsigned");
            write_stored_zip(&unsigned, &entries)?;
            let key_path = resources_dir.join("key/key.pk8");
            let key_der = fs::read(&key_path).map_err(|e| os_err(&e, &key_path))?;
            let key = SigningKeyPair::new(&key_der)?;
            let cert_der = synthetic_alternate_cert(tag);
            let result = apk_tools::sign_v2_with(
                &unsigned,
                dest,
                &cert_der,
                key.public_key_der(),
                &mut |data| Ok(key.sign(data)),
            );
            let _ = fs::remove_file(&unsigned);
            result
        }
    }
}

/// Populate `inputs_dir` with `{source,normal,access,foreign}.apk` for `check_windows_recovery`.
pub fn build_recovery_fixtures(inputs_dir: &Path, resources_dir: &Path) -> Result<(), PyError> {
    fs::create_dir_all(inputs_dir).map_err(|e| os_err(&e, inputs_dir))?;
    for (name, debuggable, mode) in [
        ("source", false, SigningMode::Alternate("official-source")),
        ("normal", false, SigningMode::Patcher),
        ("access", true, SigningMode::Patcher),
        ("foreign", false, SigningMode::Alternate("foreign-source")),
    ] {
        build_synthetic_apk(
            &inputs_dir.join(format!("{name}.apk")),
            PACKAGE,
            1,
            debuggable,
            mode,
            resources_dir,
            &[],
        )?;
    }
    Ok(())
}

/// Populate `inputs_dir` with `{local,official,named,no-label}.apk` for `check_windows_signing`.
pub fn build_signing_fixtures(inputs_dir: &Path, resources_dir: &Path) -> Result<(), PyError> {
    fs::create_dir_all(inputs_dir).map_err(|e| os_err(&e, inputs_dir))?;
    build_synthetic_apk(
        &inputs_dir.join("local.apk"),
        PACKAGE,
        1,
        false,
        SigningMode::Patcher,
        resources_dir,
        &[],
    )?;
    build_synthetic_apk(
        &inputs_dir.join("official.apk"),
        PACKAGE,
        1,
        false,
        SigningMode::Alternate("official-source"),
        resources_dir,
        &[],
    )?;

    let base_manifest = build_manifest(PACKAGE, 1, false);
    let named_manifest = axml::set_label(&base_manifest, APP_NAME)
        .map_err(|e| PyError::new(e.class, e.message))?;
    build_synthetic_apk(
        &inputs_dir.join("named.apk"),
        PACKAGE,
        1,
        false,
        SigningMode::Patcher,
        resources_dir,
        &[("AndroidManifest.xml", &named_manifest)],
    )?;

    // A valid manifest with no label resource ID lets Rust exercise the real rename refusal.
    let label_id = axml::LABEL_RES_ID.to_le_bytes();
    let matches: Vec<usize> = base_manifest
        .windows(4)
        .enumerate()
        .filter_map(|(i, w)| (w == label_id).then_some(i))
        .collect();
    assert_eq!(matches.len(), 1, "expected unique label resource ID");
    let mut no_label_manifest = base_manifest;
    no_label_manifest[matches[0]..matches[0] + 4].copy_from_slice(&0x0101_0000u32.to_le_bytes());
    build_synthetic_apk(
        &inputs_dir.join("no-label.apk"),
        PACKAGE,
        1,
        false,
        SigningMode::Alternate("official-no-label"),
        resources_dir,
        &[("AndroidManifest.xml", &no_label_manifest)],
    )?;
    Ok(())
}

/// Populate `inputs_dir` with `{normal,access,official}.apk`, synthetic `{pristine,en,id}` file
/// trees, `summary.json`, and `producer.json` for `check_windows_controls` and
/// `check_windows_checkpoints`.
pub fn build_checkpoint_fixtures(
    inputs_dir: &Path,
    resources_dir: &Path,
    vectors_path: &Path,
) -> Result<(), PyError> {
    fs::create_dir_all(inputs_dir).map_err(|e| os_err(&e, inputs_dir))?;
    for (name, debuggable, mode) in [
        ("normal", false, SigningMode::Patcher),
        ("access", true, SigningMode::Patcher),
        ("official", false, SigningMode::Alternate("official-source")),
    ] {
        build_synthetic_apk(
            &inputs_dir.join(format!("{name}.apk")),
            PACKAGE,
            1,
            debuggable,
            mode,
            resources_dir,
            &[],
        )?;
    }

    let pristine_1_0: Vec<u8> = (0u8..=255).cycle().take(256 * 512).collect();
    let pristine_1_db: Vec<u8> = b"index".repeat(400);
    let pristine_15_0: Vec<u8> = b"texture".repeat(900);

    let mut english_1_0 = b"EN".repeat(100);
    english_1_0.extend_from_slice(&pristine_1_0[200..]);
    english_1_0.extend_from_slice(b"added");
    let mut english_15_0 = pristine_15_0.clone();
    english_15_0.extend_from_slice(b"x");

    let mut indonesian_1_0 = b"ID".repeat(300);
    indonesian_1_0.extend_from_slice(&pristine_1_0[600..]);

    let write_tree = |folder: &Path, files: &[(&str, &[u8])]| -> Result<(), PyError> {
        for &(rel, bytes) in files {
            let path = folder.join(rel);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(|e| os_err(&e, parent))?;
            }
            fs::write(&path, bytes).map_err(|e| os_err(&e, &path))?;
        }
        Ok(())
    };

    write_tree(
        &inputs_dir.join("pristine"),
        &[
            ("1/1_0.db", &pristine_1_0),
            ("1/1.db", &pristine_1_db),
            ("15/15_0.db", &pristine_15_0),
            ("1/1.info", br#"{"version":"synthetic"}"#),
        ],
    )?;
    write_tree(
        &inputs_dir.join("en"),
        &[("1/1_0.db", &english_1_0), ("15/15_0.db", &english_15_0)],
    )?;
    write_tree(&inputs_dir.join("id"), &[("1/1_0.db", &indonesian_1_0)])?;

    let summary = serde_json::json!({
        "counts": {"tables": 2},
        "text_skipped": [],
        "language": "en",
        "packages": [{
            "package_id": "1",
            "mode": "full",
            "stage_report": {"replacement_count": 2},
        }],
    });
    let summary_path = inputs_dir.join("summary.json");
    fs::write(&summary_path, serde_json::to_vec(&summary).unwrap())
        .map_err(|e| os_err(&e, &summary_path))?;

    let vectors = hokace_core::run_artifacts::read_record(vectors_path)?;
    let producer = &vectors["receipt"]["identity"]["producer"];
    let producer_path = inputs_dir.join("producer.json");
    fs::write(&producer_path, serde_json::to_vec(producer).unwrap())
        .map_err(|e| os_err(&e, &producer_path))?;

    Ok(())
}
