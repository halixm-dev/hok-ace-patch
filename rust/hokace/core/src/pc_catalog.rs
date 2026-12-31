//! Payload preparation for the PC per-install catalog.

use indexmap::IndexMap;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::scan::{self, Package, PyError, Slot};

mod assembly;
mod edits;
pub use assembly::{BuildRequest, Stage, build, build_with_bc7, render_atlas};

type Slots = HashMap<u64, BTreeMap<u32, Slot>>;
type Log<'a> = &'a mut dyn FnMut(String) -> Result<(), PyError>;
const STAGE_SCHEMA: u32 = 6;

fn package_name(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    matches!(parts.next(), Some(Component::Normal(part)) if part == name) && parts.next().is_none()
}

struct OpenPackage {
    package: Package,
    slots: Option<Slots>,
}

/// Lazily read the indexes and chunks needed by the per-install catalog.
pub struct Reader {
    root: PathBuf,
    follow_btree: bool,
    packages: HashMap<String, Option<OpenPackage>>,
    pub inputs: IndexMap<String, String>,
    pub locations: IndexMap<String, String>,
}

impl Reader {
    pub fn new(game: &Path, follow_btree: bool) -> Self {
        Self {
            root: game.join("WXQ_Data").join("Package").join("builtin"),
            follow_btree,
            packages: HashMap::new(),
            inputs: IndexMap::new(),
            locations: IndexMap::new(),
        }
    }

