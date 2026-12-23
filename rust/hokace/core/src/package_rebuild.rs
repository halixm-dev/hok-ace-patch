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

trait PrimeTransform {
    fn wants(&self, file_hash: u64) -> bool;
    fn is_graphic(&self, file_hash: u64) -> bool;
    fn apply(
        &mut self,
        file_hash: u64,
        raw: &[u8],
        log: &mut dyn FnMut(String),
    ) -> Result<Option<Vec<u8>>, PyError>;
}

impl PrimeTransform for Transform<'_> {
    fn wants(&self, file_hash: u64) -> bool {
        Transform::wants(self, file_hash)
    }

    fn is_graphic(&self, file_hash: u64) -> bool {
        Transform::is_graphic(self, file_hash)
    }

    fn apply(
        &mut self,
        file_hash: u64,
        raw: &[u8],
        log: &mut dyn FnMut(String),
    ) -> Result<Option<Vec<u8>>, PyError> {
        Transform::apply(self, file_hash, raw, log)
    }
}

struct EntrySet(HashSet<u64>);

impl EntrySet {
    fn keys(&self) -> std::collections::hash_set::Iter<'_, u64> {
        self.0.iter()
    }

    fn contains_key(&self, key: &u64) -> bool {
        self.0.contains(key)
    }
}

struct OpenedPackage<P> {
    entries: EntrySet,
    shard_count: usize,
    inner: P,
}

trait PrimeAppendBackend {
    type Pkg;
    type Slots;

    fn extract_prime(
        &mut self,
        apk: &Path,
        package_ids: Option<&HashSet<String>>,
        target: &Path,
        index_only: bool,
    ) -> Result<IndexMap<String, PathBuf>, PyError>;

    fn open_package(&mut self, folder: &Path) -> Result<OpenedPackage<Self::Pkg>, PyError>;
    fn build_slot_map(&mut self, pkg: &Self::Pkg) -> Result<Self::Slots, PyError>;
    fn has_slot(&self, slots: &Self::Slots, file_hash: u64) -> bool;
    fn read_raw(
        &mut self,
        pkg: &Self::Pkg,
        slots: &Self::Slots,
        file_hash: u64,
    ) -> Result<Option<Vec<u8>>, PyError>;
    fn package_output(&mut self, device: &Self::Pkg, output: &Path) -> Result<PathBuf, PyError>;
    fn add_assets(
        &mut self,
        package_id: &str,
        target: &Path,
        assets: &[(u64, Vec<u8>)],
        prime: &Self::Pkg,
        slots: &Self::Slots,
        log: &mut dyn FnMut(String),
    ) -> Result<Vec<String>, PyError>;
}

struct RealBackend;

impl PrimeAppendBackend for RealBackend {
    type Pkg = Package;
    type Slots = std::collections::HashMap<u64, std::collections::BTreeMap<u32, scan::Slot>>;

    fn extract_prime(
        &mut self,
        apk: &Path,
        package_ids: Option<&HashSet<String>>,
        target: &Path,
        index_only: bool,
    ) -> Result<IndexMap<String, PathBuf>, PyError> {
        extract_prime(apk, package_ids, target, index_only)
    }

    fn open_package(&mut self, folder: &Path) -> Result<OpenedPackage<Self::Pkg>, PyError> {
        let pkg = Package::open(folder)?;
        let entries = EntrySet(pkg.entries.keys().copied().collect());
        let shard_count = pkg.shard_paths.len();
        Ok(OpenedPackage {
            entries,
            shard_count,
            inner: pkg,
        })
    }

    fn build_slot_map(&mut self, pkg: &Self::Pkg) -> Result<Self::Slots, PyError> {
        scan::build_slot_map(pkg, &mut Vec::new())
    }

    fn has_slot(&self, slots: &Self::Slots, file_hash: u64) -> bool {
        slots.contains_key(&file_hash)
    }

    fn read_raw(
        &mut self,
        pkg: &Self::Pkg,
        slots: &Self::Slots,
        file_hash: u64,
    ) -> Result<Option<Vec<u8>>, PyError> {
        read_raw(pkg, slots, file_hash)
    }

    fn package_output(&mut self, device: &Self::Pkg, output: &Path) -> Result<PathBuf, PyError> {
        package_output(device, output)
    }

    fn add_assets(
        &mut self,
        package_id: &str,
        target: &Path,
        assets: &[(u64, Vec<u8>)],
        prime: &Self::Pkg,
        slots: &Self::Slots,
        log: &mut dyn FnMut(String),
    ) -> Result<Vec<String>, PyError> {
        qts_insert::add_assets(package_id, target, assets, prime, Some(slots), log)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "{prefix}-{}-{nanos}-{seq}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    struct FakePackage {
        package_id: String,
        index_path: PathBuf,
        shard_paths: Vec<PathBuf>,
    }

