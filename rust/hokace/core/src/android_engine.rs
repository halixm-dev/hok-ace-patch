//! Android's native engine feasibility checks, before any device operation.

use std::path::Path;

use hokace_codecs::{astc_encode, bc7, lz4, texture, zstd};
use serde_json::{Map, Value, json};

use crate::{
    catalog,
    facade::Refusal,
    languages,
    package_rebuild::REBUILD_PACKAGES,
    pyos,
    scan::{PyError, PyErrorDetail},
};

const ZSTD_SAMPLE: &[u8] =
    b"\x28\xb5\x2f\xfd\x60\xb0\x03\x55\x00\x00\x18abc\x01\x00\xaa\xf8\xbb\x21";

fn refusal(message: impl Into<String>) -> PyError {
    PyError::new("PatchError", message)
}

fn codec_refusal(codec: &str, message: String) -> PyError {
    refusal(message.clone()).with_detail(PyErrorDetail::Refusal(Refusal::CodecFailure {
        codec: codec.to_owned(),
        message,
    }))
}

fn check_codec<T: PartialEq>(
    name: &str,
    output: Result<T, impl std::fmt::Display>,
    expected: T,
) -> Result<(), PyError> {
    let actual =
        output.map_err(|error| codec_refusal(name, format!("{name} probe failed: {error}")))?;
    if actual != expected {
        return Err(codec_refusal(
            name,
            format!("{name} probe returned unexpected bytes"),
        ));
    }
    Ok(())
}

/// Typed front-end facade for [`preflight`].
pub fn preflight_typed(engine: &Path) -> Result<Value, Refusal> {
    preflight(engine).map_err(|error| Refusal::from_py_error(&error))
}

/// Check the codecs used by the mobile pipeline and load both catalogs read-only.
pub fn preflight(engine: &Path) -> Result<Value, PyError> {
    if !REBUILD_PACKAGES.is_empty() {
        return Err(refusal(
            "Android requires all codecs and an empty package rebuild configuration",
        ));
    }
    let raw: Vec<_> = (0_u8..=255).cycle().take(16 * 1024).collect();
    let block =
        lz4::compress_hc12(&raw).map_err(|error| refusal(format!("LZ4 probe failed: {error}")))?;
    let decoded = lz4::decompress(&block, raw.len());
    let oodle = hokace_oodle::encode_stored(&raw);
    check_codec("LZ4", decoded, raw.clone())?;
    check_codec("Oodle", hokace_oodle::decode(&oodle, raw.len()), raw)?;
    check_codec(
        "Zstandard",
        zstd::decompress(ZSTD_SAMPLE, 0),
        b"abc".repeat(400),
    )?;

    let color = [18, 52, 86, 255];
    // The solid path leaves the encoder's first non-solid block calibration untouched.
    let block = astc_encode::encode_solid_block(color);
    check_codec(
        "ASTC",
        texture::decode_astc(&block, 4, 4, 4, 4),
        color.repeat(16),
    )?;
    let rgba = [0; 64];
    let block =
        bc7::encode_block(&rgba).map_err(|error| refusal(format!("BC7 probe failed: {error}")))?;
    check_codec("BC7", texture::decode_bc7(&block, 4, 4), rgba.to_vec())?;

    let mut counts = Map::new();
    let mut textures = 0;
    for language in languages::LANGUAGES {
        let folder = engine.join(language.catalog);
        if !pyos::is_file(&folder.join("catalog.json.gz"))? {
            let message = format!("The {} catalog is missing from the engine", language.name);
            return Err(refusal(message.clone()).with_detail(PyErrorDetail::Refusal(
                Refusal::MissingCatalog {
                    language: language.code.to_owned(),
                    message,
                },
            )));
        }
        let catalog = catalog::load_catalog(&folder).map_err(|error| {
            let message = format!(
                "The {} catalog could not be loaded: {}",
                language.name, error.message
            );
            refusal(message.clone()).with_detail(PyErrorDetail::Refusal(
                Refusal::MissingCatalog {
                    language: language.code.to_owned(),
                    message,
                },
            ))
        })?;
        counts.insert(language.code.into(), json!(catalog.known.len()));
        if language.code == languages::DEFAULT_LANGUAGE {
            textures = catalog.graphics.len();
        }
    }
    Ok(json!({
        "codec_backend": "native",
        "machine": std::env::consts::ARCH,
        "catalog_tables": counts[languages::DEFAULT_LANGUAGE],
        "catalog_textures": textures,
        "languages": counts,
        "lz4_roundtrip": true,
        "zstd_decode": true,
        "oodle_stored_roundtrip": true,
        "astc_solid_roundtrip": true,
        "bc7_roundtrip": true,
        "full_codec_gate": true
    }))
}
