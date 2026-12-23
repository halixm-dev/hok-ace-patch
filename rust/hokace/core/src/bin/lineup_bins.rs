//! Map the three package-1 config bins whose rows carry lineup share codes.
//!
//! Port of `tools/research/lineup_bins.py`:
//! `lineup_bins --game <dump> --prime <prime-layer> --out <dir>`
//!
//! A share code is base64 of raw deflate of an `OSProto.OneLineup` protobuf. This tool inspects
//! the three lineup share-code config bins (`F79FB1A213A9DA90`, `6A2B886E5DCF22DC`,
//! `C0C56FEFDCA0EA5D`) across prime and override layers, matches each bin against the package-10
//! Lua `ResData.*` annotations and package-1 data-bin registry, decodes every `OneLineup` share
//! code, checks protobuf/deflate/base64 round trips and derived digests, and writes
//! `lineup-strings.json` and `lineup-bins.json` into `--out`.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::error::Error;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::LazyLock;

use flate2::{Compression, Crc, write::DeflateEncoder};
use hokace_core::{
    config_bin::{self, Field, ROW_FIELD, Value as ConfigValue},
    lineup_codes, pyzlib, qts_relocate,
    scan::{self, Package},
};
use indexmap::IndexMap;
use md5::{Digest, Md5};
use regex::Regex;
use serde_json::{Map, Value, json};

type Check<T> = Result<T, Box<dyn Error>>;

const USAGE: &str = "Usage: lineup_bins --game <dump> --prime <prime-layer> --out <dir>";
const LAYERS: [&str; 2] = ["prime", "override"];
const CODE_FIELD_NAMES: [&str; 3] = ["FormationDataCode", "Encode", "LineupCode"];
const ANNOTATIONS_MARKER: &[u8] = b"---@class ResData.ResSeasonAILineupDataBin";
const REGISTRY_MARKER: &[u8] = b"ResData.ResSeasonAILineupDataBin";

static CLASS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^---@class ResData\.(\S+)").expect("valid class regex"));
static FIELD_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^---@field (\S+) (\S+)").expect("valid field regex"));

#[derive(Clone, Copy)]
enum FieldKind {
    Int,
    Ints,
    Str,
    Msg(&'static MessageSchema),
}

struct FieldSpec {
    number: u128,
    name: &'static str,
    kind: FieldKind,
}

struct MessageSchema {
    name: &'static str,
    fields: &'static [FieldSpec],
}

impl MessageSchema {
    fn get(&self, number: u128) -> Option<&'static FieldSpec> {
        self.fields.iter().find(|spec| spec.number == number)
    }
}

static HERO: MessageSchema = MessageSchema {
    name: "STLineupHero",
    fields: &[
        FieldSpec {
            number: 1,
            name: "ID",
            kind: FieldKind::Int,
        },
        FieldSpec {
            number: 3,
            name: "Level",
            kind: FieldKind::Int,
        },
        FieldSpec {
            number: 4,
            name: "EquipIDs",
            kind: FieldKind::Ints,
        },
        FieldSpec {
            number: 5,
            name: "Type",
            kind: FieldKind::Int,
        },
        FieldSpec {
            number: 6,
            name: "IsEvo",
            kind: FieldKind::Int,
        },
        FieldSpec {
            number: 7,
            name: "Desc",
            kind: FieldKind::Str,
        },
        FieldSpec {
            number: 8,
            name: "PositionX",
            kind: FieldKind::Int,
        },
        FieldSpec {
            number: 9,
            name: "PositionZ",
            kind: FieldKind::Int,
        },
    ],
};

static OPERATION: MessageSchema = MessageSchema {
    name: "STOperationDetail",
    fields: &[
        FieldSpec {
            number: 1,
            name: "Index",
            kind: FieldKind::Int,
        },
        FieldSpec {
            number: 2,
            name: "BeginRound",
            kind: FieldKind::Int,
        },
        FieldSpec {
            number: 3,
            name: "EndRound",
            kind: FieldKind::Int,
        },
        FieldSpec {
            number: 4,
            name: "MainHeroIDs",
            kind: FieldKind::Msg(&HERO),
        },
        FieldSpec {
            number: 5,
            name: "SubHeroIDs",
            kind: FieldKind::Msg(&HERO),
        },
        FieldSpec {
            number: 6,
            name: "Desc",
            kind: FieldKind::Str,
        },
    ],
};

static LORD: MessageSchema = MessageSchema {
    name: "STLineupLordInfo",
    fields: &[
        FieldSpec {
            number: 1,
            name: "LordID",
            kind: FieldKind::Int,
        },
        FieldSpec {
            number: 2,
            name: "Desc",
            kind: FieldKind::Str,
        },
    ],
};

static ONE_LINEUP: MessageSchema = MessageSchema {
    name: "OneLineup",
    fields: &[
        FieldSpec {
            number: 1,
            name: "Name",
            kind: FieldKind::Str,
        },
        FieldSpec {
            number: 2,
            name: "Provider",
            kind: FieldKind::Str,
        },
        FieldSpec {
            number: 3,
            name: "PreviewHeroes",
            kind: FieldKind::Msg(&HERO),
        },
        FieldSpec {
            number: 4,
            name: "Type",
            kind: FieldKind::Int,
        },
        FieldSpec {
            number: 5,
            name: "SimpleDesc",
            kind: FieldKind::Str,
        },
        FieldSpec {
            number: 6,
            name: "PositionDesc",
            kind: FieldKind::Str,
        },
        FieldSpec {
            number: 7,
            name: "EquipDesc",
            kind: FieldKind::Str,
        },
        FieldSpec {
            number: 8,
            name: "OperationDetails",
            kind: FieldKind::Msg(&OPERATION),
        },
        FieldSpec {
            number: 9,
            name: "LordInfos",
            kind: FieldKind::Msg(&LORD),
        },
        FieldSpec {
            number: 10,
            name: "TalentIDs",
            kind: FieldKind::Ints,
        },
        FieldSpec {
            number: 11,
            name: "EffectCardIDs",
            kind: FieldKind::Ints,
        },
        FieldSpec {
            number: 12,
            name: "TalentDesc",
            kind: FieldKind::Str,
        },
        FieldSpec {
            number: 13,
            name: "EffectCardDesc",
            kind: FieldKind::Str,
        },
        FieldSpec {
            number: 14,
            name: "Version",
            kind: FieldKind::Str,
        },
        FieldSpec {
            number: 15,
            name: "SeasonID",
            kind: FieldKind::Int,
        },
    ],
};