    impl FakePackage {
        fn new(folder: &Path) -> Self {
            let package_id = folder
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap()
                .to_owned();
            let index_path = folder.join(format!("{package_id}.db"));
            let shard_paths = vec![folder.join(format!("{package_id}_0.db"))];
            Self {
                package_id,
                index_path,
                shard_paths,
            }
        }
    }

    struct FakeTransform {
        hashes: HashSet<u64>,
        textures: HashSet<u64>,
    }

    impl FakeTransform {
        fn new(hashes: &[u64], textures: &[u64]) -> Self {
            Self {
                hashes: hashes.iter().copied().collect(),
                textures: textures.iter().copied().collect(),
            }
        }
    }

    impl PrimeTransform for FakeTransform {
        fn wants(&self, file_hash: u64) -> bool {
            self.hashes.contains(&file_hash) || self.textures.contains(&file_hash)
        }

        fn is_graphic(&self, file_hash: u64) -> bool {
            self.textures.contains(&file_hash)
        }

        fn apply(
            &mut self,
            _file_hash: u64,
            raw: &[u8],
            _log: &mut dyn FnMut(String),
        ) -> Result<Option<Vec<u8>>, PyError> {
            let mut out = b"english ".to_vec();
            out.extend_from_slice(raw);
            Ok(Some(out))
        }
    }

    struct SyntheticHarness {
        _temp: TempDir,
        folder: PathBuf,
        game: PathBuf,
        work: PathBuf,
        output: PathBuf,
        builtin: PathBuf,
        device: HashMap<String, HashSet<u64>>,
        prime: HashMap<String, HashSet<u64>>,
        calls: Vec<(String, Vec<u64>)>,
        tree_full: HashSet<String>,
        refuse: HashSet<u64>,
    }

    impl SyntheticHarness {
        fn new(name: &str) -> Self {
            let temp = TempDir::new(name);
            let folder = temp.path.clone();
            let game = folder.join("game");
            let work = folder.join("work");
            let output = folder.join("out");
            let builtin = game.join("WXQ_Data").join("Package").join("builtin");
            Self {
                _temp: temp,
                folder,
                game,
                work,
                output,
                builtin,
                device: HashMap::new(),
                prime: HashMap::new(),
                calls: Vec::new(),
                tree_full: HashSet::new(),
                refuse: HashSet::new(),
            }
        }

        fn add(&mut self, package_id: &str, device: &[u64], prime: &[u64]) {
            let folder = self.builtin.join(package_id);
            fs::create_dir_all(&folder).unwrap();
            for name in [format!("{package_id}.db"), format!("{package_id}_0.db")] {
                let mut data = b"device ".to_vec();
                data.extend_from_slice(name.as_bytes());
                fs::write(folder.join(&name), data).unwrap();
            }
            self.device
                .insert(package_id.to_owned(), device.iter().copied().collect());
            self.prime
                .insert(package_id.to_owned(), prime.iter().copied().collect());
        }

        fn staged(&self, folder: &Path) -> HashSet<u64> {
            let marker = folder.join("appended.txt");
            if !marker.exists() {
                return HashSet::new();
            }
            fs::read_to_string(marker)
                .unwrap()
                .split_whitespace()
                .map(|line| u64::from_str_radix(line, 16).unwrap())
                .collect()
        }

        fn run_pass(&mut self, transform: &mut FakeTransform) -> (Vec<Value>, Vec<Value>) {
            let game = self.game.clone();
            let apk = self.folder.join("installed.apk");
            let work = self.work.clone();
            let output = self.output.clone();
            let skip = HashSet::new();
            let mut lines = Vec::new();
            add_prime_only_with(
                self,
                &game,
                &apk,
                transform,
                &work,
                &output,
                &skip,
                &mut |line| lines.push(line),
            )
            .unwrap()
        }
    }

    impl PrimeAppendBackend for SyntheticHarness {
        type Pkg = FakePackage;
        type Slots = ();

        fn extract_prime(
            &mut self,
            _apk: &Path,
            package_ids: Option<&HashSet<String>>,
            target: &Path,
            _index_only: bool,
        ) -> Result<IndexMap<String, PathBuf>, PyError> {
            let mut ids: Vec<String> = match package_ids {
                Some(ids) => ids.iter().cloned().collect(),
                None => self.prime.keys().cloned().collect(),
            };
            ids.sort();
            let mut found = IndexMap::new();
            for package_id in ids {
                let folder = target.join(&package_id);
                fs::create_dir_all(&folder).map_err(|error| os(&error, &folder))?;
                found.insert(package_id, folder);
            }
            Ok(found)
        }

