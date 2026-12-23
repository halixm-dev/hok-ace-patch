//! Capture and compare offline staging controls without building or changing the inputs.

use std::collections::BTreeSet;
use std::error::Error;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hokace_core::{pristine_delta, pyos};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const SUMMARY: &str = "device_patch_summary.json";
const NORMALIZATIONS: [&str; 2] = [
    "packages[*].source_package: builtin-relative",
    "packages[*].source_package: added-from-apk prime-relative",
];
const USAGE: &str = "Usage: compare_continuation_controls capture --staged <out> --pristine <builtin> --apk <apk> --report <file>\n       compare_continuation_controls compare <baseline> <changed>\n       compare_continuation_controls self-check";
const ARGUMENT_ERRORS: [&str; 4] = [
    USAGE,
    "Unsupported control schema",
    "Report must be outside both input directories",
    "Report must not replace the APK input",
];

fn read(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn identity(path: &Path, size: u64) -> Result<Value> {
    Ok(json!({"size": size, "sha256": pyos::sha256_file(path)?}))
}

fn linked(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.is_symlink()
    }
}

fn manifest_walk(root: &Path, directory: &Path, files: &mut Map<String, Value>) -> Result<()> {
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        let metadata = fs::symlink_metadata(&path)?;
        if linked(&metadata) {
            return Err(format!("linked input: {}", path.display()).into());
        }
        if metadata.is_dir() {
            manifest_walk(root, &path, files)?;
        } else if metadata.is_file() {
            let key = path
                .strip_prefix(root)?
                .components()
                .map(|part| part.as_os_str().to_str().ok_or("filename is not Unicode"))
                .collect::<std::result::Result<Vec<_>, _>>()?
                .join("/");
            files.insert(key, identity(&path, metadata.len())?);
        }
    }
    Ok(())
}

fn manifest(root: &Path) -> Result<Map<String, Value>> {
    let mut files = Map::new();
    manifest_walk(root, root, &mut files)?;
    Ok(files)
}

fn normalize_summary(mut value: Value) -> Result<Value> {
    const BUILTIN: &str = "/WXQ_Data/Package/builtin/";
    let summary = value
        .as_object_mut()
        .ok_or("Expected a staging summary object")?;
    let Some(packages) = summary.get_mut("packages") else {
        return Ok(value);
    };
    for package in packages
        .as_array_mut()
        .ok_or("Expected a list of summary packages")?
    {
        let package = package
            .as_object_mut()
            .ok_or("Expected a summary package object")?;
        let Some(path) = package.get("source_package") else {
            continue;
        };
        let path = path
            .as_str()
            .ok_or("Expected a summary source path")?
            .replace('\\', "/");
        let source = if let Some((_, relative)) = path.rsplit_once(BUILTIN) {
            if relative.is_empty() || relative.contains('/') || matches!(relative, "." | "..") {
                return Err(format!("unrecognized package path: {path}").into());
            }
            format!("<builtin>/{relative}")
        } else if package
            .get("mode")
            .is_some_and(|mode| mode == "added-from-apk")
        {
            let id = package
                .get("package_id")
                .map_or_else(|| "None".to_owned(), pyos::py_str);
            let mut parts = path.rsplitn(3, '/');
            if parts.next() != Some(id.as_str()) || parts.next() != Some("prime") {
                return Err(format!("unrecognized prime source path: {path}").into());
            }
            format!("<work>/prime/{id}")
        } else {
            return Err(format!("unrecognized summary source path: {path}").into());
        };
        package.insert("source_package".into(), Value::String(source));
    }
    Ok(value)
}

fn digest(data: &[u8]) -> String {
    let mut text = String::with_capacity(64);
    for byte in Sha256::digest(data) {
        use std::fmt::Write as _;
        write!(text, "{byte:02x}").expect("writing to String cannot fail");
    }
    text
}