    fn package(&mut self, id: &str, log: Log<'_>) -> Result<Option<&mut OpenPackage>, PyError> {
        use std::collections::hash_map::Entry;

        let package = match self.packages.entry(id.to_owned()) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                if !package_name(id) {
                    return Ok(None);
                }
                let folder = self.root.join(id);
                let result =
                    crate::pyos::is_file(&folder.join(format!("{id}.db"))).and_then(|exists| {
                        exists
                            .then(|| {
                                Package::open(&folder).map(|package| OpenPackage {
                                    package,
                                    slots: None,
                                })
                            })
                            .transpose()
                    });
                entry.insert(match result {
                    Ok(package) => package,
                    Err(error) => {
                        log(format!(
                            "package {id}: index does not read ({}); left alone",
                            error.message
                        ))?;
                        None
                    }
                })
            }
        };
        Ok(package.as_mut())
    }

    fn has(&mut self, id: &str, asset: u64, log: Log<'_>) -> Result<bool, PyError> {
        Ok(self
            .package(id, log)?
            .is_some_and(|package| package.package.entries.contains_key(&asset)))
    }

    pub fn read(&mut self, id: &str, asset: u64, log: Log<'_>) -> Result<Option<Vec<u8>>, PyError> {
        let follow_btree = self.follow_btree;
        let Some(open) = self.package(id, log)? else {
            return Ok(None);
        };
        if !open.package.entries.contains_key(&asset) {
            return Ok(None);
        }
        let slots = match &open.slots {
            Some(slots) => slots,
            None => open.slots.insert(if follow_btree {
                scan::build_slot_map(&open.package, &mut Vec::new())?
            } else {
                scan::stock_slot_map(&open.package)?
            }),
        };
        let raw = scan::extract(&open.package, slots, asset)?;
        let name = format!("{asset:016X}");
        self.inputs.insert(name.clone(), digest(&raw));
        self.locations.insert(name, id.to_owned());
        Ok(Some(raw))
    }

    pub fn holder(
        &mut self,
        asset: u64,
        preferred: &str,
        log: Log<'_>,
    ) -> Result<Option<String>, PyError> {
        if self.has(preferred, asset, log)? {
            return Ok(Some(preferred.to_owned()));
        }
        if !crate::pyos::is_dir(&self.root)? {
            return Ok(None);
        }
        let mut names = fs::read_dir(&self.root)
            .and_then(|entries| {
                entries
                    .map(|entry| entry.map(|entry| entry.file_name()))
                    .collect::<io::Result<Vec<_>>>()
            })
            .map_err(|error| PyError::os(&error, &self.root))?
            .into_iter()
            .filter_map(|name| name.into_string().ok())
            .filter(|name| name != preferred && name.chars().all(crate::pystr::is_digit))
            .collect::<Vec<_>>();
        names.sort_unstable();
        for name in names {
            if self.has(&name, asset, log)? {
                log(format!(
                    "{asset:016X} is not in package {preferred}: found by a scan of every index in package {name}"
                ))?;
                return Ok(Some(name));
            }
        }
        Ok(None)
    }

    /// Validate a staged catalog against file stamps and, when they change, its asset hashes.
    pub fn cached(
        &mut self,
        stage: &Path,
        version: &str,
        language: &str,
        catalog: &str,
        cycle: &[String],
        foreign_base: bool,
        log: Log<'_>,
    ) -> Result<CacheCandidate, PyError> {
        use serde_json::Value;

        let candidate = cache_candidate(stage, version, language, catalog, cycle, foreign_base);
        let CacheCandidate::Check(text) = candidate else {
            return Ok(candidate);
        };
        // Keep the reference behavior for unusual hand-edited records.
        let Ok(mut record) = serde_json::from_str::<Value>(&text) else {
            return Ok(CacheCandidate::Reference);
        };
        let empty = Value::Object(Default::default());
        let Some(packages) = record.get("packages").unwrap_or(&empty).as_object() else {
            return Ok(CacheCandidate::Reference);
        };
        let Some(ids) = cached_record_ids(packages) else {
            return Ok(CacheCandidate::Reference);
        };
        let stamps = record.get("stamps");
        if let Some(stamps) = stamps.filter(|stamps| {
            stamps
                .as_object()
                .is_some_and(|entries| !entries.is_empty())
        }) {
            let Some(current) = json_stamps(&self.root, &ids)? else {
                return Ok(CacheCandidate::Reference);
            };
            if *stamps == current {
                return Ok(CacheCandidate::Check(text));
            }
        }
        let Some(assets) = cached_plan_inputs(&record, packages) else {
            return Ok(CacheCandidate::Reference);
        };
        for (id, asset, allowed) in assets {
            if self.read(id, asset, log)?.is_none() {
                return Ok(CacheCandidate::Miss);
            }
            let hash = self.inputs[&format!("{asset:016X}")].as_str();
            if !allowed.iter().any(|value| value.as_str() == Some(hash)) {
                return Ok(CacheCandidate::Miss);
            }
        }
        let Some(stamps) = json_stamps(&self.root, &ids)? else {
            return Ok(CacheCandidate::Reference);
        };
        record["stamps"] = stamps;
        let path = stage.join("pc_stage.json");
        let updated = crate::pyos::dumps(&record, crate::pyos::Layout::Indent1);
        crate::pyos::write_text(&path, &updated)?;
        Ok(CacheCandidate::Check(updated))
    }
}

fn cached_record_ids(packages: &serde_json::Map<String, serde_json::Value>) -> Option<Vec<&str>> {
    let mut ids = packages
        .values()
        .map(serde_json::Value::as_str)
        .collect::<Option<Vec<_>>>()?;
    if ids.iter().any(|id| !package_name(id)) {
        return None;
    }
    ids.sort_unstable();
    ids.dedup();
    Some(ids)
}

fn cached_plan_inputs<'a>(
    record: &'a serde_json::Value,
    packages: &'a serde_json::Map<String, serde_json::Value>,
) -> Option<Vec<(&'a str, u64, &'a Vec<serde_json::Value>)>> {
    let Some(inputs) = record.get("inputs") else {
        return Some(Vec::new());
    };
    let inputs = inputs.as_object()?;
    let mut assets = Vec::with_capacity(inputs.len());
    for (name, allowed) in inputs {
        let (Ok(asset), Some(allowed)) = (u64::from_str_radix(name, 16), allowed.as_array()) else {
            return None;
        };
        let id = packages
            .get(name)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        assets.push((id, asset, allowed));
    }
    Some(assets)
}

