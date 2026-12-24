//! Count untranslated Chinese in catalogued tables and allowed Official recommendation lineups.
//!
//! Port of `tools/research/census_catalog.py`:
//! `census_catalog --game <game-dir> --apk <apk> --work <scratch-dir> --output <json> [--overlay <staged-dir>]`
//!
//! Optional `--overlay <staged-dir>` checks a staged patch against the same pristine layer,
//! reading the actual effective bytes without translating them again. No game, catalog, or staged
//! bytes are modified. Creator nicknames (`Provider`/`Author`) stay as written.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::LazyLock;

use hokace_core::{
    build_device_patch,
    catalog::CatalogData,
    catalog_supplement::Supplement,
    config_bin::{self, ROW_FIELD, Value as ConfigValue},
    extra_text, languages, lineup_codes, package_rebuild, protobuf, qts_relocate,
    scan::{self, Package},
    translation,
};
use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Map, Value, json};

type Check<T> = Result<T, Box<dyn Error>>;

const OFFICIAL_LINEUPS: u64 = 0xF79F_B1A2_13A9_DA90;

const USAGE: &str = "Usage: census_catalog --game <game-dir> --apk <apk> --work <scratch-dir> --output <json> [--overlay <staged-dir>]";

static TOKENS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{[^{}]*\}").expect("valid token regex"));

#[derive(Debug, Clone)]
struct CensusArgs {
    game: PathBuf,
    apk: PathBuf,
    work: PathBuf,
    output: PathBuf,
    overlay: Option<PathBuf>,
}

#[derive(Debug, Default)]
struct StringRecord {
    tables: Vec<String>,
    packages: Vec<String>,
    rows: usize,
    example_key: String,
}

impl StringRecord {
    fn to_json(&self) -> Value {
        json!({
            "tables": self.tables,
            "packages": self.packages,
            "rows": self.rows,
            "example_key": self.example_key,
        })
    }
}

fn strip_tokens(text: &str) -> Cow<'_, str> {
    TOKENS.replace_all(text, |caps: &regex::Captures<'_>| {
        let token = caps.get(0).map_or("", |m| m.as_str());
        translation::brace_key_value(token)
            .map_or("", |(_, rhs)| rhs)
            .to_owned()
    })
}

/// Provider (row field 19) and Author (OneLineup field 2) identify creators and stay as written.
fn lineup_nicknames(raw: &[u8]) -> Check<HashSet<String>> {
    let mut names = HashSet::new();
    let code_field = lineup_codes::lineup_bin(OFFICIAL_LINEUPS)
        .expect("OFFICIAL_LINEUPS is registered in LINEUP_BINS")
        .code_field;
    for entry in config_bin::fields(raw)? {
        if entry.number != ROW_FIELD || entry.wire != 2 {
            continue;
        }
        let ConfigValue::Bytes(row) = entry.value else {
            continue;
        };
        for inner in config_bin::fields(&row)? {
            if inner.wire != 2 {
                continue;
            }
            let ConfigValue::Bytes(value) = inner.value else {
                continue;
            };
            if inner.number == 19 {
                names.insert(String::from_utf8(value)?);
            } else if inner.number == code_field {
                let decoded = lineup_codes::decode_code(&value)?;
                for field in config_bin::fields(&decoded)? {
                    if field.number == 2
                        && field.wire == 2
                        && let ConfigValue::Bytes(author) = field.value
                    {
                        names.insert(String::from_utf8(author)?);
                    }
                }
            }
        }
    }
    Ok(names)
}

fn iter_i18n_records(data: &[u8]) -> Check<Vec<(&str, &str)>> {
    let mut records = Vec::new();
    for outer in protobuf::localization_fields(data) {
        let outer = outer?;
        let mut key: Option<&str> = None;
        let mut text: Option<&str> = None;
        for inner in protobuf::localization_fields(outer.payload) {
            let inner = inner?;
            let decoded = std::str::from_utf8(inner.payload)?;
            match inner.tag {
                10 => key = Some(decoded),
                18 => text = Some(decoded),
                _ => {}
            }
        }
        let key = key.ok_or("missing localization key field 10")?;
        let text = text.ok_or("missing localization text field 18")?;
        records.push((key, text));
    }
    Ok(records)
}

