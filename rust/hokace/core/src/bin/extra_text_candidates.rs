//! Measure extra-text candidate config assets that are not in the allowlist: where they live,
//! and what a cycle wins.
//!
//! Port of `tools/research/extra_text_candidates.py`:
//! `extra_text_candidates --game <dump> [--candidate <hex>]`
//!
//! `--game` is a session dump: the folder holding `WXQ_Data/Package/builtin`, or `builtin` itself.
//! The catalog is read, never written, and no game or catalog files are modified.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hokace_core::{
    build_device_patch,
    catalog::CatalogData,
    catalog_supplement::Supplement,
    extra_text, languages, lineup_codes, pb_text, qts_relocate,
    scan::{self, Package},
};
use indexmap::IndexMap;

type Check<T> = Result<T, Box<dyn Error>>;

const USAGE: &str = "Usage: extra_text_candidates --game <dump> [--candidate <hex>]";

#[derive(Debug, Default, PartialEq, Eq)]
struct Measurement {
    raw: Option<usize>,
    fields: usize,
    distinct: usize,
    covered: usize,
    rewrites: u64,
    planned: usize,
    selected: bool,
    note: String,
}

fn is_numeric_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit())
}

/// The `builtin` folder holding the packages, from a session or game dir.
fn find_dump(candidate: &Path) -> Option<PathBuf> {
    let candidates = [
        candidate.to_path_buf(),
        candidate.join("game/WXQ_Data/Package"),
        candidate.join("WXQ_Data/Package"),
    ];
    for path in candidates {
        let builtin = if path.file_name().and_then(|n| n.to_str()) == Some("builtin") {
            path
        } else {
            path.join("builtin")
        };
        if !builtin.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(&builtin) else {
            continue;
        };
        if entries.flatten().any(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(is_numeric_name)
        }) {
            return Some(builtin);
        }
    }
    None
}

/// Every readable package in the dump, by id in numeric order.
fn packages_of(builtin: &Path) -> IndexMap<String, Package> {
    let Ok(entries) = fs::read_dir(builtin) else {
        return IndexMap::new();
    };
    let mut dirs: Vec<(u64, String, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_dir() {
                return None;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if !is_numeric_name(&name) {
                return None;
            }
            let id = name.parse::<u64>().ok()?;
            Some((id, name, path))
        })
        .collect();
    dirs.sort_by_key(|(id, _, _)| *id);

    let mut found = IndexMap::new();
    for (_, name, dir) in dirs {
        if let Ok(package) = Package::open(&dir) {
            found.insert(name, package);
        }
    }
    found
}

/// For each wanted hash, the ids of the packages whose index carries it.
fn locate(packages: &IndexMap<String, Package>, hashes: &HashSet<u64>) -> HashMap<u64, Vec<String>> {
    let mut where_found: HashMap<u64, Vec<String>> = HashMap::new();
    for (package_id, package) in packages {
        for &file_hash in package.entries.keys() {
            if hashes.contains(&file_hash) {
                where_found
                    .entry(file_hash)
                    .or_default()
                    .push(package_id.clone());
            }
        }
    }
    where_found
}