pub enum CacheCandidate {
    Miss,
    Reference,
    Check(String),
}

/// Read the stage identity before consulting the game or decoding any assets.
pub fn cache_candidate(
    stage: &Path,
    version: &str,
    language: &str,
    catalog: &str,
    cycle: &[String],
    foreign_base: bool,
) -> CacheCandidate {
    use serde_json::Value;
    let Ok(text) = fs::read_to_string(stage.join("pc_stage.json")) else {
        return CacheCandidate::Miss;
    };
    let Ok(record @ Value::Object(_)) = serde_json::from_str::<Value>(&text) else {
        return CacheCandidate::Reference;
    };
    let schema_ok = record.get("schema").and_then(Value::as_f64) == Some(f64::from(STAGE_SCHEMA));
    let cycle_ok = record
        .get("cycle_assets")
        .map_or(cycle.is_empty(), |value| {
            value.as_array().is_some_and(|stored| {
                stored.len() == cycle.len()
                    && stored
                        .iter()
                        .zip(cycle)
                        .all(|(stored, expected)| stored.as_str() == Some(expected))
            })
        });
    if !schema_ok
        || !cycle_ok
        || record.get("version").and_then(Value::as_str) != Some(version)
        || record.get("language").and_then(Value::as_str) != Some(language)
        || record.get("catalog").and_then(Value::as_str) != Some(catalog)
        || record
            .get("foreign_base")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            != foreign_base
    {
        return CacheCandidate::Miss;
    }
    match crate::pyos::is_file(&stage.join("catalog.json.gz")) {
        Ok(true) => {}
        Ok(false) => return CacheCandidate::Miss,
        Err(_) => return CacheCandidate::Reference,
    }
    CacheCandidate::Check(text)
}

/// File sizes and modification times used to validate a per-install catalog cache.
pub fn package_stamps(
    game: &Path,
    package_ids: &[String],
) -> Result<indexmap::IndexMap<String, (u64, i128)>, PyError> {
    let root = game.join("WXQ_Data").join("Package").join("builtin");
    stamps_at(
        &root,
        &package_ids.iter().map(String::as_str).collect::<Vec<_>>(),
    )
}

fn stamps_at(root: &Path, package_ids: &[&str]) -> Result<IndexMap<String, (u64, i128)>, PyError> {
    let mut stamps = indexmap::IndexMap::new();
    for &package in package_ids {
        let folder = root.join(package);
        if !crate::pyos::is_dir(&folder)? {
            continue;
        }
        let entries = fs::read_dir(&folder)
            .and_then(|entries| {
                entries
                    .map(|entry| entry.map(|entry| entry.path()))
                    .collect::<io::Result<Vec<_>>>()
            })
            .map_err(|error| PyError::os(&error, &folder))?;
        let mut entries = entries;
        if cfg!(windows) {
            entries.sort_by_cached_key(|path| path.to_string_lossy().to_lowercase());
        } else {
            entries.sort();
        }
        for path in entries {
            if !crate::pyos::is_file(&path)? {
                continue;
            }
            let metadata = fs::metadata(&path).map_err(|error| PyError::os(&error, &path))?;
            let modified = metadata
                .modified()
                .map_err(|error| PyError::os(&error, &path))?;
            let nanos = match modified.duration_since(UNIX_EPOCH) {
                Ok(age) => age.as_nanos() as i128,
                Err(error) => -(error.duration().as_nanos() as i128),
            };
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            stamps.insert(format!("{package}/{name}"), (metadata.len(), nanos));
        }
    }
    Ok(stamps)
}

fn json_stamps(root: &Path, ids: &[&str]) -> Result<Option<serde_json::Value>, PyError> {
    Ok(stamps_at(root, ids)?
        .into_iter()
        .map(|(name, stamp)| Some((name, serde_json::to_value(stamp).ok()?)))
        .collect::<Option<serde_json::Map<_, _>>>()
        .map(serde_json::Value::Object))
}

