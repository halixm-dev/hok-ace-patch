//! Assemble and publish the PC edition's per-install catalog.

pub use super::edits::render_atlas;
use super::edits::{Edits, TextAssets};
use super::{CacheCandidate, Log, Reader, STAGE_SCHEMA, json_stamps, write_stage};
use crate::{
    extra_text::TABLES,
    languages, pc_edition,
    pyos::{self, Layout},
    scan::PyError,
};
use hokace_codecs::bc7;
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{BufReader, Read},
    path::{Path, PathBuf},
    time::Instant,
};

pub struct BuildRequest<'a> {
    pub game: &'a Path,
    pub resources: &'a Path,
    pub supplement: &'a Path,
    pub work: &'a Path,
    pub version: &'a str,
    pub language: &'a str,
    pub previous: &'a BTreeMap<String, String>,
    pub cycle_assets: &'a [u64],
    pub follow_btree: bool,
    pub foreign_base: bool,
}

pub struct Stage {
    pub catalog: PathBuf,
    pub language: String,
    pub cached: bool,
    pub patched: Map<String, Value>,
    pub skipped: Vec<String>,
    pub timings: Vec<(&'static str, f64)>,
}

pub(super) fn malformed(what: &str) -> PyError {
    PyError::value(format!("Invalid PC catalog {what}"))
}

pub fn build(request: &BuildRequest<'_>, log: Log<'_>) -> Result<Stage, PyError> {
    build_with_bc7(request, log, &mut |_, rgba| bc7::encode_block(rgba))
}

pub(super) type AtlasEncoder<'a> = dyn FnMut(&str, &[u8; 64]) -> Result<[u8; 16], String> + 'a;

/// Build the same catalog with a caller-supplied BC7 block encoder for atlas recordings.
pub fn build_with_bc7(
    request: &BuildRequest<'_>,
    log: Log<'_>,
    encode_bc7: &mut AtlasEncoder<'_>,
) -> Result<Stage, PyError> {
    let started = Instant::now();
    let language = languages::get(request.language).map_err(PyError::value)?;
    let bundle = request.resources.join(language.catalog);
    let english = request.resources.join(languages::ENGLISH.catalog);
    let game_id = pc_edition::game_id(&pyos::resolve(request.game).to_string_lossy());
    let stage = request.work.join("pc").join(game_id).join(language.catalog);
    let catalog_file = bundle.join("catalog.json.gz");
    let catalog_hash = pyos::sha256_file(&catalog_file)?;
    let cycle_assets: BTreeSet<_> = request.cycle_assets.iter().copied().collect();
    let cycle: Vec<_> = cycle_assets
        .iter()
        .map(|hash| format!("{hash:016X}"))
        .collect();
    let mut reader = Reader::new(request.game, request.follow_btree);
    let cache = reader.cached(
        &stage,
        request.version,
        language.code,
        &catalog_hash,
        &cycle,
        request.foreign_base,
        log,
    )?;
    let mut timings = vec![("inputs", started.elapsed().as_secs_f64())];
    if let CacheCandidate::Check(record) = cache {
        let mut record: Value =
            serde_json::from_str(&record).map_err(|_| malformed("stage record"))?;
        let patched = record["patched"]
            .as_object_mut()
            .map(std::mem::take)
            .ok_or_else(|| malformed("stage patched hashes"))?;
        let skipped = serde_json::from_value(record["skipped"].take())
            .map_err(|_| malformed("stage refusals"))?;
        log(format!(
            "PC catalog: {} stage reused ({} assets patched)",
            language.catalog,
            patched.len()
        ))?;
        timings.push(("total", started.elapsed().as_secs_f64()));
        return Ok(Stage {
            catalog: stage,
            language: language.code.to_owned(),
            cached: true,
            patched,
            skipped,
            timings,
        });
    }

    let file = File::open(&catalog_file).map_err(|error| PyError::os(&error, &catalog_file))?;
    let mut raw = String::new();
    flate2::read::MultiGzDecoder::new(BufReader::new(file))
        .read_to_string(&mut raw)
        .map_err(|error| PyError::os(&error, &catalog_file))?;
    let mut data: Value = serde_json::from_str(&raw)
        .map_err(|error| PyError::new("JSONDecodeError", error.to_string()))?;
    let graphics = data
        .get_mut("graphics")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| malformed("graphics"))?;
    let mut edits = Edits::new(std::mem::take(graphics))?;
    let mark = Instant::now();
    edits.regioned_atlases(&mut reader, &bundle, encode_bc7, log)?;
    edits.label_textures(&mut reader, &bundle, log)?;
    timings.push(("atlases", mark.elapsed().as_secs_f64()));
    let mark = Instant::now();
    if bundle != english {
        edits.redrawn(&mut reader, &bundle, request.previous, log)?;
    }
    timings.push(("redrawn", mark.elapsed().as_secs_f64()));
    let mark = Instant::now();
    edits.faction_banners(&mut reader, &bundle, log)?;
    timings.push(("factions", mark.elapsed().as_secs_f64()));
    let mark = Instant::now();
    let mut text = TextAssets {
        bundle: &bundle,
        supplement: request.supplement,
        catalog: None,
        language,
    };
    edits.text_assets(
        &mut reader,
        &mut text,
        TABLES.script_assets.iter().copied().collect(),
        true,
        log,
    )?;
    edits.text_assets(
        &mut reader,
        &mut text,
        cycle_assets
            .into_iter()
            .chain(TABLES.pc_safe_assets.iter().copied())
            .collect(),
        false,
        log,
    )?;
    timings.push(("scripts", mark.elapsed().as_secs_f64()));
    let mark = Instant::now();

