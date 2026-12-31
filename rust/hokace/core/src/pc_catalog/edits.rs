//! PC catalog edits: atlas/texture rewrites and text asset preparation.

use super::assembly::{AtlasEncoder, malformed};
use super::{Log, Reader, block_runs, digest, entry_payload, redrawn_hash};
use crate::{
    build_device_patch, card_titles,
    catalog::CatalogData,
    catalog_supplement::Supplement,
    extra_text::{self, TABLES},
    hand_card_titles, languages, mobile_graphics as graphics, pyos,
    scan::PyError,
    sprite_table::{REGION_SPRITE_ASSETS, sprite_rects},
};
use hokace_codecs::bc7;
use indexmap::IndexMap;
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs,
    path::Path,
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

pub(super) struct Edits {
    pub(super) graphics: Vec<Option<graphics::Graphic>>,
    entries: IndexMap<String, usize>,
    pub(super) overrides: BTreeMap<String, Vec<u8>>,
    pub(super) patched: Map<String, Value>,
    pub(super) valid: BTreeMap<String, BTreeSet<String>>,
    pub(super) skipped: Vec<String>,
}

impl Edits {
    pub(super) fn new(graphics: Vec<Value>) -> Result<Self, PyError> {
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

    pub(super) fn regioned_atlases(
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

    pub(super) fn label_textures(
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

    pub(super) fn card_labels(
        &mut self,
        reader: &mut Reader,
        bundle: &Path,
        log: Log<'_>,
    ) -> Result<(), PyError> {
        use hand_card_titles::{
            HEIGHT, PACKAGE, WIDTH, load_pc_faction_edits, load_pc_title_edits,
        };

        let load = |edits: Result<Vec<_>, crate::axml::PyErr>| {
            edits.map_err(|error| PyError::new(error.class, error.message))
        };
        let factions = load(load_pc_faction_edits(bundle))?;
        let titles = load(load_pc_title_edits(bundle))?;
        let edits = factions
            .into_iter()
            .map(|edit| ("faction banner", edit))
            .chain(
                titles
                    .into_iter()
                    .map(|edit| ("Secret Technique hand title", edit)),
            );
        for (label, (asset, edit)) in edits {
            let Some(source) = reader.read(PACKAGE, asset, log)? else {
                continue;
            };
            let name = format!("{asset:016X}");
            let Some(ranges) = edit
                .patch_ranges()
                .filter(|_| edit.apply(&source).is_some())
            else {
                log(format!(
                    "{name}: PC {label} differs from the measured texture; left alone"
                ))?;
                self.skipped.push(name);
                continue;
            };
            let payload = format!("{name}.pc.blocks");
            let mut entry = asset_entry(asset, PACKAGE, label);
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

    pub(super) fn redrawn(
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

    pub(super) fn text_assets(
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

pub(super) struct TextAssets<'a> {
    pub(super) bundle: &'a Path,
    pub(super) supplement: &'a Path,
    pub(super) catalog: Option<CatalogData>,
    pub(super) language: &'static languages::Language,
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