const INFERRED: &[(&str, &[u32])] = &[
    ("OneLineup", &[10, 11, 12, 13]),
    ("STLineupHero", &[]),
    ("STOperationDetail", &[]),
    ("STLineupLordInfo", &[]),
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliArgs {
    game: PathBuf,
    prime: PathBuf,
    out: PathBuf,
}

fn parse_args<I>(args: I) -> Result<Option<CliArgs>, &'static str>
where
    I: IntoIterator<Item = std::ffi::OsString>,
{
    let mut iter = args.into_iter();
    let mut game = None;
    let mut prime = None;
    let mut out = None;

    while let Some(flag) = iter.next() {
        match flag.to_str() {
            Some("-h" | "--help") => return Ok(None),
            Some("--game") => game = Some(PathBuf::from(iter.next().ok_or(USAGE)?)),
            Some("--prime") => prime = Some(PathBuf::from(iter.next().ok_or(USAGE)?)),
            Some("--out") => out = Some(PathBuf::from(iter.next().ok_or(USAGE)?)),
            _ => return Err(USAGE),
        }
    }

    Ok(Some(CliArgs {
        game: game.ok_or(USAGE)?,
        prime: prime.ok_or(USAGE)?,
        out: out.ok_or(USAGE)?,
    }))
}

fn has_cjk(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(
            c,
            '\u{3000}'..='\u{303F}' | '\u{3400}'..='\u{9FFF}' | '\u{FF00}'..='\u{FFEF}'
        )
    })
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack.windows(needle.len()).any(|window| window == needle)
}

fn base64_only(data: &[u8]) -> Vec<u8> {
    data.iter()
        .copied()
        .filter(|&b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
        .collect()
}

fn decode_ascii_replace(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| if b < 0x80 { char::from(b) } else { '\u{FFFD}' })
        .collect()
}

fn decode_latin1_lower(bytes: &[u8]) -> String {
    bytes
        .iter()
        .flat_map(|&b| char::from(b).to_lowercase())
        .collect()
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = Crc::new();
    crc.update(data);
    crc.sum()
}

