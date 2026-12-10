//! PC staging through the official QtsVFS metadata builder and verifier.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use indexmap::IndexMap;
use serde_json::{Value, json};

use crate::build_device_patch::Metadata;
use crate::native_verify;
use crate::package_metadata::Loader;
use crate::pyos::{self, Layout};
use crate::scan::{self, Package, PyError};

use super::{Asset, DESCRIPTOR_OFFSET, DESCRIPTOR_SIZE, StageMode, runtime, stage};

pub trait OfficialPackageBuilder: Loader {
    /// Build one package from the batch's inputs and layout, with the game's DLLs.
    fn build_package(
        &mut self,
        game: &Path,
        source: &Path,
        output: &Path,
        config: &Path,
        package_id: &str,
    ) -> Result<(), PyError>;
}

/// The PC run callback uses global slot donations and verifies the replacements natively.
pub fn stage_official_pc(
    builder: &mut impl OfficialPackageBuilder,
    game: &Path,
    replacements: &Path,
    stage_root: &Path,
    source_dir: &Path,
    source_hashes: &IndexMap<String, String>,
) -> Result<Value, PyError> {
    let source = Package::open(source_dir)?;
    let mut official = PcStage { builder, game };
    stage(
        replacements,
        stage_root,
        &source,
        true,
        Some(source_hashes),
        &mut None,
        StageMode::Official(&mut official),
    )
}

pub(super) trait OfficialStage {
    fn metadata(
        &mut self,
        assets: &[Asset<'_>],
        build_root: &Path,
        package_id: &str,
    ) -> Result<IndexMap<u64, Metadata>, PyError>;

    fn verify(
        &mut self,
        source: &Package,
        staged: &Path,
        replacements: BTreeMap<u64, Vec<u8>>,
        work: &Path,
    ) -> Result<Value, PyError>;
}

struct PcStage<'a, B> {
    builder: &'a mut B,
    game: &'a Path,
}

impl<B: OfficialPackageBuilder> OfficialStage for PcStage<'_, B> {
    /// `build_official_metadata_batch(game, assets, build_root, package_id)`.
    fn metadata(
        &mut self,
        assets: &[Asset<'_>],
        build_root: &Path,
        package_id: &str,
    ) -> Result<IndexMap<u64, Metadata>, PyError> {
        // The DLL resolves its paths after moving CWD to the game's plugin directory.
        let build_root = pyos::resolve(build_root);
        let source = build_root.join("src");
        let output = build_root.join("out");
        let config = build_root.join("config");
        pyos::mkdir(&output, true)?;
        pyos::mkdir(&config, true)?;
        let batch = source.join("BatchAssets");
        pyos::mkdir(&batch, true)?;
        let mut description = String::new();
        for asset in assets {
            let hash = asset.file_hash;
            let filename = format!("{hash:016X}.assets");
            let path = batch.join(&filename);
            fs::write(&path, &asset.raw).map_err(|error| PyError::os(&error, &path))?;
            writeln!(
                description,
                "{hash}|0|{}|BatchAssets/{filename}|{}|0,{},{};",
                asset.raw.len(),
                path.display(),
                asset.entry.compression,
                asset.fit.chunk_size,
            )
            .expect("writing to a String cannot fail");
        }
        let layout = Value::Object(pyos::object([
            ("Version", json!("1.0.6.65")),
            ("BuildID", json!(1)),
            // The builder can read an uninitialized shard size when MaxStorageSize is absent.
            ("MaxStorageSize", json!(1 << 30)),
            ("AllInOne", json!(false)),
            ("InternalPackage", json!(package_id)),
            ("ExtraExportDataPackage", json!("")),
            ("WriteVersion", json!(true)),
            ("WriteBuildID", json!(true)),
        ]));
        pyos::write_text(
            &config.join("qts_layout_desc.json"),
            &pyos::dumps(&layout, Layout::Indent2),
        )?;
        pyos::write_text(
            &config.join(format!("qts_package_desc_{package_id}.txt")),
            &description,
        )?;
        self.builder
            .build_package(self.game, &source, &output, &config, package_id)?;

        let built = Package::open(&output.join(package_id))?;
        let index =
            fs::read(&built.index_path).map_err(|error| PyError::os(&error, &built.index_path))?;
        let slots = scan::stock_slot_map(&built)?;
        assets
            .iter()
            .map(|asset| {
                let hash = asset.file_hash;
                let entry = built
                    .entries
                    .get(&hash)
                    .ok_or_else(|| runtime(format!("Official QtsVFS build omitted {hash:016X}")))?;
                let start = (entry.entry_offset + DESCRIPTOR_OFFSET) as usize;
                let descriptor = index.get(start..start + DESCRIPTOR_SIZE).ok_or_else(|| {
                    runtime(format!("Official descriptor is truncated for {hash:016X}"))
                })?;
                let chunks = slots
                    .get(&hash)
                    .into_iter()
                    .flat_map(BTreeMap::values)
                    .map(|chunk| {
                        let slot = &chunk.slot;
                        (slot.chunk_id, slot.hash1, slot.header_flags)
                    })
                    .collect();
                Ok((
                    hash,
                    Metadata {
                        descriptor: descriptor.to_vec(),
                        chunks,
                    },
                ))
            })
            .collect()
    }

    fn verify(
        &mut self,
        source: &Package,
        staged: &Path,
        replacements: BTreeMap<u64, Vec<u8>>,
        work: &Path,
    ) -> Result<Value, PyError> {
        native_verify::verify_staged_package(
            self.builder,
            self.game,
            &source.package_dir,
            staged,
            &replacements,
            work,
            false,
        )
    }
}
