//! Validation of translated localization records against the original text.

use crate::protobuf::{self, Error, LocalizationField};
use indexmap::IndexMap;
use std::collections::{HashMap, HashSet};

type Sources = HashMap<String, String>;
type Context<T> = HashMap<String, HashMap<String, HashMap<String, T>>>;

#[derive(Debug, Default)]
pub struct Catalog {
    unique: Sources,
    context: Context<String>,
    english_updates: Context<(String, String)>,
    pub english_bridge: IndexMap<String, (String, String)>,
    targets: HashSet<String>,
}

impl Catalog {
    /// Builds the text view of an already validated catalog.
    pub fn from_entries(
        unique: Sources,
        contextual: impl IntoIterator<Item = (String, String, String, String)>,
        english_updates: impl IntoIterator<Item = (String, String, String, String, String)>,
    ) -> Self {
        let targets = unique.values().cloned().collect();
        let mut catalog = Self {
            unique,
            targets,
            ..Self::default()
        };
        for (asset, key, source, target) in contextual {
            catalog.targets.insert(target.clone());
            catalog
                .context
                .entry(asset)
                .or_default()
                .entry(key)
                .or_default()
                .insert(source, target);
        }
        for (asset, key, previous, target, base_source) in english_updates {
            catalog.targets.insert(target.clone());
            catalog
                .english_updates
                .entry(asset)
                .or_default()
                .entry(key)
                .or_default()
                .insert(previous, (target, base_source));
        }
        catalog
    }

    /// Attaches an EN -> (target, cn_base_source) bridge for patching over a foreign English base.
    pub fn with_english_bridge(
        mut self,
        bridge: impl IntoIterator<Item = (String, (String, String))>,
    ) -> Self {
        self.english_bridge.extend(bridge);
        self
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum TableError {
    Wire(Error),
    UnexpectedTopLevel,
    UnexpectedRecord,
    Empty,
}

impl From<Error> for TableError {
    fn from(error: Error) -> Self {
        Self::Wire(error)
    }
}

impl TableError {
    pub fn python_class(&self) -> &'static str {
        match self {
            Self::Wire(err) => err.python_class(),
            _ => "ProtobufError",
        }
    }
}

impl std::fmt::Display for TableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Wire(err) => err.fmt(f),
            Self::UnexpectedTopLevel => f.write_str("Unexpected top-level field"),
            Self::UnexpectedRecord => f.write_str("Missing, duplicate, or unknown record fields"),
            Self::Empty => f.write_str("Empty table"),
        }
    }
}

impl std::error::Error for TableError {}

