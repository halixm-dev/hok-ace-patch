//! `tools/package_rebuild.py`: the prime-only content of the APK's built-in packages, reached by
//! append (`add_prime_only`) through the per-asset decision both layers share (`Transform`).
//!
//! `rebuild_package` is not ported: it drives Tencent's builder (`resources/qtsvfs`), and
//! `REBUILD_PACKAGES` is empty (ADR 0003), so no run calls it.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use serde_json::{Value, json};

use crate::catalog::CatalogData;
use crate::device_extensions::package_output;
use crate::extra_text::{self, TABLES};
use crate::languages;
use crate::mobile_graphics::{self as mg, Graphic};
use crate::qts_relocate::read_raw;
use crate::resource_tokens::{Terms, expand_tokens};
use crate::scan::{self, Package, PyError};
use crate::translation;
use crate::{pyzip, qts_insert};

pub const PRIME_PREFIX: &str = "assets/bin/Data/Package/builtin/";
/// `REBUILD_PACKAGES`: empty on purpose (ADR 0003).
pub const REBUILD_PACKAGES: [&str; 0] = [];

fn os(error: &io::Error, path: &Path) -> PyError {
    PyError::os(error, path)
}

/// `extract_prime(apk, package_ids, target, index_only)`: the APK's built-in packages copied to
/// `<target>/<id>/`, by id in the order the archive lists them. `None` copies every package.
pub fn extract_prime(
    apk: &Path,
    package_ids: Option<&HashSet<String>>,
    target: &Path,
    index_only: bool,
) -> Result<IndexMap<String, PathBuf>, PyError> {
    let mut archive = pyzip::ZipFile::open(apk)?;
    let mut found = IndexMap::new();
    for member in archive.members.clone() {
        let filename = member.filename.clone();
        let Some(rest) = filename.strip_prefix(PRIME_PREFIX) else {
            continue;
        };
        if member.is_dir() {
            continue;
        }
        let (package_id, name) = rest.split_once('/').unwrap_or((rest, ""));
        if package_ids.is_some_and(|ids| !ids.contains(package_id)) {
            continue;
        }
        if name.contains('/') || !name.ends_with(".db") {
            continue;
        }
        if index_only && name != format!("{package_id}.db") {
            continue;
        }
        let folder = target.join(package_id);
        fs::create_dir_all(&folder).map_err(|error| os(&error, &folder))?;
        let path = folder.join(name);
        let current = fs::metadata(&path).ok().map(|m| m.len());
        if current != Some(member.file_size) {
            let mut out = fs::File::create(&path).map_err(|error| os(&error, &path))?;
            archive.copy_member(&member, &mut out)?;
        }
        found.insert(package_id.to_owned(), folder);
    }
    Ok(found)
}

/// `make_transform(catalog, catalog_dir, log, refused, candidates)`: the per-asset decision both
/// layers share. `refused` collects every catalog texture this copy cannot take.
pub struct Transform<'a> {
    catalog: &'a CatalogData,
    text: translation::Catalog,
    catalog_dir: PathBuf,
    terms: Terms<'static>,
    pub graphics: IndexMap<i128, Graphic>,
    /// `transform.config`: the allowlist plus a cycle's candidates.
    pub config: HashSet<u64>,
    pub refused: HashSet<u64>,
}

impl<'a> Transform<'a> {
    pub fn new(catalog: &'a CatalogData, catalog_dir: &Path, candidates: &[u64]) -> Self {
        Self {
            catalog,
            text: catalog.text_view(),
            catalog_dir: catalog_dir.to_owned(),
            terms: languages::for_catalog(catalog_dir).resource_terms,
            graphics: mg::catalog_graphics(&catalog.graphics),
            config: TABLES
                .safe_assets
                .iter()
                .chain(candidates)
                .copied()
                .collect(),
            refused: HashSet::new(),
        }
    }

    fn is_graphic(&self, file_hash: u64) -> bool {
        self.graphics.contains_key(&i128::from(file_hash))
    }