        fn open_package(&mut self, folder: &Path) -> Result<OpenedPackage<Self::Pkg>, PyError> {
            let name = folder.file_name().and_then(|n| n.to_str()).unwrap();
            let entries = if folder.parent() == Some(self.builtin.as_path()) {
                self.device[name].clone()
            } else if folder.parent() == Some(self.output.as_path()) {
                self.device[name]
                    .union(&self.staged(folder))
                    .copied()
                    .collect()
            } else {
                self.prime[name].clone()
            };
            let inner = FakePackage::new(folder);
            let shard_count = inner.shard_paths.len();
            Ok(OpenedPackage {
                entries: EntrySet(entries),
                shard_count,
                inner,
            })
        }

        fn build_slot_map(&mut self, _pkg: &Self::Pkg) -> Result<Self::Slots, PyError> {
            Ok(())
        }

        fn has_slot(&self, _slots: &Self::Slots, _file_hash: u64) -> bool {
            true
        }

        fn read_raw(
            &mut self,
            _pkg: &Self::Pkg,
            _slots: &Self::Slots,
            file_hash: u64,
        ) -> Result<Option<Vec<u8>>, PyError> {
            Ok(Some(format!("{file_hash:x}").into_bytes()))
        }

        fn package_output(&mut self, device: &Self::Pkg, output: &Path) -> Result<PathBuf, PyError> {
            let target = output.join(&device.package_id);
            if !target.exists() {
                fs::create_dir_all(&target).map_err(|error| os(&error, &target))?;
                for path in std::iter::once(&device.index_path).chain(&device.shard_paths) {
                    let file = path.file_name().expect("a package file has a name");
                    fs::copy(path, target.join(file)).map_err(|error| os(&error, path))?;
                }
            }
            Ok(target)
        }

        fn add_assets(
            &mut self,
            package_id: &str,
            target: &Path,
            assets: &[(u64, Vec<u8>)],
            _prime: &Self::Pkg,
            _slots: &Self::Slots,
            _log: &mut dyn FnMut(String),
        ) -> Result<Vec<String>, PyError> {
            let hashes: Vec<u64> = assets.iter().map(|(h, _)| *h).collect();
            self.calls.push((package_id.to_owned(), hashes.clone()));
            if self.tree_full.contains(package_id) {
                return Err(PyError::new(
                    "TreeFull",
                    format!("{package_id}_0.db: no free page pair for a split"),
                ));
            }
            let written: Vec<String> = hashes
                .iter()
                .filter(|h| !self.refuse.contains(h))
                .map(|h| format!("{h:016X}"))
                .collect();
            let marker = target.join("appended.txt");
            let mut file = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&marker)
                .map_err(|error| os(&error, &marker))?;
            for line in &written {
                writeln!(file, "{line}").map_err(|error| os(&error, &marker))?;
            }
            Ok(written)
        }
    }

    #[test]
    fn tree_full_is_skipped_and_removes_newly_created_copy() {
        let mut h = SyntheticHarness::new("append-tree-full-skip");
        h.add("10", &[1], &[1, 2, 3]);
        h.add("20", &[5], &[5, 6]);
        h.tree_full.insert("10".to_owned());
        let mut transform = FakeTransform::new(&[2, 3, 6], &[3]);
        let (entries, skipped) = h.run_pass(&mut transform);
        let entry_ids: Vec<&str> = entries
            .iter()
            .map(|e| e["package_id"].as_str().unwrap())
            .collect();
        assert_eq!(entry_ids, vec!["20"]);
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0]["package_id"], "10");
        assert_eq!(skipped[0]["assets"], 2);
        assert_eq!(skipped[0]["textures"], 1);
        assert!(
            skipped[0]["reason"]
                .as_str()
                .unwrap()
                .contains("no free page pair")
        );
        assert!(
            !h.output.join("10").exists(),
            "the copy the pass created must not stay behind"
        );
    }

    #[test]
    fn tree_full_keeps_earlier_staged_copy() {
        let mut h = SyntheticHarness::new("append-tree-full-keep");
        h.add("10", &[1], &[1, 2]);
        fs::create_dir_all(h.output.join("10")).unwrap();
        fs::write(h.output.join("10").join("10_0.db"), b"an earlier pass's text").unwrap();
        h.tree_full.insert("10".to_owned());
        let mut transform = FakeTransform::new(&[2], &[]);
        let (entries, skipped) = h.run_pass(&mut transform);
        let skipped_ids: Vec<&str> = skipped
            .iter()
            .map(|e| e["package_id"].as_str().unwrap())
            .collect();
        assert!(entries.is_empty());
        assert_eq!(skipped_ids, vec!["10"]);
        assert_eq!(
            fs::read(h.output.join("10").join("10_0.db")).unwrap(),
            b"an earlier pass's text"
        );
    }

    #[test]
    fn rerun_offers_nothing_already_staged() {
        let mut h = SyntheticHarness::new("append-rerun-staged");
        h.add("10", &[1], &[1, 2, 3]);
        let mut transform = FakeTransform::new(&[2, 3], &[]);
        let (entries, skipped) = h.run_pass(&mut transform);
        assert_eq!(entries[0]["assets"], 2);
        assert!(skipped.is_empty());
        let (again, skipped) = h.run_pass(&mut transform);
        assert!(again.is_empty());
        assert!(skipped.is_empty());
        assert_eq!(
            h.calls,
            vec![("10".to_owned(), vec![2, 3])],
            "a staged asset must not be appended a second time"
        );
    }

    #[test]
    fn rerun_appends_only_missing_assets() {
        let mut h = SyntheticHarness::new("append-rerun-missing");
        h.add("10", &[1], &[1, 2, 3]);
        let mut first = FakeTransform::new(&[2], &[]);
        h.run_pass(&mut first);
        let mut second = FakeTransform::new(&[2, 3], &[]);
        let (entries, _) = h.run_pass(&mut second);
        assert_eq!(
            h.calls,
            vec![("10".to_owned(), vec![2]), ("10".to_owned(), vec![3])]
        );
        assert_eq!(entries[0]["assets"], 1);
    }

    #[test]
    fn refused_assets_reported_beside_written_share() {
        let mut h = SyntheticHarness::new("append-refused-partial");
        h.add("10", &[1], &[1, 2, 3, 4]);
        h.refuse = [3, 4].into_iter().collect();
        let mut transform = FakeTransform::new(&[2, 3, 4], &[4]);
        let (entries, skipped) = h.run_pass(&mut transform);
        assert_eq!(entries[0]["assets"], 1);
        assert_eq!(skipped[0]["package_id"], "10");
        assert_eq!(skipped[0]["assets"], 2);
        assert_eq!(skipped[0]["textures"], 1);
    }

    #[test]
    fn rerun_reports_refused_asset_again() {
        let mut h = SyntheticHarness::new("append-rerun-refused");
        h.add("10", &[1], &[1, 2, 3]);
        h.refuse = [3].into_iter().collect();
        let mut transform = FakeTransform::new(&[2, 3], &[]);
        h.run_pass(&mut transform);
        let (entries, skipped) = h.run_pass(&mut transform);
        assert!(entries.is_empty());
        assert_eq!(skipped[0]["assets"], 1);
        assert_eq!(skipped[0]["reason"], "no asset could be re-encoded");
        assert!(
            h.output.join("10").is_dir(),
            "the first run's copy holds its appends"
        );
    }

    #[test]
    fn nothing_appended_when_all_refused() {
        let mut h = SyntheticHarness::new("append-all-refused");
        h.add("10", &[1], &[1, 2]);
        h.refuse = [2].into_iter().collect();
        let mut transform = FakeTransform::new(&[2], &[]);
        let (entries, skipped) = h.run_pass(&mut transform);
        assert!(entries.is_empty());
        assert_eq!(skipped[0]["reason"], "no asset could be re-encoded");
        assert!(!h.output.join("10").exists());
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
    add_prime_only_with(
        &mut RealBackend,
        game,
        apk,
        transform,
        work,
        output,
        skip,
        log,
    )
}

