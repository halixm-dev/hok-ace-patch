//! Reapply the research catalog corrections to an explicitly selected resources directory.

use std::env;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::LazyLock;

use flate2::{Compression, GzBuilder, read::MultiGzDecoder};
use hokace_core::{
    catalog::py_repr,
    pyos::{Layout, dumps},
};
use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Map, Value};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Edits = IndexMap<String, String>;
type JsonMap = Map<String, Value>;

const YAO: &str = "你的英雄<a href=13><color=#ffffff>╦<b>合成</b></color></a>提升的等级+1。";
const SNOWMAN: &str = concat!(
    "持有时每场战斗后累积奖励：\n胜利：钻石<color=#99DEB0>+10</color>、全体英雄等级<color=#99DEB0>+20</color>\n",
    "失败：钻石<color=#99DEB0>+3</color>、全体英雄等级<color=#99DEB0>+60</color>\n",
    "平局不计入。打出后领取全部累积（当前钻石{810299Diamond:0}，等级{810299Level:0}）。",
);
const FULL_NAME_SOURCE: &str = "香香";
const FULL_NAME: &str = "Xiang Xiang";
const NAME_FIXES: &[(&str, &str)] = &[("Xiangxiang", "Xiang")];
static XIANG_PAIR_OR_SINGLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"Xiang Xiang|\bXiang\b").expect("valid chessplayer name pattern"));
const USAGE: &str = "Usage: apply_catalog_fixes --resources <path> [en|id ...]\n\
    Run from the repository root. The chosen catalogs are edited in place.";

struct Rules {
    additions: JsonMap,
    rewrites: JsonMap,
    english: JsonMap,
}

impl Rules {
    fn load() -> Result<Self> {
        let dir = Path::new("resources/catalog_fixes");
        Ok(Self {
            additions: serde_json::from_slice(&fs::read(dir.join("catalog_additions.json"))?)?,
            rewrites: serde_json::from_slice(&fs::read(dir.join("catalog_rewrites.json"))?)?,
            english: serde_json::from_slice(&fs::read(dir.join("catalog_english_fixes.json"))?)?,
        })
    }
}

fn translation<'a>(unique: &'a Map<String, Value>, zh: &str) -> Result<&'a str> {
    unique
        .get(zh)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing string translation for {}", py_repr(zh)).into())
}

fn indonesian_fixes(unique: &Map<String, Value>) -> Result<(Edits, Edits)> {
    let yao = translation(unique, YAO)?.replace("<b>ditingkatkan</b>", "<b>Combine</b>");
    if !yao.contains("<b>Combine</b>") {
        return Err("Yao's translation has no Combine keyword link".into());
    }
    let change = [
        ("棋手".into(), "Chessplayer".into()),
        ("传承".into(), "Inheritance".into()),
        ("阵营祝福".into(), "Faction Blessing".into()),
        (YAO.into(), yao),
    ]
    .into_iter()
    .collect();

    let mut add = Edits::from([
        ("指定1名英雄，场上和其品阶相同的英雄等级+4。".into(),
         "Pilih 1 Hero. Tingkatkan Level semua Hero di papan dengan Tier yang sama sebesar 4.".into()),
        ("指定场上1名10级以上的英雄，将其等级随机分配给其他英雄中等级最低的3名（不会分配给同一英雄）。".into(),
         concat!("Tunjuk 1 Hero Level 10 atau lebih dan bagikan Level-nya secara acak ke 3 Hero lain dengan Level terendah",
                 " (tidak bisa diberikan ke Hero yang sama).").into()),
    ]);
    let new_zh = SNOWMAN
        .replace("钻石<color=#99DEB0>+10<", "钻石<color=#99DEB0>+{0|10}<")
        .replace("钻石<color=#99DEB0>+3<", "钻石<color=#99DEB0>+{0|3}<")
        .replace("{810299Diamond:0}", "{810299Diamond:0|0}");
    let old_id = translation(unique, SNOWMAN)?;
    let mut lines: Vec<_> = old_id.split('\n').map(str::to_owned).collect();
    for (index, amount) in [(1, "10"), (2, "3")] {
        let marker = format!("<color=#99DEB0>+{amount}</color>");
        let line = lines
            .get_mut(index)
            .filter(|line| line.contains(&marker))
            .ok_or_else(|| {
                format!(
                    "Snowman translation is missing Diamond amount {amount} on line {}",
                    index + 1
                )
            })?;
        // The Diamond amount is the first marker on its line.
        *line = line.replacen(
            &marker,
            &format!("<color=#99DEB0>+{{0|{amount}}}</color>"),
            1,
        );
    }
    if old_id.matches("{810299Diamond:0}").count() != 1 {
        return Err("Snowman translation must have one Diamond counter".into());
    }
    add.insert(
        new_zh,
        lines
            .join("\n")
            .replace("{810299Diamond:0}", "{810299Diamond:0|0}"),
    );
    for (zh, value) in &add {
        if unique.get(zh).is_some_and(|old| old != value.as_str()) {
            return Err(format!("upstream now translates {}; review it", py_repr(zh)).into());
        }
    }
    Ok((change, add))
}