fn md5_digest(data: &[u8]) -> [u8; 16] {
    let mut hasher = Md5::new();
    hasher.update(data);
    hasher.finalize().into()
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn salted_md5(code: &str) -> String {
    let payload = format!("{}{}osgame", code.chars().count(), code);
    hex_lower(&md5_digest(payload.as_bytes()))
}

/// Rebuild a protobuf message from its parsed fields, recursing into known submessages.
fn reencode(data: &[u8], schema: &MessageSchema, by_number: bool) -> Check<Vec<u8>> {
    let mut entries = config_bin::fields(data)?;
    for entry in &mut entries {
        if entry.wire == 2
            && let Some(spec) = schema.get(entry.number)
            && let FieldKind::Msg(sub) = spec.kind
            && let ConfigValue::Bytes(bytes) = &entry.value
        {
            entry.value = ConfigValue::Bytes(reencode(bytes, sub, by_number)?);
        }
    }
    if by_number {
        entries.sort_by_key(|entry| entry.number);
    }
    Ok(config_bin::encode(&entries)?)
}

fn package_dir(root: &Path, package: &str) -> Check<PathBuf> {
    let candidates = [
        root.join("WXQ_Data/Package/builtin").join(package),
        root.join(package),
    ];
    for candidate in candidates {
        if candidate.is_dir() {
            return Ok(candidate);
        }
    }
    Err(format!("no package {package} under {}", root.display()).into())
}

fn read_assets(
    pkg_dir: &Path,
    wanted: Option<&HashSet<u64>>,
) -> Check<Vec<(String, Vec<u8>)>> {
    let package = Package::open(pkg_dir)?;
    let slots = scan::build_slot_map(&package, &mut Vec::new())?;
    let mut out = Vec::new();
    for &file_hash in package.entries.keys() {
        if let Some(filter) = wanted
            && !filter.contains(&file_hash)
        {
            continue;
        }
        if let Ok(Some(raw)) = qts_relocate::read_raw(&package, &slots, file_hash) {
            out.push((format!("{file_hash:016X}"), raw));
        }
    }
    Ok(out)
}

type ResDataClasses = IndexMap<String, Vec<(String, String)>>;

/// `{ResData class: [(field, type)] in declared order}`, from the package's Lua annotation asset.
fn load_annotations(pkg_dir: &Path) -> Check<ResDataClasses> {
    let pkg_name = pkg_dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    for (name, raw) in read_assets(pkg_dir, None)? {
        if !contains_bytes(&raw, ANNOTATIONS_MARKER) {
            continue;
        }
        let mut classes: ResDataClasses = IndexMap::new();
        let mut current: Option<String> = None;
        let decoded = String::from_utf8_lossy(&raw);
        for line in decoded.lines() {
            if let Some(caps) = CLASS_RE.captures(line) {
                let class_name = caps[1].to_owned();
                classes.insert(class_name.clone(), Vec::new());
                current = Some(class_name);
                continue;
            }
            if let Some(caps) = FIELD_RE.captures(line)
                && let Some(class_name) = current.as_deref()
            {
                if let Some(fields) = classes.get_mut(class_name) {
                    fields.push((caps[1].to_owned(), caps[2].to_owned()));
                }
            } else if !line.starts_with("---") {
                current = None;
            }
        }
        println!(
            "annotations: {pkg_name}/{name}, {} ResData classes",
            classes.len()
        );
        return Ok(classes);
    }
    Err(format!("no ResData annotations in package {}", pkg_dir.display()).into())
}

/// `{ResData type: data-bin file name}`, from the package-1 registry asset.
fn load_registry(pkg_dir: &Path) -> Check<IndexMap<String, String>> {
    for (_, raw) in read_assets(pkg_dir, None)? {
        let prefix_len = raw.len().min(1 << 16);
        if !raw.starts_with(b"\n") || !contains_bytes(&raw[..prefix_len], REGISTRY_MARKER) {
            continue;
        }
        let Ok(top) = config_bin::fields(&raw) else {
            continue;
        };
        let mut names = IndexMap::new();
        let mut ok = true;
        for field in top {
            if field.number != 1 || field.wire != 2 {
                continue;
            }
            let ConfigValue::Bytes(entry_bytes) = field.value else {
                ok = false;
                break;
            };
            let Ok(entry) = config_bin::fields(&entry_bytes) else {
                ok = false;
                break;
            };
            let mut key = None;
            let mut val = None;
            for inner in entry {
                if let ConfigValue::Bytes(bytes) = inner.value {
                    match inner.number {
                        1 => key = Some(bytes),
                        2 => val = Some(bytes),
                        _ => {}
                    }
                }
            }
            let (Some(k_bytes), Some(v_bytes)) = (key, val) else {
                ok = false;
                break;
            };
            let (Ok(k_str), Ok(v_str)) = (String::from_utf8(k_bytes), String::from_utf8(v_bytes))
            else {
                ok = false;
                break;
            };
            names.insert(k_str, v_str);
        }
        if ok && names.contains_key("ResData.ResSeasonAILineupDataBin") {
            return Ok(names);
        }
    }
    Ok(IndexMap::new())
}

fn is_scalar(kind: &str, classes: &ResDataClasses) -> bool {
    kind == "number"
        || kind == "boolean"
        || kind
            .strip_prefix("ResData.")
            .is_some_and(|rest| !classes.contains_key(rest))
}

fn wire_fits(declared: &str, wire: u8, classes: &ResDataClasses) -> bool {
    if let Some(elem) = declared.strip_suffix("[]") {
        if is_scalar(elem, classes) {
            matches!(wire, 0 | 1 | 2 | 5)
        } else {
            wire == 2
        }
    } else if is_scalar(declared, classes) {
        matches!(wire, 0 | 1 | 5)
    } else {
        wire == 2
    }
}

fn fitting_classes(parsed_rows: &[Vec<Field>], classes: &ResDataClasses) -> Vec<String> {
    let mut fitting = Vec::new();
    for (name, declared) in classes {
        if declared.is_empty() {
            continue;
        }
        let all_fit = parsed_rows.iter().all(|row| {
            row.iter().all(|field| {
                let Ok(idx) = usize::try_from(field.number) else {
                    return false;
                };
                idx >= 1
                    && idx <= declared.len()
                    && wire_fits(&declared[idx - 1].1, field.wire, classes)
            })
        });
        if all_fit {
            fitting.push(name.clone());
        }
    }
    fitting
}

fn collect_strings(
    data: &[u8],
    schema: &MessageSchema,
    path: &str,
    found: &mut Vec<(String, String)>,
    seen: &mut BTreeMap<String, usize>,
) -> Check<()> {
    let message = schema.name;
    for entry in config_bin::fields(data)? {
        let spec = schema.get(entry.number);
        let field_name = match spec {
            Some(s) => s.name.to_owned(),
            None => format!("#{}", entry.number),
        };
        let field_path = if path.is_empty() {
            field_name.clone()
        } else {
            format!("{path}.{field_name}")
        };
        *seen
            .entry(format!(
                "{message}.{field_name}#{}:{}",
                entry.number, entry.wire
            ))
            .or_insert(0) += 1;

        match spec.map(|s| s.kind) {
            Some(FieldKind::Msg(sub)) if entry.wire == 2 => {
                if let ConfigValue::Bytes(bytes) = &entry.value {
                    collect_strings(bytes, sub, &field_path, found, seen)?;
                }
            }
            Some(FieldKind::Str) if entry.wire == 2 => {
                if let ConfigValue::Bytes(bytes) = &entry.value {
                    let text = std::str::from_utf8(bytes)?;
                    if has_cjk(text) {
                        found.push((field_path, text.to_owned()));
                    }
                }
            }
            None => {
                *seen
                    .entry(format!("{message}.UNKNOWN#{}", entry.number))
                    .or_insert(0) += 1;
            }
            _ => {}
        }
    }
    Ok(())
}

/// Check which deflate settings reproduce `stream` from `inflated`.
///
/// Checks `pyzlib::deflate_raw` (zlib 1.3.1 default: `level=6,memLevel=8,strategy=0`) and
/// `flate2` levels 0..=9 (`rust_backend`).
fn deflate_settings(stream: &[u8], inflated: &[u8]) -> Vec<String> {
    let mut matches = Vec::new();
    if pyzlib::deflate_raw(inflated) == stream {
        matches.push("level=6,memLevel=8,strategy=0".to_owned());
    }
    for level in 0..=9 {
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::new(level));
        if encoder.write_all(inflated).is_ok()
            && let Ok(encoded) = encoder.finish()
            && encoded == stream
        {
            matches.push(format!("flate2:level={level}"));
        }
    }
    matches
}

#[derive(Debug, Default)]
struct BinMeasurement {
    strings: Vec<(String, String)>,
    row_strings: Vec<(String, String)>,
    fields_seen: BTreeMap<String, usize>,
    round_trip: IndexMap<String, usize>,
    deflate_settings: BTreeMap<String, usize>,
    derived: IndexMap<String, usize>,
}