    let mut inputs = Map::new();
    for (name, checksum) in reader.inputs {
        let mut allowed = edits.valid.remove(&name).unwrap_or_default();
        allowed.insert(checksum);
        inputs.insert(name, json!(allowed));
    }
    let ids: Vec<_> = reader
        .locations
        .values()
        .map(String::as_str)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let stamps = json_stamps(&reader.root, &ids)?.ok_or_else(|| malformed("file stamps"))?;
    let packages: Map<_, _> = reader
        .locations
        .into_iter()
        .map(|(name, id)| (name, Value::String(id)))
        .collect();
    let record = json!({
        "schema": STAGE_SCHEMA, "version": request.version, "language": language.code, "catalog": catalog_hash,
        "cycle_assets": cycle, "foreign_base": request.foreign_base, "inputs": inputs, "packages": packages, "patched": edits.patched,
        "skipped": edits.skipped, "stamps": stamps,
    });
    *graphics = edits
        .graphics
        .into_iter()
        .flatten()
        .map(Value::Object)
        .collect();
    if request.foreign_base && language.code == "id" {
        let english_catalog = crate::catalog::load_catalog(&english)
            .map_err(|error| PyError::new(error.class, error.message))?;
        let mut target_catalog = crate::catalog::CatalogData::from_value(&data)
            .map_err(|error| PyError::new(error.class, error.message))?;
        target_catalog.merge_english_bridge(&english_catalog);
        let bridge_map: Map<String, Value> = target_catalog
            .english_bridge
            .iter()
            .map(|(en_str, (target, cn_base))| (en_str.clone(), json!([target, cn_base])))
            .collect();
        let updates_list: Vec<Value> = target_catalog
            .english_updates
            .iter()
            .map(|((asset, key, prev), target)| {
                let base = &target_catalog.english_sources
                    [&(asset.clone(), key.clone(), prev.clone())];
                json!([asset, key, prev, target, base])
            })
            .collect();
        if let Some(obj) = data.as_object_mut() {
            obj.insert("english_bridge".to_owned(), Value::Object(bridge_map));
            obj.insert("english_updates".to_owned(), Value::Array(updates_list));
        }
    }
    let (linked, copied) = write_stage(
        &stage,
        &bundle,
        &english,
        &pyos::dumps(&data, Layout::Inline),
        &edits.overrides,
        &pyos::dumps(&record, Layout::Indent1),
    )?;
    timings.push(("stage", mark.elapsed().as_secs_f64()));
    timings.push(("total", started.elapsed().as_secs_f64()));
    let refusals = if edits.skipped.is_empty() {
        String::new()
    } else {
        format!(", {} textures refused", edits.skipped.len())
    };
    log(format!(
        "PC catalog: {} stage built: {} assets patched, {} payloads written, {linked} payloads linked, {copied} copied{refusals}",
        language.catalog,
        edits.patched.len(),
        edits.overrides.len()
    ))?;
    Ok(Stage {
        catalog: stage,
        language: language.code.to_owned(),
        cached: false,
        patched: edits.patched,
        skipped: edits.skipped,
        timings,
    })
}