fn pair(zh: &str, value: &str) -> Result<String> {
    Ok(format!(
        "{}: {}",
        serde_json::to_string(zh)?,
        serde_json::to_string(value)?
    ))
}

fn unique_offset(text: &str, needle: &str) -> Option<usize> {
    let mut matches = text.match_indices(needle);
    let (first, _) = matches.next()?;
    matches.next().is_none().then_some(first)
}

fn fix_english(data: &mut Value, fixes: &JsonMap) -> Result<usize> {
    fn fix(value: &mut Value, fixes: &JsonMap) -> Result<bool> {
        let text = value
            .as_str()
            .ok_or("English translation must be a string")?;
        if let Some(replacement) = fixes.get(text) {
            *value = replacement.clone();
            return Ok(true);
        }
        Ok(false)
    }

    let mut fixed = 0;
    let unique = data["unique"].as_object_mut().ok_or("missing unique map")?;
    for value in unique.values_mut() {
        fixed += usize::from(fix(value, fixes)?);
    }
    let rows = data["english_updates"]
        .as_array_mut()
        .ok_or("missing english_updates array")?;
    for row in rows {
        let text = row
            .get_mut(3)
            .ok_or("missing new English text in english_updates row")?;
        fixed += usize::from(fix(text, fixes)?);
    }
    Ok(fixed)
}

fn rename_names(value: &str, source: &str) -> String {
    if !source.contains(FULL_NAME_SOURCE) {
        return NAME_FIXES
            .iter()
            .fold(value.to_owned(), |text, (old, new)| text.replace(old, new));
    }
    let expanded = value.replace("Xiangxiang", FULL_NAME);
    let mut out = String::with_capacity(expanded.len() + 16);
    let mut last = 0;
    for found in XIANG_PAIR_OR_SINGLE.find_iter(&expanded) {
        out.push_str(&expanded[last..found.start()]);
        out.push_str(FULL_NAME);
        last = found.end();
    }
    out.push_str(&expanded[last..]);
    out
}

fn record_replacement(
    replacements: &mut IndexMap<String, String>,
    old: &str,
    new: &str,
) -> Result<()> {
    if let Some(previous) = replacements.get(old) {
        if previous != new {
            return Err(format!(
                "conflicting name fixes for {}: {} and {}",
                py_repr(old),
                py_repr(previous),
                py_repr(new)
            )
            .into());
        }
    } else {
        replacements.insert(old.to_owned(), new.to_owned());
    }
    Ok(())
}

fn fix_names(raw: &str) -> Result<(String, usize)> {
    let mut expected: Value = serde_json::from_str(raw)?;
    let mut replacements: IndexMap<String, String> = IndexMap::new();
    let mut fixed = 0;
    let unique = expected["unique"]
        .as_object_mut()
        .ok_or("missing unique map")?;
    for (source, value) in unique.iter_mut() {
        let text = value.as_str().ok_or("translation must be a string")?;
        let renamed = rename_names(text, source);
        if renamed != text {
            record_replacement(&mut replacements, text, &renamed)?;
            *value = Value::String(renamed);
            fixed += 1;
        }
    }
    let rows = expected["english_updates"]
        .as_array_mut()
        .ok_or("missing english_updates array")?;
    for row in rows {
        let source = row.get(4).and_then(Value::as_str).unwrap_or("").to_owned();
        let text = row
            .get(3)
            .and_then(Value::as_str)
            .ok_or("missing new English text in english_updates row")?
            .to_owned();
        let renamed = rename_names(&text, &source);
        if renamed != text {
            record_replacement(&mut replacements, &text, &renamed)?;
            *row.get_mut(3).unwrap() = Value::String(renamed);
            fixed += 1;
        }
    }
    if fixed == 0 {
        return Ok((raw.to_owned(), 0));
    }
    let mut out = raw.to_owned();
    for (old, new) in &replacements {
        out = out.replace(&serde_json::to_string(old)?, &serde_json::to_string(new)?);
    }
    if serde_json::from_str::<Value>(&out)? != expected {
        return Err("name fix changed something other than translations and update targets".into());
    }
    Ok((out, fixed))
}