#[derive(Debug)]
pub struct Translation {
    pub output: Option<Vec<u8>>,
    // Counter insertion order reaches the scan report.
    pub counts: Vec<(&'static str, usize)>,
    /// Non-CJK natural-language English strings not in `catalog.targets`, kept out of `counts`
    /// so pristine CN table counts remain byte-for-byte identical.
    pub foreign_non_cjk: usize,
}

/// Heuristic for natural-language English strings translated by a third-party patcher.
pub fn looks_like_foreign_english(source: &str) -> bool {
    if source.len() < 8 || !source.contains(' ') || source.contains('_') || source.contains('/') {
        return false;
    }
    let mut words = 0usize;
    for token in source.split_ascii_whitespace() {
        let trimmed = token.trim_matches(|c: char| c.is_ascii_punctuation());
        if !trimmed.is_empty()
            && trimmed.bytes().all(|b| b.is_ascii_alphabetic())
            && trimmed.bytes().any(|b| b.is_ascii_lowercase())
        {
            words += 1;
            if words >= 2 {
                return true;
            }
        }
    }
    false
}

fn should_enable_english_bridge(raw: &[u8], catalog: &Catalog) -> bool {
    if catalog.english_bridge.is_empty() {
        return false;
    }
    let mut cjk_records = 0usize;
    let mut bridge_hits = 0usize;
    for outer in protobuf::localization_fields(raw) {
        let Ok(outer) = outer else {
            return false;
        };
        if outer.tag != 10 {
            return false;
        }
        let Ok((first, second)) = record_parts(outer.payload) else {
            return false;
        };
        let source_field = if first.tag == 10 { &second } else { &first };
        let Ok(source) = protobuf::decode_str(source_field.payload) else {
            return false;
        };
        if contains_cjk(source) {
            cjk_records += 1;
        } else if !catalog.targets.contains(source)
            && source.len() >= 4
            && source.bytes().any(|b| b.is_ascii_lowercase())
            && catalog.english_bridge.contains_key(source)
        {
            bridge_hits += 1;
        }
    }
    bridge_hits > 0 && bridge_hits >= cjk_records
}

fn increment(counts: &mut Vec<(&'static str, usize)>, key: &'static str) {
    if let Some((_, count)) = counts.iter_mut().find(|(existing, _)| *existing == key) {
        *count += 1;
    } else {
        counts.push((key, 1));
    }
}

fn record_parts(
    nested: &[u8],
) -> Result<(LocalizationField<'_>, LocalizationField<'_>), TableError> {
    let mut parts = protobuf::localization_fields(nested);
    let first = parts.next().transpose()?;
    let second = parts.next().transpose()?;
    let mut extra = false;
    for part in parts {
        part?;
        extra = true;
    }
    match (first, second) {
        (Some(a), Some(b)) if !extra && a.tag != b.tag => Ok((a, b)),
        _ => Err(TableError::UnexpectedRecord),
    }
}

pub fn translate_table(
    raw: &[u8],
    asset: u64,
    catalog: &Catalog,
    build_output: bool,
) -> Result<Translation, TableError> {
    let asset = format!("{asset:016X}");
    let contextual = catalog.context.get(&asset);
    let english_updates = catalog.english_updates.get(&asset);
    let bridge_enabled = should_enable_english_bridge(raw, catalog);
    let mut foreign_non_cjk = 0usize;
    let mut output = build_output.then(|| Vec::with_capacity(raw.len()));
    let mut record = Vec::new();
    let mut counts = Vec::new();
    for outer in protobuf::localization_fields(raw) {
        let outer = outer?;
        if outer.tag != 10 {
            return Err(TableError::UnexpectedTopLevel);
        }
        let (first, second) = record_parts(outer.payload)?;
        let (key_field, source_field) = if first.tag == 10 {
            (&first, &second)
        } else {
            (&second, &first)
        };
        let key = protobuf::decode_str(key_field.payload)?;
        let source = protobuf::decode_str(source_field.payload)?;
        increment(&mut counts, "records");
        let mut bridged = false;
        let candidate = if let Some((target, base)) = english_updates
            .and_then(|keys| keys.get(key))
            .and_then(|sources| sources.get(source))
        {
            Some((target.as_str(), base.as_str()))
        } else if catalog.targets.contains(source) {
            increment(&mut counts, "already_english");
            None
        } else if contains_cjk(source) {
            let target = contextual
                .and_then(|keys| keys.get(key))
                .and_then(|sources| sources.get(source))
                .or_else(|| catalog.unique.get(source));
            if target.is_none() {
                increment(&mut counts, "unknown");
            }
            target.map(|target| (target.as_str(), source))
        } else if bridge_enabled
            && let Some((target, base)) = catalog.english_bridge.get(source)
        {
            bridged = true;
            Some((target.as_str(), base.as_str()))
        } else {
            if looks_like_foreign_english(source) {
                foreign_non_cjk += 1;
            }
            None
        };
        let target = candidate.and_then(|(target, base)| {
            if validate_translation(base, Some(target)).0 {
                Some(target)
            } else {
                increment(&mut counts, "invalid_translation");
                None
            }
        });
        if let Some(target) = target.filter(|target| *target != source) {
            if let Some(output) = &mut output {
                record.clear();
                for field in [first, second] {
                    if field.tag == 10 {
                        record.extend_from_slice(field.raw);
                    } else {
                        protobuf::put_field(&mut record, 18, target.as_bytes());
                    }
                }
                protobuf::put_field(output, 10, &record);
            }
            increment(&mut counts, "translated");
            if bridged {
                increment(&mut counts, "bridged_from_english");
            }
        } else if let Some(output) = &mut output {
            output.extend_from_slice(outer.raw);
        }
    }
    if counts.is_empty() {
        return Err(TableError::Empty);
    }
    Ok(Translation {
        output,
        counts,
        foreign_non_cjk,
    })
}

pub fn contains_cjk(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}'))
}

fn tags(text: &str) -> impl Iterator<Item = (usize, &str)> {
    matches_at(text, |suffix| {
        let body = suffix.strip_prefix('<')?;
        if body.starts_with("/>") {
            return Some(3);
        }
        if !body
            .strip_prefix('/')
            .unwrap_or(body)
            .as_bytes()
            .first()?
            .is_ascii_alphabetic()
        {
            return None;
        }
        Some(body.find('>')? + 2)
    })
}

fn placeholders(text: &str) -> impl Iterator<Item = (usize, &str)> {
    matches_at(text, |suffix| {
        if let Some(body) = suffix.strip_prefix('{') {
            let end = body.find(['{', '}'])?;
            return body[end..].starts_with('}').then_some(end + 2);
        }
        let body = suffix.strip_prefix('%')?;
        let digits = decimal_prefix(body);
        if digits > 0
            && let Some(positional) = body[digits..].strip_prefix('$')
            && let Some(len) = printf_body(positional)
        {
            return Some(digits + 2 + len);
        }
        printf_body(body).map(|len| len + 1)
    })
}

fn matches_at(
    text: &str,
    mut matcher: impl FnMut(&str) -> Option<usize>,
) -> impl Iterator<Item = (usize, &str)> {
    let mut end = 0;
    text.char_indices().filter_map(move |(index, _)| {
        if index < end {
            return None;
        }
        let len = matcher(&text[index..])?;
        end = index + len;
        Some((index, &text[index..end]))
    })
}

fn printf_body(text: &str) -> Option<usize> {
    let flags = text.trim_start_matches(['-', '+', '0', ' ', '#']);
    let width = flags
        .strip_prefix('*')
        .unwrap_or(&flags[decimal_prefix(flags)..]);
    let mut conversion = width;
    if let Some(precision) = width.strip_prefix('.') {
        let digits = decimal_prefix(precision);
        if digits == 0 {
            return None;
        }
        conversion = &precision[digits..];
    }
    let bytes = conversion.as_bytes();
    if !b"diuoxXfFeEgGaAcspn%".contains(bytes.first()?)
        || bytes.get(1).is_some_and(u8::is_ascii_alphabetic)
    {
        return None;
    }
    Some(text.len() - conversion.len() + 1)
}

fn decimal_prefix(text: &str) -> usize {
    text.find(|c: char| !is_decimal(c)).unwrap_or(text.len())
}

fn is_decimal(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_digit();
    }
    // Unicode 15.0 Nd ranges used by CPython 3.12's regex \d. The mathematical block
    // contains five consecutive sets of digits. All the other ranges contain ten.
    const STARTS: &[u32] = &[
        0x660, 0x6f0, 0x7c0, 0x966, 0x9e6, 0xa66, 0xae6, 0xb66, 0xbe6, 0xc66, 0xce6, 0xd66, 0xde6,
        0xe50, 0xed0, 0xf20, 0x1040, 0x1090, 0x17e0, 0x1810, 0x1946, 0x19d0, 0x1a80, 0x1a90,
        0x1b50, 0x1bb0, 0x1c40, 0x1c50, 0xa620, 0xa8d0, 0xa900, 0xa9d0, 0xa9f0, 0xaa50, 0xabf0,
        0xff10, 0x104a0, 0x10d30, 0x11066, 0x110f0, 0x11136, 0x111d0, 0x112f0, 0x11450, 0x114d0,
        0x11650, 0x116c0, 0x11730, 0x118e0, 0x11950, 0x11c50, 0x11d50, 0x11da0, 0x11f50, 0x16a60,
        0x16ac0, 0x16b50, 0x1e140, 0x1e2f0, 0x1e4f0, 0x1e950, 0x1fbf0,
    ];
    let c = u32::from(c);
    let index = STARTS.partition_point(|start| *start <= c);
    (0x1d7ce..=0x1d7ff).contains(&c) || (index > 0 && c - STARTS[index - 1] < 10)
}

