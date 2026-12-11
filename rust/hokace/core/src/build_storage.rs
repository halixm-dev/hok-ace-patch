//! Byte accounting for the Android offline build.

use std::{
    collections::HashSet,
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

use indexmap::IndexMap;
use serde_json::{Value, json};

use crate::{
    catalog::load_catalog,
    extra_text::TABLES,
    hand_card_titles, languages,
    mobile_graphics::DEVICE_REVISIONS,
    package_rebuild::{PRIME_PREFIX, extract_prime},
    pyos,
    pyzip::ZipFile,
    scan::{Package, PyError},
};

pub const MAX_BYTES: u64 = 8 * 1024 * 1024 * 1024;

pub type PrimeFiles = IndexMap<String, IndexMap<String, u64>>;

/// Estimate the copy of the pristine files used as build input.
pub fn pristine_copy_bytes(
    delta: Option<&crate::pristine_delta::Delta>,
    manifest: Option<&Value>,
) -> Result<i128, PyError> {
    let Some(delta) = delta else { return Ok(0) };
    let mut total: i128 = delta
        .files
        .iter()
        .map(|entry| i128::from(entry.pristine_size))
        .sum();
    for (package, kept) in delta.bodies.iter().flatten() {
        if kept.is_empty() {
            continue;
        }
        let entries = delta
            .files
            .iter()
            .filter(|entry| entry.path.split('/').next() == Some(package));
        if let Some(manifest) = manifest {
            let files = manifest
                .get("files")
                .ok_or_else(|| PyError::key("files"))?
                .as_object()
                .ok_or_else(|| PyError::value("Invalid build source files"))?;
            if entries.clone().all(|entry| {
                let hash = files
                    .get(&format!("packages/{}", entry.path))
                    .and_then(|identity| identity["sha256"].as_str());
                hash == Some(entry.staged_sha256.as_str())
                    || hash == entry.pristine_sha256.as_deref()
            }) {
                continue;
            }
            let prefix = format!("packages/{package}/");
            for (_, identity) in files.iter().filter(|(name, _)| name.starts_with(&prefix)) {
                let bytes = identity.get("bytes").ok_or_else(|| PyError::key("bytes"))?;
                total += bytes
                    .as_u64()
                    .map(i128::from)
                    .or_else(|| bytes.as_i64().map(i128::from))
                    .ok_or_else(|| PyError::value("Invalid build source size"))?;
            }
            total -= entries
                .map(|entry| i128::from(entry.pristine_size))
                .sum::<i128>();
        } else {
            total += entries
                .map(|entry| i128::from(entry.staged_size.max(entry.pristine_size)))
                .sum::<i128>();
        }
        let chunks: usize = kept.values().map(|body| body.chunks.len()).sum();
        total += i128::from(delta.package_body_bytes(package)) + 64 * chunks as i128 + 0x4000;
    }
    Ok(total)
}

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Estimate the bytes needed in addition to the existing game snapshot.
pub fn estimate(
    packages: &Path,
    catalog: &Path,
    apk: &Path,
    manifest: &Value,
    scratch: Option<&Path>,
    pristine_copy_bytes: &Value,
) -> Result<Value, PyError> {
    let valid_size = |value: &Value| value.as_u64().filter(|&size| size <= MAX_BYTES);
    let pristine_copy_bytes = valid_size(pristine_copy_bytes)
        .ok_or_else(|| PyError::value("Invalid pristine copy size"))?;
    let files = manifest
        .get("files")
        .ok_or_else(|| PyError::key("files"))?
        .as_object()
        .ok_or_else(|| PyError::value("Invalid build source files"))?;
    let mut sizes = IndexMap::<String, u64>::new();
    let mut package_bytes = 0;
    for (name, identity) in files {
        let Some(relative) = name.strip_prefix("packages/") else {
            continue;
        };
        let size = valid_size(identity.get("bytes").ok_or_else(|| PyError::key("bytes"))?)
            .ok_or_else(|| PyError::value("Invalid build source size"))?;
        package_bytes += size;
        if package_bytes > MAX_BYTES {
            return Err(PyError::value("Build source exceeds snapshot budget"));
        }
        let package = relative.split('/').next().unwrap_or_default();
        *sizes.entry(package.to_owned()).or_default() += size;
    }
    if package_bytes == 0 {
        return Err(PyError::value("Build source exceeds snapshot budget"));
    }

    let loaded = load_catalog(catalog).map_err(|error| PyError::new(error.class, error.message))?;
    let mut tables = loaded.known;
    tables.extend(
        TABLES
            .safe_assets
            .iter()
            .chain(&TABLES.script_assets)
            .copied()
            .map(i128::from),
    );
    let mut wanted = tables.clone();
    wanted.extend(loaded.graphics.keys().copied());
    wanted.extend(DEVICE_REVISIONS.iter().map(|&(alias, _)| i128::from(alias)));

    let mut device = IndexMap::new();
    let mut staged = HashSet::new();
    let mut source_payload_bytes = 0u64;
    for directory in fs::read_dir(packages).map_err(|error| PyError::os(&error, packages))? {
        let directory = directory
            .map_err(|error| PyError::os(&error, packages))?
            .path();
        let name = directory
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        if !directory.is_dir() || name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_digit())
        {
            continue;
        }
        let package = Package::open(&directory)?;
        let mut index = fs::File::open(&package.index_path)
            .map_err(|error| PyError::os(&error, &package.index_path))?;
        let mut keys = HashSet::new();
        for (&key, entry) in &package.entries {
            keys.insert(key);
            if tables.contains(&i128::from(key)) {
                index
                    .seek(SeekFrom::Start(entry.entry_offset + 44))
                    .map_err(|error| PyError::os(&error, &package.index_path))?;
                let mut length = [0; 4];
                index.read_exact(&mut length).map_err(|error| {
                    if error.kind() == std::io::ErrorKind::UnexpectedEof {
                        PyError::value("Truncated build input descriptor")
                    } else {
                        PyError::os(&error, &package.index_path)
                    }
                })?;
                source_payload_bytes += u64::from(u32::from_le_bytes(length));
            }
        }
        if TABLES.unity_text_packages.contains(name)
            || keys.iter().any(|&key| wanted.contains(&i128::from(key)))
        {
            staged.insert(name.to_owned());
        }
        device.insert(name.to_owned(), keys);
    }

    let prime_files = prime_files(apk)?;
    let scratch = scratch.unwrap_or_else(|| packages.parent().unwrap_or(Path::new(".")));
    let folder = scratch.join(format!("storage-estimate-{}", pyos::random_hex()));
    fs::create_dir(&folder).map_err(|error| PyError::os(&error, &folder))?;
    let folder = Scratch(folder);
    let indexes = extract_prime(apk, None, &folder.0, true)?;
    let index_bytes: u64 = prime_files
        .iter()
        .filter_map(|(package, files)| files.get(&format!("{package}.db")))
        .sum();
    if let Some(keys) = device.get(hand_card_titles::PACKAGE) {
        let edits = hand_card_titles::load_card_edits(catalog)
            .map_err(|error| PyError::new(error.class, error.message))?;
        if edits.iter().any(|(key, _)| keys.contains(key)) {
            staged.insert(hand_card_titles::PACKAGE.to_owned());
        }
    }
    let mut prime_bytes = 0;
    for (name, directory) in indexes {
        if let (Some(keys), Ok(prime)) = (device.get(&name), Package::open(&directory))
            && prime
                .entries
                .keys()
                .any(|&key| wanted.contains(&i128::from(key)) && !keys.contains(&key))
        {
            prime_bytes += prime_files[&name].values().sum::<u64>();
            staged.insert(name);
        }
    }
    let staged_bytes: u64 = staged.iter().filter_map(|name| sizes.get(name)).sum();
    let mut payloads = IndexMap::new();
    catalog_files(catalog, catalog, &mut payloads)?;
    let english = catalog.with_file_name(languages::ENGLISH.catalog);
    if english != catalog && english.is_dir() {
        catalog_files(&english, &english, &mut payloads)?;
    }
    let catalog_bytes: u64 = payloads.values().sum();
    let replacements = 4 * (source_payload_bytes + catalog_bytes);
    let mut staged_packages: Vec<_> = staged.into_iter().collect();
    staged_packages.sort_by(|a, b| {
        let numeric = |name: &str| {
            name.len()
                .saturating_sub(name.bytes().take_while(|&byte| byte == b'0').count())
        };
        numeric(a)
            .cmp(&numeric(b))
            .then_with(|| a.trim_start_matches('0').cmp(b.trim_start_matches('0')))
            .then_with(|| a.cmp(b))
    });
    Ok(json!({"schema":2, "estimate_only":true, "components":{
        "prime_index_bytes":index_bytes, "prime_extraction_bytes":prime_bytes,
        "staged_package_bytes":staged_bytes, "staging_attempt_bytes":staged_bytes,
        "replacement_work_bytes":replacements, "pristine_copy_bytes":pristine_copy_bytes},
        "additional_bytes":index_bytes + prime_bytes + 2 * staged_bytes + replacements + pristine_copy_bytes,
        "source_payload_bytes":source_payload_bytes, "catalog_bytes":catalog_bytes,
        "package_bytes":package_bytes, "staged_packages":staged_packages}))
}