fn delta_report(delta: &pristine_delta::Delta) -> Value {
    let files: Vec<Value> = delta
        .files
        .iter()
        .map(|file| {
            let ranges: Vec<Value> = file.ranges.iter().map(|(offset, data)| {
            json!({"offset": offset, "size": data.len(), "sha256": digest(data)})
        }).collect();
            json!({"path": file.path, "pristine_size": file.pristine_size,
            "pristine_sha256": file.pristine_sha256, "staged_size": file.staged_size,
            "staged_sha256": file.staged_sha256, "ranges": ranges})
        })
        .collect();
    let assets = delta.assets.as_ref().map(|packages| {
        packages
            .iter()
            .map(|(package, assets)| {
                let kept: Map<String, Value> = assets
                    .iter()
                    .map(|(name, (before, after))| (name.clone(), json!([before, after])))
                    .collect();
                (package.clone(), Value::Object(kept))
            })
            .collect::<Map<String, Value>>()
    });
    let bodies: Map<String, Value> = delta
        .bodies
        .iter()
        .flatten()
        .map(|(package, assets)| {
            let kept: Map<String, Value> = assets
                .iter()
                .map(|(name, body)| {
                    let chunks: Vec<Value> = body.chunks.iter().map(|(size, data)| {
                json!({"raw_size": size, "stored_size": data.len(), "sha256": digest(data)})
            }).collect();
                    (
                        name.clone(),
                        json!({"head_size": body.head_size, "record_size": body.record.len(),
                "record_sha256": digest(&body.record), "chunks": chunks}),
                    )
                })
                .collect();
            (package.clone(), Value::Object(kept))
        })
        .collect();
    json!({"files": files, "assets": assets, "bodies": bodies,
        "encoded_sha256": digest(&pristine_delta::encode(delta)),
        "range_bytes": delta.range_bytes(), "kept_body_bytes": delta.kept_body_bytes()})
}

fn contained(path: &Path, root: &Path) -> bool {
    if cfg!(windows) {
        path.components().count() >= root.components().count()
            && path
                .components()
                .zip(root.components())
                .all(|(path, root)| path.as_os_str().eq_ignore_ascii_case(root.as_os_str()))
    } else {
        path.starts_with(root)
    }
}

fn capture(staged: &Path, pristine: &Path, apk: &Path, report: &Path) -> Result<ExitCode> {
    let report = pyos::resolve(report);
    if [pristine, staged]
        .iter()
        .any(|root| contained(&report, &pyos::resolve(root)))
    {
        return Err("Report must be outside both input directories".into());
    }
    let resolved_apk = pyos::resolve(apk);
    if contained(&report, &resolved_apk) && contained(&resolved_apk, &report) {
        return Err("Report must not replace the APK input".into());
    }
    let source = manifest(pristine)?;
    let mut output = manifest(staged)?;
    let summary = normalize_summary(read(&staged.join(SUMMARY))?)?;
    output.shift_remove(SUMMARY);
    let delta = pristine_delta::make(pristine, staged, None, true)?;
    let count = output.len();
    let result = json!({"schema": 1, "normalizations": NORMALIZATIONS, "pristine": source,
        "apk": identity(apk, fs::metadata(apk)?.len())?, "output": output,
        "summary": summary, "delta": delta_report(&delta)});
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(report)?;
    file.write_all(&pyos::text_bytes(&pyos::dumps(
        &result,
        pyos::Layout::Indent2Sorted,
    )))?;
    println!("Captured {count} output files; no parity verdict");
    Ok(ExitCode::SUCCESS)
}

fn compare(baseline: &Path, changed: &Path) -> Result<ExitCode> {
    let a = read(baseline)?;
    let b = read(changed)?;
    let schema_one = |value: &Value| value == &Value::Bool(true) || value.as_f64() == Some(1.0);
    if !schema_one(&a["schema"]) || !schema_one(&b["schema"]) {
        return Err("Unsupported control schema".into());
    }
    let keys: BTreeSet<_> = [a.as_object(), b.as_object()]
        .into_iter()
        .flatten()
        .flat_map(|section| section.keys())
        .filter(|key| !matches!(key.as_str(), "normalizations" | "schema"))
        .collect();
    let differing: Vec<_> = keys
        .into_iter()
        .filter(|key| a[*key] != b[*key])
        .map(String::as_str)
        .collect();
    if differing.is_empty() {
        println!("PASS identical input, output, normalized summary and pristine delta controls");
        Ok(ExitCode::SUCCESS)
    } else {
        println!("FAIL differing sections: {}", differing.join(", "));
        Ok(ExitCode::FAILURE)
    }
}