fn remove_tags(text: &str) -> String {
    let mut visible = String::with_capacity(text.len());
    let mut start = 0;
    for (index, tag) in tags(text) {
        visible.push_str(&text[start..index]);
        start = index + tag.len();
    }
    visible.push_str(&text[start..]);
    visible
}

/// Splits a `{key:value}` brace placeholder into `(key, value)`.
pub fn brace_key_value(token: &str) -> Option<(&str, &str)> {
    let inner = token.strip_prefix('{')?.strip_suffix('}')?;
    inner.split_once(':')
}

fn rhs_branches_match(src_rhs: &str, dst_rhs: &str) -> bool {
    let mut src_branches = src_rhs.split('|');
    let mut dst_branches = dst_rhs.split('|');
    loop {
        match (src_branches.next(), dst_branches.next()) {
            (Some(src), Some(dst)) => {
                if !src.trim().is_empty() && dst.trim().is_empty() {
                    return false;
                }
            }
            (None, None) => return true,
            _ => return false,
        }
    }
}

/// Checks that `target` keeps `source`'s placeholders.
///
/// Most placeholders must match verbatim. For `{key:rhs}` tokens whose source `rhs`
/// contains CJK display text (such as `{bool_...:未获得|已获得}` or `{开奖回合:...}`),
/// the key, `|` branch count, non-empty branches, and inner `<tag>` sequence must match
/// while the display text itself may be translated.
pub fn placeholders_match<'a>(
    source: impl IntoIterator<Item = &'a str>,
    target: impl IntoIterator<Item = &'a str>,
) -> bool {
    let source: Vec<&'a str> = source.into_iter().collect();
    let target: Vec<&'a str> = target.into_iter().collect();
    if source.len() != target.len() {
        return false;
    }
    let mut translatable = Vec::new();
    let mut exact = Vec::new();
    for token in source {
        if let Some((key, rhs)) = brace_key_value(token)
            && contains_cjk(rhs)
        {
            translatable.push((key, rhs));
        } else {
            exact.push(token);
        }
    }
    if translatable.is_empty() {
        return counts(exact.into_iter()) == counts(target.into_iter());
    }
    let mut remaining = counts(target.into_iter());
    for token in exact {
        let Some(count) = remaining.get_mut(token) else {
            return false;
        };
        *count -= 1;
        if *count == 0 {
            remaining.remove(token);
        }
    }
    for (src_key, src_rhs) in translatable {
        let matched = remaining.keys().copied().find(|candidate| {
            let Some((dst_key, dst_rhs)) = brace_key_value(candidate) else {
                return false;
            };
            dst_key == src_key
                && rhs_branches_match(src_rhs, dst_rhs)
                && tags(src_rhs)
                    .map(|(_, tag)| tag)
                    .eq(tags(dst_rhs).map(|(_, tag)| tag))
        });
        let Some(matched) = matched else {
            return false;
        };
        let count = remaining.get_mut(matched).expect("matched key exists");
        *count -= 1;
        if *count == 0 {
            remaining.remove(matched);
        }
    }
    remaining.is_empty()
}

