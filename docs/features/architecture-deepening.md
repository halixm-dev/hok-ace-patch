---
feature: architecture-deepening
status: verified; offline, real-dump, live PC and live Android cycles green
updated: 2026-12-15
branch: feat/architecture-deepening
commits: bd78d76..HEAD
---

# Architecture deepening: deeper modules behind smaller seams across pipeline, Windows, Android and Rust

Vocabulary: **Staging**, **Catalog**, **Package**, **Append**, **Relocation**, **Regioned atlas**,
**Receipt** in [`GLOSSARY.md`](../../GLOSSARY.md). Decisions respected: ADR 0003, 0004, 0005, 0006,
0008, 0009, 0010, 0011 and Rust ADR-009, 015, 016, 019 in [decisions](../adr/).

## Report

### What landed

| Area | Change |
|---|---|
| Staging | `build_patch` calls `device_extensions.extend_graphics` then `extra_text.extend_text` with one loaded Catalog; the import cycle between them is gone. `check_staging_passes.py` fails on any import cycle in `tools/*.py`. |
| Lua edits | Lua layout patches live in `tools/lua_edits.py` with public `s2_hook_sources()`; `extra_text.py` keeps only the Config bin Allowlist. Dead prefab text wiring removed; `unity_text.SerializedFile` kept for title relayout. |
| Atlas translation | `mobile_graphics` owns codec-parameterized Regioned atlas placement, atomic Secret Technique title relayout (`relayout_titles`, `load_title_layout`), label and banner placement and moved-atlas detection for both Mobile Staging (`astc`) and `pc_catalog` (`bc7`). `card_titles.py` is a compatibility facade; `TITLE_ATLAS` lives in `sprite_table.py`. Pixel diff and dimensions are public. |
| Package mutation | `tools/package_mutation.py` owns index-record offsets, the shard B-tree (`Shard`), active-leaf scans, chunk encode with the LZ4 equal-size guard, Oodle stored framing, and `PackageMutator` with read-back verification and rollback of index and shard. Relocation, Append, Asset restore, Pristine delta and the builder all use it. `qts_relocate.py` is a compatibility facade. |
| Runtime adapter | `engine_hooks` owns every runtime hook (B-tree slot map, text-scan tracking) without attribute flags; `codec_backend.load_native_extension` is the one native loader; `engine_hooks.load_catalog_data` is pure; `catalog_supplement.data_dir` is public. |
| PC edition | `app/pc_edition.py` routes through one coarse seam (`pc_job_native` or the Python reference); the callback shim and inline native probes are gone. Rust gained partial launcher-update detection and recovery; Receipt scanning has one implementation. |
| Windows patcher | Step 6 reports progress; dead push and write-back paths deleted; CI runs checkpoint, control, file-transaction, recovery and signing checks. Persistence lives in `run_artifacts` (`write_atomic`, `publish_json`, `durable_copy`, settings). `Patcher` takes an injected `FileTransport`. The four mixins became collaborators; `patcher_cli` dispatches headless modes before Tk, PIL or ADB load; `patcher_controllers` holds PC (`PcWorkspaceState`, `PcJobController`) and USB controllers and view-state projection; `app_paths` owns path bootstrap. Added confirmation-gated **Abort saved work** (`RunStore.discard_missing_runs`) for `error_run_missing`. |
| Android | `EngineHost` (JNI and Chaquopy adapters) sits behind every engine call with matching argument order, including `removalBytes`; `DurableFiles.writeAtomic` replaces the copied atomic writes; schema-1 stubs removed. |
| Rust core | `hokace-core` `facade.rs` defines `Refusal`, `ProgressStep`, `WaitReason`; PC job errors and the Android bridge route on variants (`NativeEngine.Refusal`) rather than message prefixes. |
| Protobuf | `pb_text.walk_strings` is the one schema-less string walker; `resource_tokens` delegates to it. |

### Verification

All with `.venv\Scripts\python.exe` from the root unless noted:

- `-m unittest discover -s tools/tests`: 34 tests OK.
- `check_staging_contract.py`, `check_references.py`, `check_ui_strings.py` (517 strings), `check_run_artifacts.py`: pass.
- `check_staging_passes.py` 3, `check_package_mutation.py` 15, `check_append.py` 8, `check_btree_split.py` 3, `check_pristine_delta.py` 18, `check_unreachable_redownload.py` 15, `check_pc_catalog.py` 9, `check_lua_edits.py` 5, `check_pb_text.py` 11: OK.
- `check_windows_checkpoints.py` 30, `check_windows_controls.py` 25, `check_windows_file_transaction.py` 16, `check_windows_repatch.py` 15, `check_windows_recovery.py` 113, `check_windows_signing.py` 18: OK.
- `check_graphics.py`: all checks passed (run on tickets 01 and 06; `--skip-slow` on ticket 03 and follow-up).
- `check_bc7_native.py --blocks 20`: PASS; frozen executable `--smoketest`: 27 of 27.
- `cargo test --workspace` and `cargo clippy --workspace --all-targets` in `rust/hokace`: pass.
- Android `testDebugUnitTest compileDebugAndroidTestSources`: 185 tests, 0 failures, 2 skipped.
- Real-data offline checks (`clean-game` + `normal.apk`):
  - `master` vs `feat/architecture-deepening` English staging: all 14 staged package files, `device_patch_summary.json`, and `package1_stage_manifest.json` byte-for-byte identical.
  - `check_asset_restore.py`: all checks passed.
  - `check_pristine_delta.py --game --apk`: 18 synthetic tests + `en`/`id`/`en-then-id`/`id-then-en`/`en-then-en` byte-identical round trips and refusals passed.
  - `check_append.py --game --apk`: 8 tests OK, 279 assets appended, 517/517 read back unchanged.
  - `check_btree_split.py --game`: 3 tests OK.
  - `check_windows_remove.py --pristine --staged --work`: PASS (`7` packages, `14` files, `10` changed/removed, `114s` install, `98s` remove).
- PC edition checks (`D:\WXQ`):
  - Read-only `status` (`hok_patcher.py --pc-job status`): `ok: true`, `state: installed`, `language: en`, `version: 2.1.2.2` (35.5 s).
  - `check_pc_install.py` on a restored scratch copy of `D:\WXQ`: `OK` across both `en:id` and `id:en` cycles (install, check, repeat install, switch via receipts, restore byte-identical, ADR 0011 `LocalFileList.json` and listed file sizes intact, `207` assets patched; 24m47s).
- Live verification ([2026-12-14 to 12-15](../evidence/2026-12-14-architecture-deepening.md)):
  - PC edition live install (`D:\WXQ`, `v2.1.3.2`): `ok: true`, `state: installed`, `en`, `303.1 s` (`580,548` translated, `204` graphics, `0` skipped); follow-up check `3.7 s`.
  - Android on-device instrumentation probes (`Redmi Note 9 Pro`, API 35): `43 / 43` passed in `86.0 s`.
  - Live Android patch (`com.tencent.tmgp.osgame` `2.0.1`, Wireless debugging): `COMPLETE` in `600.5 s` (`536` tables, `231` textures applied, `4` packages written, normal APK restored and verified, `64.6 MB` pristine delta saved).

### Journey

Thirteen tickets ran in parallel worktrees and merged into one branch. Three merges needed
integration fixes: ticket 06 left a `codec_backend`/`engine_hooks` cycle (the native loader moved
into `codec_backend`); tickets 05 and 06 left a `package_mutation`/`qts_relocate` cycle (the shard
code moved into `package_mutation`, `qts_relocate` became a facade); tickets 07 and 12 collided on
`close_error` in `job.rs` (now `stop_check_error`). Code review then moved the remaining callers of
`qts_relocate.install_btree_slot_map` in `tools/research` and `rust/harness` to `engine_hooks`.

### Still owed

None.

## [S1] Problem

Passes hid inside each other (extra text inside Texture translation), modules imported each other in
cycles, and the same mechanics were copied: index offsets and B-tree scans in five Package writers,
pixel diffs in check scripts, protobuf walkers twice, atomic writes four times on Windows and eleven
on Android. Runtime hooks set attribute flags across modules. PC edition probed the native module
inline in 20+ places behind a 19-callback shim. Windows `Patcher` grew through four implicit-state
mixins and Tk loaded for headless jobs. Rust and Android routed control flow on English message
prefixes.

## [S2] Design

Each concern gets one deep module with a small interface, introduced beside callers and then
migrated onto: Staging names its passes in order; `package_mutation` owns every Package write and
verifies by read-back; `mobile_graphics` owns Atlas translation for both codecs; `engine_hooks` owns
the runtime; `pb_text` owns wire walking; `run_artifacts` owns Windows persistence; `EngineHost` and
`DurableFiles` own the Android equivalents; `facade.rs` owns typed refusals. Seams take injected
adapters (`FileTransport`, `EngineHost`, the PC backend) so tests use fakes rather than marker
comments or widget stubs.

## [S3] Out of Scope

UI redesign (Rust ADR-009 keeps Tk churn minimal), the Flutter cutover itself, changes to staged
bytes or to the ADR invariants, and removing the Python fallback (Rust ADR-019).