/// Materialize a complete stage before replacing the previous one.
pub fn write_stage(
    stage: &Path,
    bundle: &Path,
    english: &Path,
    catalog_json: &str,
    overrides: &BTreeMap<String, Vec<u8>>,
    record_json: &str,
) -> Result<(usize, usize), PyError> {
    for name in overrides.keys() {
        validate_override_name(name)?;
    }
    let parent = stage
        .parent()
        .ok_or_else(|| PyError::value("PC stage needs a parent"))?;
    let name = stage
        .file_name()
        .ok_or_else(|| PyError::value("PC stage needs a name"))?
        .to_string_lossy();
    fs::create_dir_all(parent).map_err(|error| PyError::os(&error, parent))?;
    let lock_path = parent.join(format!(".{name}.lock"));
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|error| PyError::os(&error, &lock_path))?;
    lock.try_lock().map_err(|_| {
        PyError::new(
            "RuntimeError",
            "Another operation is building this PC catalog",
        )
    })?;

    let old = parent.join(format!("{name}.old"));
    if !stage.exists() && old.exists() {
        crate::pyos::replace(&old, stage)?;
    }
    let building = parent.join(format!(".{name}.building-{}", crate::pyos::random_hex()));
    fs::create_dir(&building).map_err(|error| PyError::os(&error, &building))?;
    let outcome = (|| {
        let counts = populate_building_dir(
            &building,
            bundle,
            english,
            overrides,
            catalog_json,
            record_json,
        )?;
        publish_building_dir(&building, stage, &old)?;
        Ok(counts)
    })();
    if outcome.is_err() {
        let _ = fs::remove_dir_all(&building);
    }
    outcome
}

fn validate_override_name(name: &str) -> Result<(), PyError> {
    let mut parts = Path::new(name).components();
    if !matches!(parts.next(), Some(Component::Normal(part)) if part == name)
        || parts.next().is_some()
        || (cfg!(windows) && (name.contains(':') || name.ends_with([' ', '.'])))
        || ["catalog.json.gz", "pc_stage.json"]
            .iter()
            .any(|reserved| name.eq_ignore_ascii_case(reserved))
    {
        return Err(PyError::value(format!(
            "Invalid PC catalog override name: {name}"
        )));
    }
    Ok(())
}

fn populate_building_dir(
    building: &Path,
    bundle: &Path,
    english: &Path,
    overrides: &BTreeMap<String, Vec<u8>>,
    catalog_json: &str,
    record_json: &str,
) -> Result<(usize, usize), PyError> {
    let mut files = BTreeMap::new();
    let folders = if bundle == english {
        &[][..]
    } else {
        std::slice::from_ref(&english)
    };
    for folder in folders.iter().copied().chain(std::iter::once(bundle)) {
        for entry in fs::read_dir(folder).map_err(|error| PyError::os(&error, folder))? {
            let entry = entry.map_err(|error| PyError::os(&error, folder))?;
            let path = entry.path();
            let name = entry.file_name();
            if !name.to_str().is_some_and(|name| {
                ["catalog.json.gz", "pc_stage.json", "previews"]
                    .iter()
                    .any(|reserved| name.eq_ignore_ascii_case(reserved))
            }) && crate::pyos::is_file(&path)?
            {
                files.insert(name, path);
            }
        }
    }
    let (mut linked, mut copied) = (0, 0);
    for (name, source) in files {
        if name
            .to_str()
            .is_some_and(|name| overrides.contains_key(name))
        {
            continue;
        }
        let target = building.join(name);
        match fs::hard_link(&source, &target) {
            Ok(()) => linked += 1,
            Err(error) if target.exists() => return Err(PyError::os(&error, &target)),
            Err(_) => {
                crate::device_extensions::copy2(&source, &target)?;
                copied += 1;
            }
        }
    }
    for (name, payload) in overrides {
        let target = building.join(name);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|error| PyError::os(&error, &target))?;
        file.write_all(payload)
            .map_err(|error| PyError::os(&error, &target))?;
    }
    let catalog = building.join("catalog.json.gz");
    let mut compressed = flate2::write::GzEncoder::new(
        File::create(&catalog).map_err(|error| PyError::os(&error, &catalog))?,
        flate2::Compression::best(),
    );
    compressed
        .write_all(&crate::pyos::text_bytes(catalog_json))
        .and_then(|()| compressed.finish().map(drop))
        .map_err(|error| PyError::os(&error, &catalog))?;
    crate::pyos::write_text(&building.join("pc_stage.json"), record_json)?;
    Ok((linked, copied))
}