fn measure_bin(
    parsed_rows: &[Vec<Field>],
    code_number: u128,
    row_classes: &[(String, String)],
) -> Check<BinMeasurement> {
    let mut out = BinMeasurement::default();

    for entries in parsed_rows {
        for field in entries {
            if field.wire == 2
                && field.number != code_number
                && let Ok(idx) = usize::try_from(field.number)
                && idx >= 1
                && idx <= row_classes.len()
                && let ConfigValue::Bytes(bytes) = &field.value
                && let Ok(text) = std::str::from_utf8(bytes)
                && has_cjk(text)
            {
                out.row_strings
                    .push((row_classes[idx - 1].0.clone(), text.to_owned()));
            }
        }

        let code_bytes = entries.iter().find_map(|field| {
            if field.number == code_number
                && field.wire == 2
                && let ConfigValue::Bytes(bytes) = &field.value
            {
                Some(bytes.as_slice())
            } else {
                None
            }
        });
        let Some(stored) = code_bytes else {
            *out.round_trip
                .entry("rows without a code".to_owned())
                .or_insert(0) += 1;
            continue;
        };

        let text = decode_ascii_replace(stored);
        let filtered = base64_only(stored);
        *out.round_trip.entry("codes".to_owned()).or_insert(0) += 1;
        if filtered != stored {
            *out.round_trip
                .entry("codes with non-base64 characters".to_owned())
                .or_insert(0) += 1;
        }

        let stream = pyzlib::b64decode(&filtered)?;
        let inflated = pyzlib::inflate_raw(&stream)?;
        let mut in_code = Vec::new();
        collect_strings(&inflated, &ONE_LINEUP, "", &mut in_code, &mut out.fields_seen)?;

        // Count a string once per code that uses it, preserving first-seen order.
        let mut seen_in_code = HashSet::new();
        for pair in in_code {
            if seen_in_code.insert(pair.clone()) {
                out.strings.push(pair);
            }
        }

        let stored_order_ok = reencode(&inflated, &ONE_LINEUP, false)? == inflated;
        let field_order_ok = reencode(&inflated, &ONE_LINEUP, true)? == inflated;
        let b64_ok = pyzlib::b64encode(&stream) == filtered;
        let settings = deflate_settings(&stream, &inflated);

        *out.round_trip
            .entry("protobuf re-serialized in stored order identical".to_owned())
            .or_insert(0) += usize::from(stored_order_ok);
        *out.round_trip
            .entry("protobuf re-serialized in field-number order identical".to_owned())
            .or_insert(0) += usize::from(field_order_ok);
        *out.round_trip
            .entry("base64 identical".to_owned())
            .or_insert(0) += usize::from(b64_ok);
        *out.round_trip
            .entry("deflate reproduced by some zlib setting".to_owned())
            .or_insert(0) += usize::from(!settings.is_empty());
        for setting in settings {
            *out.deflate_settings.entry(setting).or_insert(0) += 1;
        }

        let crc_code = crc32(stored);
        let crc_pb = crc32(&inflated);
        let md5_code = md5_digest(stored);
        let md5_pb = md5_digest(&inflated);

        let digests: [(&str, String); 8] = [
            ("len(code)", stored.len().to_string()),
            ("len(deflate)", stream.len().to_string()),
            ("len(protobuf)", inflated.len().to_string()),
            ("crc32(code)", crc_code.to_string()),
            ("crc32(protobuf)", crc_pb.to_string()),
            ("md5(code)", hex_lower(&md5_code)),
            ("md5(protobuf)", hex_lower(&md5_pb)),
            ("salted md5(code)", salted_md5(&text)),
        ];
        let raw_digests: [(&str, &[u8]); 4] = [
            ("md5(code)", &md5_code),
            ("md5(protobuf)", &md5_pb),
            ("crc32(code)", &crc_code.to_le_bytes()),
            ("crc32(protobuf)", &crc_pb.to_le_bytes()),
        ];

        for field in entries {
            if field.number == code_number {
                continue;
            }
            let field_name = usize::try_from(field.number)
                .ok()
                .and_then(|idx| idx.checked_sub(1))
                .and_then(|idx| row_classes.get(idx))
                .map(|(name, _)| name.as_str())
                .unwrap_or("?");

            if field.wire != 0
                && let ConfigValue::Bytes(bytes) = &field.value
            {
                for &(label, digest) in &raw_digests {
                    if bytes.as_slice() == digest {
                        *out.derived
                            .entry(format!(
                                "field {} ({field_name}) = raw {label}",
                                field.number
                            ))
                            .or_insert(0) += 1;
                    }
                }
            }

            let shown = match (field.wire, &field.value) {
                (1, ConfigValue::Bytes(bytes)) if bytes.len() == 8 => {
                    u64::from_le_bytes(bytes.as_slice().try_into().expect("8 bytes")).to_string()
                }
                (5, ConfigValue::Bytes(bytes)) if bytes.len() == 4 => {
                    u32::from_le_bytes(bytes.as_slice().try_into().expect("4 bytes")).to_string()
                }
                (0, ConfigValue::Int(val)) => val.to_string(),
                (_, ConfigValue::Bytes(bytes)) => decode_latin1_lower(bytes),
                (_, ConfigValue::Int(val)) => val.to_string(),
            };
            if shown.is_empty() {
                continue;
            }
            for (label, digest) in &digests {
                if shown == *digest
                    || (shown.chars().count() >= 6 && field.wire == 2 && digest.contains(&shown))
                {
                    *out.derived
                        .entry(format!("field {} ({field_name}) = {label}", field.number))
                        .or_insert(0) += 1;
                }
            }
        }
    }

    Ok(out)
}

fn index_map_to_json(counts: &IndexMap<String, usize>) -> Value {
    let map: Map<String, Value> = counts.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
    Value::Object(map)
}

fn btree_map_to_json(counts: &BTreeMap<String, usize>) -> Value {
    let map: Map<String, Value> = counts.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
    Value::Object(map)
}

