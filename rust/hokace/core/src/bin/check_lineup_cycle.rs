//! Verify lineup config translations against two game layers and optional staged controls.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hokace_core::{
    build_device_patch,
    catalog::CatalogData,
    catalog_supplement::Supplement,
    config_bin::{self, CHECKSUM_FIELD, Field, INDEX_FIELD, ROW_FIELD, Value},
    extra_text, languages,
    lineup_codes::{self, LINEUP_BINS, LineupBin, ONE_LINEUP, Schema},
    pyos, qts_relocate,
    resource_tokens::{Terms, expand_resource_tokens},
    scan::{self, Package},
};
use serde_json::{Value as Json, json};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

struct Translation {
    catalog: CatalogData,
    terms: Terms<'static>,
}

impl Translation {
    fn target(&self, original: &str) -> String {
        extra_text::official(&self.catalog, original)
            .filter(|text| !text.is_empty())
            .map_or_else(
                || original.to_owned(),
                |text| expand_resource_tokens(&text, self.terms),
            )
    }

    fn rewrite(&self, hash: u64, raw: &[u8]) -> Result<Option<Vec<u8>>> {
        Ok(extra_text::rewrite_config(
            hash,
            raw,
            &self.catalog,
            &mut |line| println!("{line}"),
            Some(self.terms),
        )?)
    }
}

fn assets(root: &Path, wanted: Option<&HashSet<u64>>) -> Result<BTreeMap<String, Vec<u8>>> {
    let path = [root.join("WXQ_Data/Package/builtin/1"), root.join("1")]
        .into_iter()
        .find(|candidate| candidate.is_dir())
        .ok_or_else(|| format!("no package 1 under {}", root.display()))?;
    let package = Package::open(&path)?;
    let slots = scan::build_slot_map(&package, &mut Vec::new())?;
    Ok(package
        .entries
        .keys()
        .filter(|hash| wanted.is_none_or(|wanted| wanted.contains(hash)))
        .filter_map(|&hash| {
            qts_relocate::read_raw(&package, &slots, hash)
                .ok()
                .flatten()
                .map(|raw| (format!("{hash:016X}"), raw))
        })
        .collect())
}

fn bytes(value: &Value) -> Result<&[u8]> {
    match value {
        Value::Bytes(bytes) => Ok(bytes),
        Value::Int(_) => Err("expected a length-delimited field".into()),
    }
}

#[derive(Default)]
struct Tally {
    text: usize,
    target: usize,
    identical: usize,
    different: usize,
    order_changed: usize,
    codes: usize,
}

impl Tally {
    fn compare_text(&mut self, old: &Value, new: &Value, translation: &Translation) -> Result<()> {
        self.text += 1;
        let original = std::str::from_utf8(bytes(old)?)?;
        self.target +=
            usize::from(std::str::from_utf8(bytes(new)?)? == translation.target(original));
        Ok(())
    }

    fn compare_other(&mut self, old: &Value, new: &Value) {
        if old == new {
            self.identical += 1;
        } else {
            self.different += 1;
        }
    }

    fn compare_message(
        &mut self,
        old: &[u8],
        new: &[u8],
        schema: &Schema,
        translation: &Translation,
    ) -> Result<()> {
        let old = config_bin::fields(old)?;
        let new = config_bin::fields(new)?;
        if old
            .iter()
            .map(|f| (f.number, f.wire))
            .ne(new.iter().map(|f| (f.number, f.wire)))
        {
            self.order_changed += 1;
            return Ok(());
        }
        for (a, b) in old.iter().zip(&new) {
            let kind = schema.0.iter().find(|(field, _)| *field == a.number);
            match (a.wire, kind) {
                (2, Some((_, None))) => self.compare_text(&a.value, &b.value, translation)?,
                (2, Some((_, Some(inner)))) => {
                    self.compare_message(bytes(&a.value)?, bytes(&b.value)?, inner, translation)?
                }
                _ => self.compare_other(&a.value, &b.value),
            }
        }
        Ok(())
    }
}