fn visible_cjk(text: &str) -> bool {
    let visible = remove_tags(text);
    let mut start = 0;
    for (index, token) in placeholders(&visible) {
        if contains_cjk(&visible[start..index]) {
            return true;
        }
        if let Some((_, rhs)) = brace_key_value(token)
            && contains_cjk(rhs)
        {
            return true;
        }
        start = index + token.len();
    }
    contains_cjk(&visible[start..])
}

fn counts<T: Eq + std::hash::Hash>(items: impl Iterator<Item = T>) -> HashMap<T, usize> {
    let mut counts = HashMap::new();
    for item in items {
        *counts.entry(item).or_default() += 1;
    }
    counts
}

fn controls(text: &str) -> impl Iterator<Item = char> {
    text.chars()
        .filter(|c| matches!(c, '\u{2540}'..='\u{257f}'))
}

/// Returns the same validation reason as the reference runtime.
pub fn validate_translation(source: &str, translated: Option<&str>) -> (bool, &'static str) {
    let Some(translated) = translated else {
        return (false, "empty");
    };
    if translated
        .chars()
        .all(|c| c.is_whitespace() || matches!(c, '\u{1c}'..='\u{1f}'))
    {
        return (false, "empty");
    }
    if visible_cjk(translated) {
        return (false, "still_chinese");
    }
    if !(tags(source)
        .map(|(_, tag)| tag)
        .eq(tags(translated).map(|(_, tag)| tag))
        || (source.starts_with("<{") && source.ends_with('>')))
    {
        return (false, "tags_changed");
    }
    if !placeholders_match(
        placeholders(source).map(|(_, token)| token),
        placeholders(translated).map(|(_, token)| token),
    ) {
        return (false, "placeholders_changed");
    }
    if counts(controls(source)) != counts(controls(translated)) {
        return (false, "control_tokens_changed");
    }
    if source.contains(';') && source.matches(';').count() != translated.matches(';').count() {
        return (false, "semicolons_changed");
    }
    let source_len = source.chars().count();
    if source_len >= 4 && translated.chars().count() > source_len.saturating_mul(8).max(48) {
        return (false, "extreme_expansion");
    }
    (true, "ok")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholder_boundaries_allow_adjacent_tokens_and_unicode_digits() {
        let input = "%d%% %０.２f {%汉} %dmg %2$*s";
        assert_eq!(
            placeholders(input)
                .map(|(_, text)| text)
                .collect::<Vec<_>>(),
            ["%d", "%%", "%０.２f", "{%汉}", "%2$*s"]
        );
    }

    fn build_table(rows: &[(&str, &str)]) -> Vec<u8> {
        let mut out = Vec::new();
        for &(key, value) in rows {
            let mut rec = Vec::new();
            protobuf::put_field(&mut rec, 10, key.as_bytes());
            protobuf::put_field(&mut rec, 18, value.as_bytes());
            protobuf::put_field(&mut out, 10, &rec);
        }
        out
    }

    fn decode_table(raw: &[u8]) -> Vec<(String, String)> {
        let mut rows = Vec::new();
        for outer in protobuf::localization_fields(raw) {
            let outer = outer.unwrap();
            let (first, second) = record_parts(outer.payload).unwrap();
            let (k, v) = if first.tag == 10 {
                (first, second)
            } else {
                (second, first)
            };
            rows.push((
                protobuf::decode_str(k.payload).unwrap().to_owned(),
                protobuf::decode_str(v.payload).unwrap().to_owned(),
            ));
        }
        rows
    }

    #[test]
    fn pristine_cn_table_stays_untouched_even_with_english_bridge_loaded() {
        let catalog = Catalog::from_entries(
            HashMap::from([
                ("开始游戏".to_owned(), "Mulai Permainan".to_owned()),
                ("退出".to_owned(), "Keluar".to_owned()),
                ("设置".to_owned(), "Pengaturan".to_owned()),
            ]),
            [],
            [],
        )
        .with_english_bridge([(
            "Start Game".to_owned(),
            ("Mulai Permainan".to_owned(), "开始游戏".to_owned()),
        )]);
        let raw = build_table(&[
            ("k1", "开始游戏"),
            ("k2", "退出"),
            ("k3", "Start Game"),
        ]);
        let res = translate_table(&raw, 0x0A, &catalog, true).unwrap();
        assert_eq!(res.counts, vec![("records", 3), ("translated", 2)]);
        let decoded = decode_table(res.output.as_deref().unwrap());
        assert_eq!(
            decoded,
            vec![
                ("k1".to_owned(), "Mulai Permainan".to_owned()),
                ("k2".to_owned(), "Keluar".to_owned()),
                ("k3".to_owned(), "Start Game".to_owned()),
            ]
        );
    }

    #[test]
    fn english_predominant_table_bridges_en_and_translates_leftover_cn() {
        let catalog = Catalog::from_entries(
            HashMap::from([
                ("开始游戏".to_owned(), "Mulai Permainan".to_owned()),
                ("退出游戏".to_owned(), "Keluar Permainan".to_owned()),
                ("未翻译的".to_owned(), "Belum Diterjemahkan".to_owned()),
            ]),
            [],
            [],
        )
        .with_english_bridge([
            (
                "Start Game".to_owned(),
                ("Mulai Permainan".to_owned(), "开始游戏".to_owned()),
            ),
            (
                "Exit Game".to_owned(),
                ("Keluar Permainan".to_owned(), "退出游戏".to_owned()),
            ),
        ]);
        let raw = build_table(&[
            ("k1", "Start Game"),
            ("k2", "Exit Game"),
            ("k3", "未翻译的"),
            ("k4", "Third party custom text"),
        ]);
        let res = translate_table(&raw, 0x0A, &catalog, true).unwrap();
        assert_eq!(
            res.counts,
            vec![
                ("records", 4),
                ("translated", 3),
                ("bridged_from_english", 2),
            ]
        );
        assert_eq!(res.foreign_non_cjk, 1);
        let decoded = decode_table(res.output.as_deref().unwrap());
        assert_eq!(
            decoded,
            vec![
                ("k1".to_owned(), "Mulai Permainan".to_owned()),
                ("k2".to_owned(), "Keluar Permainan".to_owned()),
                ("k3".to_owned(), "Belum Diterjemahkan".to_owned()),
                ("k4".to_owned(), "Third party custom text".to_owned()),
            ]
        );
    }

    #[test]
    fn translatable_brace_rhs_validates_key_branches_tags_and_cjk() {
        let sang_qi_src = "<a href=4><color=#ffffff>╤<b>凯旋</b></color></a>：根据棋手等级，获得1份奖励（{bool_ResCardInfoDataBin_5341_53411_0:1能量|<a href=3130012><color=#ffffff>╆<b>转瞬</b></color></a>英雄牌}）。";
        let sang_qi_en = "<a href=4><color=#ffffff>╤<b>Triumph</b></color></a>: Based on Chessplayer Level, gain 1 reward ({bool_ResCardInfoDataBin_5341_53411_0:1 Energy|<a href=3130012><color=#ffffff>╆<b>Fleeting</b></color></a> Hero Card}).";
        let sang_qi_id = "<a href=4><color=#ffffff>╤<b>Triumph</b></color></a>: Berdasarkan Level Chessplayer, dapatkan 1 hadiah ({bool_ResCardInfoDataBin_5341_53411_0:1 Energy|Kartu Hero <a href=3130012><color=#ffffff>╆<b>Fleeting</b></color></a>}).";
        let sang_qi_untranslated_rhs = "<a href=4><color=#ffffff>╤<b>Triumph</b></color></a>: Based on Chessplayer Level, gain 1 reward ({bool_ResCardInfoDataBin_5341_53411_0:1能量|<a href=3130012><color=#ffffff>╆<b>转瞬</b></color></a>英雄牌}).";
        assert_eq!(validate_translation(sang_qi_src, Some(sang_qi_en)), (true, "ok"));
        assert_eq!(validate_translation(sang_qi_src, Some(sang_qi_id)), (true, "ok"));
        assert_eq!(
            validate_translation(sang_qi_src, Some(sang_qi_untranslated_rhs)),
            (false, "still_chinese")
        );

        let fuzi_src = "每回合首次<a href=13><color=#ffffff>╦<b>合成</b></color></a>时，获得1张<color=#ffffff><b>招募战术</b></color>。{bool_ResCardInfoDataBin_1391_13911_0:（未获得）|（已获得）}";
        let fuzi_en = "First time you <a href=13><color=#ffffff>╦<b>Combine</b></color></a> each Round, Obtain 1 <color=#ffffff><b>Recruitment Tactics</b></color>. {bool_ResCardInfoDataBin_1391_13911_0:(Not Obtained)|(Obtained)}";
        let fuzi_wrong_key = "First time you <a href=13><color=#ffffff>╦<b>Combine</b></color></a> each Round, Obtain 1 <color=#ffffff><b>Recruitment Tactics</b></color>. {bool_other:(Not Obtained)|(Obtained)}";
        let fuzi_missing_branch = "First time you <a href=13><color=#ffffff>╦<b>Combine</b></color></a> each Round, Obtain 1 <color=#ffffff><b>Recruitment Tactics</b></color>. {bool_ResCardInfoDataBin_1391_13911_0:(Not Obtained)}";
        let fuzi_empty_branch = "First time you <a href=13><color=#ffffff>╦<b>Combine</b></color></a> each Round, Obtain 1 <color=#ffffff><b>Recruitment Tactics</b></color>. {bool_ResCardInfoDataBin_1391_13911_0:(Not Obtained)|}";
        assert_eq!(validate_translation(fuzi_src, Some(fuzi_en)), (true, "ok"));
        assert_eq!(
            validate_translation(fuzi_src, Some(fuzi_wrong_key)),
            (false, "placeholders_changed")
        );
        assert_eq!(
            validate_translation(fuzi_src, Some(fuzi_missing_branch)),
            (false, "placeholders_changed")
        );
        assert_eq!(
            validate_translation(fuzi_src, Some(fuzi_empty_branch)),
            (false, "placeholders_changed")
        );

        // Numeric RHS and CJK variable names remain exact.
        assert_eq!(
            validate_translation("消耗{推演战术:-5}能量", Some("Costs {推演战术:-5} Energy")),
            (true, "ok")
        );
        assert_eq!(
            validate_translation("获得{AddEnergy:2}能量", Some("Gain {AddEnergy:3} Energy")),
            (false, "placeholders_changed")
        );
        assert_eq!(
            validate_translation(
                "第{开奖回合:4/7/10回合中的某一}回合",
                Some("Round {开奖回合:4/7/10}")
            ),
            (true, "ok")
        );
    }

    #[test]
    fn looks_like_foreign_english_filters_identifiers_and_paths() {
        assert!(looks_like_foreign_english("Click to start"));
        assert!(looks_like_foreign_english("Battle Pass Season"));
        assert!(!looks_like_foreign_english("Short"));
        assert!(!looks_like_foreign_english("UI_Button_Start game"));
        assert!(!looks_like_foreign_english("Assets/UI/MainMenu text"));
        assert!(!looks_like_foreign_english("HP +1000"));
        assert!(!looks_like_foreign_english("ALL CAPS TITLE"));
    }
}