#[derive(Default)]
struct LayerCounts {
    prime: usize,
    override_layer: usize,
}

impl LayerCounts {
    fn bump(&mut self, layer: &str) {
        if layer == "prime" {
            self.prime += 1;
        } else {
            self.override_layer += 1;
        }
    }
}

fn run_lineup_bins(args: &CliArgs) -> Check<()> {
    let classes = load_annotations(&package_dir(&args.prime, "10")?)?;
    let registry = load_registry(&package_dir(&args.prime, "1")?)?;
    println!("registry: {} data bins", registry.len());

    let bin_names: Vec<String> = lineup_codes::LINEUP_BINS
        .iter()
        .map(|(hash, _)| format!("{hash:016X}"))
        .collect();
    let wanted: HashSet<u64> = lineup_codes::LINEUP_BINS
        .iter()
        .map(|(hash, _)| *hash)
        .collect();

    let mut report_bins: IndexMap<String, IndexMap<String, Value>> = IndexMap::new();
    let mut listing: IndexMap<String, BTreeMap<String, BTreeMap<String, LayerCounts>>> =
        IndexMap::new();

    for layer in LAYERS {
        let root = if layer == "prime" {
            &args.prime
        } else {
            &args.game
        };
        let assets: IndexMap<String, Vec<u8>> =
            read_assets(&package_dir(root, "1")?, Some(&wanted))?
                .into_iter()
                .collect();

        for name in &bin_names {
            let Some(raw) = assets.get(name) else {
                report_bins
                    .entry(name.clone())
                    .or_default()
                    .insert(layer.to_owned(), json!("absent"));
                continue;
            };

            let top = config_bin::fields(raw)?;
            let mut parsed_rows = Vec::new();
            for field in &top {
                if field.number == ROW_FIELD
                    && field.wire == 2
                    && let ConfigValue::Bytes(row_bytes) = &field.value
                {
                    parsed_rows.push(config_bin::fields(row_bytes)?);
                }
            }

            let fitting = fitting_classes(&parsed_rows, &classes);
            let semantic: Vec<&String> = fitting
                .iter()
                .filter(|table| {
                    classes
                        .get(*table)
                        .is_some_and(|declared| {
                            declared
                                .iter()
                                .any(|(field, _)| CODE_FIELD_NAMES.contains(&field.as_str()))
                        })
                })
                .collect();
            if semantic.len() != 1 {
                return Err(format!(
                    "{name} {layer}: {fitting:?} fit the rows; none or several hold a code field"
                )
                .into());
            }
            let table = semantic[0].clone();
            let registry_key = format!("ResData.{table}");
            let Some(in_registry) = registry.get(&registry_key) else {
                return Err(format!(
                    "{name} {layer}: {table} is not in the package-1 data-bin registry"
                )
                .into());
            };

            let declared = &classes[&table];
            let code_idx = declared
                .iter()
                .position(|(field, _)| CODE_FIELD_NAMES.contains(&field.as_str()))
                .ok_or_else(|| format!("{name} {layer}: code field missing in {table}"))?;
            let code_number = (code_idx + 1) as u128;
            let measured = measure_bin(&parsed_rows, code_number, declared)?;

            let mut top_counts: BTreeMap<u128, usize> = BTreeMap::new();
            for field in &top {
                *top_counts.entry(field.number).or_insert(0) += 1;
            }
            let top_level_fields: Vec<Value> = top_counts
                .into_iter()
                .map(|(num, count)| json!([num as u64, count]))
                .collect();

            let other_fitting: Vec<&String> =
                fitting.iter().filter(|c| **c != table).collect();
            let total_codes = measured.round_trip.get("codes").copied().unwrap_or(0);
            let deflate_for_every_code: Vec<&String> = measured
                .deflate_settings
                .iter()
                .filter(|(_, count)| **count == total_codes && total_codes > 0)
                .map(|(setting, _)| setting)
                .collect();

            let entry_json = json!({
                "bytes": raw.len(),
                "table": table,
                "other_fitting_classes": other_fitting,
                "in_registry": in_registry,
                "code_field": format!("{} (#{code_number})", declared[code_idx].0),
                "rows": parsed_rows.len(),
                "top_level_fields": top_level_fields,
                "round_trip": index_map_to_json(&measured.round_trip),
                "deflate_settings_for_every_code": deflate_for_every_code,
                "deflate_settings": btree_map_to_json(&measured.deflate_settings),
                "derived_from_code": index_map_to_json(&measured.derived),
                "onelineup_fields_seen": btree_map_to_json(&measured.fields_seen),
            });

            report_bins
                .entry(name.clone())
                .or_default()
                .insert(layer.to_owned(), entry_json);

            let bin_key = format!("{name} {table}");
            for (field, text) in measured.strings {
                listing
                    .entry(bin_key.clone())
                    .or_default()
                    .entry(format!("code: {field}"))
                    .or_default()
                    .entry(text)
                    .or_default()
                    .bump(layer);
            }
            for (field, text) in measured.row_strings {
                listing
                    .entry(bin_key.clone())
                    .or_default()
                    .entry(format!("row: {field}"))
                    .or_default()
                    .entry(text)
                    .or_default()
                    .bump(layer);
            }
        }
    }

    fs::create_dir_all(&args.out)?;

    let mut strings_out = Map::new();
    let mut changed_count = 0usize;
    let mut distinct_entries = 0usize;
    let mut distinct_sources = BTreeSet::new();

    for (bin_name, fields) in &listing {
        let mut fields_map = Map::new();
        for (field, texts) in fields {
            let mut items = Vec::with_capacity(texts.len());
            for (text, counts) in texts {
                let prime_count = counts.prime;
                let override_count = counts.override_layer;
                if prime_count != override_count {
                    changed_count += 1;
                }
                distinct_entries += 1;
                distinct_sources.insert(text.as_str());
                items.push(json!({
                    "source": text,
                    "prime": prime_count,
                    "override": override_count,
                }));
            }
            fields_map.insert(field.clone(), Value::Array(items));
        }
        strings_out.insert(bin_name.clone(), Value::Object(fields_map));
    }

    let strings_path = args.out.join("lineup-strings.json");
    fs::write(
        &strings_path,
        format!("{}\n", serde_json::to_string_pretty(&Value::Object(strings_out))?),
    )?;

    let mut report_out = Map::new();
    for (name, layers) in &report_bins {
        let layer_map: Map<String, Value> = layers
            .iter()
            .map(|(layer, val)| (layer.clone(), val.clone()))
            .collect();
        report_out.insert(name.clone(), Value::Object(layer_map));
    }
    let mut inferred_map = Map::new();
    for &(message, numbers) in INFERRED {
        inferred_map.insert(message.to_owned(), json!(numbers));
    }
    report_out.insert(
        "inferred_field_numbers".to_owned(),
        Value::Object(inferred_map),
    );

    let bins_path = args.out.join("lineup-bins.json");
    fs::write(
        &bins_path,
        format!("{}\n", serde_json::to_string_pretty(&Value::Object(report_out))?),
    )?;

    println!("{changed_count} entries are used by a different number of codes or rows in the two layers");
    for name in &bin_names {
        for layer in LAYERS {
            let entry = &report_bins[name][layer];
            if let Some(status) = entry.as_str() {
                println!("{name} {layer}: {status}");
                continue;
            }
            println!(
                "{name} {layer}: {} (registry: {}), {} rows, {}",
                entry["table"].as_str().unwrap_or("?"),
                entry["in_registry"].as_str().unwrap_or("?"),
                entry["rows"].as_u64().unwrap_or(0),
                entry["round_trip"],
            );
        }
    }
    let utf8_bytes: usize = distinct_sources.iter().map(|s| s.len()).sum();
    println!(
        "{distinct_entries} distinct (bin, field, string) entries, {} distinct strings, {utf8_bytes} B of UTF-8 -> {}",
        distinct_sources.len(),
        strings_path.display()
    );
    Ok(())
}