fn nicknames(fields: &[Field], layout: &LineupBin) -> Result<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    for row in fields.iter().filter(|field| field.number == ROW_FIELD) {
        for field in config_bin::fields(bytes(&row.value)?)? {
            if field.number == layout.code_field {
                let code = lineup_codes::decode_code(bytes(&field.value)?)?;
                for provider in config_bin::fields(&code)?
                    .iter()
                    .filter(|f| f.number == 2 && f.wire == 2)
                {
                    names.insert(std::str::from_utf8(bytes(&provider.value)?)?.to_owned());
                }
            } else if field.number == 19 && field.wire == 2 {
                names.insert(std::str::from_utf8(bytes(&field.value)?)?.to_owned());
            }
        }
    }
    Ok(names)
}

fn field_value(fields: &[Field], number: u128) -> Result<&Value> {
    fields
        .iter()
        .rfind(|field| field.number == number)
        .map(|field| &field.value)
        .ok_or_else(|| format!("missing field {number}").into())
}

fn check_bin(
    hash: u64,
    layout: &LineupBin,
    raw: &[u8],
    translation: &Translation,
) -> Result<(Json, bool)> {
    let Some(new) = translation.rewrite(hash, raw)? else {
        return Ok((json!({"translated": false}), false));
    };
    let old_fields = config_bin::fields(raw)?;
    let new_fields = config_bin::fields(&new)?;
    let mut tally = Tally::default();
    for (old, new) in old_fields
        .iter()
        .zip(&new_fields)
        .filter(|(field, _)| field.number == ROW_FIELD)
    {
        let old_row = config_bin::fields(bytes(&old.value)?)?;
        let new_row = config_bin::fields(bytes(&new.value)?)?;
        for (a, b) in old_row.iter().zip(&new_row) {
            if a.number == layout.code_field {
                tally.codes += 1;
                tally.compare_message(
                    &lineup_codes::decode_code(bytes(&a.value)?)?,
                    &lineup_codes::decode_code(bytes(&b.value)?)?,
                    &ONE_LINEUP,
                    translation,
                )?;
            } else if a.wire == 2 && layout.text_fields.contains(&a.number) {
                tally.compare_text(&a.value, &b.value, translation)?;
            } else {
                tally.compare_other(&a.value, &b.value);
            }
        }
    }
    let sealed = config_bin::is_sealed(&new)?;
    let index_kept =
        field_value(&old_fields, INDEX_FIELD)? == field_value(&new_fields, INDEX_FIELD)?;
    let changed_checksum =
        field_value(&old_fields, CHECKSUM_FIELD)? != field_value(&new_fields, CHECKSUM_FIELD)?;
    let names = nicknames(&old_fields, layout)?;
    let strings = lineup_codes::strings(hash, &new)?;
    let chinese_left = strings.iter().filter(|text| !names.contains(*text)).count();
    let kept = names.intersection(&strings.into_iter().collect()).count();
    let fixed = translation.rewrite(hash, &new)?.is_none();
    let ok = sealed
        && index_kept
        && tally.text == tally.target
        && tally.different == 0
        && tally.order_changed == 0
        && chinese_left == 0
        && fixed;
    Ok((
        json!({
            "bytes": new.len(), "sealed": sealed, "index kept": index_kept,
            "old checksum stale": changed_checksum, "text fields": tally.text,
            "read back as target": tally.target, "other fields identical": tally.identical,
            "OTHER FIELDS DIFFER": tally.different, "field order changed": tally.order_changed,
            "codes": tally.codes, "chinese left": chinese_left, "nicknames kept": kept,
            "rerun is a no-op": fixed,
        }),
        ok,
    ))
}

fn files(root: &Path, directory: &Path, result: &mut BTreeMap<String, String>) -> Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            files(root, &path, result)?;
        } else if path.is_file() {
            result.insert(
                path.strip_prefix(root)?.to_string_lossy().into_owned(),
                pyos::sha256_file(&path)?,
            );
        }
    }
    Ok(())
}