fn apply(path: &Path, lang: &str, rules: &Rules) -> Result<()> {
    let mut raw = String::new();
    MultiGzDecoder::new(File::open(path)?).read_to_string(&mut raw)?;
    let mut expected: Value = serde_json::from_str(&raw)?;
    let unique = expected["unique"]
        .as_object_mut()
        .ok_or("missing unique map")?;
    let (mut change, mut add) = if lang == "id" {
        indonesian_fixes(unique)?
    } else {
        (Edits::new(), Edits::new())
    };
    for (zh, entry) in &rules.rewrites {
        if let Some(value) = entry.get(lang) {
            let value = value.as_str().ok_or("rewrite must be a string")?;
            if !unique.contains_key(zh) {
                return Err(
                    format!("upstream no longer has {}; drop its rewrite", py_repr(zh)).into(),
                );
            }
            change.insert(zh.clone(), value.to_owned());
        }
    }
    let mut upstream = Vec::new();
    for (zh, entry) in &rules.additions {
        if let Some(value) = entry.get(lang) {
            let value = value.as_str().ok_or("addition must be a string")?;
            match unique.get(zh) {
                None => {
                    add.insert(zh.clone(), value.to_owned());
                }
                Some(old) if old != value => upstream.push(zh),
                Some(_) => {}
            }
        }
    }

    let mut out = raw.clone();
    let mut changed = 0;
    for (zh, value) in &change {
        let old = translation(unique, zh)?;
        if old != value {
            let old = pair(zh, old)?;
            let offset = unique_offset(&out, &old)
                .ok_or_else(|| format!("expected exactly one JSON pair for {}", py_repr(zh)))?;
            out.replace_range(offset..offset + old.len(), &pair(zh, value)?);
            changed += 1;
        }
    }
    let mut prefix = String::new();
    let mut added = 0;
    let mut from_additions = 0;
    for (zh, value) in &add {
        if !unique.contains_key(zh) {
            prefix.push_str(&pair(zh, value)?);
            prefix.push_str(", ");
            added += 1;
            from_additions += usize::from(rules.additions.contains_key(zh));
        }
    }
    let anchor = "\"unique\": {";
    let offset = unique_offset(&out, anchor).ok_or("expected exactly one unique map anchor")?;
    out.insert_str(offset + anchor.len(), &prefix);
    unique.extend(
        change
            .into_iter()
            .chain(add)
            .map(|(zh, text)| (zh, Value::String(text))),
    );
    let mut data: Value = serde_json::from_str(&out)?;
    if data != expected {
        return Err("something other than the named entries changed".into());
    }
    drop(expected);

    let mut fixed = 0;
    if lang == "en" {
        if dumps(&data, Layout::Inline) != out {
            return Err("catalog no longer round-trips through json".into());
        }
        fixed = fix_english(&mut data, &rules.english)?;
        if fixed != 0 {
            out = dumps(&data, Layout::Inline);
        }
    }
    let (renamed_out, renamed) = fix_names(&out)?;
    out = renamed_out;
    if out != raw {
        let mut gzip = GzBuilder::new()
            .mtime(0)
            .write(Vec::new(), Compression::best());
        gzip.write_all(out.as_bytes())?;
        fs::write(path, gzip.finish()?)?;
    }
    let catalog = if lang == "en" {
        "catalog"
    } else {
        "catalog_id"
    };
    println!(
        "{catalog}: {changed} changed, {added} added ({from_additions} from catalog_additions.json), \
        {fixed} strings fixed from catalog_english_fixes.json, {renamed} chessplayer names fixed"
    );
    for zh in upstream {
        let head: String = zh.chars().take(30).collect();
        println!(
            "  upstream now translates {}; its translation kept",
            py_repr(&head)
        );
    }
    Ok(())
}

fn run() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let first = args.next();
    if first
        .as_deref()
        .is_some_and(|arg| arg == "--help" || arg == "-h")
    {
        println!("{USAGE}");
        return Ok(());
    }
    if first.as_deref().is_none_or(|arg| arg != "--resources") {
        return Err(USAGE.into());
    }
    let resources = PathBuf::from(args.next().ok_or(USAGE)?);
    let mut languages = args
        .map(|arg| match arg.to_str() {
            Some("en") => Ok("en"),
            Some("id") => Ok("id"),
            _ => Err(USAGE),
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if languages.is_empty() {
        languages.extend(["en", "id"]);
    }
    let rules = Rules::load()?;
    for lang in languages {
        let catalog = if lang == "en" {
            "catalog"
        } else {
            "catalog_id"
        };
        let path = resources.join(catalog).join("catalog.json.gz");
        apply(&path, lang, &rules).map_err(|err| format!("{}: {err}", path.display()))?;
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}
