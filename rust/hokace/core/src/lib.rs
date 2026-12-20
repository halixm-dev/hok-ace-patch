//! The patchers' shared core (`rust/DECISIONS.md`, ADR-012).
//!
//! Units land here wave by wave as `rust/MAP.md` lists them; until the lift each one is also reached
//! from Python through its rust-anything crate, with Python as the fallback (ADR-019).

/// The workspace's version, as Cargo records it.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod adb_device;
pub mod android_engine;
pub mod android_host;
pub mod android_stores;
pub mod apk_preparation;
pub mod apk_tools;
pub mod asset_fingerprints;
pub mod axml;
pub mod broken_list;
pub mod build_device_patch;
pub mod build_mobile_patch;
pub mod build_storage;
pub mod card_titles;
pub mod catalog;
pub mod catalog_supplement;
pub mod catalog_updates;
pub mod config_bin;
pub mod device_extensions;
pub mod device_transaction;
pub mod device_transport;
pub mod extra_text;
pub mod facade;
pub mod game_data_pull;
pub mod hand_card_titles;
pub mod languages;
pub mod launcher;
pub mod lineup_codes;
pub mod mobile_graphics;
pub mod mobile_snapshot;
pub mod native_verify;
pub mod package_metadata;
pub mod package_rebuild;
pub mod patch_session;
pub mod patch_summary;
pub mod patcher_core;
pub mod pb_text;
pub mod pc_catalog;
pub mod pc_edition;
pub mod pristine_delta;
pub mod pristine_layer;
pub mod protobuf;
pub mod pyjson;
pub mod pyos;
pub mod pystr;
pub mod pyzip;
pub mod pyzlib;
pub mod qts;
pub mod qts_insert;
pub mod qts_relocate;
pub mod resource_tokens;
pub mod run;
pub mod run_artifacts;
mod s2_lua;
pub mod scan;
pub mod sprite_table;
pub mod terminology;
pub mod transaction;
pub mod translation;
pub mod translation_payload;
pub mod unity_package_installer;
pub mod unity_text;
pub mod windows_checkpoints;

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert!(!super::VERSION.is_empty());
    }
}