fn self_check() -> Result<ExitCode> {
    const WORK: &str = r"D:\scratch\run\work";
    const GAME: &str = r"D:\scratch\game\WXQ_Data\Package\builtin";

    let normalized = normalize_summary(json!({
        "packages": [
            {"package_id": "15", "mode": "rebuilt", "source_package": format!(r"{GAME}\15")},
            {"package_id": "21", "mode": "added-from-apk", "source_package": format!(r"{WORK}\prime\21")},
            {"package_id": "10", "mode": "added-from-apk", "source_package": "/tmp/work/prime/10"},
        ]
    }))?;
    let got: Vec<&str> = normalized["packages"]
        .as_array()
        .ok_or("expected packages array")?
        .iter()
        .map(|p| p["source_package"].as_str().unwrap_or_default())
        .collect();
    if got != ["<builtin>/15", "<work>/prime/21", "<work>/prime/10"] {
        return Err(format!("unexpected normalized sources: {got:?}").into());
    }

    let untouched = json!({"packages": [{"package_id": "1"}]});
    if normalize_summary(untouched.clone())? != untouched {
        return Err("package without source_package was modified".into());
    }

    for bad in [
        json!({"package_id": "21", "mode": "added-from-apk", "source_package": format!(r"{WORK}\prime\10")}),
        json!({"package_id": "21", "mode": "added-from-apk", "source_package": format!(r"{WORK}\other\21")}),
        json!({"package_id": "21", "mode": "rebuilt", "source_package": format!(r"{WORK}\prime\21")}),
        json!({"package_id": "15", "mode": "rebuilt", "source_package": format!(r"{GAME}\15\nested")}),
        json!({"package_id": "15", "mode": "rebuilt", "source_package": format!(r"{GAME}\")}),
    ] {
        if normalize_summary(json!({"packages": [bad]})).is_ok() {
            return Err(format!("accepted invalid package: {bad}").into());
        }
    }

    struct TempDir(PathBuf);
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let dir = TempDir(
        std::env::temp_dir().join(format!(
            "hokace-continuation-controls-{}",
            pyos::random_hex()
        )),
    );
    fs::create_dir_all(&dir.0)?;
    let report = json!({"schema": 1, "normalizations": NORMALIZATIONS, "output": {"a": 1}});
    let older = json!({"schema": 1, "normalizations": [NORMALIZATIONS[0]], "output": {"a": 1}});
    let differing = json!({"schema": 1, "normalizations": NORMALIZATIONS, "output": {"a": 2}});

    let a_path = dir.0.join("a.json");
    let b_path = dir.0.join("b.json");
    let c_path = dir.0.join("c.json");
    fs::write(&a_path, serde_json::to_vec(&older)?)?;
    fs::write(&b_path, serde_json::to_vec(&report)?)?;
    fs::write(&c_path, serde_json::to_vec(&differing)?)?;

    if compare(&a_path, &b_path)? != ExitCode::SUCCESS {
        return Err("an older capture's normalization list failed the compare".into());
    }
    if compare(&b_path, &c_path)? != ExitCode::FAILURE {
        return Err("differing output passed".into());
    }

    println!("PASS continuation-control normalization and compare gates");
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continuation_control_self_check_passes() {
        assert_eq!(self_check().expect("self_check"), ExitCode::SUCCESS);
    }
}

fn run() -> Result<ExitCode> {
    let mut args = std::env::args_os().skip(1);
    match args.next().as_deref().and_then(|arg| arg.to_str()) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        Some("compare") => {
            let paths: Vec<_> = args.map(PathBuf::from).collect();
            if let [baseline, changed] = paths.as_slice() {
                compare(baseline, changed)
            } else {
                Err(USAGE.into())
            }
        }
        Some("capture") => {
            let [mut staged, mut pristine, mut apk, mut report] = [None, None, None, None];
            while let Some(flag) = args.next() {
                let path = args.next().ok_or(USAGE)?;
                let slot = match flag.to_str() {
                    Some("--staged") => &mut staged,
                    Some("--pristine") => &mut pristine,
                    Some("--apk") => &mut apk,
                    Some("--report") => &mut report,
                    _ => return Err(USAGE.into()),
                };
                *slot = Some(path);
            }
            capture(
                Path::new(&staged.ok_or(USAGE)?),
                Path::new(&pristine.ok_or(USAGE)?),
                Path::new(&apk.ok_or(USAGE)?),
                Path::new(&report.ok_or(USAGE)?),
            )
        }
        Some("self-check" | "--self-check") => self_check(),
        _ => Err(USAGE.into()),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("compare_continuation_controls: {error}");
            if ARGUMENT_ERRORS.contains(&error.to_string().as_str()) {
                ExitCode::from(2)
            } else {
                ExitCode::FAILURE
            }
        }
    }
}