fn record_string(
    store: &mut BTreeMap<String, StringRecord>,
    source: &str,
    package: &str,
    asset: u64,
    key: &str,
) {
    let row = store
        .entry(source.to_owned())
        .or_insert_with(|| StringRecord {
            tables: Vec::new(),
            packages: Vec::new(),
            rows: 0,
            example_key: key.to_owned(),
        });
    let table_hex = format!("{asset:016X}");
    if !row.tables.contains(&table_hex) {
        row.tables.push(table_hex);
    }
    if !row.packages.iter().any(|existing| existing == package) {
        row.packages.push(package.to_owned());
    }
    row.rows += 1;
}

fn collect_numeric_dirs(dir: &Path, out: &mut HashSet<String>) -> Check<()> {
    if !dir.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit()) {
            out.insert(name);
        }
    }
    Ok(())
}

fn counter_to_json(counts: &IndexMap<String, usize>) -> Value {
    let map: Map<String, Value> = counts
        .iter()
        .map(|(k, v)| (k.clone(), json!(v)))
        .collect();
    Value::Object(map)
}

fn records_to_json(store: &BTreeMap<String, StringRecord>) -> Value {
    let map: Map<String, Value> = store
        .iter()
        .map(|(k, v)| (k.clone(), v.to_json()))
        .collect();
    Value::Object(map)
}

