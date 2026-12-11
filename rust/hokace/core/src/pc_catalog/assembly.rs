//! Assemble and publish the PC edition's per-install catalog.

use super::{
    CacheCandidate, Log, Reader, STAGE_SCHEMA, block_runs, digest, entry_payload, json_stamps,
    redrawn_hash, write_stage,
};
use crate::{
    build_device_patch, card_titles,
    catalog::CatalogData,
    catalog_supplement::Supplement,
    extra_text::{self, TABLES},
    hand_card_titles, languages, mobile_graphics as graphics, pc_edition,
    pyos::{self, Layout},
    scan::PyError,
    sprite_table::{REGION_SPRITE_ASSETS, sprite_rects},
};
use hokace_codecs::bc7;
use indexmap::IndexMap;
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs::{self, File},
    io::{BufReader, Read},
    path::{Path, PathBuf},
    time::Instant,
};

const ATLAS_PACKAGE: &str = "19";
const LOBBY_ATLAS: u64 = 0xC9F4_9510_F2F6_7402;

fn lobby_buttons_moved(source: &[u8], table: Option<&[u8]>, entry: &graphics::Graphic) -> bool {
    let Some(table) = table.filter(|_| source.len() == 1024 * 512) else {
        return false;
    };
    let sprites = sprite_rects(table, 1024, Some(1024));
    let Some(regions) = entry.get("regions").and_then(Value::as_array) else {
        return false;
    };
    let catalog_buttons = regions
        .iter()
        .filter_map(|region| region["sprite"].as_str());
    !sprites.is_empty()
        && catalog_buttons
            .chain(graphics::atlas_labels("C9F49510F2F67402").iter().copied())
            .all(|name| sprites.iter().all(|(sprite, _)| sprite != name))
}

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
}

pub struct Stage {
    pub catalog: PathBuf,
    pub language: String,
    pub cached: bool,
    pub patched: Map<String, Value>,
    pub skipped: Vec<String>,
    pub timings: Vec<(&'static str, f64)>,
}

fn malformed(what: &str) -> PyError {
    PyError::value(format!("Invalid PC catalog {what}"))
}

pub fn build(request: &BuildRequest<'_>, log: Log<'_>) -> Result<Stage, PyError> {
    build_with_bc7(request, log, &mut |_, rgba| bc7::encode_block(rgba))
}

type AtlasEncoder<'a> = dyn FnMut(&str, &[u8; 64]) -> Result<[u8; 16], String> + 'a;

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
        "cycle_assets": cycle, "inputs": inputs, "packages": packages, "patched": edits.patched,
        "skipped": edits.skipped, "stamps": stamps,
    });
    *graphics = edits
        .graphics
        .into_iter()
        .flatten()
        .map(Value::Object)
        .collect();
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

struct Edits {
    graphics: Vec<Option<graphics::Graphic>>,
    entries: IndexMap<String, usize>,
    overrides: BTreeMap<String, Vec<u8>>,
    patched: Map<String, Value>,
    valid: BTreeMap<String, BTreeSet<String>>,
    skipped: Vec<String>,
}

impl Edits {
    fn new(graphics: Vec<Value>) -> Result<Self, PyError> {
        let mut entries = IndexMap::new();
        let mut rows = Vec::with_capacity(graphics.len());
        for row in graphics {
            let Value::Object(row) = row else {
                return Err(malformed("graphics entry"));
            };
            entries.insert(field(&row, "hash")?.to_uppercase(), rows.len());
            rows.push(Some(row));
        }
        Ok(Self {
            graphics: rows,
            entries,
            overrides: BTreeMap::new(),
            patched: Map::new(),
            valid: BTreeMap::new(),
            skipped: Vec::new(),
        })
    }

    fn record(&mut self, name: &str, checksum: String) {
        self.valid
            .entry(name.to_owned())
            .or_default()
            .insert(checksum.clone());
        self.patched
            .insert(name.to_owned(), Value::String(checksum));
    }

    fn already(&mut self, entry: &mut graphics::Graphic, name: &str, source: &[u8]) {
        let checksum = digest(source);
        entry.insert("patched_sha256".to_owned(), json!(checksum));
        self.record(name, checksum);
    }