    /// Whether the transform may change <file_hash>: `graphics | tables | scripts | config`.
    pub fn wants(&self, file_hash: u64) -> bool {
        self.is_graphic(file_hash)
            || self.catalog.known.contains(&i128::from(file_hash))
            || TABLES.script_assets.contains(&file_hash)
            || self.config.contains(&file_hash)
    }

    /// `transform(file_hash, raw)`: the translated bytes, or None when the asset needs no change.
    pub fn apply(
        &mut self,
        file_hash: u64,
        raw: &[u8],
        log: &mut dyn FnMut(String),
    ) -> Result<Option<Vec<u8>>, PyError> {
        if self.catalog.known.contains(&i128::from(file_hash)) {
            let translated = match translation::translate_table(raw, file_hash, &self.text, true) {
                Ok(translated) => translated,
                Err(error) => {
                    log(format!(
                        "  {file_hash:016X}: table not translated ({error})"
                    ));
                    return Ok(None);
                }
            };
            let count = translated
                .counts
                .iter()
                .find(|(k, _)| *k == "translated")
                .map_or(0, |(_, n)| *n);
            if count == 0 {
                return Ok(None);
            }
            let new = translated.output.unwrap_or_default();
            let mut token_log = |line: &str| log(line.to_owned());
            return Ok(Some(expand_tokens(&new, Some(&mut token_log), self.terms)));
        }
        if let Some(graphic) = self.graphics.get(&i128::from(file_hash)) {
            let new = mg::english_raw(raw, graphic, &self.catalog_dir, None)?;
            return Ok(match new {
                Some(new) if new.len() == raw.len() => (new != raw).then_some(new),
                _ => {
                    self.refused.insert(file_hash);
                    None
                }
            });
        }
        if TABLES.script_assets.contains(&file_hash) {
            return Ok(extra_text::rewrite_script(file_hash, raw, self.catalog));
        }
        if self.config.contains(&file_hash) {
            return extra_text::rewrite_config(file_hash, raw, self.catalog, log, Some(self.terms));
        }
        Ok(None)
    }
}