fn run() -> Check<ExitCode> {
    let Some(args) = parse_args(std::env::args_os().skip(1))? else {
        println!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    };
    run_lineup_bins(&args)?;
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
    use std::ffi::OsString;

    use hokace_core::config_bin::{CHECKSUM_FIELD, DIGEST_FIELD, INDEX_FIELD};
    use hokace_core::qts_insert::{self, CHUNK_SIZE_AT, RAW_LENGTH_AT};
    use hokace_core::qts_relocate::{LEAF_TYPE, PAGE, Shard};

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> std::io::Result<Self> {
            let path = std::env::temp_dir().join(format!(
                "hokace-lineup-bins-{}",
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
        pkg_dir: &Path,
        package_id: &str,
        assets: &[(u64, u64, u16, &[u8])],
    ) -> Check<()> {
        fs::create_dir_all(pkg_dir)?;
        let index_path = pkg_dir.join(format!("{package_id}.db"));
        let shard_path = pkg_dir.join(format!("{package_id}_0.db"));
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

    fn pb_str(number: u128, text: &str) -> Field {
        Field {
            number,
            wire: 2,
            value: ConfigValue::Bytes(text.as_bytes().to_vec()),
        }
    }

    fn pb_bytes(number: u128, bytes: Vec<u8>) -> Field {
        Field {
            number,
            wire: 2,
            value: ConfigValue::Bytes(bytes),
        }
    }

    fn pb_int(number: u128, val: u128) -> Field {
        Field {
            number,
            wire: 0,
            value: ConfigValue::Int(val),
        }
    }

    fn build_onelineup_bytes(name: &str, provider: &str, desc: &str, reverse_order: bool) -> Vec<u8> {
        let hero = config_bin::encode(&[
            pb_int(1, 101),
            pb_int(3, 2),
            pb_str(7, "前排坦克"),
        ])
        .expect("encode hero");
        let op = config_bin::encode(&[
            pb_int(1, 1),
            pb_int(2, 1),
            pb_int(3, 5),
            pb_bytes(4, hero.clone()),
            pb_str(6, "前期连胜"),
        ])
        .expect("encode operation");
        let lord = config_bin::encode(&[pb_int(1, 7), pb_str(2, "主公思路")])
            .expect("encode lord");

        let mut fields = vec![
            pb_str(1, name),
            pb_str(2, provider),
            pb_bytes(3, hero),
            pb_int(4, 1),
            pb_str(5, desc),
            pb_bytes(8, op),
            pb_bytes(9, lord),
            pb_str(14, "1.10.1"),
            pb_int(15, 2),
        ];
        if reverse_order {
            fields.swap(0, 4);
        }
        config_bin::encode(&fields).expect("encode OneLineup")
    }

    fn build_sealed_bin(rows: &[Vec<Field>]) -> Vec<u8> {
        let mut entries = vec![pb_bytes(DIGEST_FIELD, Vec::new())];
        for row in rows {
            let encoded = config_bin::encode(row).expect("encode row");
            entries.push(pb_bytes(ROW_FIELD, encoded));
        }
        entries.push(pb_bytes(INDEX_FIELD, Vec::new()));
        entries.push(pb_int(CHECKSUM_FIELD, 0));
        config_bin::encode(&config_bin::reseal(&entries).expect("reseal")).expect("encode bin")
    }

    fn build_registry_asset(pairs: &[(&str, &str)]) -> Vec<u8> {
        let mut top = Vec::new();
        for &(res_type, file_name) in pairs {
            let inner = config_bin::encode(&[pb_str(1, res_type), pb_str(2, file_name)])
                .expect("encode registry pair");
            top.push(pb_bytes(1, inner));
        }
        config_bin::encode(&top).expect("encode registry")
    }

    #[test]
    fn cli_args_parse_and_help() {
        let help = parse_args([OsString::from("--help")]).expect("help succeeds");
        assert!(help.is_none());

        let parsed = parse_args([
            OsString::from("--game"),
            OsString::from("dump"),
            OsString::from("--prime"),
            OsString::from("prime_dir"),
            OsString::from("--out"),
            OsString::from("out_dir"),
        ])
        .expect("valid args")
        .expect("not help");
        assert_eq!(parsed.game, PathBuf::from("dump"));
        assert_eq!(parsed.prime, PathBuf::from("prime_dir"));
        assert_eq!(parsed.out, PathBuf::from("out_dir"));

        assert!(parse_args([OsString::from("--game"), OsString::from("dump")]).is_err());
        assert!(parse_args([OsString::from("--unknown")]).is_err());
    }

    #[test]
    fn onelineup_share_code_decodes_and_verifies_round_trip() {
        let in_order = build_onelineup_bytes("魏国连胜", "官方作者", "速八找主核", false);
        let code = lineup_codes::encode_code(&in_order);
        assert_eq!(lineup_codes::decode_code(&code).expect("decode"), in_order);
        assert_eq!(reencode(&in_order, &ONE_LINEUP, false).expect("stored"), in_order);
        assert_eq!(reencode(&in_order, &ONE_LINEUP, true).expect("sorted"), in_order);

        let stream = pyzlib::b64decode(&code).expect("b64decode");
        let settings = deflate_settings(&stream, &in_order);
        assert!(
            settings.iter().any(|s| s == "level=6,memLevel=8,strategy=0"),
            "expected zlib default setting in {settings:?}"
        );

        let out_of_order = build_onelineup_bytes("魏国连胜", "官方作者", "速八找主核", true);
        assert_eq!(
            reencode(&out_of_order, &ONE_LINEUP, false).expect("stored"),
            out_of_order
        );
        assert_ne!(
            reencode(&out_of_order, &ONE_LINEUP, true).expect("sorted"),
            out_of_order
        );

        let mut found = Vec::new();
        let mut seen = BTreeMap::new();
        collect_strings(&in_order, &ONE_LINEUP, "", &mut found, &mut seen)
            .expect("collect strings");
        assert!(found.contains(&("Name".to_owned(), "魏国连胜".to_owned())));
        assert!(found.contains(&("PreviewHeroes.Desc".to_owned(), "前排坦克".to_owned())));
        assert!(found.contains(&("OperationDetails.Desc".to_owned(), "前期连胜".to_owned())));
        assert!(found.contains(&("LordInfos.Desc".to_owned(), "主公思路".to_owned())));
        // ASCII Version field must not appear in CJK strings.
        assert!(!found.iter().any(|(field, _)| field == "Version"));
        assert_eq!(seen.get("OneLineup.Version#14:2"), Some(&1));
    }

    #[test]
    fn measure_bin_detects_derived_digests_and_non_base64_chars() {
        let pb = build_onelineup_bytes("蜀国羁绊", "策划", "中期发力", false);
        let clean_code = lineup_codes::encode_code(&pb);
        let mut noisy_code = clean_code.clone();
        noisy_code.push(b'\n');

        let code_text = decode_ascii_replace(&noisy_code);
        let salted = salted_md5(&code_text);
        let raw_crc = crc32(&noisy_code);
        let raw_md5 = md5_digest(&noisy_code);

        let row = vec![
            pb_int(1, noisy_code.len() as u128),
            pb_bytes(2, noisy_code.clone()),
            pb_int(3, u128::from(raw_crc)),
            pb_str(4, &salted),
            pb_bytes(5, raw_md5.to_vec()),
        ];
        let row_classes = vec![
            ("CodeLen".to_owned(), "number".to_owned()),
            ("FormationDataCode".to_owned(), "string".to_owned()),
            ("CodeCrc".to_owned(), "number".to_owned()),
            ("CodeSaltMd5".to_owned(), "string".to_owned()),
            ("CodeRawMd5".to_owned(), "string".to_owned()),
        ];

        let measured = measure_bin(&[row], 2, &row_classes).expect("measure");
        assert_eq!(measured.round_trip.get("codes"), Some(&1));
        assert_eq!(
            measured.round_trip.get("codes with non-base64 characters"),
            Some(&1)
        );
        assert_eq!(
            measured.round_trip.get("base64 identical"),
            Some(&1)
        );
        assert_eq!(
            measured
                .round_trip
                .get("deflate reproduced by some zlib setting"),
            Some(&1)
        );
        assert_eq!(
            measured.derived.get("field 1 (CodeLen) = len(code)"),
            Some(&1)
        );
        assert_eq!(
            measured.derived.get("field 3 (CodeCrc) = crc32(code)"),
            Some(&1)
        );
        assert_eq!(
            measured
                .derived
                .get("field 4 (CodeSaltMd5) = salted md5(code)"),
            Some(&1)
        );
        assert_eq!(
            measured.derived.get("field 5 (CodeRawMd5) = raw md5(code)"),
            Some(&1)
        );
    }

    #[test]
    fn inspects_synthetic_packages_across_layers_and_emits_json() {
        let scratch = Scratch::new().expect("create scratch");
        let prime_root = scratch.0.join("prime");
        let game_root = scratch.0.join("game");
        let out_dir = scratch.0.join("out");

        let annotations = "\
---@class ResData.ResSeasonAILineupDataBin
---@field ID number
---@field Title string
---@field FormationDataCode string
---@field Note string

---@class ResData.ResOtherLineupDataBin
---@field ID number
---@field Flag number
---@field Encode string

---@class ResData.ResThirdLineupDataBin
---@field Tag string
---@field ID number
---@field LineupCode string

---@class ResData.ResUnrelatedBin
---@field ID number
---@field Label string
---@field Extra string
---@field Note string
";

        build_synthetic_package(
            &prime_root.join("10"),
            "10",
            &[(0xAAAA_0000_0000_0001, 0x0001_0001, 1, annotations.as_bytes())],
        )
        .expect("build prime pkg 10");

        let registry_raw = build_registry_asset(&[
            ("ResData.ResSeasonAILineupDataBin", "ResSeasonAILineupDataBin.bin"),
            ("ResData.ResOtherLineupDataBin", "ResOtherLineupDataBin.bin"),
            ("ResData.ResThirdLineupDataBin", "ResThirdLineupDataBin.bin"),
        ]);

        let code_a1 = lineup_codes::encode_code(&build_onelineup_bytes(
            "官方阵容一",
            "作者甲",
            "前期稳血",
            false,
        ));
        let code_a2 = lineup_codes::encode_code(&build_onelineup_bytes(
            "官方阵容二",
            "作者乙",
            "后期转型",
            false,
        ));
        let code_b = lineup_codes::encode_code(&build_onelineup_bytes(
            "次要阵容",
            "作者丙",
            "过渡平滑",
            false,
        ));
        let code_c = lineup_codes::encode_code(&build_onelineup_bytes(
            "第三阵容",
            "作者丁",
            "装备优先",
            false,
        ));

        let bin1_prime = build_sealed_bin(&[vec![
            pb_int(1, 1),
            pb_str(2, "赛季推荐"),
            pb_bytes(3, code_a1.clone()),
            pb_str(4, "行内备注"),
        ]]);
        let bin1_override = build_sealed_bin(&[
            vec![
                pb_int(1, 1),
                pb_str(2, "赛季推荐"),
                pb_bytes(3, code_a1),
                pb_str(4, "行内备注"),
            ],
            vec![
                pb_int(1, 2),
                pb_str(2, "新增推荐"),
                pb_bytes(3, code_a2),
                pb_str(4, "ASCII note"),
            ],
        ]);
        let bin2_prime =
            build_sealed_bin(&[vec![pb_int(1, 10), pb_int(2, 1), pb_bytes(3, code_b)]]);
        let bin3_override = build_sealed_bin(&[vec![
            pb_str(1, "高胜率"),
            pb_int(2, 20),
            pb_bytes(3, code_c),
        ]]);

        build_synthetic_package(
            &prime_root.join("1"),
            "1",
            &[
                (0xBBBB_0000_0000_0001, 0x0002_0001, 1, &registry_raw),
                (0xF79F_B1A2_13A9_DA90, 0x0002_0002, 1, &bin1_prime),
                (0x6A2B_886E_5DCF_22DC, 0x0002_0003, 1, &bin2_prime),
            ],
        )
        .expect("build prime pkg 1");

        build_synthetic_package(
            &game_root.join("WXQ_Data/Package/builtin/1"),
            "1",
            &[
                (0xF79F_B1A2_13A9_DA90, 0x0003_0001, 1, &bin1_override),
                (0xC0C5_6FEF_DCA0_EA5D, 0x0003_0002, 1, &bin3_override),
            ],
        )
        .expect("build override pkg 1");

        let args = CliArgs {
            game: game_root,
            prime: prime_root,
            out: out_dir.clone(),
        };
        run_lineup_bins(&args).expect("run_lineup_bins");

        let bins_text = fs::read_to_string(out_dir.join("lineup-bins.json")).expect("read bins");
        let strings_text =
            fs::read_to_string(out_dir.join("lineup-strings.json")).expect("read strings");
        assert!(bins_text.ends_with('\n'));
        assert!(strings_text.ends_with('\n'));

        let bins_json: Value = serde_json::from_str(&bins_text).expect("parse bins json");
        let strings_json: Value = serde_json::from_str(&strings_text).expect("parse strings json");

        assert_eq!(
            bins_json["F79FB1A213A9DA90"]["prime"]["table"],
            json!("ResSeasonAILineupDataBin")
        );
        assert_eq!(bins_json["F79FB1A213A9DA90"]["prime"]["rows"], json!(1));
        assert_eq!(bins_json["F79FB1A213A9DA90"]["override"]["rows"], json!(2));
        assert_eq!(
            bins_json["F79FB1A213A9DA90"]["prime"]["code_field"],
            json!("FormationDataCode (#3)")
        );
        assert_eq!(
            bins_json["F79FB1A213A9DA90"]["prime"]["in_registry"],
            json!("ResSeasonAILineupDataBin.bin")
        );
        assert!(
            bins_json["F79FB1A213A9DA90"]["prime"]["deflate_settings_for_every_code"]
                .as_array()
                .expect("array")
                .iter()
                .any(|v| v == "level=6,memLevel=8,strategy=0")
        );
        assert_eq!(bins_json["6A2B886E5DCF22DC"]["override"], json!("absent"));
        assert_eq!(bins_json["C0C56FEFDCA0EA5D"]["prime"], json!("absent"));
        assert_eq!(
            bins_json["C0C56FEFDCA0EA5D"]["override"]["table"],
            json!("ResThirdLineupDataBin")
        );
        assert_eq!(
            bins_json["inferred_field_numbers"]["OneLineup"],
            json!([10, 11, 12, 13])
        );

        let bin1_strings = &strings_json["F79FB1A213A9DA90 ResSeasonAILineupDataBin"];
        assert_eq!(
            bin1_strings["code: Name"],
            json!([
                {"source": "官方阵容一", "prime": 1, "override": 1},
                {"source": "官方阵容二", "prime": 0, "override": 1}
            ])
        );
        assert_eq!(
            bin1_strings["row: Title"],
            json!([
                {"source": "新增推荐", "prime": 0, "override": 1},
                {"source": "赛季推荐", "prime": 1, "override": 1}
            ])
        );
        assert_eq!(
            strings_json["6A2B886E5DCF22DC ResOtherLineupDataBin"]["code: Name"],
            json!([{"source": "次要阵容", "prime": 1, "override": 0}])
        );
        assert_eq!(
            strings_json["C0C56FEFDCA0EA5D ResThirdLineupDataBin"]["row: Tag"],
            json!([{"source": "高胜率", "prime": 0, "override": 1}])
        );
    }
}