    fn set_entry(
        &mut self,
        entry: &mut graphics::Graphic,
        source: &[u8],
        result: &[u8],
        ranges: Option<&[[usize; 2]]>,
        payload_name: String,
    ) -> Result<(), PyError> {
        let name = field(entry, "hash")?.to_uppercase();
        let (payload, [before, after, payload_hash]) = entry_payload(source, result, ranges);
        if let Some(ranges) = ranges {
            entry.insert("patch_ranges".to_owned(), json!(ranges));
        } else {
            entry.shift_remove("patch_ranges");
        }
        entry.insert("source_sha256".to_owned(), json!(before));
        entry.insert("patched_sha256".to_owned(), json!(after));
        entry.insert("payload_sha256".to_owned(), json!(payload_hash));
        entry.insert("payload".to_owned(), json!(payload_name));
        self.overrides.insert(payload_name, payload.into_owned());
        self.record(&name, after);
        Ok(())
    }

    fn regioned_atlases(
        &mut self,
        reader: &mut Reader,
        bundle: &Path,
        encode_bc7: &mut AtlasEncoder<'_>,
        log: Log<'_>,
    ) -> Result<(), PyError> {
        for (atlas, table_asset) in REGION_SPRITE_ASSETS {
            let name = format!("{atlas:016X}");
            let Some(source) = reader.read(ATLAS_PACKAGE, atlas, log)? else {
                continue;
            };
            let table = reader.read(ATLAS_PACKAGE, table_asset, log)?;
            let mut encode = |rgba: &[u8; 64]| encode_bc7(&name, rgba);
            let index = self.entries.get(&name).copied();
            let (mut entry, result) = if let Some(index) = index {
                let entry = self.graphics[index]
                    .take()
                    .ok_or_else(|| malformed("atlas entry"))?;
                if atlas == LOBBY_ATLAS && lobby_buttons_moved(&source, table.as_deref(), &entry) {
                    log(format!(
                        "{name}: lobby button sprites moved to standalone textures"
                    ))?;
                    continue;
                }
                let result = render(
                    &source,
                    table.as_deref(),
                    bundle,
                    &entry,
                    false,
                    &mut encode,
                )?;
                (entry, result)
            } else if let Some((width, height)) = graphics::label_atlas_size(atlas) {
                let entry = texture_entry(&name, "bc7", width, height, "Secret Technique titles");
                let result = self.title_atlas(
                    reader,
                    bundle,
                    &source,
                    table.as_deref(),
                    table_asset,
                    &entry,
                    &mut encode,
                    log,
                )?;
                (entry, result)
            } else {
                continue;
            };
            let Some(result) = result.filter(|bytes| bytes.len() == source.len()) else {
                self.skipped.push(name.clone());
                log(format!(
                    "{name}: refused at this installation's sprite table; dropped from the PC catalog"
                ))?;
                continue;
            };
            self.texture_edit(&mut entry, &name, &source, &result)?;
            if let Some(index) = index {
                self.graphics[index] = Some(entry);
            } else {
                self.graphics.push(Some(entry));
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn title_atlas(
        &mut self,
        reader: &mut Reader,
        bundle: &Path,
        source: &[u8],
        table: Option<&[u8]>,
        table_asset: u64,
        entry: &graphics::Graphic,
        encode_bc7: &mut graphics::Bc7Encoder<'_>,
        log: Log<'_>,
    ) -> Result<Option<Vec<u8>>, PyError> {
        let layout = card_titles::load_layout(bundle)
            .map_err(|error| PyError::new(error.class, error.message))?;
        let mut originals = BTreeMap::new();
        let mut jobs = BTreeMap::new();
        if let Some(layout) = layout.filter(|_| table.is_some_and(|raw| !raw.is_empty())) {
            let mut read_error = None;
            let moved = card_titles::relayout(
                &mut |asset| match reader.read(ATLAS_PACKAGE, asset, log) {
                    Ok(Some(data)) => {
                        originals.insert(asset, data.clone());
                        Some(data)
                    }
                    Ok(None) => None,
                    Err(error) => {
                        read_error = Some(error);
                        None
                    }
                },
                &layout,
            );
            if let Some(error) = read_error {
                return Err(error);
            }
            let moved = moved.map_err(|error| PyError::new(error.class, error.message))?;
            let Some(moved) = moved else {
                log(format!(
                    "package {ATLAS_PACKAGE}: the Secret Technique title layout does not match this installation; its titles stay as they are"
                ))?;
                return Ok(None);
            };
            jobs.extend(moved);
        }
        let table = jobs.get(&table_asset).map(Vec::as_slice).or(table);
        let result = render(source, table, bundle, entry, true, encode_bc7)?;
        if result
            .as_ref()
            .is_some_and(|bytes| bytes.len() == source.len())
        {
            for (asset, new) in jobs {
                let mut entry = asset_entry(asset, ATLAS_PACKAGE, "Secret Technique title layout");
                self.set_entry(
                    &mut entry,
                    &originals[&asset],
                    &new,
                    None,
                    format!("{asset:016X}.pc.asset"),
                )?;
                self.graphics.push(Some(entry));
            }
        }
        Ok(result)
    }

    fn label_textures(
        &mut self,
        reader: &mut Reader,
        bundle: &Path,
        log: Log<'_>,
    ) -> Result<(), PyError> {
        for (asset, (width, height, _)) in graphics::LABEL_TEXTURES {
            let name = format!("{asset:016X}");
            let Some(source) = reader.read(ATLAS_PACKAGE, asset, log)? else {
                continue;
            };
            let codec = if (width, height) == (380, 120) && source.len() == width * height {
                "bc7"
            } else {
                "rgba32"
            };
            let Some(result) = graphics::label_texture(&source, &name, bundle, codec)? else {
                self.skipped.push(name.clone());
                log(format!(
                    "{name}: could not draw the {width}x{height} {} label ({} source bytes); left out of the PC catalog",
                    codec.to_uppercase(),
                    source.len()
                ))?;
                continue;
            };
            let mut entry = texture_entry(&name, codec, width, height, "repo-drawn label");
            self.texture_edit(&mut entry, &name, &source, &result)?;
            self.graphics.push(Some(entry));
        }
        Ok(())
    }

    fn texture_edit(
        &mut self,
        entry: &mut graphics::Graphic,
        name: &str,
        source: &[u8],
        result: &[u8],
    ) -> Result<(), PyError> {
        if result == source {
            self.already(entry, name, source);
        } else {
            self.set_entry(
                entry,
                source,
                result,
                Some(&block_runs(source, result)),
                format!("{name}.pc.blocks"),
            )?;
        }
        Ok(())
    }

    fn faction_banners(
        &mut self,
        reader: &mut Reader,
        bundle: &Path,
        log: Log<'_>,
    ) -> Result<(), PyError> {
        use hand_card_titles::{HEIGHT, PACKAGE, WIDTH, load_pc_faction_edits};

        let edits = load_pc_faction_edits(bundle)
            .map_err(|error| PyError::new(error.class, error.message))?;
        for (asset, edit) in edits {
            let Some(source) = reader.read(PACKAGE, asset, log)? else {
                continue;
            };
            let name = format!("{asset:016X}");
            let Some(ranges) = edit
                .patch_ranges()
                .filter(|_| edit.apply(&source).is_some())
            else {
                log(format!(
                    "{name}: PC faction banner differs from the measured texture; left alone"
                ))?;
                self.skipped.push(name);
                continue;
            };
            let payload = format!("{name}.pc.blocks");
            let mut entry = asset_entry(asset, PACKAGE, "faction banner");
            entry.extend([
                ("format".to_owned(), json!("bc7")),
                ("width".to_owned(), json!(WIDTH)),
                ("height".to_owned(), json!(HEIGHT)),
                ("source_sha256".to_owned(), json!(edit.source)),
                ("patched_sha256".to_owned(), json!(edit.target)),
                ("payload_sha256".to_owned(), json!(digest(&edit.blocks))),
                ("payload".to_owned(), json!(payload)),
                ("patch_ranges".to_owned(), json!(ranges)),
            ]);
            if let Some(&index) = self.entries.get(&name) {
                self.graphics[index] = Some(entry);
            } else {
                self.graphics.push(Some(entry));
            }
            self.overrides.insert(payload, edit.blocks);
            self.record(&name, edit.target);
            self.valid.entry(name).or_default().insert(edit.source);
        }
        Ok(())
    }

    fn redrawn(
        &mut self,
        reader: &mut Reader,
        bundle: &Path,
        previous: &BTreeMap<String, String>,
        log: Log<'_>,
    ) -> Result<(), PyError> {
        let regions: HashSet<_> = REGION_SPRITE_ASSETS
            .into_iter()
            .map(|(atlas, _)| atlas)
            .collect();
        for (name, index) in self.entries.clone() {
            let asset = u64::from_str_radix(&name, 16).map_err(|_| malformed("asset hash"))?;
            if regions.contains(&asset) {
                continue;
            }
            let Some(entry) = self.graphics[index].as_mut() else {
                continue;
            };
            let Some(payload) = entry
                .get("payload")
                .and_then(Value::as_str)
                .filter(|name| name.ends_with(".blocks"))
            else {
                continue;
            };
            let own = bundle.join(payload);
            if !pyos::is_file(&own)? {
                continue;
            }
            let payload = fs::read(&own).map_err(|error| PyError::os(&error, &own))?;
            let payload_hash = digest(&payload);
            if entry.get("payload_sha256").and_then(Value::as_str) == Some(&payload_hash) {
                continue;
            }
            let package = entry
                .get("package")
                .filter(|value| !value.is_null())
                .map(pyos::py_str)
                .unwrap_or_default();
            let Some(source) = reader.read(&package, asset, log)? else {
                continue;
            };
            entry.insert("payload_sha256".to_owned(), json!(payload_hash));
            let checksum = digest(&source);
            let patched = if previous.get(&name) == Some(&checksum) {
                checksum
            } else if entry.get("source_sha256").and_then(Value::as_str) == Some(&checksum) {
                let ranges: Vec<[usize; 2]> = serde_json::from_value(
                    entry
                        .get("patch_ranges")
                        .ok_or_else(|| PyError::key("patch_ranges"))?
                        .clone(),
                )
                .map_err(|_| malformed("redrawn patch ranges"))?;
                redrawn_hash(&source, &payload, &ranges)
            } else {
                log(format!(
                    "{name}: installed source matches neither the catalog nor the last install; the engine skips it"
                ))?;
                continue;
            };
            entry.insert("patched_sha256".to_owned(), json!(patched));
            self.record(&name, patched);
        }
        Ok(())
    }

    fn text_assets(
        &mut self,
        reader: &mut Reader,
        text: &mut TextAssets<'_>,
        assets: BTreeSet<u64>,
        script: bool,
        log: Log<'_>,
    ) -> Result<(), PyError> {
        let (preferred, label, extension) = if script {
            (&TABLES.script_pc_package, "Lua script", "lua")
        } else {
            (&TABLES.config_pc_package, "config bin", "bin")
        };
        for asset in assets {
            let Some(package) = reader.holder(asset, preferred, log)? else {
                log(format!("{asset:016X}: {label} not in this installation"))?;
                continue;
            };
            let Some(source) = reader.read(&package, asset, log)? else {
                continue;
            };
            let result = text.rewrite(asset, &source, script, log)?;
            let Some(result) = result.filter(|result| *result != source) else {
                if !script {
                    log(format!(
                        "{asset:016X}: config bin left as it is (nothing to translate, or refused)"
                    ))?;
                }
                continue;
            };
            let mut entry = asset_entry(asset, &package, label);
            self.set_entry(
                &mut entry,
                &source,
                &result,
                None,
                format!("{asset:016X}.pc.{extension}"),
            )?;
            self.graphics.push(Some(entry));
            if !script {
                log(format!(
                    "{asset:016X}: config bin translated ({} -> {} B)",
                    source.len(),
                    result.len()
                ))?;
            }
        }
        Ok(())
    }
}

struct TextAssets<'a> {
    bundle: &'a Path,
    supplement: &'a Path,
    catalog: Option<CatalogData>,
    language: &'static languages::Language,
}

impl TextAssets<'_> {
    fn rewrite(
        &mut self,
        asset: u64,
        source: &[u8],
        script: bool,
        log: Log<'_>,
    ) -> Result<Option<Vec<u8>>, PyError> {
        let catalog = match &self.catalog {
            Some(catalog) => catalog,
            None => {
                let supplement = Supplement::load(self.supplement).map_err(PyError::value)?;
                self.catalog
                    .insert(build_device_patch::load_catalog(self.bundle, &supplement)?.catalog)
            }
        };
        if script {
            return Ok(extra_text::rewrite_script(asset, source, catalog));
        }
        let mut error = None;
        let result = extra_text::rewrite_config(
            asset,
            source,
            catalog,
            &mut |line| {
                if error.is_none() {
                    error = log(line).err();
                }
            },
            Some(self.language.resource_terms),
        );
        if let Some(error) = error {
            return Err(error);
        }
        result
    }
}

fn field<'a>(entry: &'a graphics::Graphic, key: &str) -> Result<&'a str, PyError> {
    entry
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| PyError::key(key))
}