fn compare_builds(
    control: &Path,
    cycle: &Path,
    game: &Path,
    translation: &Translation,
) -> Result<bool> {
    let (mut before, mut after) = (BTreeMap::new(), BTreeMap::new());
    files(control, control, &mut before)?;
    files(cycle, cycle, &mut after)?;
    let (left, right): (BTreeSet<_>, BTreeSet<_>) =
        (before.keys().collect(), after.keys().collect());
    let only: Vec<_> = left.symmetric_difference(&right).collect();
    let differ: Vec<_> = before
        .iter()
        .filter(|(name, hash)| after.get(*name).is_some_and(|other| other != *hash))
        .map(|(name, _)| name)
        .collect();
    println!("files in one build only: {}", pyos::py_str(&json!(only)));
    println!("files that differ: {}", pyos::py_str(&json!(differ)));
    let summary: Json =
        serde_json::from_slice(&fs::read(cycle.join("device_patch_summary.json"))?)?;
    let enabled = summary["cycle_assets"]
        .as_array()
        .ok_or("missing cycle assets")?;
    println!("cycle_assets: {}", pyos::py_str(&summary["cycle_assets"]));
    let old = assets(control, None)?;
    let new = assets(cycle, None)?;
    let hashes: BTreeSet<_> = old.keys().chain(new.keys()).collect();
    let differ: Vec<_> = hashes
        .into_iter()
        .filter(|name| old.get(*name) != new.get(*name))
        .collect();
    println!(
        "package 1: {} vs {} entries, assets that differ: {}",
        old.len(),
        new.len(),
        pyos::py_str(&json!(differ))
    );
    let pristine = assets(game, None)?;
    let mut ok = json!(differ) == summary["cycle_assets"];
    for name in enabled {
        let name = name.as_str().ok_or("invalid cycle asset name")?;
        let raw = pristine
            .get(name)
            .ok_or_else(|| format!("no pristine asset {name}"))?;
        let expected = translation.rewrite(u64::from_str_radix(name, 16)?, raw)?;
        let same = old.get(name) == Some(raw) && new.get(name) == expected.as_ref();
        println!(
            "{name}: control is the game's copy and cycle is the pass's output: {}",
            pyos::py_str(&json!(same))
        );
        ok &= same;
    }
    Ok(ok)
}

const USAGE: &str = "Usage: check_lineup_cycle --game <dump> --prime <prime-layer> [--control <out> --cycle <out> --language en|id]";

fn run() -> Result<ExitCode> {
    let mut args = std::env::args_os().skip(1);
    let mut paths = BTreeMap::new();
    let mut selected = "en";
    while let Some(flag) = args.next() {
        match flag.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return Ok(ExitCode::SUCCESS);
            }
            Some("--language") => {
                selected = match args.next().as_deref().and_then(std::ffi::OsStr::to_str) {
                    Some("en") => "en",
                    Some("id") => "id",
                    _ => return Err(USAGE.into()),
                };
            }
            Some(name @ ("--game" | "--prime" | "--control" | "--cycle")) => {
                paths.insert(name.to_owned(), PathBuf::from(args.next().ok_or(USAGE)?));
            }
            _ => return Err(USAGE.into()),
        }
    }
    let game = paths.get("--game").ok_or(USAGE)?;
    let prime = paths.get("--prime").ok_or(USAGE)?;
    let resources = Path::new("resources");
    let supplement = Supplement::load(&resources.join("catalog_supplement"))?;
    let translations = languages::LANGUAGES
        .iter()
        .map(|language| {
            let loaded =
                build_device_patch::load_catalog(&resources.join(language.catalog), &supplement)?;
            Ok((
                language.code,
                Translation {
                    catalog: loaded.catalog,
                    terms: language.resource_terms,
                },
            ))
        })
        .collect::<Result<BTreeMap<_, _>>>()?;
    let wanted = LINEUP_BINS.iter().map(|(hash, _)| *hash).collect();
    let mut ok = true;
    for (layer, root) in [("prime", prime), ("override", game)] {
        let assets = assets(root, Some(&wanted))?;
        for (hash, layout) in LINEUP_BINS {
            let name = format!("{hash:016X}");
            let Some(raw) = assets.get(&name) else {
                println!("{layer} {name}: absent");
                continue;
            };
            for (language, translation) in &translations {
                let (report, passed) = check_bin(*hash, layout, raw, translation)?;
                ok &= passed;
                println!(
                    "{layer} {name} {language}: {} -> {}",
                    raw.len(),
                    pyos::py_str(&report)
                );
            }
        }
    }
    if let (Some(control), Some(cycle)) = (paths.get("--control"), paths.get("--cycle")) {
        ok &= compare_builds(control, cycle, game, &translations[selected])?;
    }
    println!(
        "{}",
        if ok {
            "every lineup bin reads back"
        } else {
            "A CHECK FAILED"
        }
    );
    Ok(if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn main() -> ExitCode {
    run().unwrap_or_else(|error| {
        eprintln!("{error}");
        ExitCode::from(if error.to_string() == USAGE { 2 } else { 1 })
    })
}