/// `add_prime_only(game, apk, transform, work, output, skip, log)`: (entries for what the pass
/// added, entries for what it could not add).
pub fn add_prime_only(
    game: &Path,
    apk: &Path,
    transform: &mut Transform,
    work: &Path,
    output: &Path,
    skip: &HashSet<String>,
    log: &mut dyn FnMut(String),
) -> Result<(Vec<Value>, Vec<Value>), PyError> {
    let root = game.join("WXQ_Data").join("Package").join("builtin");
    let indexes = extract_prime(apk, None, &work.join("prime-index"), true)?;
    let mut entries = Vec::new();
    let mut skipped = Vec::new();
    let note = |skipped: &mut Vec<Value>,
                package_id: &str,
                reason: String,
                assets: usize,
                textures: usize,
                log: &mut dyn FnMut(String)| {
        log(format!(
            "package {package_id}: {assets} translated assets stay in Chinese ({reason})"
        ));
        skipped.push(
            json!({"package_id": package_id, "mode": "added-from-apk", "reason": reason,
                            "assets": assets, "textures": textures}),
        );
    };
    let mut sorted: Vec<(&String, &PathBuf)> = indexes.iter().collect();
    sorted.sort();
    for (package_id, index_dir) in sorted {
        let device_dir = root.join(package_id);
        if skip.contains(package_id) || !device_dir.join(format!("{package_id}_0.db")).is_file() {
            continue;
        }
        let Ok(index) = Package::open(index_dir) else {
            continue;
        };
        let mut wanted: HashSet<u64> = index
            .entries
            .keys()
            .copied()
            .filter(|h| transform.wants(*h))
            .collect();
        if wanted.is_empty() {
            continue;
        }
        let device = match Package::open(&device_dir) {
            Ok(device) => device,
            Err(error) => {
                log(format!(
                    "package {package_id}: device package will not read ({}); nothing appended",
                    error.message
                ));
                continue;
            }
        };
        wanted.retain(|h| !device.entries.contains_key(h));
        if wanted.is_empty() {
            continue;
        }
        let staged_dir = output.join(package_id);
        if staged_dir.is_dir() {
            match Package::open(&staged_dir) {
                Ok(staged) => wanted.retain(|h| !staged.entries.contains_key(h)),
                Err(error) => {
                    log(format!(
                        "package {package_id}: staged copy will not read ({}); nothing appended",
                        error.message
                    ));
                    continue;
                }
            }
            if wanted.is_empty() {
                continue;
            }
        }
        let ids: HashSet<String> = std::iter::once(package_id.clone()).collect();
        let Some(prime_dir) =
            extract_prime(apk, Some(&ids), &work.join("prime"), false)?.shift_remove(package_id)
        else {
            log(format!(
                "package {package_id}: the APK index lists it but the package is not there"
            ));
            continue;
        };
        let prime = Package::open(&prime_dir)?;
        let slots = scan::build_slot_map(&prime, &mut Vec::new())?;
        let mut assets: Vec<(u64, Vec<u8>)> = Vec::new();
        let mut order: Vec<u64> = wanted.into_iter().collect();
        order.sort_unstable();
        for file_hash in order {
            let raw = if slots.contains_key(&file_hash) {
                read_raw(&prime, &slots, file_hash)?
            } else {
                None
            };
            let Some(raw) = raw.filter(|r| !r.is_empty()) else {
                continue;
            };
            if let Some(new) = transform.apply(file_hash, &raw, log)? {
                assets.push((file_hash, new));
            }
        }
        if assets.is_empty() {
            continue;
        }
        let texture_count = |hashes: &mut dyn Iterator<Item = u64>| {
            hashes.filter(|h| transform.is_graphic(*h)).count()
        };
        let textures = texture_count(&mut assets.iter().map(|(h, _)| *h));
        if device.shard_paths.len() != 1 {
            let reason = format!("its device copy has {} shards", device.shard_paths.len());
            note(
                &mut skipped,
                package_id,
                reason,
                assets.len(),
                textures,
                log,
            );
            continue;
        }
        let created = !staged_dir.is_dir();
        let target = package_output(&device, output)?;
        let written =
            match qts_insert::add_assets(package_id, &target, &assets, &prime, Some(&slots), log) {
                Ok(written) => written,
                Err(error) if error.class == "TreeFull" => {
                    if created {
                        let _ = fs::remove_dir_all(&target);
                    }
                    note(
                        &mut skipped,
                        package_id,
                        error.message,
                        assets.len(),
                        textures,
                        log,
                    );
                    continue;
                }
                Err(error) => return Err(error),
            };
        if written.is_empty() {
            if created {
                let _ = fs::remove_dir_all(&target);
            }
            note(
                &mut skipped,
                package_id,
                "no asset could be re-encoded".to_owned(),
                assets.len(),
                textures,
                log,
            );
            continue;
        }
        let written_hashes: HashSet<u64> = written
            .iter()
            .map(|name| u64::from_str_radix(name, 16).expect("a hex name"))
            .collect();
        if written.len() != assets.len() {
            let refused: Vec<u64> = assets
                .iter()
                .map(|(h, _)| *h)
                .filter(|h| !written_hashes.contains(h))
                .collect();
            let reason = format!(
                "its encoder cannot re-encode {} of {}",
                refused.len(),
                assets.len()
            );
            let refused_textures = texture_count(&mut refused.iter().copied());
            note(
                &mut skipped,
                package_id,
                reason,
                refused.len(),
                refused_textures,
                log,
            );
        }
        entries.push(json!({
            "package_id": package_id,
            "mode": "added-from-apk",
            "source_package": prime_dir.display().to_string(),
            "fit_summary": null,
            "stage_report": {"status": "verified", "replacement_count": written.len()},
            "assets": written.len(),
            "textures": texture_count(&mut written_hashes.iter().copied()),
        }));
    }
    Ok((entries, skipped))
}