fn catalog_files(
    root: &Path,
    directory: &Path,
    files: &mut IndexMap<PathBuf, u64>,
) -> Result<(), PyError> {
    for entry in fs::read_dir(directory).map_err(|error| PyError::os(&error, directory))? {
        let entry = entry.map_err(|error| PyError::os(&error, directory))?;
        let path = entry.path();
        let kind = entry
            .file_type()
            .map_err(|error| PyError::os(&error, &path))?;
        if kind.is_dir() {
            catalog_files(root, &path, files)?;
        } else if path.is_file() {
            let relative = path.strip_prefix(root).expect("catalog descendant");
            if !files.contains_key(relative) {
                let size = fs::metadata(&path)
                    .map_err(|error| PyError::os(&error, &path))?
                    .len();
                files.insert(relative.to_owned(), size);
            }
        }
    }
    Ok(())
}

/// Validate prime package names and count uncompressed bytes from the APK index.
pub fn prime_files(apk: &Path) -> Result<PrimeFiles, PyError> {
    let archive = ZipFile::open(apk)?;
    let mut found = PrimeFiles::new();
    let mut total = 0u64;
    for entry in archive.members {
        if entry.is_dir() {
            continue;
        }
        let Some(name) = entry.filename.strip_prefix(PRIME_PREFIX) else {
            continue;
        };
        let (package, filename) = prime_path(name)?;
        let files = found.entry(package.to_owned()).or_default();
        if entry.file_size > MAX_BYTES || files.contains_key(filename) {
            return Err(PyError::value("Duplicate or oversized APK prime file"));
        }
        files.insert(filename.to_owned(), entry.file_size);
        total = total.saturating_add(entry.file_size);
    }
    if found.is_empty() || total > MAX_BYTES {
        return Err(PyError::value(
            "APK prime extraction exceeds storage budget",
        ));
    }
    Ok(found)
}

