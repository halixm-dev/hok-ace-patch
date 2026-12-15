# Glossary: domain terms and their Rust names

The meanings live in the repo's `GLOSSARY.md`; this file only maps each term to its name in Rust, so
every unit names the same thing the same way. Add a row when a unit brings a new term.

| Term (`GLOSSARY.md`) | Python | Rust |
|---|---|---|
| Mobile edition | `patcher_core`, `android_bridge` | `hokace_core::patcher_core`, `hokace_core::android_engine` |
| PC edition | `app/pc_edition.py`, `app/patcher_controllers.py` | `hokace_core::pc_edition`, `hokace_core::pc_catalog` |
| Data layer | (prose) | `hokace_core::package_rebuild` |
| Prime layer | `package_rebuild.extract_prime` | `hokace_core::package_rebuild::extract_prime` |
| Override layer | (prose) | `hokace_core::build_device_patch` |
| Pristine layer | `app/pristine_layer.py` | `hokace_core::pristine_layer` |
| Pristine delta | `tools/pristine_delta.py` | `hokace_core::pristine_delta` |
| Catalog | `tools/engine_hooks.py` (`load_catalog_data`) | `hokace_core::catalog::CatalogData` |
| Staging summary | `build_device_patch.build_patch` docstring | `hokace_core::patch_summary`, `hokace_core::build_device_patch` |
| Package mutation | `tools/package_mutation.py` (`qts_relocate.py` facade) | `hokace_core::qts_relocate`, `hokace_core::qts_insert` |
| Lua layout edits | `tools/lua_edits.py`, `tools/s2_lua.py` | `hokace_core::extra_text`, `hokace_core::s2_lua` |
| Domain refusals | `NativeEngine.Refusal`, PC/Android host errors | `hokace_core::facade::{Refusal, ProgressStep, WaitReason}` |
| Atlas block scan | `block_scan.stale_blocks` | `stale_blocks_rs::port::stale_blocks` |

Names reflect the current `hokace_core` modules (`rust/hokace/core/src/lib.rs`).