fn publish_building_dir(building: &Path, stage: &Path, old: &Path) -> Result<(), PyError> {
    match fs::remove_dir_all(old) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(PyError::os(&error, old)),
    }
    let had_stage = stage.exists();
    if had_stage {
        crate::pyos::replace(stage, old)?;
    }
    if let Err(error) = replace_when_free(building, stage) {
        if had_stage {
            crate::pyos::replace(old, stage)?;
        }
        return Err(error);
    }
    let _ = fs::remove_dir_all(old);
    Ok(())
}

/// Rename `source` to `target`. An antivirus scan of the new files can hold the folder for a moment, so
/// wait up to two seconds for it.
fn replace_when_free(source: &Path, target: &Path) -> Result<(), PyError> {
    for _ in 0..20 {
        match crate::pyos::replace(source, target) {
            Err(error) if error.class == "PermissionError" => {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            done => return done,
        }
    }
    crate::pyos::replace(source, target)
}

/// Coalesce adjacent changed 16-byte blocks, including a partial final block.
pub fn block_runs(old: &[u8], new: &[u8]) -> Vec<[usize; 2]> {
    let mut runs: Vec<[usize; 2]> = Vec::new();
    for (index, block) in new.chunks(16).enumerate() {
        let offset = index * 16;
        let previous = old
            .get(offset..offset.saturating_add(16).min(old.len()))
            .unwrap_or_default();
        if block == previous {
            continue;
        }
        if let Some([start, len]) = runs.last_mut()
            && *start + *len == offset
        {
            *len += 16;
        } else {
            runs.push([offset, 16]);
        }
    }
    runs
}

/// Build the stored bytes and hashes for a whole-file or block-run entry.
pub fn entry_payload<'a>(
    source: &[u8],
    result: &'a [u8],
    ranges: Option<&[[usize; 2]]>,
) -> (std::borrow::Cow<'a, [u8]>, [String; 3]) {
    let payload = match ranges {
        None => std::borrow::Cow::Borrowed(result),
        Some(ranges) => std::borrow::Cow::Owned(
            ranges
                .iter()
                .flat_map(|&[offset, len]| {
                    result
                        .get(offset..offset.saturating_add(len).min(result.len()))
                        .unwrap_or_default()
                        .iter()
                        .copied()
                })
                .collect(),
        ),
    };
    let hashes = [digest(source), digest(result), digest(&payload)];
    (payload, hashes)
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Hash the installed source with this language's block payload applied in catalog order.
pub fn redrawn_hash(source: &[u8], payload: &[u8], ranges: &[[usize; 2]]) -> String {
    let mut result = source.to_vec();
    let mut cursor = 0usize;
    for &[offset, len] in ranges {
        let end = cursor.saturating_add(len);
        let old_start = offset.min(result.len());
        let old_end = offset.saturating_add(len).min(result.len());
        let new_start = cursor.min(payload.len());
        let new_end = end.min(payload.len());
        result.splice(
            old_start..old_end,
            payload[new_start..new_end].iter().copied(),
        );
        cursor = end;
    }
    digest(&result)
}