fn prime_path(name: &str) -> Result<(&str, &str), PyError> {
    let bad_path = || PyError::value("Unsupported APK prime path for storage estimate");
    let digits = |text: &str, max| {
        !text.is_empty() && text.len() <= max && text.bytes().all(|byte| byte.is_ascii_digit())
    };
    let (package, filename) = name.split_once('/').ok_or_else(bad_path)?;
    let stem = filename.strip_suffix(".db").ok_or_else(bad_path)?;
    let (index, shard) = stem
        .split_once('_')
        .map_or((stem, None), |(index, shard)| (index, Some(shard)));
    if !digits(package, 10) || !digits(index, 10) || shard.is_some_and(|shard| !digits(shard, 3)) {
        return Err(bad_path());
    }
    if package.parse::<u32>().is_err() || package != index {
        return Err(PyError::value("APK prime package identity differs"));
    }
    Ok((package, filename))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_budget_replaces_rebuild_bytes_for_changed_packages() {
        use crate::pristine_delta::{AssetBody, Delta, FileEntry};
        let delta = Delta {
            files: vec![FileEntry {
                path: "1/1.db".into(),
                pristine_size: 12,
                pristine_sha256: Some("pristine".into()),
                staged_size: 16,
                staged_sha256: "staged".into(),
                ranges: vec![],
            }],
            info: Value::Null,
            assets: None,
            bodies: Some(IndexMap::from([(
                "1".into(),
                IndexMap::from([(
                    "asset".into(),
                    AssetBody {
                        record: vec![0; 3],
                        head_size: 0,
                        chunks: vec![(1, vec![0; 5])],
                    },
                )]),
            )])),
        };
        let growth = 3 + 5 + 64 + 0x4000;
        assert_eq!(pristine_copy_bytes(None, None).unwrap(), 0);
        assert_eq!(
            pristine_copy_bytes(Some(&delta), None).unwrap(),
            12 + 16 + growth
        );
        for hash in ["staged", "pristine", "updated"] {
            let manifest = json!({"files":{
                "packages/1/1.db":{"bytes":30, "sha256":hash},
                "packages/1/1_2.db":{"bytes":7, "sha256":"other"},
                "packages/2/2.db":{"bytes":99, "sha256":"other"},
            }});
            let expected = if hash == "updated" { 37 + growth } else { 12 };
            assert_eq!(
                pristine_copy_bytes(Some(&delta), Some(&manifest)).unwrap(),
                expected
            );
        }
    }

    #[test]
    fn prime_paths_require_numeric_matching_names() {
        assert_eq!(prime_path("01/01_002.db").unwrap(), ("01", "01_002.db"));
        assert_eq!(
            prime_path("1/2.db").unwrap_err().message,
            "APK prime package identity differs"
        );
        assert_eq!(
            prime_path("4294967296/4294967296.db").unwrap_err().message,
            "APK prime package identity differs"
        );
        for path in ["1/../1.db", "1/1_0000.db", "1/1.DB", "１/１.db"] {
            assert_eq!(
                prime_path(path).unwrap_err().message,
                "Unsupported APK prime path for storage estimate"
            );
        }
    }
}
