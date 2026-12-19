//! `tools/extra_text.py`: the third patch pass, Chinese strings in assets the PC catalog has no
//! localization table for (allowlisted config bins, named Lua scripts, Unity prefab labels).
//!
//! The pass's tables (`SCRIPT_EDITS` and the rest) are read from `data/extra_text.json`, which
//! `rust/generators/extra_text_tables.py` writes from the Python module, so Python stays their source.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::LazyLock;

use indexmap::IndexMap;
use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

use crate::axml::PyErr;
use crate::catalog::CatalogData;
use crate::device_extensions::relocate_assets;
use crate::languages::RESOURCE_TOKENS;
use crate::qts_relocate::read_raw;
use crate::resource_tokens::{Terms, expand_resource_tokens, expand_tokens};
use crate::scan::{self, Package, PyError};
use crate::{config_bin, lineup_codes, pb_text, pystr, s2_lua, unity_text};

/// The tables `extra_text_tables.py` writes, in the Python module's own order.
pub struct Tables {
    pub bot_name_assets: HashSet<u64>,
    pub safe_assets: Vec<u64>,
    pub pc_safe_assets: Vec<u64>,
    pub config_pc_package: String,
    /// `CANDIDATE_ASSETS`, (hash, measurement) in its dict order.
    pub candidate_assets: Vec<(u64, String)>,
    pub skipped_strings: HashSet<String>,
    pub unity_text_packages: HashSet<String>,
    pub official_fixes: IndexMap<String, String>,
    pub excluded_packages: HashSet<String>,
    /// `SCRIPT_LABELS`: (template with `{}`, Chinese label) pairs.
    pub script_labels: IndexMap<u64, Vec<(String, String)>>,
    /// `SCRIPT_EDITS`: (exact literal, replacement) pairs.
    pub script_edits: IndexMap<u64, Vec<(String, String)>>,
    /// `SCRIPT_TRANSLATIONS`: (Lua table name, Chinese texts).
    pub script_translations: IndexMap<u64, (String, Vec<String>)>,
    /// `SCRIPT_ASSETS` in the frozenset's iteration order.
    pub script_assets: Vec<u64>,
    pub script_pc_package: String,
    s2_scripts: HashMap<u64, s2_lua::Script>,
}

fn hex(value: &Value) -> u64 {
    u64::from_str_radix(value.as_str().expect("a hex hash"), 16).expect("a hex hash")
}

fn text(value: &Value) -> String {
    value.as_str().expect("a string").to_owned()
}

fn list<'a>(data: &'a Value, key: &str) -> &'a Vec<Value> {
    data[key].as_array().expect("a list")
}

fn pairs(value: &Value) -> Vec<(String, String)> {
    value
        .as_array()
        .expect("pairs")
        .iter()
        .map(|pair| (text(&pair[0]), text(&pair[1])))
        .collect()
}

/// `extra_text`'s tables, parsed once.
pub static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    let data: Value = serde_json::from_str(include_str!("../data/extra_text.json"))
        .expect("data/extra_text.json parses");
    let hashes = |key: &str| list(&data, key).iter().map(hex).collect::<Vec<_>>();
    let strings = |key: &str| list(&data, key).iter().map(text).collect::<HashSet<_>>();
    let script = |key: &str| {
        list(&data, key)
            .iter()
            .map(|row| (hex(&row[0]), pairs(&row[1])))
            .collect::<IndexMap<_, _>>()
    };
    Tables {
        bot_name_assets: hashes("bot_name_assets").into_iter().collect(),
        safe_assets: hashes("safe_assets"),
        pc_safe_assets: hashes("pc_safe_assets"),
        config_pc_package: text(&data["config_pc_package"]),
        candidate_assets: list(&data, "candidate_assets")
            .iter()
            .map(|row| (hex(&row[0]), text(&row[1])))
            .collect(),
        skipped_strings: strings("skipped_strings"),
        unity_text_packages: strings("unity_text_packages"),
        official_fixes: pairs(&data["official_fixes"]).into_iter().collect(),
        excluded_packages: strings("excluded_packages"),
        script_labels: script("script_labels"),
        script_edits: script("script_edits"),
        script_translations: list(&data, "script_translations")
            .iter()
            .map(|row| {
                let sources = row[2]
                    .as_array()
                    .expect("sources")
                    .iter()
                    .map(text)
                    .collect();
                (hex(&row[0]), (text(&row[1]), sources))
            })
            .collect(),
        script_assets: hashes("script_assets"),
        script_pc_package: text(&data["script_pc_package"]),
        s2_scripts: data["s2_scripts"]
            .as_object()
            .expect("S2 Lua scripts")
            .iter()
            .map(|(asset, script)| {
                (
                    u64::from_str_radix(asset, 16).expect("S2 Lua asset hash"),
                    s2_lua::Script::from_generated(script),
                )
            })
            .collect(),
    }
});

