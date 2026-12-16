# Carry forward the remaining Rust research checks

Status: ready-for-agent

- [x] Inventory the remaining checks by input and confirm the named generators in [Wave 9](../../../rust/MAP.md). BC7 PC capture and `time-build` and atlas label drafts have parity evidence.
- [x] Group remaining ports by input data. Record Python/Rust parity per unit and document skipped fixtures. Keep one-off probes and shipped artwork outside this work.
- [x] Preserve Python reference checks until each replacement passes. Surface any check the Flutter release needs to [flutter-cutover ticket 12](../../flutter-cutover/issues/12-offline-parity.md).

| Inputs | Remaining checks |
|---|---|
| Staged or mixed game layers | Ported to `hokace-core` binaries (`check_changed_input_controls.rs`, `check_update_redownload.rs`); pending live-dump parity runs |
| Refactored/new Python checks (since 2026-12-10) | Ported: `check_pb_text`, `check_package_mutation`, `check_pc_catalog`, runtime cases of `check_lua_edits` (`research_checks`), and package-10 rewrite/bytecode validation of `check_s2_lua` (`check_s2_lua.rs`); Lupa Lua 5.4 hook compilation/VM execution stays in Python |
| Python-only architecture guard | `check_staging_passes` (import-cycle / pass-order guard; keep in Python) |

Ported to `rust/hokace/core/src/bin/` and tracked in [Wave 9](../../../rust/MAP.md#wave-9-research-checks-adr-011): `check_asset_restore`, `check_update_repatch`, `check_windows_checkpoints`, `check_windows_controls`, and `check_windows_recovery`.

`check_android_process_death` matched Python across ten fake-ADB scenarios. A physical-device run remains unverified.

`check_windows_file_transaction` covers 21 transaction cases on the shared fake device. The changed-only recovery snapshot is covered by a Rust unit test.

`check_windows_signing` matched all 18 offline scenarios, including the APK identities and full-file hashes.

The independent Rust repatch fixtures cover language switching, Remove, reinstall, newer-download delta replacement, legacy bootstrap, and pull boundaries. The Python reference passed all 15 cases.

`check_bridge_continuation` passed 27 offline scenarios in both implementations, with outputs or case variants compared in 15. The two exact file-open count checks remain in Python.

`check_graphics` matched all 111 checks on the November 25 dump, including both encoder counts and zero calls on each rerun. The extension-loading and fallback probes in `check_bc7_native` remain in Python.

`check_unreachable_redownload` matched all 15 synthetic plans and refusals.

`research_checks check_pb_text` ports all 11 offline cases from `tools/research/check_pb_text.py` (parameterized `pb_text::walk_strings`, CJK `rewrite`/`collect`, shared `NotMessage`, `resource_tokens` expansion/idempotency/logging, and `config_bin` resealing via `extra_text::rewrite_config`).

`research_checks check_lua_edits` ports the 2 runtime behavior cases from `tools/research/check_lua_edits.py` (`extra_text::rewrite_script` labels/translations/idempotency and `unity_text::SerializedFile` + `card_titles::relayout`). The 3 Python-only module-split and Lupa Lua 5.4 hook-compilation guards remain in Python.

`research_checks check_package_mutation` ports the offline QtsVFS mutation checks from `tools/research/check_package_mutation.py` (active B-tree leaf scans ignoring spare pages + missing-leaf refusal, LZ4 equal-size collision encoding, Oodle stored framing, unsupported compression, `device_extensions::write_assets` relocation + index updates, `qts_insert::add_assets` append, and `pristine_delta::restore_assets` restoration + check-token refusal). Python `PackageMutator` mock-injection rollback tests and `qts_builder` / `synthetic_metadata_builder` helper tests remain in Python.

`research_checks check_pc_catalog` ports the offline atlas and PC catalog assembly checks from `tools/research/check_pc_catalog.py` without mocks using synthetic QtsVFS packages and sprite tables (`mobile_graphics::dimensions`, `mobile_graphics::label_texture`, `hand_card_titles` ASTC/PC banner manifests, `pc_catalog::build` caching/invalidation, S2 lobby moved-atlas drop, ADR-0006 missing-table refusal, and ADR-0009 title-atlas refusal/rollback). Python-side `mobile_graphics.sprite_diff` and mock-injected `translate_regioned_atlas` helper tests remain in Python.

`check_s2_lua` (`rust/hokace/core/src/bin/check_s2_lua.rs`) ports the package-10 S2 Lua 5.4 rewrite, idempotency, digest-guard, `FILTER` locale/empty-catalog, and structural Lua 5.4 prototype/opcode-walk checks for all 18 S2 script assets (+ 2 offline unit tests). `--emit-hooks` Lua 5.4 bytecode compilation, `hooks == s2_lua._HOOKS`, and Lupa VM mock execution (`_ATLAS_MOCK`, `_MOCKS`) remain in `tools/research/check_s2_lua.py`. Live package-10 dump run skipped (fixture not run in session).

`check_update_redownload` (`rust/hokace/core/src/bin/check_update_redownload.rs`) ports `tools/research/check_update_redownload.py` end to end using `pristine_delta`, `mobile_snapshot::{translation, build_checkpoint, redownload, mixed::cache}`, hard-linked update-cycle layers, and `Watchdog.tar` extraction (+ 2 offline unit tests). Live `D:\scratch\hok-update-cycle` parity run skipped (fixture not run in session).

`check_changed_input_controls` (`rust/hokace/core/src/bin/check_changed_input_controls.rs`) ports Cases 1–5 (`measure_identity`, `checkpoint_snapshot`, `build_native`, `inspect`, `copy_completed`, catalog/same-size engine mutations) and Case 6's staged receipt refusal under changed `windows-source` tree-manifest producer identities (+ 2 offline unit tests). Python-process `windows_producer_identity` (hashing interpreter and mapped DLLs) remains in `tools/research/check_changed_input_controls.py`. Live two-dump parity run (`--game-a`, `--game-b`) skipped (dumps not run in session).
