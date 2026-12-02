//! Build from a private Android scratch session and audit the staged files.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::time::Instant;

use serde_json::{Map, Value, json};

use crate::build_device_patch::{Options, build_patch};
use crate::catalog_supplement::Supplement;
use crate::pristine_delta;
use crate::pyos::{self, Layout};
use crate::scan::PyError;
use crate::unity_package_installer::RuntimeStager;

fn refuse(message: impl Into<String>) -> PyError {
    PyError::new("PatchError", message)
}

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, PyError> {
    value.get(name).ok_or_else(|| PyError::key(name))
}

fn verify_sources(
    session: &Path,
    game: &Path,
    apk: &Path,
    trusted: Option<&Path>,
) -> Result<(), PyError> {
    let control = pyos::read_json(&session.join("control.json"), false)?;
    let builtin = game.join("WXQ_Data/Package/builtin");
    let files = field(&control, "verified_source_files")?;
    let files = files.as_object().ok_or_else(|| {
        PyError::new(
            "AttributeError",
            format!(
                "'{}' object has no attribute 'items'",
                pyos::type_name(files)
            ),
        )
    })?;
    for (name, expected) in files {
        let name_path = Path::new(name);
        if name_path.components().any(|part| {
            matches!(
                part,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        }) {
            return Err(refuse("Invalid control input path"));
        }
        let path = pyos::resolve(&builtin.join(name_path));
        if trusted.is_some_and(|root| path.starts_with(root)) {
            continue;
        }
        if !path.starts_with(session) {
            return Err(refuse("Invalid control input path"));
        }
        if pyos::sha256_file(&path)?.as_str() != expected {
            return Err(refuse(format!(
                "Scratch source differs from desktop control: {name}"
            )));
        }
    }
    if trusted.is_none()
        && pyos::sha256_file(apk)?.as_str() != field(field(&control, "apk")?, "sha256")?
    {
        return Err(refuse("Scratch APK differs from desktop control"));
    }
    Ok(())
}

fn entries(directory: &Path) -> Result<Vec<PathBuf>, PyError> {
    fs::read_dir(directory)
        .and_then(|entries| {
            entries
                .map(|entry| entry.map(|item| item.path()))
                .collect::<io::Result<Vec<_>>>()
        })
        .map_err(|error| PyError::os(&error, directory))
}

fn name(path: &Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
}

fn staged_hashes(output: &Path, summary: &Value) -> Result<Value, PyError> {
    let packages = field(summary, "packages")?
        .as_array()
        .ok_or_else(|| PyError::value("Invalid package report"))?;
    let reported = packages
        .iter()
        .map(|item| field(item, "package_id").map(pyos::py_str))
        .collect::<Result<BTreeSet<_>, _>>()?;
    let mut staged = BTreeSet::new();
    for path in entries(output)? {
        let name = name(&path);
        if !name.is_empty()
            && name.bytes().all(|byte| byte.is_ascii_digit())
            && pyos::is_dir(&path)?
        {
            staged.insert(name.to_owned());
        }
    }
    if staged != reported {
        return Err(refuse(
            "Staged package directories do not match the build summary",
        ));
    }
    if pyos::truthy(field(summary, "cycle_assets")?) {
        return Err(refuse("Android scratch builds cannot enable cycle assets"));
    }
    let mut hashes = Map::new();
    for package in staged {
        let mut files = entries(&output.join(&package))?;
        if cfg!(windows) {
            files.sort_by_key(|path| name(path).to_lowercase());
        } else {
            files.sort();
        }
        for path in files {
            if pyos::is_file(&path)? {
                hashes.insert(
                    format!("{package}/{}", name(&path)),
                    json!(pyos::sha256_file(&path)?),
                );
            }
        }
    }
    Ok(Value::Object(hashes))
}

/// Validate and retain the pending delta of a checkpoint built without kept records.
pub fn fresh_checkpoint_delta(
    session: &Path,
    summary: &Value,
    language: &str,
) -> Result<(), PyError> {
    if let Some(reason) = pristine_delta::text_not_pristine(summary)? {
        return Err(refuse(format!(
            "Checkpoint source is not pristine: {reason}"
        )));
    }
    let delta = pristine_delta::make(
        &session.join("game/WXQ_Data/Package/builtin"),
        &session.join("out"),
        Some(json!({"patcher": "android", "language": language})),
        true,
    )?;
    pristine_delta::write(&delta, &session.join("pristine-delta.bin"))
}

/// Stage one verified scratch input with the Rust mobile pipeline.
pub fn build(
    session: &Path,
    catalog: &Path,
    supplement: &Path,
    trusted: Option<&Path>,
) -> Result<Value, PyError> {
    let game = session.join("game");
    let apk = session.join("normal.apk");
    if !pyos::is_dir(&game)? || !pyos::is_file(&apk)? {
        return Err(refuse(
            "Scratch session requires game/ and a verified matching normal.apk",
        ));
    }
    verify_sources(session, &game, &apk, trusted)?;
    let work = session.join("work");
    let output = session.join("out");
    if pyos::exists(&work)? || pyos::exists(&output)? {
        return Err(refuse("Use a new scratch session: work/out already exists"));
    }
    let started = Instant::now();
    let path = session.join("build.log");
    let mut log = File::create(&path).map_err(|error| PyError::os(&error, &path))?;
    let supplement = Supplement::load(supplement).map_err(PyError::value)?;
    let options = Options {
        apk: Some(apk),
        ..Options::default()
    };
    let mut log_error = None;
    let built = build_patch(
        &game,
        catalog,
        &work,
        &output,
        &options,
        &supplement,
        &mut RuntimeStager,
        &mut |line| {
            if log_error.is_none() {
                log_error = log
                    .write_all(&pyos::text_bytes(&format!("{line}\n")))
                    .and_then(|()| log.flush())
                    .err();
            }
        },
    );
    if let Some(error) = log_error {
        return Err(PyError::os(&error, &path));
    }
    let summary = built?.summary;
    let hashes = staged_hashes(&output, &summary)?;
    pyos::write_text(
        &session.join("staged-hashes.json"),
        &pyos::dumps(&hashes, Layout::Indent2),
    )?;
    let metrics = json!({"elapsed_seconds": started.elapsed().as_secs_f64()});
    pyos::write_text(
        &session.join("metrics.json"),
        &pyos::dumps(&metrics, Layout::Inline),
    )?;
    Ok(summary)
}