/// What a rewrite of one asset would look at, what the catalog covers, and what it would change.
fn measure(
    package: &Package,
    file_hash: u64,
    catalog: &CatalogData,
    skip: &HashSet<i128>,
) -> Check<Measurement> {
    let mut row = Measurement::default();
    let entry = package
        .entries
        .get(&file_hash)
        .ok_or_else(|| format!("asset {file_hash:016X} not in package {}", package.package_id))?;
    let slots = scan::build_slot_map(package, &mut Vec::new())?;
    let Some(raw) = qts_relocate::read_raw(package, &slots, file_hash)? else {
        row.note = format!("unreadable at compression {}", entry.compression);
        return Ok(row);
    };
    row.raw = Some(raw.len());

    let (strings, changed) = if lineup_codes::lineup_bin(file_hash).is_some() {
        let strings = match lineup_codes::strings(file_hash, &raw) {
            Ok(strings) => strings,
            Err(error) if error.class == lineup_codes::NOT_LINEUP_BIN => {
                row.note = "not a protobuf message".to_owned();
                return Ok(row);
            }
            Err(error) => return Err(Box::new(error)),
        };
        let mut translate = |text: &str| extra_text::official(catalog, text);
        let (_, changed) = match lineup_codes::rewrite_bin(file_hash, &raw, &mut translate) {
            Ok(result) => result,
            Err(error) if error.class == lineup_codes::NOT_LINEUP_BIN => {
                row.note = "not a protobuf message".to_owned();
                return Ok(row);
            }
            Err(error) => return Err(Box::new(error)),
        };
        (strings, changed)
    } else {
        let Ok(strings) = pb_text::collect(&raw, 0) else {
            row.note = "not a protobuf message".to_owned();
            return Ok(row);
        };
        let mut translate = |text: &str| extra_text::translate_for(file_hash, catalog, text);
        let Ok((_, changed)) = pb_text::rewrite(&raw, &mut translate, 0) else {
            row.note = "not a protobuf message".to_owned();
            return Ok(row);
        };
        (strings, changed)
    };

    let distinct: HashSet<&str> = strings.iter().map(String::as_str).collect();
    row.fields = strings.len();
    row.distinct = distinct.len();
    row.covered = distinct
        .iter()
        .filter(|&&text| catalog.unique.contains_key(text))
        .count();
    row.rewrites = changed;

    let jobs = extra_text::plan_package(
        package,
        catalog,
        skip,
        &mut |_| {},
        &[file_hash],
        None,
    )?;
    row.planned = jobs.len();
    row.selected = jobs.contains_key(&file_hash);
    Ok(row)
}