fn asset_entry(asset: u64, package: &str, label: &str) -> graphics::Graphic {
    Map::from_iter([
        ("hash".to_owned(), json!(format!("{asset:016X}"))),
        ("package".to_owned(), json!(package)),
        ("label".to_owned(), json!(label)),
    ])
}

fn texture_entry(
    name: &str,
    format: &str,
    width: usize,
    height: usize,
    label: &str,
) -> graphics::Graphic {
    Map::from_iter([
        ("hash".to_owned(), json!(name)),
        ("package".to_owned(), json!(ATLAS_PACKAGE)),
        ("format".to_owned(), json!(format)),
        ("width".to_owned(), json!(width)),
        ("height".to_owned(), json!(height)),
        ("label".to_owned(), json!(label)),
    ])
}

fn render(
    source: &[u8],
    table: Option<&[u8]>,
    bundle: &Path,
    entry: &graphics::Graphic,
    title: bool,
    encode_bc7: &mut graphics::Bc7Encoder<'_>,
) -> Result<Option<Vec<u8>>, PyError> {
    let width = entry
        .get("width")
        .and_then(Value::as_i64)
        .ok_or_else(|| malformed("atlas width"))?;
    let height = entry
        .get("height")
        .and_then(Value::as_i64)
        .ok_or_else(|| malformed("atlas height"))?;
    match table.filter(|table| !table.is_empty()) {
        Some(table) => render_atlas_with_encoder(
            source,
            table,
            bundle,
            entry,
            (width, height),
            title,
            encode_bc7,
        ),
        None => Ok(None),
    }
}

pub fn render_atlas(
    source: &[u8],
    table: &[u8],
    bundle: &Path,
    entry: &graphics::Graphic,
    (width, height): (i64, i64),
    title: bool,
) -> Result<Option<Vec<u8>>, PyError> {
    render_atlas_with_encoder(
        source,
        table,
        bundle,
        entry,
        (width, height),
        title,
        &mut bc7::encode_block,
    )
}

fn render_atlas_with_encoder(
    source: &[u8],
    table: &[u8],
    bundle: &Path,
    entry: &graphics::Graphic,
    (width, height): (i64, i64),
    title: bool,
    encode_bc7: &mut graphics::Bc7Encoder<'_>,
) -> Result<Option<Vec<u8>>, PyError> {
    let sprites: graphics::Sprites = sprite_rects(table, width, Some(height))
        .into_iter()
        .collect();
    if sprites.is_empty() {
        return Ok(None);
    }
    if title {
        graphics::label_atlas_with_encoder(
            source,
            field(entry, "hash")?,
            bundle,
            &sprites,
            "bc7",
            encode_bc7,
        )
    } else {
        graphics::port_atlas_with_encoder(source, entry, bundle, &sprites, "bc7", encode_bc7)
    }
}