fn run_census(args: &CensusArgs, catalogs: &IndexMap<&'static str, CatalogData>) -> Check<Value> {
    let text_views: IndexMap<&'static str, translation::Catalog> = catalogs
        .iter()
        .map(|(&code, catalog)| (code, catalog.text_view()))
        .collect();

    let mut counts: IndexMap<&'static str, IndexMap<String, usize>> = catalogs
        .keys()
        .map(|&code| (code, IndexMap::new()))
        .collect();
    let mut unknown: IndexMap<&'static str, BTreeMap<String, StringRecord>> = catalogs
        .keys()
        .map(|&code| (code, BTreeMap::new()))
        .collect();
    let mut chinese: IndexMap<&'static str, BTreeMap<String, StringRecord>> = catalogs
        .keys()
        .map(|&code| (code, BTreeMap::new()))
        .collect();
    let mut lineups: IndexMap<&'static str, Value> = catalogs
        .keys()
        .map(|&code| (code, json!({})))
        .collect();
    let mut tables: IndexMap<&'static str, usize> = IndexMap::new();
    let mut refused: Vec<Value> = Vec::new();

    let prime_dir = args.work.join("prime");
    let prime = package_rebuild::extract_prime(&args.apk, None, &prime_dir, true)?;

    let layer = args.game.join("WXQ_Data/Package/builtin");
    let mut folders = HashSet::new();
    collect_numeric_dirs(&layer, &mut folders)?;
    if let Some(overlay) = &args.overlay {
        collect_numeric_dirs(overlay, &mut folders)?;
    }

    let mut known: HashSet<u64> = HashSet::new();
    for catalog in catalogs.values() {
        for &hash in &catalog.known {
            if let Ok(hash_u64) = u64::try_from(hash) {
                known.insert(hash_u64);
            }
        }
    }
    let mut wanted = known;
    wanted.insert(OFFICIAL_LINEUPS);

    let mut all_packages: Vec<String> = folders
        .union(&prime.keys().cloned().collect())
        .cloned()
        .collect();
    all_packages.sort_by_key(|name| name.parse::<u64>().unwrap_or(u64::MAX));

    let en_view = text_views
        .get("en")
        .or_else(|| text_views.values().next())
        .ok_or("at least one catalog is required")?;

    for package in all_packages {
        let mut override_dir = layer.join(&package);
        if let Some(overlay) = &args.overlay {
            let candidate = overlay.join(&package);
            if candidate.join(format!("{package}.db")).is_file() {
                override_dir = candidate;
            }
        }
        let override_pkg = if override_dir.join(format!("{package}.db")).is_file() {
            Some(Package::open(&override_dir)?)
        } else {
            None
        };
        let mut prime_pkg = match prime.get(&package) {
            Some(dir) => Some(Package::open(dir)?),
            None => None,
        };

        let override_entries: HashSet<u64> = override_pkg
            .as_ref()
            .map(|pkg| pkg.entries.keys().copied().collect())
            .unwrap_or_default();
        let prime_entries: HashSet<u64> = prime_pkg
            .as_ref()
            .map(|pkg| pkg.entries.keys().copied().collect())
            .unwrap_or_default();

        let override_assets: BTreeSet<u64> = override_entries
            .intersection(&wanted)
            .copied()
            .collect();
        let prime_known: BTreeSet<u64> = prime_entries
            .difference(&override_entries)
            .copied()
            .filter(|hash| wanted.contains(hash))
            .collect();

        if !prime_known.is_empty() {
            let only = HashSet::from([package.clone()]);
            let full = package_rebuild::extract_prime(&args.apk, Some(&only), &prime_dir, false)?;
            let full_dir = full
                .get(&package)
                .ok_or_else(|| format!("APK missing prime package {package}"))?;
            prime_pkg = Some(Package::open(full_dir)?);
        }

        let any_assets = !override_assets.is_empty() || !prime_known.is_empty();
        let sources: [(&'static str, Option<&Package>, BTreeSet<u64>); 2] = [
            ("override", override_pkg.as_ref(), override_assets),
            ("prime_only", prime_pkg.as_ref(), prime_known),
        ];

        for (layer_name, source_pkg, assets) in sources {
            if assets.is_empty() {
                continue;
            }
            let Some(source_pkg) = source_pkg else {
                continue;
            };
            let slots = scan::build_slot_map(source_pkg, &mut Vec::new())?;
            for asset in assets {
                let raw = qts_relocate::read_raw(source_pkg, &slots, asset)?.ok_or_else(|| {
                    format!("Unreadable catalog table: {package}/{asset:016X}")
                })?;

                if asset == OFFICIAL_LINEUPS {
                    let texts = lineup_codes::strings(asset, &raw)?;
                    let nicknames = lineup_nicknames(&raw)?;
                    let distinct_texts: HashSet<&str> = texts.iter().map(String::as_str).collect();
                    let nickname_count = distinct_texts
                        .iter()
                        .filter(|&&t| nicknames.contains(t))
                        .count();
                    for (&code, catalog) in catalogs {
                        let mut missing: IndexMap<String, usize> = IndexMap::new();
                        let mut remaining: IndexMap<String, usize> = IndexMap::new();
                        for text in &texts {
                            if nicknames.contains(text) {
                                continue;
                            }
                            *remaining.entry(text.clone()).or_insert(0) += 1;
                            if extra_text::official(catalog, text).is_none() {
                                *missing.entry(text.clone()).or_insert(0) += 1;
                            }
                        }
                        let remaining_json = if args.overlay.is_some() {
                            counter_to_json(&remaining)
                        } else {
                            Value::Null
                        };
                        lineups.insert(
                            code,
                            json!({
                                "layer": layer_name,
                                "chinese_fields": texts.len(),
                                "distinct_chinese": distinct_texts.len(),
                                "nickname_count": nickname_count,
                                "missing": counter_to_json(&missing),
                                "remaining_chinese": remaining_json,
                            }),
                        );
                    }
                    continue;
                }

                if let Err(error) = translation::translate_table(&raw, asset, en_view, false) {
                    if error.python_class() == "ProtobufError" {
                        refused.push(json!({
                            "package": package,
                            "asset": format!("{asset:016X}"),
                            "layer": layer_name,
                            "reason": error.to_string(),
                        }));
                        continue;
                    }
                    return Err(Box::new(error));
                }

                *tables.entry(layer_name).or_insert(0) += 1;
                let raw_records = iter_i18n_records(&raw)?;
                for (&code, catalog) in catalogs {
                    let translated =
                        translation::translate_table(&raw, asset, &text_views[code], true)?;
                    let lang_counts = counts.get_mut(code).expect("language initialized");
                    for (metric, count) in translated.counts {
                        *lang_counts.entry(metric.to_owned()).or_insert(0) += count;
                    }
                    let lang_unknown = unknown.get_mut(code).expect("language initialized");
                    for &(key, text) in &raw_records {
                        if translation::contains_cjk(&strip_tokens(text))
                            && catalog.lookup(i128::from(asset), key, text).is_none()
                        {
                            record_string(lang_unknown, text, &package, asset, key);
                        }
                    }
                    let effective = if args.overlay.is_some() {
                        raw.as_slice()
                    } else {
                        translated.output.as_deref().unwrap_or(&[])
                    };
                    let lang_chinese = chinese.get_mut(code).expect("language initialized");
                    for (key, text) in iter_i18n_records(effective)? {
                        if translation::contains_cjk(&strip_tokens(text)) {
                            record_string(lang_chinese, text, &package, asset, key);
                        }
                    }
                }
            }
        }

        if any_assets {
            let summary: Map<String, Value> = tables
                .iter()
                .map(|(&k, &v)| (k.to_owned(), json!(v)))
                .collect();
            println!("Package {package}: {}", Value::Object(summary));
        }
    }

    let tables_json: Map<String, Value> = tables
        .iter()
        .map(|(&k, &v)| (k.to_owned(), json!(v)))
        .collect();
    let mut languages_json = Map::new();
    for &code in catalogs.keys() {
        let lang_unknown = &unknown[code];
        let lang_chinese = &chinese[code];
        let total_rows: usize = lang_unknown.values().map(|row| row.rows).sum();
        languages_json.insert(
            code.to_owned(),
            json!({
                "counts": counter_to_json(&counts[code]),
                "distinct": lang_unknown.len(),
                "rows": total_rows,
                "strings": records_to_json(lang_unknown),
                "official_lineups": lineups[code],
                "remaining_chinese": records_to_json(lang_chinese),
            }),
        );
    }

    let report = json!({
        "source": args.game.display().to_string(),
        "overlay": args.overlay.as_ref().map(|p| p.display().to_string()),
        "catalog_tables_read": Value::Object(tables_json),
        "refused": refused,
        "languages": Value::Object(languages_json),
    });

    if let Some(parent) = args.output.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let mut serialized = serde_json::to_string_pretty(&report)?;
    serialized.push('\n');
    fs::write(&args.output, serialized)?;

    Ok(report)
}

fn resources_dir() -> PathBuf {
    let local = PathBuf::from("resources");
    if local.join("catalog_supplement").is_dir() {
        return local;
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../resources")
}

fn parse_args<I>(args: I) -> Result<Option<CensusArgs>, &'static str>
where
    I: IntoIterator<Item = std::ffi::OsString>,
{
    let mut iter = args.into_iter();
    let mut game = None;
    let mut apk = None;
    let mut work = None;
    let mut output = None;
    let mut overlay = None;

    while let Some(flag) = iter.next() {
        match flag.to_str() {
            Some("-h" | "--help") => return Ok(None),
            Some("--game") => game = Some(PathBuf::from(iter.next().ok_or(USAGE)?)),
            Some("--apk") => apk = Some(PathBuf::from(iter.next().ok_or(USAGE)?)),
            Some("--work") => work = Some(PathBuf::from(iter.next().ok_or(USAGE)?)),
            Some("--output") => output = Some(PathBuf::from(iter.next().ok_or(USAGE)?)),
            Some("--overlay") => overlay = Some(PathBuf::from(iter.next().ok_or(USAGE)?)),
            _ => return Err(USAGE),
        }
    }

    Ok(Some(CensusArgs {
        game: game.ok_or(USAGE)?,
        apk: apk.ok_or(USAGE)?,
        work: work.ok_or(USAGE)?,
        output: output.ok_or(USAGE)?,
        overlay,
    }))
}

fn run() -> Check<ExitCode> {
    let Some(args) = parse_args(std::env::args_os().skip(1))? else {
        println!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    };

    let resources = resources_dir();
    let supplement = Supplement::load(&resources.join("catalog_supplement"))?;
    let mut catalogs = IndexMap::new();
    for language in languages::LANGUAGES {
        let loaded =
            build_device_patch::load_catalog(&resources.join(language.catalog), &supplement)?;
        catalogs.insert(language.code, loaded.catalog);
    }

    let report = run_census(&args, &catalogs)?;
    for &code in catalogs.keys() {
        let lang = &report["languages"][code];
        let summary = json!({
            "counts": lang["counts"],
            "distinct": lang["distinct"],
            "rows": lang["rows"],
        });
        let remaining_count = lang["remaining_chinese"]
            .as_object()
            .map_or(0, Map::len);
        println!("{code} {summary} remaining Chinese: {remaining_count}");
        println!("{code} Official lineups: {}", lang["official_lineups"]);
    }

    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    run().unwrap_or_else(|error| {
        eprintln!("{error}");
        ExitCode::from(if error.to_string() == USAGE { 2 } else { 1 })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hokace_core::config_bin::{CHECKSUM_FIELD, DIGEST_FIELD, Field, INDEX_FIELD};
    use hokace_core::protobuf::Record;
    use hokace_core::qts_insert::{self, CHUNK_SIZE_AT, RAW_LENGTH_AT};
    use hokace_core::qts_relocate::{LEAF_TYPE, PAGE, Shard};

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> std::io::Result<Self> {
            let path = std::env::temp_dir().join(format!(
                "hokace-census-catalog-{}",
                hokace_core::pyos::random_hex()
            ));
            fs::create_dir_all(&path)?;
            Ok(Self(path))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_words(data: &mut [u8], offset: usize, values: &[u32]) {
        for (bytes, value) in data[offset..].as_chunks_mut::<4>().0.iter_mut().zip(values) {
            bytes.copy_from_slice(&value.to_le_bytes());
        }
    }

    fn write_u16(data: &mut [u8], offset: usize, value: u16) {
        data[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u32(data: &mut [u8], offset: usize, value: u32) {
        data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn write_i32(data: &mut [u8], offset: usize, value: i32) {
        data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u64(data: &mut [u8], offset: usize, value: u64) {
        data[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
    }

    fn read_u32(data: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes(data[offset..offset + 4].try_into().expect("4 bytes"))
    }

    fn one_leaf_shard(path: &Path) -> std::io::Result<()> {
        const NIL: u32 = u32::MAX;
        const TABLE: usize = 0x1a000;
        const TABLE_SIZE: u32 = 0x318;
        const DATA: u32 = 0x1b000;
        let page_bytes = PAGE as usize;

        let mut data = vec![0u8; DATA as usize];
        write_words(&mut data, 0x08, &[DATA, DATA, 0x1000, 0x1000, 0x3000, NIL]);
        write_words(
            &mut data,
            0x30,
            &[TABLE as u32, TABLE_SIZE, TABLE as u32, TABLE_SIZE],
        );
        for offset in [0x1000usize, 0x2000usize] {
            write_words(
                &mut data,
                offset + page_bytes - 16,
                &[0x1000, NIL, NIL, LEAF_TYPE << 16],
            );
        }
        write_words(&mut data, TABLE, &[0x20, 1, 1, 0, 5, 0x20]);
        write_words(
            &mut data,
            TABLE + 24,
            &[0x1000, 0x1000, 0x2000, NIL, NIL, NIL],
        );
        fs::write(path, data)
    }

    fn build_synthetic_package(
        package_dir: &Path,
        package_id: &str,
        assets: &[(u64, u64, u16, &[u8])],
    ) -> Check<()> {
        fs::create_dir_all(package_dir)?;
        let index_path = package_dir.join(format!("{package_id}.db"));
        let shard_path = package_dir.join(format!("{package_id}_0.db"));
        one_leaf_shard(&index_path)?;
        one_leaf_shard(&shard_path)?;
        let mut index = Shard::open(&index_path)?;
        let mut shard = Shard::open(&shard_path)?;

        let head_size: usize = 60;
        let entry_size: usize = 28 + head_size + 8;
        for &(file_hash, hash1, compression, raw) in assets {
            let payload = qts_insert::encode(raw, compression)?
                .ok_or("unsupported compression in synthetic fixture")?;
            let trailer = (32 + payload.len() + 3) & !3;
            let mut slot_buf = vec![0u8; trailer + 16];
            write_u32(&mut slot_buf, 0, 0);
            write_i32(&mut slot_buf, 4, -1);
            write_u32(&mut slot_buf, 8, (trailer + 16) as u32);
            write_u64(&mut slot_buf, 12, hash1);
            write_u32(&mut slot_buf, 20, 16);
            write_u32(&mut slot_buf, 24, (payload.len() + 4) as u32);
            write_u32(&mut slot_buf, 28, raw.len() as u32);
            slot_buf[32..32 + payload.len()].copy_from_slice(&payload);
            write_u64(&mut slot_buf, trailer, file_hash);
            write_u32(&mut slot_buf, trailer + 8, 0);
            write_u32(&mut slot_buf, trailer + 12, 0);
            shard.append_record(&slot_buf, (hash1 & 0xFFFF_FFFF) as u32)?;

            let mut rec = vec![0u8; entry_size];
            write_u32(&mut rec, 0, 0);
            write_i32(&mut rec, 4, -1);
            write_u32(&mut rec, 8, entry_size as u32);
            write_u64(&mut rec, 12, hash1);
            write_u32(&mut rec, 24, head_size as u32);
            write_u16(&mut rec, 28 + head_size - 8, compression);
            write_u64(&mut rec, 28 + head_size, file_hash);
            write_u32(&mut rec, RAW_LENGTH_AT, raw.len() as u32);
            write_u32(&mut rec, head_size + CHUNK_SIZE_AT, raw.len() as u32);
            let key = read_u32(&rec, 12);
            index.append_record(&rec, key)?;
        }
        shard.save()?;
        index.save()?;
        Ok(())
    }

    fn write_stored_zip(path: &Path, entries: &[(&str, &[u8])]) -> std::io::Result<()> {
        let mut archive = Vec::new();
        let mut central = Vec::new();
        for &(name, data) in entries {
            let offset = archive.len() as u32;
            let mut crc = flate2::Crc::new();
            crc.update(data);
            let crc32 = crc.sum();
            let size = data.len() as u32;
            let name_bytes = name.as_bytes();
            let name_len = name_bytes.len() as u16;

            // Local file header
            archive.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            archive.extend_from_slice(&20u16.to_le_bytes());
            archive.extend_from_slice(&0u16.to_le_bytes());
            archive.extend_from_slice(&0u16.to_le_bytes()); // stored
            archive.extend_from_slice(&0u16.to_le_bytes());
            archive.extend_from_slice(&0u16.to_le_bytes());
            archive.extend_from_slice(&crc32.to_le_bytes());
            archive.extend_from_slice(&size.to_le_bytes());
            archive.extend_from_slice(&size.to_le_bytes());
            archive.extend_from_slice(&name_len.to_le_bytes());
            archive.extend_from_slice(&0u16.to_le_bytes());
            archive.extend_from_slice(name_bytes);
            archive.extend_from_slice(data);

            // Central directory header
            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&crc32.to_le_bytes());
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&name_len.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name_bytes);
        }
        let cd_offset = archive.len() as u32;
        let cd_size = central.len() as u32;
        let count = entries.len() as u16;
        archive.extend_from_slice(&central);

        // End of central directory
        archive.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&count.to_le_bytes());
        archive.extend_from_slice(&count.to_le_bytes());
        archive.extend_from_slice(&cd_size.to_le_bytes());
        archive.extend_from_slice(&cd_offset.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());

        fs::write(path, archive)
    }

    fn build_official_lineup_bin(
        provider: &str,
        author: &str,
        title: &str,
        description: &str,
    ) -> Vec<u8> {
        let one_lineup = config_bin::encode(&[
            Field {
                number: 1,
                wire: 2,
                value: ConfigValue::Bytes(title.as_bytes().to_vec()),
            },
            Field {
                number: 2,
                wire: 2,
                value: ConfigValue::Bytes(author.as_bytes().to_vec()),
            },
            Field {
                number: 5,
                wire: 2,
                value: ConfigValue::Bytes(description.as_bytes().to_vec()),
            },
        ])
        .expect("encode OneLineup");
        let share_code = lineup_codes::encode_code(&one_lineup);
        let row = config_bin::encode(&[
            Field {
                number: 4,
                wire: 2,
                value: ConfigValue::Bytes(share_code),
            },
            Field {
                number: 19,
                wire: 2,
                value: ConfigValue::Bytes(provider.as_bytes().to_vec()),
            },
        ])
        .expect("encode row");
        let entries = vec![
            Field {
                number: DIGEST_FIELD,
                wire: 2,
                value: ConfigValue::Bytes(Vec::new()),
            },
            Field {
                number: ROW_FIELD,
                wire: 2,
                value: ConfigValue::Bytes(row),
            },
            Field {
                number: INDEX_FIELD,
                wire: 2,
                value: ConfigValue::Bytes(Vec::new()),
            },
            Field {
                number: CHECKSUM_FIELD,
                wire: 0,
                value: ConfigValue::Int(0),
            },
        ];
        config_bin::encode(&config_bin::reseal(&entries).expect("reseal")).expect("encode bin")
    }

    fn synthetic_catalog(
        table_hashes: &[u64],
        unique: &[(&str, &str)],
    ) -> CatalogData {
        let unique_map: Map<String, Value> = unique
            .iter()
            .map(|&(k, v)| (k.to_owned(), Value::String(v.to_owned())))
            .collect();
        let hashes: Vec<Value> = table_hashes
            .iter()
            .map(|h| Value::String(format!("{h:016X}")))
            .collect();
        let data = json!({
            "schema": 1,
            "unique": Value::Object(unique_map),
            "contextual": [],
            "table_hashes": hashes,
            "graphics": [],
        });
        CatalogData::from_value(&data).expect("valid synthetic catalog")
    }

    #[test]
    fn lineup_nicknames_extracts_provider_and_author_only() {
        let bin = build_official_lineup_bin("主播小明", "作者老王", "热门阵容", "强力连胜运营");
        let names = lineup_nicknames(&bin).expect("extract nicknames");
        assert!(names.contains("主播小明"));
        assert!(names.contains("作者老王"));
        assert!(!names.contains("热门阵容"));
        assert!(!names.contains("强力连胜运营"));
        assert_eq!(names.len(), 2);
    }

    #[test]
    fn census_scans_synthetic_packages_and_builds_report() {
        let scratch = Scratch::new().expect("create scratch");
        let game_dir = scratch.0.join("game");
        let builtin_dir = game_dir.join("WXQ_Data/Package/builtin");
        let work_dir = scratch.0.join("work");
        let apk_path = scratch.0.join("game.apk");
        let output_path = scratch.0.join("out/census.json");

        let table_override = 0x1111_2222_3333_4444u64;
        let table_bad = 0x1111_2222_3333_5555u64;
        let table_prime = 0x2222_3333_4444_5555u64;

        let override_i18n = protobuf::serialize_i18n([
            Record {
                key: "k_known",
                translation: "已知文本",
            },
            Record {
                key: "k_unknown",
                translation: "{Token}未知文本",
            },
            Record {
                key: "k_token_only",
                translation: "{能量}",
            },
        ]);
        let bad_i18n = b"\x08\x01\xff\xff".as_slice();
        let lineup_bin =
            build_official_lineup_bin("主播小明", "作者老王", "热门阵容", "未翻译说明");

        build_synthetic_package(
            &builtin_dir.join("1"),
            "1",
            &[
                (table_override, 0x0001_0001, 1, &override_i18n),
                (table_bad, 0x0001_0002, 1, bad_i18n),
                (OFFICIAL_LINEUPS, 0x0001_0003, 1, &lineup_bin),
            ],
        )
        .expect("build override pkg 1");

        // Build prime-only package 2 and pack it into a synthetic APK.
        let prime_src = scratch.0.join("prime_src/2");
        let prime_i18n = protobuf::serialize_i18n([Record {
            key: "k_prime",
            translation: "底包独有文本",
        }]);
        build_synthetic_package(&prime_src, "2", &[(table_prime, 0x0002_0001, 1, &prime_i18n)])
            .expect("build prime pkg 2");
        let db_idx = fs::read(prime_src.join("2.db")).expect("read 2.db");
        let db_shard = fs::read(prime_src.join("2_0.db")).expect("read 2_0.db");
        write_stored_zip(
            &apk_path,
            &[
                ("assets/bin/Data/Package/builtin/2/2.db", &db_idx),
                ("assets/bin/Data/Package/builtin/2/2_0.db", &db_shard),
            ],
        )
        .expect("write synthetic apk");

        let mut catalogs = IndexMap::new();
        catalogs.insert(
            "en",
            synthetic_catalog(
                &[table_override, table_bad, table_prime],
                &[("已知文本", "Known Text"), ("热门阵容", "Hot Lineup")],
            ),
        );
        catalogs.insert(
            "id",
            synthetic_catalog(
                &[table_override, table_bad, table_prime],
                &[
                    ("已知文本", "Teks Dikenal"),
                    ("热门阵容", "Formasi Populer"),
                    ("底包独有文本", "Teks Paket Utama"),
                ],
            ),
        );

        let args = CensusArgs {
            game: game_dir.clone(),
            apk: apk_path.clone(),
            work: work_dir.clone(),
            output: output_path.clone(),
            overlay: None,
        };
        let report = run_census(&args, &catalogs).expect("run_census without overlay");

        assert_eq!(report["catalog_tables_read"]["override"], 1);
        assert_eq!(report["catalog_tables_read"]["prime_only"], 1);
        assert_eq!(report["refused"].as_array().expect("refused array").len(), 1);
        assert_eq!(report["refused"][0]["asset"], format!("{table_bad:016X}"));

        // EN: 2 unknown Chinese strings ("{Token}未知文本", "底包独有文本"); "{能量}" stripped to "".
        let en = &report["languages"]["en"];
        assert_eq!(en["distinct"], 2);
        assert_eq!(en["rows"], 2);
        assert!(en["strings"].get("{Token}未知文本").is_some());
        assert!(en["strings"].get("底包独有文本").is_some());
        assert!(en["strings"].get("{能量}").is_none());
        assert_eq!(en["remaining_chinese"].as_object().expect("en remaining").len(), 2);

        // EN Official lineups: nicknames excluded from missing; remaining_chinese is null without overlay.
        let en_lineups = &en["official_lineups"];
        assert_eq!(en_lineups["layer"], "override");
        assert_eq!(en_lineups["chinese_fields"], 4);
        assert_eq!(en_lineups["distinct_chinese"], 4);
        assert_eq!(en_lineups["nickname_count"], 2);
        assert_eq!(en_lineups["missing"]["未翻译说明"], 1);
        assert!(en_lineups["missing"].get("主播小明").is_none());
        assert!(en_lineups["missing"].get("作者老王").is_none());
        assert!(en_lineups["missing"].get("热门阵容").is_none());
        assert!(en_lineups["remaining_chinese"].is_null());

        // ID: prime-only string is known in ID, so only 1 unknown string remains.
        let id = &report["languages"]["id"];
        assert_eq!(id["distinct"], 1);
        assert_eq!(id["rows"], 1);
        assert!(id["strings"].get("{Token}未知文本").is_some());

        // Output JSON file was written and matches the returned report.
        let on_disk: Value =
            serde_json::from_str(&fs::read_to_string(&output_path).expect("read output json"))
                .expect("valid json on disk");
        assert_eq!(on_disk, report);

        // Overlay mode: checks effective raw bytes and populates lineup remaining_chinese.
        let overlay_dir = scratch.0.join("overlay");
        fs::create_dir_all(&overlay_dir).expect("create overlay");
        let overlay_output = scratch.0.join("out/census_overlay.json");
        let overlay_args = CensusArgs {
            game: game_dir,
            apk: apk_path,
            work: work_dir,
            output: overlay_output,
            overlay: Some(overlay_dir),
        };
        let overlay_report = run_census(&overlay_args, &catalogs).expect("run_census with overlay");
        let en_overlay_lineups = &overlay_report["languages"]["en"]["official_lineups"];
        assert_eq!(en_overlay_lineups["remaining_chinese"]["热门阵容"], 1);
        assert_eq!(en_overlay_lineups["remaining_chinese"]["未翻译说明"], 1);
        assert!(en_overlay_lineups["remaining_chinese"].get("主播小明").is_none());
    }

    #[test]
    fn strip_tokens_keeps_colon_display_values_visible() {
        assert_eq!(strip_tokens("{能量}"), "");
        assert_eq!(strip_tokens("{推演战术:-5}"), "-5");
        assert_eq!(
            strip_tokens("Obtain 1 ({bool_k:（未获得）|（已获得）})"),
            "Obtain 1 (（未获得）|（已获得）)"
        );
        assert_eq!(
            strip_tokens("Obtain 1 ({bool_k:(Not Obtained)|(Obtained)})"),
            "Obtain 1 ((Not Obtained)|(Obtained))"
        );
    }
}