#[allow(clippy::too_many_arguments)]
fn add_prime_only_with<B: PrimeAppendBackend, T: PrimeTransform>(
    backend: &mut B,
    game: &Path,
    apk: &Path,
    transform: &mut T,
    work: &Path,
    output: &Path,
    skip: &HashSet<String>,
    log: &mut dyn FnMut(String),
) -> Result<(Vec<Value>, Vec<Value>), PyError> {
    let root = game.join("WXQ_Data").join("Package").join("builtin");
    let indexes = backend.extract_prime(apk, None, &work.join("prime-index"), true)?;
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
        let Ok(index) = backend.open_package(index_dir) else {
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
        let device = match backend.open_package(&device_dir) {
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
            match backend.open_package(&staged_dir) {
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
            backend.extract_prime(apk, Some(&ids), &work.join("prime"), false)?.shift_remove(package_id)
        else {
            log(format!(
                "package {package_id}: the APK index lists it but the package is not there"
            ));
            continue;
        };
        let prime = backend.open_package(&prime_dir)?;
        let slots = backend.build_slot_map(&prime.inner)?;
        let mut assets: Vec<(u64, Vec<u8>)> = Vec::new();
        let mut order: Vec<u64> = wanted.into_iter().collect();
        order.sort_unstable();
        for file_hash in order {
            let raw = if backend.has_slot(&slots, file_hash) {
                backend.read_raw(&prime.inner, &slots, file_hash)?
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
        if device.shard_count != 1 {
            let reason = format!("its device copy has {} shards", device.shard_count);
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
        let target = backend.package_output(&device.inner, output)?;
        let written =
            match backend.add_assets(package_id, &target, &assets, &prime.inner, &slots, log) {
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
