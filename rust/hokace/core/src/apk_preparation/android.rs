//! Prepare app-private normal and access APKs with the platform's stable-key RSA signer.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use serde_json::{Map, Value, json};

use super::{APP_NAME, MANIFEST, apk_manifest, axml_error};
use crate::run_artifacts::{replace_file, sync_directory, sync_file};
use crate::{apk_tools, axml, pyos, scan::PyError};

pub trait Signer {
    fn certificate_der(&mut self) -> Result<Vec<u8>, PyError>;
    fn public_key_der(&mut self) -> Result<Vec<u8>, PyError>;
    fn sign(&mut self, data: &[u8]) -> Result<Vec<u8>, PyError>;
}

fn refusal(message: impl Into<String>) -> PyError {
    PyError::new("PatchError", message)
}

fn identity(path: &Path) -> Result<Value, PyError> {
    Ok(json!({"bytes": pyos::size(path)?, "sha256": pyos::sha256_file(path)?}))
}

/// Publish a freshly signed APK only after flushing its contents.
pub fn sign(source: &Path, target: &Path, signer: &mut dyn Signer) -> Result<Value, PyError> {
    let (source, target) = (pyos::resolve(source), pyos::resolve(target));
    if !pyos::is_file(&source)? || pyos::exists(&target)? || pyos::same_path(&source, &target) {
        return Err(refusal(
            "Signing requires an existing APK and a fresh output path",
        ));
    }
    let parent = target.parent().unwrap_or(Path::new("."));
    pyos::mkdir(parent, true)?;
    let mut name = target
        .file_name()
        .ok_or_else(|| refusal("Signing requires an existing APK and a fresh output path"))?
        .to_os_string();
    name.push(".partial");
    let partial = target.with_file_name(name);
    let result = (|| {
        let cert = signer.certificate_der()?;
        let key = signer.public_key_der()?;
        apk_tools::sign_v2_with(&source, &partial, &cert, &key, &mut |data| {
            signer.sign(data)
        })?;
        let identity = identity(&partial)?;
        sync_file(&partial)?;
        replace_file(&partial, &target)?;
        sync_directory(parent)?;
        Ok(identity)
    })();
    match pyos::unlink(&partial) {
        Ok(()) => (),
        Err(error) if error.class == "FileNotFoundError" => (),
        Err(error) => return Err(error),
    }
    result
}

/// Prepare both APK roles. Roll back the owned directory on any preparation failure.
pub fn prepare(
    engine: &Path,
    source: &Path,
    destination: &Path,
    signer: &mut dyn Signer,
) -> Result<Value, PyError> {
    let (source, destination) = (pyos::resolve(source), pyos::resolve(destination));
    let (source, destination) = (source.as_path(), destination.as_path());
    if pyos::exists(destination)? {
        return Err(refusal(
            "APK preparation requires a fresh private directory",
        ));
    }
    let manifest = apk_manifest(source)?;
    if axml::is_debuggable(&manifest).map_err(axml_error)? {
        return Err(refusal(
            "An access APK cannot become normal recovery material",
        ));
    }
    let (normal, warning) = match axml::set_label(&manifest, APP_NAME) {
        Ok(normal) => (normal, Value::Null),
        Err(error) => (manifest.clone(), json!(error.message)),
    };
    if let Some(parent) = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
    {
        pyos::mkdir(parent, true)?;
    }
    fs::create_dir(destination)
        .map_err(|error| pyos::os_error(&error, pyos::Call::Win, &[destination]))?;
    let result = prepare_owned(
        engine,
        source,
        destination,
        signer,
        &manifest,
        normal,
        warning,
    );
    if result.is_err() {
        pyos::rmtree(destination)?;
    }
    result
}

fn prepare_owned(
    engine: &Path,
    source: &Path,
    destination: &Path,
    signer: &mut dyn Signer,
    original: &[u8],
    normal: Vec<u8>,
    warning: Value,
) -> Result<Value, PyError> {
    let mut results = Map::new();
    let normal_path = destination.join("normal.apk");
    let access = axml::patch(&normal, true).map_err(axml_error)?;
    let unsigned = destination.join("unsigned.apk");
    for (role, input, target, manifest) in [
        ("normal", source, normal_path.clone(), normal),
        (
            "access",
            normal_path.as_path(),
            destination.join("access.apk"),
            access,
        ),
    ] {
        let already_normal = role == "normal" && manifest == original && {
            let path = engine.join("key/cert.der");
            let cert = fs::read(&path)
                .map_err(|error| pyos::os_error(&error, pyos::Call::Crt, &[&path]))?;
            apk_tools::signed_with(source, &cert)?
        };
        let apk = if already_normal {
            fs::copy(source, &target).map_err(|error| PyError::os(&error, &target))?;
            let apk = identity(&target)?;
            sync_file(&target)?;
            sync_directory(destination)?;
            apk
        } else {
            apk_tools::rewrite_apk(
                input,
                &unsigned,
                &HashMap::from([(MANIFEST.into(), manifest.clone())]),
                &mut |_, _| {},
            )?;
            let apk = sign(&unsigned, &target, signer)?;
            pyos::unlink(&unsigned)?;
            if apk_manifest(&target)? != manifest {
                return Err(refusal(format!(
                    "The {role} APK does not carry the manifest written into it"
                )));
            }
            if role == "access" && !axml::is_debuggable(&manifest).map_err(axml_error)? {
                return Err(refusal(
                    "The access manifest does not turn android:debuggable on",
                ));
            }
            apk
        };
        results.insert(role.into(), apk);
    }
    results.insert("label_warning".into(), warning);
    Ok(Value::Object(results))
}