fn resources_dir() -> PathBuf {
    let local = PathBuf::from("resources");
    if local.join("catalog_supplement").is_dir() {
        return local;
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../resources")
}

struct CliArgs {
    game: PathBuf,
    candidate: Option<String>,
}

fn parse_args<I>(args: I) -> Result<Option<CliArgs>, &'static str>
where
    I: IntoIterator<Item = std::ffi::OsString>,
{
    let mut iter = args.into_iter();
    let mut game = None;
    let mut candidate = None;

    while let Some(flag) = iter.next() {
        match flag.to_str() {
            Some("-h" | "--help") => return Ok(None),
            Some("--game") => game = Some(PathBuf::from(iter.next().ok_or(USAGE)?)),
            Some("--candidate") => {
                let raw = iter.next().ok_or(USAGE)?;
                candidate = Some(raw.to_string_lossy().into_owned());
            }
            _ => return Err(USAGE),
        }
    }

    Ok(Some(CliArgs {
        game: game.ok_or(USAGE)?,
        candidate,
    }))
}

fn run() -> Check<ExitCode> {
    let Some(args) = parse_args(std::env::args_os().skip(1))? else {
        println!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    };

    let Some(builtin) = find_dump(&args.game) else {
        return Err(format!("{} does not hold WXQ_Data/Package/builtin", args.game.display()).into());
    };

    let resources = resources_dir();
    let supplement = Supplement::load(&resources.join("catalog_supplement"))?;
    let catalog = build_device_patch::load_catalog(
        &resources.join(languages::ENGLISH.catalog),
        &supplement,
    )?
    .catalog;

    let packages = packages_of(&builtin);
    let candidate_hashes: HashSet<u64> = extra_text::TABLES
        .candidate_assets
        .iter()
        .map(|(hash, _)| *hash)
        .collect();
    let where_found = locate(&packages, &candidate_hashes);
    let skip: HashSet<i128> = catalog
        .known
        .iter()
        .copied()
        .chain(catalog.graphics.keys().copied())
        .collect();

    println!(
        "{}\n{} packages, catalog covers {} distinct strings\n",
        builtin.display(),
        packages.len(),
        catalog.unique.len()
    );

    for (file_hash, what) in &extra_text::TABLES.candidate_assets {
        let Some(places) = where_found.get(file_hash) else {
            println!("{file_hash:016X}  not in the downloaded layer");
            println!("{:18}{what}", "");
            continue;
        };
        for package_id in places {
            let package = &packages[package_id];
            let row = measure(package, *file_hash, &catalog, &skip)?;
            let note = if row.note.is_empty() {
                String::new()
            } else {
                format!("  [{}]", row.note)
            };
            println!(
                "{file_hash:016X}  pkg {package_id:>3}  raw {:>7}  fields {:>5}  distinct {:>5}  official {:>4}  rewrites {:>4}  selected {}{note}",
                row.raw.unwrap_or(0),
                row.fields,
                row.distinct,
                row.covered,
                row.rewrites,
                row.planned,
            );
            println!("{:18}{what}", "");
        }
    }

    let mut extra: Vec<u64> = Vec::new();
    for package in packages.values() {
        let mut planned: Vec<u64> = extra_text::plan_package(
            package,
            &catalog,
            &skip,
            &mut |_| {},
            &[],
            None,
        )?
        .into_keys()
        .collect();
        planned.sort_unstable();
        extra.extend(planned);
    }
    let safe: HashSet<u64> = extra_text::TABLES.safe_assets.iter().copied().collect();
    let outside: BTreeSet<u64> = extra
        .iter()
        .copied()
        .filter(|hash| !safe.contains(hash))
        .collect();
    let suffix = if outside.is_empty() {
        String::new()
    } else {
        let list: Vec<String> = outside.iter().map(|h| format!("{h:016X}")).collect();
        format!(" EXCEPT {}", list.join(", "))
    };
    println!(
        "\nwithout a cycle the pass plans {} assets, all of them from the allowlist{suffix}",
        extra.len()
    );

    if let Some(selector) = &args.candidate {
        let file_hash = extra_text::resolve_candidates(selector)?[0];
        if let Some(places) = where_found.get(&file_hash) {
            for package_id in places {
                let package = &packages[package_id];
                let slots = scan::build_slot_map(package, &mut Vec::new())?;
                let Some(raw) = qts_relocate::read_raw(package, &slots, file_hash)? else {
                    continue;
                };
                let strings: BTreeSet<String> = if lineup_codes::lineup_bin(file_hash).is_some() {
                    lineup_codes::strings(file_hash, &raw)?.into_iter().collect()
                } else {
                    pb_text::collect(&raw, 0)
                        .map_err(|_| format!("{file_hash:016X} is not a protobuf message"))?
                        .into_iter()
                        .collect()
                };
                let translate = |text: &str| {
                    if lineup_codes::lineup_bin(file_hash).is_some() {
                        extra_text::official(&catalog, text)
                    } else {
                        extra_text::translate_for(file_hash, &catalog, text)
                    }
                };
                println!("\n{file_hash:016X} in package {package_id}");
                println!("-- would translate:");
                for text in &strings {
                    if let Some(replacement) = translate(text) {
                        println!(
                            "   {} -> {}",
                            extra_text::py_repr(text),
                            extra_text::py_repr(&replacement)
                        );
                    }
                }
                println!("-- left Chinese:");
                for text in &strings {
                    if translate(text).is_none() {
                        println!("   {}", extra_text::py_repr(text));
                    }
                }
            }
        }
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
    use hokace_core::config_bin::{
        self, CHECKSUM_FIELD, DIGEST_FIELD, Field, INDEX_FIELD, ROW_FIELD, Value as ConfigValue,
    };
    use hokace_core::qts_insert::{self, CHUNK_SIZE_AT, RAW_LENGTH_AT};
    use hokace_core::qts_relocate::{LEAF_TYPE, PAGE, Shard};
    use serde_json::{Map, Value, json};

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> std::io::Result<Self> {
            let path = std::env::temp_dir().join(format!(
                "hokace-extra-text-candidates-{}",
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

    fn build_sealed_config_bin(strings: &[&str]) -> Vec<u8> {
        let row_fields: Vec<Field> = strings
            .iter()
            .enumerate()
            .map(|(i, text)| Field {
                number: (i + 1) as u128,
                wire: 2,
                value: ConfigValue::Bytes(text.as_bytes().to_vec()),
            })
            .collect();
        let row = config_bin::encode(&row_fields).expect("encode row");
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

    fn synthetic_catalog(unique: &[(&str, &str)]) -> CatalogData {
        let unique_map: Map<String, Value> = unique
            .iter()
            .map(|&(k, v)| (k.to_owned(), Value::String(v.to_owned())))
            .collect();
        let data = json!({
            "schema": 1,
            "unique": Value::Object(unique_map),
            "contextual": [],
            "table_hashes": [],
            "graphics": [],
        });
        CatalogData::from_value(&data).expect("valid synthetic catalog")
    }

    #[test]
    fn find_dump_resolves_session_game_and_builtin_dirs() {
        let scratch = Scratch::new().expect("create scratch");
        let builtin = scratch.0.join("game/WXQ_Data/Package/builtin");
        fs::create_dir_all(builtin.join("1")).expect("create pkg dir");

        assert_eq!(find_dump(&scratch.0), Some(builtin.clone()));
        assert_eq!(find_dump(&scratch.0.join("game")), Some(builtin.clone()));
        assert_eq!(find_dump(&builtin), Some(builtin));

        let empty = scratch.0.join("empty");
        fs::create_dir_all(&empty).expect("create empty");
        assert_eq!(find_dump(&empty), None);
    }

    #[test]
    fn measure_synthetic_candidate_config_bin_counts_coverage_and_plan() {
        let scratch = Scratch::new().expect("create scratch");
        let builtin = scratch.0.join("WXQ_Data/Package/builtin");
        let pkg_dir = builtin.join("1");

        // Pick two non-lineup, non-allowlisted candidate hashes from extra_text::TABLES.
        let safe: HashSet<u64> = extra_text::TABLES.safe_assets.iter().copied().collect();
        let non_lineup_candidates: Vec<u64> = extra_text::TABLES
            .candidate_assets
            .iter()
            .map(|(hash, _)| *hash)
            .filter(|hash| !safe.contains(hash) && lineup_codes::lineup_bin(*hash).is_none())
            .take(2)
            .collect();
        assert_eq!(non_lineup_candidates.len(), 2, "expected at least 2 candidates");
        let good_hash = non_lineup_candidates[0];
        let bad_hash = non_lineup_candidates[1];

        let config_raw = build_sealed_config_bin(&[
            "测试技能",
            "测试技能",
            "未收录描述",
            "ASCII Only",
        ]);
        let bad_raw = b"\xff\xff\xff\xff\xff".as_slice();

        build_synthetic_package(
            &pkg_dir,
            "1",
            &[
                (good_hash, 0x0001_0001, 1, &config_raw),
                (bad_hash, 0x0001_0002, 1, bad_raw),
            ],
        )
        .expect("build synthetic package");

        let packages = packages_of(&builtin);
        assert_eq!(packages.len(), 1);
        let located = locate(&packages, &HashSet::from([good_hash, bad_hash]));
        assert_eq!(located.get(&good_hash), Some(&vec!["1".to_owned()]));
        assert_eq!(located.get(&bad_hash), Some(&vec!["1".to_owned()]));

        let catalog = synthetic_catalog(&[("测试技能", "Test Skill")]);
        let skip = HashSet::new();

        let good_row =
            measure(&packages["1"], good_hash, &catalog, &skip).expect("measure good candidate");
        assert_eq!(good_row.raw, Some(config_raw.len()));
        assert_eq!(good_row.fields, 3);
        assert_eq!(good_row.distinct, 2);
        assert_eq!(good_row.covered, 1);
        assert_eq!(good_row.rewrites, 2);
        assert_eq!(good_row.planned, 1);
        assert!(good_row.selected);
        assert!(good_row.note.is_empty());

        let bad_row =
            measure(&packages["1"], bad_hash, &catalog, &skip).expect("measure bad candidate");
        assert_eq!(bad_row.raw, Some(bad_raw.len()));
        assert_eq!(bad_row.fields, 0);
        assert_eq!(bad_row.rewrites, 0);
        assert_eq!(bad_row.note, "not a protobuf message");

        // Without a cycle candidate, plan_package leaves non-allowlisted candidates untouched.
        let baseline =
            extra_text::plan_package(&packages["1"], &catalog, &skip, &mut |_| {}, &[], None)
                .expect("baseline plan_package");
        assert!(baseline.is_empty());
    }
}