fn from_axml(error: PyErr) -> PyError {
    PyError::new(error.class, error.message)
}

/// Python's `repr()` of a `str`, for the messages that quote one.
pub fn py_repr(value: &str) -> String {
    let quote = if value.contains('\'') && !value.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(quote);
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7F => {
                out.push_str(&format!("\\x{:02x}", c as u32))
            }
            c if (0x80..0xA0).contains(&(c as u32)) => {
                out.push_str(&format!("\\x{:02x}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// `resolve_candidates(selector)`: the CANDIDATE_ASSETS hashes <selector> names, or `UnknownCandidate`.
pub fn resolve_candidates(selector: &str) -> Result<Vec<u64>, PyError> {
    let unknown = |message: String| PyError::new("UnknownCandidate", message);
    let mut resolved = Vec::new();
    let tokens = selector
        .split(|c: char| c == ',' || pystr::is_space(c))
        .map(pystr::strip)
        .filter(|part| !part.is_empty())
        .map(str::to_uppercase);
    for token in tokens {
        let hex_digits = (4..=16).contains(&token.chars().count())
            && token
                .chars()
                .all(|c| c.is_ascii_digit() || ('A'..='F').contains(&c));
        if !hex_digits {
            return Err(unknown(format!(
                "{} is not a hexadecimal asset hash",
                py_repr(&token)
            )));
        }
        let matches: Vec<u64> = TABLES
            .candidate_assets
            .iter()
            .map(|(hash, _)| *hash)
            .filter(|hash| format!("{hash:016X}").starts_with(&token))
            .collect();
        if matches.len() != 1 {
            return Err(unknown(format!(
                "{} names {} candidates, and a cycle enables one",
                py_repr(&token),
                matches.len()
            )));
        }
        if !resolved.contains(&matches[0]) {
            resolved.push(matches[0]);
        }
    }
    if resolved.is_empty() {
        return Err(unknown("no asset named".to_owned()));
    }
    Ok(resolved)
}

struct Pinyin {
    characters: HashMap<char, String>,
    phrases: HashMap<String, Vec<String>>,
    prefixes: HashSet<String>,
}

static PINYIN: LazyLock<Pinyin> = LazyLock::new(|| {
    let mut text = String::new();
    flate2::read::GzDecoder::new(&include_bytes!("../data/pinyin.tsv.gz")[..])
        .read_to_string(&mut text)
        .expect("data/pinyin.tsv.gz reads");
    let mut table = Pinyin {
        characters: HashMap::new(),
        phrases: HashMap::new(),
        prefixes: HashSet::new(),
    };
    for line in text.lines().filter(|line| !line.starts_with('#')) {
        let mut fields = line.split('\t');
        let (kind, han, reading) = (fields.next(), fields.next(), fields.next());
        let (Some(kind), Some(han), Some(reading)) = (kind, han, reading) else {
            continue;
        };
        if kind == "C" {
            if let Some(c) = han.chars().next() {
                table.characters.insert(c, reading.to_owned());
            }
        } else {
            let mut prefix = String::new();
            for c in han.chars() {
                prefix.push(c);
                table.prefixes.insert(prefix.clone());
            }
            table.phrases.insert(
                han.to_owned(),
                reading.split(' ').map(str::to_owned).collect(),
            );
        }
    }
    table
});

/// pypinyin's `mmseg.seg.cut` (forward maximum matching, `no_non_phrases=True`).
fn cut(run: &[char], table: &Pinyin) -> Vec<String> {
    let mut words = Vec::new();
    let mut remain = run;
    while !remain.is_empty() {
        let mut last_valid = None;
        let mut broke = false;
        for index in 0..remain.len() {
            let word: String = remain[..=index].iter().collect();
            if table.prefixes.contains(&word) {
                if table.phrases.contains_key(&word) {
                    last_valid = Some(index + 1);
                }
            } else {
                let n = last_valid.unwrap_or(1);
                words.push(remain[..n].iter().collect());
                remain = &remain[n..];
                broke = true;
                break;
            }
        }
        if broke {
            continue;
        }
        match last_valid {
            Some(n) => {
                words.push(remain[..n].iter().collect());
                remain = &remain[n..];
            }
            None => {
                words.extend(remain.iter().map(|c| c.to_string()));
                break;
            }
        }
    }
    words
}

fn capitalize(syllable: &str) -> String {
    let mut chars = syllable.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first
            .to_uppercase()
            .chain(chars.flat_map(char::to_lowercase))
            .collect(),
    }
}

fn romanise(run: &[char]) -> String {
    let table = &*PINYIN;
    let mut out = String::new();
    for word in cut(run, table) {
        if let Some(syllables) = table.phrases.get(&word) {
            out.extend(syllables.iter().map(|s| capitalize(s)));
        } else {
            for c in word.chars() {
                match table.characters.get(&c) {
                    Some(reading) => out.push_str(&capitalize(reading)),
                    None => out.push_str(&capitalize(&c.to_string())),
                }
            }
        }
    }
    out
}

/// `pinyin_name(text)`: the Chinese runs in <text> romanised, for names the catalog does not translate.
pub fn pinyin_name(text: &str) -> String {
    let normal: String = text.nfkc().collect();
    let mut out = String::new();
    let mut run: Vec<char> = Vec::new();
    for c in normal.chars() {
        if pb_text::is_cjk(c) {
            run.push(c);
        } else {
            if !run.is_empty() {
                out.push_str(&romanise(&run));
                run.clear();
            }
            out.push(c);
        }
    }
    if !run.is_empty() {
        out.push_str(&romanise(&run));
    }
    out.replace('ü', "u")
}

/// `translator_for(file_hash, catalog)`: official first, romanisation for bot names.
pub fn translate_for(file_hash: u64, catalog: &CatalogData, text: &str) -> Option<String> {
    if TABLES.skipped_strings.contains(text) {
        return None;
    }
    if let Some(fix) = TABLES.official_fixes.get(text) {
        return Some(fix.clone());
    }
    if let Some(official) = catalog.unique.get(text) {
        return Some(official.clone());
    }
    if TABLES.bot_name_assets.contains(&file_hash) {
        return Some(pinyin_name(text));
    }
    None
}

/// `official_only(catalog)`: the catalog's official English for one string, no romanisation.
pub fn official(catalog: &CatalogData, text: &str) -> Option<String> {
    if TABLES.skipped_strings.contains(text) {
        return None;
    }
    // `OFFICIAL_FIXES.get(text) or catalog.unique.get(text)`: an empty fix falls through.
    match TABLES
        .official_fixes
        .get(text)
        .filter(|fix| !fix.is_empty())
    {
        Some(fix) => Some(fix.clone()),
        None => catalog.unique.get(text).cloned(),
    }
}

/// `bytes.count(needle)`: non-overlapping occurrences.
fn count(haystack: &[u8], needle: &[u8]) -> usize {
    if needle.is_empty() {
        return haystack.len() + 1;
    }
    let (mut found, mut at) = (0, 0);
    while let Some(offset) = find(&haystack[at..], needle) {
        found += 1;
        at += offset + needle.len();
    }
    found
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// `bytes.replace(old, new)` for an <old> that occurs once.
fn replace_once(data: &[u8], old: &[u8], new: &[u8]) -> Vec<u8> {
    let at = find(data, old).expect("counted once");
    [&data[..at], new, &data[at + old.len()..]].concat()
}

/// `str.format(template, value)` for templates holding one `{}`.
fn format_one(template: &str, value: &str) -> String {
    let (mut out, mut chars) = (String::new(), template.chars().peekable());
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('{', Some('{')) | ('}', Some('}')) => {
                chars.next();
                out.push(c);
            }
            ('{', Some('}')) => {
                chars.next();
                out.push_str(value);
            }
            _ => out.push(c),
        }
    }
    out
}

const LITERAL_BREAKERS: [char; 4] = ['"', '\\', '\r', '\n'];

/// `rewrite_script(file_hash, raw, catalog)`: the SCRIPT_LABELS literals translated and the
/// SCRIPT_EDITS applied, or None when nothing changes.
pub fn rewrite_script(file_hash: u64, raw: &[u8], catalog: &CatalogData) -> Option<Vec<u8>> {
    if raw.starts_with(s2_lua::SIGNATURE) {
        return TABLES
            .s2_scripts
            .get(&file_hash)?
            .rewrite(raw, || official(catalog, "通用"));
    }
    let mut new = raw.to_vec();
    for (template, label) in TABLES.script_labels.get(&file_hash).into_iter().flatten() {
        let Some(target) = official(catalog, label).filter(|t| !t.is_empty()) else {
            continue;
        };
        if target.contains(LITERAL_BREAKERS) {
            continue;
        }
        let (old, replacement) = (format_one(template, label), format_one(template, &target));
        if count(&new, old.as_bytes()) == 1 {
            new = replace_once(&new, old.as_bytes(), replacement.as_bytes());
        }
    }
    for (old, replacement) in TABLES.script_edits.get(&file_hash).into_iter().flatten() {
        if count(&new, old.as_bytes()) == 1 {
            new = replace_once(&new, old.as_bytes(), replacement.as_bytes());
        }
    }
    if let Some((name, sources)) = TABLES.script_translations.get(&file_hash) {
        let declaration = format!("local {name} = ");
        if find(&new, name.as_bytes()).is_some() && find(&new, declaration.as_bytes()).is_none() {
            let mut rows = String::new();
            for source in sources {
                let Some(target) = official(catalog, source).filter(|t| !t.is_empty()) else {
                    continue;
                };
                if !target.contains(LITERAL_BREAKERS) && !source.contains(LITERAL_BREAKERS) {
                    rows += &format!("[\"{source}\"] = \"{target}\", ");
                }
            }
            let line_end = if find(raw, b"\r\n").is_some() {
                "\r\n"
            } else {
                "\n"
            };
            let mut head = format!("local {name} = {{ {rows}}}{line_end}").into_bytes();
            head.extend_from_slice(&new);
            new = head;
        }
    }
    (new != raw).then_some(new)
}

/// The file hashes of <package>'s slot map in Python's dict order: first seen across its shards.
pub fn slot_order(package: &Package) -> Result<Vec<u64>, PyError> {
    let mut seen = HashSet::new();
    let mut order = Vec::new();
    for shard_path in &package.shard_paths {
        for slot in scan::iter_chunk_slots(shard_path, false)? {
            if seen.insert(slot.file_hash) {
                order.push(slot.file_hash);
            }
        }
    }
    Ok(order)
}

/// `plan_scripts(package, skip)`: the SCRIPT_ASSETS <package>'s own copy carries, read raw.
pub fn plan_scripts(
    package: &Package,
    skip: &HashSet<i128>,
) -> Result<IndexMap<u64, Vec<u8>>, PyError> {
    let wanted: Vec<u64> = TABLES
        .script_assets
        .iter()
        .copied()
        .filter(|hash| {
            !skip.contains(&i128::from(*hash))
                && package
                    .entries
                    .get(hash)
                    .is_some_and(|e| matches!(e.compression, 1 | 4))
        })
        .collect();
    let mut found = IndexMap::new();
    if wanted.is_empty() {
        return Ok(found);
    }
    let slots = scan::build_slot_map(package, &mut Vec::new())?;
    for file_hash in wanted {
        if !slots.contains_key(&file_hash) {
            continue;
        }
        if let Some(raw) = read_raw(package, &slots, file_hash)? {
            found.insert(file_hash, raw);
        }
    }
    Ok(found)
}

/// `plan_unity_package(package, catalog)`: new raw bytes for Unity files whose UI labels translate.
pub fn plan_unity_package(
    package: &Package,
    catalog: &CatalogData,
) -> Result<IndexMap<u64, Vec<u8>>, PyError> {
    let slots = scan::build_slot_map(package, &mut Vec::new())?;
    let mut jobs = IndexMap::new();
    for file_hash in slot_order(package)? {
        let Some(entry) = package.entries.get(&file_hash) else {
            continue;
        };
        if !matches!(entry.compression, 1 | 4) {
            continue;
        }
        let Some(raw) = read_raw(package, &slots, file_hash)? else {
            continue;
        };
        let rewritten = unity_text::SerializedFile::parse(&raw)
            .and_then(|file| file.rewrite(&mut |text: &str| official(catalog, text)));
        match rewritten {
            Ok((new, changed)) => {
                if changed > 0 {
                    jobs.insert(file_hash, new);
                }
            }
            Err(error)
                if matches!(
                    error.class,
                    unity_text::UNSUPPORTED_FILE | "error" | "ValueError"
                ) => {}
            Err(error) => return Err(from_axml(error)),
        }
    }
    Ok(jobs)
}

/// `plan_package(package, catalog, skip, log, candidates, terms)`: new raw bytes for every
/// allowlisted config bin in <package> that translates.
pub fn plan_package(
    package: &Package,
    catalog: &CatalogData,
    skip: &HashSet<i128>,
    log: &mut dyn FnMut(String),
    candidates: &[u64],
    terms: Option<Terms<'_>>,
) -> Result<IndexMap<u64, Vec<u8>>, PyError> {
    let wanted: HashSet<u64> = TABLES
        .safe_assets
        .iter()
        .chain(candidates)
        .copied()
        .filter(|hash| {
            !skip.contains(&i128::from(*hash))
                && package
                    .entries
                    .get(hash)
                    .is_some_and(|e| matches!(e.compression, 1 | 4))
        })
        .collect();
    let mut jobs = IndexMap::new();
    if wanted.is_empty() {
        return Ok(jobs);
    }
    let slots = scan::build_slot_map(package, &mut Vec::new())?;
    for file_hash in slot_order(package)? {
        if !wanted.contains(&file_hash) {
            continue;
        }
        let Some(raw) = read_raw(package, &slots, file_hash)? else {
            continue;
        };
        if let Some(new) = rewrite_config(file_hash, &raw, catalog, log, terms)? {
            jobs.insert(file_hash, new);
        }
    }
    Ok(jobs)
}

/// `rewrite_config(file_hash, raw, catalog, log, terms)`: an enabled config asset translated, or
/// None when nothing changes.
pub fn rewrite_config(
    file_hash: u64,
    raw: &[u8],
    catalog: &CatalogData,
    log: &mut dyn FnMut(String),
    terms: Option<Terms<'_>>,
) -> Result<Option<Vec<u8>>, PyError> {
    let terms = terms.filter(|t| !t.is_empty()).unwrap_or(RESOURCE_TOKENS);
    if lineup_codes::lineup_bin(file_hash).is_some() {
        let mut translate = |text: &str| {
            official(catalog, text)
                .filter(|t| !t.is_empty())
                .map(|t| expand_resource_tokens(&t, terms))
        };
        return match lineup_codes::rewrite_bin(file_hash, raw, &mut translate) {
            Ok((new, changed)) => Ok((changed > 0).then_some(new)),
            Err(error) if error.class == lineup_codes::NOT_LINEUP_BIN => {
                log(format!(
                    "  {file_hash:016X}: lineup bin not translated ({})",
                    error.message
                ));
                Ok(None)
            }
            Err(error) => Err(from_axml(error)),
        };
    }
    if !String::from_utf8_lossy(raw).chars().any(pb_text::is_cjk) {
        return Ok(None);
    }
    let mut translate = |text: &str| translate_for(file_hash, catalog, text);
    let Ok((new, changed)) = pb_text::rewrite(raw, &mut translate, 0) else {
        return Ok(None);
    };
    if changed == 0 {
        return Ok(None);
    }
    let mut token_log = |line: &str| log(line.to_owned());
    let new = expand_tokens(&new, Some(&mut token_log), terms);
    resealed(file_hash, raw, new, log)
}

/// `_resealed(file_hash, raw, new, log)`: <new> resealed when <raw> is a sealed config bin, <new>
/// itself when it is not; None to refuse.
fn resealed(
    file_hash: u64,
    raw: &[u8],
    new: Vec<u8>,
    log: &mut dyn FnMut(String),
) -> Result<Option<Vec<u8>>, PyError> {
    let sealed = match config_bin::is_sealed(raw) {
        Ok(sealed) => sealed,
        Err(error) if error.class == config_bin::NOT_CONFIG_BIN => false,
        Err(error) => return Err(from_axml(error)),
    };
    if !sealed {
        return Ok(Some(new));
    }
    let attempt = config_bin::fields(&new)
        .and_then(|fields| config_bin::reseal(&fields))
        .and_then(|fields| config_bin::encode(&fields));
    let problem = match attempt {
        Ok(resealed) => match config_bin::is_sealed(&resealed) {
            Ok(true) => return Ok(Some(resealed)),
            Ok(false) => "the resealed bin does not pass its own checksum".to_owned(),
            Err(error) if error.class == config_bin::NOT_CONFIG_BIN => {
                format!(
                    "the rewrite does not parse as a config bin ({})",
                    error.message
                )
            }
            Err(error) => return Err(from_axml(error)),
        },
        Err(error) if error.class == config_bin::NOT_CONFIG_BIN => {
            format!(
                "the rewrite does not parse as a config bin ({})",
                error.message
            )
        }
        Err(error) => return Err(from_axml(error)),
    };
    log(format!(
        "  {file_hash:016X}: sealed config bin not translated ({problem})"
    ));
    Ok(None)
}

/// `extend_text(game, catalog, output, log, skip_packages, candidates, terms)`: the summary entries
/// of the packages this pass wrote.
pub fn extend_text(
    game: &Path,
    catalog: &CatalogData,
    output: &Path,
    log: &mut dyn FnMut(String),
    skip_packages: &HashSet<String>,
    candidates: &[u64],
    terms: Option<Terms<'_>>,
) -> Result<Vec<Value>, PyError> {
    let skip: HashSet<i128> = catalog
        .known
        .iter()
        .copied()
        .chain(catalog.graphics.keys().copied())
        .collect();
    let root = game.join("WXQ_Data").join("Package").join("builtin");
    let mut folders = Vec::new();
    for item in fs::read_dir(&root).map_err(|error| PyError::os(&error, &root))? {
        let path = item.map_err(|error| PyError::os(&error, &root))?.path();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if path.is_dir() && !name.is_empty() && name.chars().all(pystr::is_digit) {
            folders.push((name, path));
        }
    }
    folders.sort();
    let mut reports = Vec::new();
    for (name, folder) in folders {
        if skip_packages.contains(&name) {
            continue;
        }
        let Ok(package) = Package::open(&folder) else {
            continue;
        };
        if package.shard_paths.len() != 1 {
            continue;
        }
        let mut jobs: IndexMap<u64, Vec<u8>> = IndexMap::new();
        for (file_hash, raw) in plan_scripts(&package, &skip)? {
            if let Some(new) = rewrite_script(file_hash, &raw, catalog) {
                jobs.insert(file_hash, new);
            }
        }
        if !TABLES.excluded_packages.contains(&name) {
            jobs.extend(plan_package(
                &package, catalog, &skip, log, candidates, terms,
            )?);
        }
        if TABLES.unity_text_packages.contains(&name) {
            jobs.extend(plan_unity_package(&package, catalog)?);
        }
        if jobs.is_empty() {
            continue;
        }
        let jobs: Vec<(u64, Vec<u8>)> = jobs.into_iter().collect();
        let written = relocate_assets(&package, output, &jobs, log)?;
        if written > 0 {
            reports.push(json!({
                "package_id": package.package_id,
                "mode": "extra-text",
                "stage_report": {"status": "relocated", "replacement_count": written},
            }));
        }
    }
    Ok(reports)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config_bin::{
        CHECKSUM_FIELD, DIGEST_FIELD, Field, INDEX_FIELD, ROW_FIELD, Value as ConfigValue,
        put_varint,
    };
    use std::path::PathBuf;

    const COVERS_HASH: u64 = 0x9E45_602F_1857_539D;

    #[test]
    fn tables_load() {
        assert!(TABLES.script_assets.len() >= TABLES.script_edits.len());
        assert_eq!(TABLES.script_pc_package, "10");
        assert!(TABLES.safe_assets.contains(&COVERS_HASH));
    }

    #[test]
    fn format_and_count() {
        assert_eq!(format_one("name = \"{}\"", "x"), "name = \"x\"");
        assert_eq!(count(b"aaaa", b"aa"), 2);
        assert_eq!(py_repr("it's"), "\"it's\"");
    }

    fn varint(value: u128) -> Vec<u8> {
        let mut out = Vec::new();
        put_varint(value, &mut out);
        out
    }

    fn field_varint(field: u128, value: u128) -> Vec<u8> {
        [varint(field << 3), varint(value)].concat()
    }

    fn field_bytes(field: u128, bytes: &[u8]) -> Vec<u8> {
        [
            varint((field << 3) | 2),
            varint(bytes.len() as u128),
            bytes.to_vec(),
        ]
        .concat()
    }

    fn field_str(field: u128, text: &str) -> Vec<u8> {
        field_bytes(field, text.as_bytes())
    }

    /// The real supplement folder (texts.json + leaderboards.json) at the repo root.
    fn supplement_folder() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../resources/catalog_supplement")
    }

    /// The English catalog folder (`resources/catalog`) at the repo root.
    fn catalog_folder() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../resources/catalog")
    }

    /// A sealed config bin row fixture through the full covers rewrite path: the real English
    /// catalog (with the supplement applied) over the two covers contract labels that changed in
    /// 2026-12-20 (`冰寒(三分)` derived, `同行(建木)` literal), the sealed config bin rewritten, and
    /// the output re-read. Uses the card-pack covers bin's hash (not a lineup bin).
    #[test]
    fn covers_config_rewrite_end_to_end() {
        let row = [
            field_str(1, "\u{51B0}\u{5BD2}(\u{4E09}\u{5206})"),
            field_str(1, "\u{540C}\u{884C}(\u{5EFA}\u{6728})"),
            field_varint(2, 1001),
        ]
        .concat();
        let index = field_bytes(1, &1001u32.to_le_bytes());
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
                value: ConfigValue::Bytes(index),
            },
            Field {
                number: CHECKSUM_FIELD,
                wire: 0,
                value: ConfigValue::Int(0),
            },
        ];
        let sealed = config_bin::reseal(&entries).expect("reseal");
        let input = config_bin::encode(&sealed).expect("encode");
        assert!(
            config_bin::is_sealed(&input).expect("sealed"),
            "the fixture must start sealed"
        );

        let catalog = crate::build_device_patch::load_catalog(
            &catalog_folder(),
            &crate::catalog_supplement::Supplement::load(&supplement_folder()).expect("supplement"),
        )
        .expect("catalog")
        .catalog;

        let mut logs: Vec<String> = Vec::new();
        let rewritten =
            rewrite_config(COVERS_HASH, &input, &catalog, &mut |line| logs.push(line), None)
                .expect("rewrite_config")
                .expect("the covers bin must rewrite");
        assert!(
            config_bin::is_sealed(&rewritten).expect("sealed"),
            "the output must stay sealed"
        );
        assert_ne!(rewritten, input);
        assert!(logs.iter().all(|line| !line.contains("not translated")));

        let fields = config_bin::fields(&rewritten).expect("fields");
        let row = fields
            .iter()
            .find(|field| field.number == ROW_FIELD)
            .expect("a row field");
        let ConfigValue::Bytes(bytes) = &row.value else {
            panic!("the row field must be bytes");
        };
        let text = String::from_utf8_lossy(bytes).into_owned();
        assert!(!text.chars().any(pb_text::is_cjk), "CJK left in the rows: {text:?}");
        assert!(text.contains("Bitter Frost (Three Kingdoms)"), "{text:?}");
        assert!(text.contains("Side by Side (The First Lands)"), "{text:?}");
        let rewritten_rows = text
            .matches("Bitter Frost (Three Kingdoms)")
            .count()
            + text.matches("Side by Side (The First Lands)").count();
        assert_eq!(rewritten_rows, 2, "rows rewritten: {text:?}");
    }
}
