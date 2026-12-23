# Map of the Rust migration

**Goal:** the whole repo as a Rust core with one Flutter UI for Windows and Android (ADR-001, ADR-009,
ADR-012, ADR-030).

**Core port milestone: done (2026-11-30). Release cutover: lifted (2026-12-18). Legacy retirement: done (2026-12-23, ADR-030).** The Flutter Windows single-file portable exe and Flutter Android APK on the Rust core are now the sole supported builds ([Flutter cutover](../docs/features/flutter-cutover.md), [Retire legacy apps](../docs/features/retire-legacy-apps.md)). The legacy Python/Kotlin/PyO3 trees were archived at git tag `legacy-final` (`d153a7d`) and deleted in Ticket 11 (`14549b2`).
The wave entries below remain as the historical progress and parity record at each checkpoint.

Start a session here, then read `HANDOFF.md` when there is one. Claim a unit before starting it
(`claimed by <session> <date>`), mark it `done` with its gate and replay results, and never take a
unit another session claimed. `rust-anything map --write` writes the measured state to
`PORT_MAP.md`; check this plan against it at each checkpoint.
The generated map covers the rust-anything bridge crates. On Windows, check the original sources
with Git's LF line endings if the tool flags CRLF checkout files as changed. Checked on 2026-12-15:
`tools/block_scan/__init__.py` is unchanged since `517ced4` (its `PORT_MAP.md` flag is CRLF /
missing local `cases.jsonl`), whereas `tools/research/pixel_diff/__init__.py` changed in `080791d`
when `sprite_diff` delegated to `mobile_graphics.sprite_diff` (neither ported function changed).

## Python in the 2.0.4.1 release builds

Checked on 2026-12-15 against tag `android-v2.0.4.1` (`119c735`). That tag's release workflow
packages both `hok-ace-patch.apk` and `hok-ace-patch-windows-x64.exe`. Evidence is from the tagged
build recipes and source entry points. The published binaries were unavailable for inspection.

| Workflow | Python in the default build | Rust path and cutover work |
|---|---|---|
| Windows app and PC edition | [PyInstaller](../app/build_exe.py) bundles Python 3.12, the [tkinter UI](../app/hok_gui.py), [headless CLI](../app/patcher_cli.py), [controllers](../app/patcher_controllers.py), and `wxq_patch` bytecode (`hok_patcher.py` is the thin entry point). [`pc_edition`](../app/pc_edition.py) routes through one coarse backend seam (`pc_job_native` or the Python reference) for Check, Install, Switch and Restore. | Rust handles selected package reads, scans and transactions through the hooks. The full Rust job is opt-in via `HOK_PC_WORKFLOW=native` and includes partial launcher-update recovery (`48a07c1`), S2 Lua layouts (`9a619e4`, `3018403`), and PC S2 faction banners (`5787e95`). Flutter shell and PC wiring are tickets 03 and 04. |
| Windows phone over USB | [`Patcher`](../app/patcher_core.py) uses explicit collaborators and an injected `FileTransport` instead of mixins, and defaults to Python for the phone workflow (APK preparation, pulling and staging data, applying or removing the patch, and continuation). [`build_patch`](../tools/build_device_patch.py) also defaults to Python. | The Rust phone workflow is opt-in via `HOK_WINDOWS_WORKFLOW=native`. The standalone Rust host exists. Dead push paths were removed, Step 6 reports progress, and `RunStore.discard_missing_runs` (`52d2633`) is ported in `hokace-core`. Flutter wiring is ticket 05. |
| Android | [Gradle](../android/app/build.gradle.kts) bundles Chaquopy and Python 3.12. [`EngineHost.kt`](../android/app/src/main/java/dev/halixm/hokacepatcher/EngineHost.kt) wraps JNI and Chaquopy behind one adapter, routing on typed `NativeEngine.Refusal` variants (`hokace-core::facade`), with `DurableFiles.writeAtomic`. Kotlin owns the UI, shell providers, run coordination, and recent updater/UI additions (`AppUpdateDownload.kt`, `AppUpdateApkProvider.kt`, `AppUpdatePrompt.kt` changelog UI, `HomeRefreshScheduler.kt`). | `-PnativeEngineHost=true` opts into the Rust JNI host for engine calls. The [release build script](../tools/ci/build_android.ps1) leaves that flag off. The opt-in build still bundles Chaquopy. Tickets 02 and 06–09 cover the plugin, saved state, coordinator, updater parity, and workflows. |
| Shared native extensions | Both app packages include `hok_codecs`, `hok_astc` and `stale_blocks_rs`. The Python host loads Rust codecs, ASTC encoding and block scanning through these extensions (`codec_backend.load_native_extension`) and retains fallback code. | The standalone Rust core supplies the native implementations directly. The release lift removes the Python host and its extension packaging from the primary builds. |

## Post-milestone remapping and drift (2026-12-15)

Tracked since `328bafb` (`android-v2.1.2.2`) through PR #78 ([architecture deepening](../docs/features/architecture-deepening.md)) and the S2 / 2.0.x updates up to `119c735`:

- **Synced in both Python and Rust:**
  - `tools/s2_lua.py` ↔ `hokace-core::s2_lua` + `core/data/extra_text.json` (`9a619e4`, `3018403`).
  - Android & PC S2 faction banners and S2 Secret Skill deck/hand cards ↔ `hokace-core::{mobile_graphics, hand_card_titles, pc_catalog::assembly}` and `check_graphics` (`10a5f4c`, `5787e95`, `732d024`).
  - PC partial launcher-update recovery ↔ `hokace-core::pc_edition::{job, workflow}` (`48a07c1`).
  - Typed domain seam (`Refusal`, `ProgressStep`, `WaitReason`) ↔ `hokace-core::facade` + `crates/hok_android` (`3a23720`).
  - `RunStore.discard_missing_runs` ("Abort saved work" for `error_run_missing` on Windows USB runs, `52d2633`) ↔ `hokace-core::{patch_session, patcher_core}` and `bin/check_windows_controls.rs`.
- **Remapped Python modules (structural refactors, behavior byte-identical):**
  - `tools/lua_edits.py` (split from `tools/extra_text.py`) ↔ `hokace-core::{extra_text, s2_lua}`.
  - `tools/package_mutation.py` (`tools/qts_relocate.py` is now a compatibility facade) ↔ `hokace-core::{qts_relocate, qts_insert, device_extensions}`.
  - `tools/mobile_graphics.py` (now owns shared atlas translation and Secret Technique title relayout; `tools/card_titles.py` is now a compatibility facade) ↔ `hokace-core::{mobile_graphics, card_titles, hand_card_titles}`.
  - `tools/pb_text.py` (`walk_strings` unified walker) ↔ `hokace-core::{pb_text, resource_tokens}`.
  - `tools/engine_hooks.py` & `tools/codec_backend.py` (centralized runtime adapter & native loader) — Python host glue until lift.
  - `app/hok_gui.py`, `app/patcher_cli.py`, `app/patcher_controllers.py`, `app/app_paths.py` (split from `app/hok_patcher.py`) — Windows shell/controllers replaced by Flutter in Wave 8.
- **Open Python-to-Rust drift:**
  - `080791d`: `tools/research/pixel_diff/__init__.py` changed its unported `sprite_diff` helper; re-record `mean-abs-diff-rs` and `outside-ranges-rs` with `--inputs <crate>/test-inputs.jsonl` when refreshing those research crates.

[Flutter cutover](../docs/features/flutter-cutover.md) completed packaging, offline parity,
live acceptance and the release lift. The primary Flutter APK carries no Chaquopy and the primary
Windows build without PyInstaller, with patch and recovery workflows running without Python. The
first Flutter release still offers both Python apps as fallback downloads under ADR-019. Python
reference code, research checks and build-time generators can stay in the repo.

## Decisions

`DECISIONS.md`, ADR-001 to ADR-030:

| ADR | Settles |
|---|---|
| 001 | Port the whole repo |
| 002 | Android library, arm64-v8a, NDK 28.2, 16 KiB pages |
| 003 | `wxq_patch`: logic from bytecode, data modules to data files |
| 004, 010 | Equivalence: files byte for byte; codec output by what it decodes to |
| 005 | Codecs in pure Rust |
| 006, 008, 019 | Runnable throughout; core first under the current UIs; Flutter last; ship beside the old apps |
| 007 | Checkpoints after each wave; device cycle before the lift and release |
| 009, 015, 018 | Flutter UI, `flutter_rust_bridge` v2, theme and strings generated from `resources/ui` |
| 011 | `tools/research`: checks and workflow generators only |
| 012 | One workspace, one core, three front ends |
| 013 | Port order |
| 014 | Pinyin table generated from pypinyin |
| 016 | Thin Kotlin plugin for Shizuku; pairing in Rust |
| 017 | Windows platform code in the core |
| 020 | Runtime data generator optional |
| 021 | PC path calls the game's own DLLs |
| 022 | LZ4 encoder byte-exact with liblz4 1.9.4 HC 12 |
| 023 | APK entries copied, not re-deflated |
| 024 | `adb.exe` behind a Rust transport |
| 025 | C++ pairing until the Rust port passes |
| 026, 027 | ASTC and BC7 judged after decoding, against Python |
| 028 | Title sizes as data |
| 029 | Flutter stays the UI; finish remaining Rust consolidation (wireless ADB shell in Rust, dead Kotlin cleanup) |
| 030 | Retire legacy Python, Kotlin, and PyO3 trees (`legacy-final` at `d153a7d`); Rust + Flutter is the sole implementation |

Terms: `GLOSSARY.md`. Port rules: `RULES.md`. Research: `research/`.

## Waves

States: `open`, `claimed by <session> <date>`, `done`. Each unit is `tools/`, `app/` or
`wxq_patch` code; a unit in `tools/` or `app/` first moves into its own package so rust-anything can
bridge it (as `tools/block_scan` did).

### Wave 0: groundwork

| Unit | State |
|---|---|
| Cargo workspace under `rust/` (ADR-012) | done: `rust/hokace/`, member `core` (2026-11-27) |
| Pinyin table generator (ADR-014) | done: `rust/generators/pinyin_table.py` -> `core/data/pinyin.tsv.gz` (2026-11-27) |
| App case: offline pipeline on the 2026-11-25 dump, both languages (`rust/harness/pipeline_case.py`) | done: `rust/app-cases/pipeline/en.json`, `id.json`; two runs each identical (2026-11-27) |
| App cases: `--smoketest`, `--pc-selftest` | Frozen smoke passed in Wave 1. The PC selftest passed for both languages in Wave 7. The release lift checks its own packaged builds. |
| Android ARM64 wheel build for unit crates (ADR-019) | done: `android/native/build_rust_wheels.py`, `stale_blocks_rs` and `hok_astc` wheels 16 KiB aligned; both installed in the app, `hok_astc` since 2026-12-02 with the `astc_encoder` wheel kept as its fallback; `hok_astc`'s device cycle passed on the Mi 10T Pro (2026-12-02) |

### Wave 1: codecs (ADR-005, ADR-010)

| Unit | State |
|---|---|
| LZ4 decode (`lz4_flex`), HC 12 compress byte-exact (ADR-022) | done in `hokace-codecs`: 14,215 dump chunks and replayed pipeline writes match Python |
| zstd decode and compress | done in `hokace-codecs`: 151 dump frames match Python, Rust encoder round-trips in the codec test |
| ooz (Oodle) decode | done in `hokace-oodle`: 60,684 dump and 108,118 APK chunks match Python exactly |
| texture2ddecoder (ASTC, BC7 and the formats the pipeline decodes) | done in `hokace-codecs`: pipeline decodes and 124 HDR fixtures match Python exactly |
| ASTC encoder (ADR-026) | ported in `hokace-astcenc`: every call of both language taps (1,272 English, 1,275 Indonesian, 749,778 blocks) matches Python byte for byte at 1, 3 and 12 threads; `hokace-codecs` encodes through it (`AstcEncoder`, both taps match through the codec tap replay); wired into the Windows app through `crates/hok_astc` (`mobile_graphics` falls back to the wheel; both taps match through `_encode_astc`; frozen `--smoketest` checks it); its Android wheel builds (`build_rust_wheels.py`) and the Android app installs and runs it (2026-12-02; the `astc_encoder` wheel stays as the fallback, and `build.log` names the encoder); device cycle passed on the Mi 10T Pro, output byte-identical to the wheel's (2026-12-02) |
| BC7 encoder (`bc7_mode6`) | done in `hokace-codecs`: both PC catalog builds match 76,535 blocks exactly, and the existing extension passes its 20,057-case replay |
| PNG decode (`png`) | done in `hokace-codecs`: 105 repo PNGs match Pillow |

Wave 1 passed its offline checkpoint on 2026-11-27. The app codecs have Python fallbacks, the
Windows smoke test passed, and the Android debug APK contains the aligned `hok_codecs` wheel.
English and Indonesian match their baselines with native codecs forced, after accounting for the
recorded scratch paths. See [the handoff](HANDOFF.md) for the verification record. The Android
app installs the Rust ASTC encoder since 2026-12-02; its device cycle passed on the Mi 10T Pro the same day. The user approved Wave 2 (ADR-007).

### Wave 2: runtime parsing

| Unit | State |
|---|---|
| `wxq_patch.qtsvfs` | Native index, slot and payload readers run through the app hooks. The mobile slot map uses Rust to resolve live B-tree offsets. All 200 cases matched across the clean and staged mobile packages, PC package 1 and generated fixtures. Position reference search and insertion match the synthetic replay and await writer integration. |
| `wxq_patch.protobuf_i18n` and `adaptive.fields` | done for the Rust core. 3,676 generated and 2,578 game cases per language matched. `adaptive.fields` is used by the native translator. |
| `wxq_patch.gemini.validate_translation` | done for the native table path. 78,258 pairs matched. |
| `wxq_patch.adaptive` (`translate_table`, `scan`, `run`) | claimed by Codex Wave 2 session 2026-11-27. `translate_table` runs in both apps with the Rust text view of the catalog. 476 calls matched, with and without staged output. The runtime's catalog loader (`Catalog.__init__`, `lookup`, `load_catalog`) is ported in `hokace-core::catalog`: 2,783 calls matched (`build/wave2-catalog`: both shipped catalogs, both as the apps build them after `engine_hooks`' edits, 2,698 lookups and every error path); not yet wired, since `scan` still reads Python's catalog. `discover`, `scan` and `apply_graphic_payload` are ported in `hokace-core::scan`, over the B-tree slot map the pipeline installs: 30 calls matched (`build/wave2-scan`: the 2026-11-25 dump in both languages, both `materialize` values, every fingerprint and staged replacement, plus synthetic games for every skip, fallback and raised error). PC jobs use Rust through the Windows scan hook and keep the stock slot map. The app hook matched 30 PC and fixture calls. The mobile pipeline still scans in Python. `run` and `_run` are ported in `hokace-core::run`, over the transaction layer in `hokace-core::transaction` (receipts, `commit`, `recover`, the stale-state prune, the Watchdog cleanup, the mutation lock) and the launcher list in `hokace-core::launcher`, with `scan`, the DLL-backed staging and hash calls, `receipt_root` and the running-game check behind `RunHost`: 42 steps matched (`build/wave2-run`: 8 synthetic installations through status, stage, install and restore, a crash mid-swap, stale and corrupt receipts, every error `_run` raises on purpose, a held lock and a cross-volume copy). Windows PC jobs use the Rust transaction engine through the native hook. The Windows hook matched the same 42 recorded steps, and the app rejected a fixture that would change a launcher-listed size. Live English PC cycle passed on data `1.12.0.3`. |
| `wxq_patch.glossary`, `hok_terminology` | deferred under ADR-020 until `pipeline` needs them. There are no active callers. |
| `wxq_patch.package_metadata`, `native_verify` | wired into PC jobs (2026-11-27). The hash lookup matches 17 recorded cases, and the core replay matched 77 calls through the game's DLLs. `engine_hooks.install` selects Rust for `query_package_hash`, `stage_package_hash_metadata_batch` and `verify_staged_package`. The Windows hooks matched 36 recorded calls, and the frozen smoke test and ARM64 wheel build passed. See the [handoff](HANDOFF.md) for the PC checks. |

Both offline mobile app cases matched with the Wave 2 readers and translator active, after accounting
for three scratch paths in each summary. The PC copy passed frozen staging, repeat installs,
both language switches and byte-for-byte restore. The live English PC cycle passed on 2026-11-30
with launcher `26111.0.4.30004` and game data `1.12.0.3`. The Wave 2 checkpoint remains open.

### Wave 3: pipeline leaves (`tools/`)

| Unit | State |
|---|---|
| `languages`, `terminology`, `catalog_supplement`, `catalog_updates` | ported in `hokace-core` (`languages`, `terminology`, `catalog_supplement`, `catalog_updates`; claimed by Claude Wave 3 session 2026-11-28): both shipped catalogs through the load edits in `engine_hooks`' order match the edited catalog byte for byte and every step's count; with the generated cases, the 4,391 calls of the group matched (`build/wave3-leaves`). Not wired: the apps still run the Python edits |
| `resource_tokens` | ported in `hokace-core::resource_tokens`: every brace string of both catalogs in both languages' terms, 666 cuts of the staged replacements, 326 generated messages and `expand_staged` on a fixture match (`build/wave3-leaves`). Not wired |
| `pb_text`, `unity_text`, `config_bin`, `lineup_codes` | ported in `hokace-core` (`pb_text`, `unity_text`, `config_bin`, `lineup_codes`, with `pyzlib` for base64, zlib 1.3.1's level-6 raw deflate and inflate; claimed by Claude Wave 3 session 2026-11-28): the 1,185 package-1 config bins of the prime layer and the three lineup bins of both layers, the staged replacements, their cuts and changed bytes, 132 shipped share codes and 228 deflate inputs up to 300 KB, and synthetic Unity SerializedFiles, 21,863 calls, match with Python's error class and text (`build/wave3-leaves`). In Python, `pb_text.walk_strings` now serves both `pb_text` and `resource_tokens`. Not wired |
| `sprite_table`, `card_titles`, `hand_card_titles` | ported in `hokace-core` (`sprite_table`, `card_titles`, `hand_card_titles`; claimed by Claude Wave 3 session 2026-11-28): the 38 package-19 assets the title passes read and the 32 package-15 hand cards of the 2026-11-25 dump, a layer with the titles moved back to their pristine boxes, their cuts and changed bytes, 31 changed layouts and synthetic sprite records, 3,037 calls, match with Python's error class and text, and the refusals `_guarded` turns into None (`build/wave3-leaves`). In Python, `mobile_graphics` now owns title relayout (`card_titles.py` is a facade) and both Python and Rust carry S2 Secret Skill deck/hand cards (`732d024`). Not wired |
| `asset_fingerprints`, `broken_list`, `axml_label`, `axml_set_debuggable` | `broken_list`, `axml_label` and `axml_set_debuggable` ported in `hokace-core` (`broken_list`, `axml`): the dump's normal and access manifests and its `BrokenList.db`, 15 synthetic manifests and their cuts and changed bytes, 17,138 calls, match with Python's error class and text (`build/wave3-leaves`). Not wired. `asset_fingerprints` ported in `hokace-core::asset_fingerprints` (claimed by Claude Wave 4 session 2026-11-28): `package_assets`, `_stored`, `asset_bodies` and `changed_assets` of every package of the 2026-11-25 dump's `clean-game` and `game` layers, an empty folder and a missing pristine one, 82 calls, match (`build/wave4-relocate`). Not wired |
| `block_scan` | done: `stale-blocks-rs`, gate passed, diff 242/242 (2026-11-27) |

### Wave 4: pipeline core (`tools/`)

| Unit | State |
|---|---|
| `qts_relocate`, `qts_insert` (`package_mutation`) | ported in `hokace-core` (`qts_relocate`, `qts_insert`; claimed by Claude Wave 4 session 2026-11-28): `Shard` (relocate, append slot and record, key insert, both leaf splits, page-table red-black words, save), `chunk_size_for`, `btree_offsets`, `read_raw`, `unreachable_slots`; 198 shard op scripts on both layers' shards (whole and cut short; root splits, leaf splits, `TreeFull`, `UnreachableSlot`, `struct.error`), 143,230 `read_raw` assets and the grids, 3,247 calls, match with every saved file byte for byte (`build/wave4-relocate`); `add_assets` of prime-only assets from `D:\scratch\rust-port\work\prime` into copies of `clean-game` packages 1, 10 and 21, 12 calls with both written files, refusals, `KeyError` and `TreeFull`, match (`build/wave4-insert`). In Python, `tools/package_mutation.py` now owns these operations and `qts_relocate.py` is a compatibility facade. Not wired |
| `package_rebuild` | append path ported in `hokace-core::package_rebuild` (claimed by Claude Wave 4 session 2026-11-28): `extract_prime` (through `pyzip`, a lenient reader of the APK's zip, since the `zip` crate refuses zipalign's extra field), `make_transform` as `Transform` and `add_prime_only`; every index and two packages extracted (copied and size-skipped), the transform over every asset of prime packages 1 and 1050016095 it may change per catalog with and without candidates, and `add_prime_only` over both layers fresh, staged and with package 1 skipped, 24 calls, match with every output file (`build/wave4-rebuild`, `rust/harness/rebuild_tap.py`, `examples/rebuild_replay.rs`). `rebuild_package` is not ported: it drives Tencent's builder DLL and `REBUILD_PACKAGES` is empty (ADR 0003). Not wired |
| `mobile_graphics` | ported in `hokace-core::mobile_graphics` (claimed by Claude Wave 4 session 2026-11-28): layouts, `english_raw`, `label_atlas`, `label_texture`, `port_atlas`, `align_rows`, `splice_label`, the BC7 and RGBA32 PC paths; every catalog edit, atlas label and label texture of both layers per catalog, then again over its own output, 1,923 calls, match (`build/wave4-graphics`, `rust/harness/graphics_tap.py`, `examples/graphics_replay.rs`). The ASTC encoder is one process-wide `AstcEncoder`, so bytes agree only when the calls run in the app's order. The repo's PNG art is decoded by `hokace-codecs::png`, not PIL; it matched on every shipped file. Updated in sync with Python for S2 faction banners (`10a5f4c`). Not wired |
| `device_extensions` | partly ported in `hokace-core::device_extensions` (claimed by Claude Wave 4 session 2026-11-28): `_native_slots`, `_package_output`, `write_assets`, `relocate_text`, `relocate_assets`, `repair_card_dictionaries`, `exclude_extra_chunks`; 56 calls on both layers (edited jobs, card dictionaries gaining chunks, refused codecs, a repair of resized records and the unmeasured skip) match with every output file (`build/wave4-extensions`). `port_graphics` (fresh and staged over both layers and catalogs, 44 calls, `build/wave4-portgraphics`) and `extend_graphics` (8 calls, `build/wave4-extendgraphics`) match with every output file. Not wired |
| `extra_text`, `lua_edits`, `s2_lua` | ported in `hokace-core::{extra_text, s2_lua}` (claimed by Claude Wave 4 session 2026-11-28), its tables stored in `rust/hokace/core/data/extra_text.json` (edited directly as the primary source of truth, `SCRIPT_ASSETS` in its frozenset order): the pinyin bot names (pypinyin's strict mmseg cut and table), config and script rewrites, the plans and `extend_text`; 6,015 bot names, 5,176 config bins, 230 scripts, the per-package plans and `extend_text` over both layers and catalogs with and without candidates, 11,568 calls, match (`build/wave4-extratext`). Python's slot-map order is kept by `slot_order`. NFKC is the `unicode-normalization` crate's Unicode version, not CPython's; no shipped name differs. In Python, Lua layout edits moved to `tools/lua_edits.py`; `s2_lua.rs` matches `tools/s2_lua.py` (`9a619e4`, `3018403`). Not wired |
| `pristine_delta` | ported in `hokace-core::pristine_delta` (claimed by Claude Wave 4 session 2026-11-28): `make` (with and without fingerprints), `encode` byte for byte (the compact ASCII header and zlib's level-6 stream, `pyos::Layout::Compact`, `pyzlib::compress`), `decode` and its refusals, `rebuild` (separate and in place, with a fallback), `accept_replaced`, `restore_assets`, `text_not_pristine`, `layer_verdict`, `files_at` and the staged-hash record; packages 1, 10, 21 and 1050016095 of the 2026-11-25 dump's `clean-game` and `game` with a created package, an edited and grown shard, the `out-en` output as a fallback, layers an update changed, emptied or replaced, a synthetic package 10 whose six assets were rewritten in place (restored), and 36 corrupted deltas, 149 calls, match with every output file (`build/wave4-delta`, `rust/harness/delta_tap.py`, `examples/delta_replay.rs`). `knowledge_identity` uses `run_artifacts.file_identity` and is exercised by the Wave 6 checkpoint replay. Not wired |
| `run_artifacts`, `mobile_snapshot`, `patch_summary` | ported in `hokace-core` (`run_artifacts`, `mobile_snapshot`, `patch_summary`; claimed by Claude Wave 4 session 2026-11-28). `run_artifacts`: canonical bytes and identity keys, the strict record reader, relative paths, manifests (`tree_manifest`, `verify_manifest`), input identities, `installed_state_key`, `file_identity`, `publish_receipt` with each failpoint, `verify_receipt`, `create_attempt`, over the shared vectors and generated mutations, 364 calls with `patch_summary`'s counters, match (`build/wave4-artifacts`, `rust/harness/artifacts_tap.py`, `examples/artifacts_replay.rs`). `windows_producer_identity` is not ported: it hashes the Python process, and the Rust producer kind is a Wave 6 question. `replace_file` renames and then syncs the target, where Python passes `MOVEFILE_WRITE_THROUGH`. `mobile_snapshot`: `validate_path`, `extract_snapshot` from a path and from a stream (the `tar` crate, read in `tarfile`'s 10,240-byte blocks so a budget overrun surfaces at the same point; `tarfile`'s header refusals and its silent end at a bad header past the first), `read_manifest`, `package_files_at`, `verify_snapshot`, `checkpoint_snapshot`; ustar, GNU and pax tars, long names, links, duplicates, refused paths and version files, truncated and corrupt streams, budgets and both limits, 248 calls, match (`build/wave4-snapshot`, `rust/harness/snapshot_tap.py`, `examples/snapshot_replay.rs`). Not wired |
| `build_device_patch`, `build_mobile_patch` (the staging contract) | `build_patch` ported in `hokace-core::build_device_patch` with the CLI `src/bin/build_device_patch.rs`. All 241 calls match over the Python stager and with `RuntimeStager`. Both pipeline app cases are identical through the CLI. The `HOK_PIPELINE=native` app case is also identical. The standalone `build_mobile_patch` Rust CLI uses the stock slot map. Full and fit-only staging matched Python stdout and every output file on a synthetic package, plus the corresponding capacity refusals on the November 25 package 1 copy. `_scan_text` is ported as `scan_text`: the scan reports its uncatalogued no-op tables in `ScanReport::uncatalogued_noop`, and the census drops them. |

### Wave 5: Android side

| Unit | State |
|---|---|
| `build_storage.py` | Rust estimator and the `HOK_STORAGE=native` caller match Python on eight cases with the November 25 dump, normal APK and both catalogs. The same switch uses Rust to budget the pristine copy for build and removal. The Windows bridge smoke matches valid, missing and damaged deltas. The rebuilt ARM64 wheel contains both storage bindings and passes the 16 KiB ELF alignment check. Device verification remains pending. |
| `android_bridge.py` | `HOK_SNAPSHOT=native` wires archive and pipe extraction, retained snapshot verification and refusal of unfinished numeric packages. `HOK_SUMMARY=native` wires build-result counts. `HOK_REMOVAL=native` uses Rust for update checks and removal staging. `HOK_MIXED=native` uses Rust for evidence, the process-local decision cache, package selection, asset restore and read-back shared by build, removal and Re-download. Native translation and removal call this cache directly and resolve the verdict and restored file list in Rust. The 23 cache and 23 removal cases matched Python. `HOK_SCRATCH=native` uses Rust for translation session ownership, update checks, kept-delta rebuild, input overlay, scratch staging, staged hashes and pending delta finalization. Nine scratch cases and 14 translation cases matched Python, including mixed asset restore with either decision backend. The host supplies the clock. Live build and removal cycles are pending. |
| Android engine startup | `HOK_ENGINE_PREFLIGHT=native` runs five Rust codec checks and loads both catalogs. Both catalog counts and 398 textures matched Python. The harness checked read-only operation and six refusals. With `-PnativeEngineHost=true`, the coordinator calls the same check directly through JNI before starting Python. The plain JVM matched the bridge, including read-only operation and error mapping. The opt-in coordinator uses Rust preflight alone. The ARM64 startup probe passed on the Redmi Note 9 Pro. |
| Android snapshot transport and ownership | `-PnativeEngineHost=true` streams the provider pipe straight into the Rust archive reader. Rust also creates the snapshot attempt, publishes and rechecks its receipt, and resets owned incomplete snapshot or staged attempts. The coordinator compares sender and receiver hashes, verifies the live layer and journals the rename. The plain JVM matched Python's extracted bytes, manifest and receipt, and passed the budget, provider error and ownership checks. The ARM64 private snapshot probe passed. |
| Android checkpoint inputs and storage | `-PnativeEngineHost=true` measures checkpoint identity directly in Rust and estimates storage for both Translate languages and Remove. The plain JVM matched the reference identity and budgets, including a nonzero kept-delta copy. It checked the no-producer fallback and refused changed source or engine evidence, damaged delta and unfinished downloads. Kotlin supplies independent live evidence and enforces the available-space check. Phone verification is pending. |
| Android build and finalization plan | `-PnativeEngineHost=true` uses direct Rust calls to stage fresh Translate and Remove builds, inspect a saved build, copy completed output under the current run's ownership, compute the finalization plan and count the result. The JVM and ARM64 phone probe matched English, an Indonesian switch and Remove against Python's synthetic inputs. Kotlin supplies the local clock, verifies the live state and owns the final journal. Rust promotes or clears the legacy kept delta. Live game apply remains a separate gate. |
| Android APK preparation | `HOK_APK_PREPARATION=native` wires APK role preparation and v2 signing in Rust with the existing Java stable-key signer. All 14 bridge cases matched Python, and Android SDK signature verification passed for both roles. With `-PnativeEngineHost=true`, Android calls Rust directly with its Java signer. On ARM64, both prepared fixture APKs matched reference ZIP entries and passed Android SDK signature verification. A second-signature failure preserved the Java exception and removed the partial output. Live device apply remains pending. |
| Android build checkpoint | `HOK_BUILD_CHECKPOINT=native` measures reusable build identity from the verified snapshot and the coordinator's game file, readiness, APK and producer evidence. The 16 identity cases matched Python. Rust audits the engine, snapshot, kept records and APK during staging and reuse, verifies final output, commits the manifest and receipt, produces the finalization plan, inspects and copies completed output, resets owned incomplete attempts and publishes kept records after coordinator verification. Snapshot attempt creation and receipt publication also run in Rust. With native scratch or removal and native mixed decisions selected, Rust stages fresh checkpoints and measures elapsed time. The host supplies local time for delta metadata and receives mixed-package counters. Three real staging flows matched Python on a private fixture. All 18 checkpoint orchestration and 11 reset and snapshot attempt cases passed in both modes. ARM64 cross-check passed. An earlier ARM64 build passed the snapshot, delta restore and removal checkpoint instrumentation test on the Redmi Note 9 Pro. The live game cycle remains pending. |
| Android Re-download | `HOK_REDOWNLOAD=native` uses Rust to verify the snapshot, combine current relocation evidence, Watchdog failures and mixed-package refusals, inspect texture slots for both catalogs, and rebuild suspect packages in private copies before including them. Rust writes the review scope and staged hashes, reads the retained evidence, and publishes the kept marker after the coordinator reports completion. Eleven private package cases matched Python through the bridge and direct JNI. The ARM64 probe matched the combined Watchdog and texture review and its kept marker with Python stopped. Kotlin owns approval, deletion and recovery. Live apply remains pending. |
| Wireless-debugging pairing (SPAKE2, TLS key export; ADR-016) | Done (2026-12-17): ported to `hokace-adb` and `hokace-adb-jni` (`libhokace_adb_rs.so`), verified on two phones, and C++/BoringSSL pairing removed; see [Flutter cutover](../docs/features/flutter-cutover.md). |

### Wave 6: Windows core (ADR-017)

| Unit | State |
|---|---|
| `adb_device` | Bound commands, APK identity audit and install verification match the Python tap. File reads redirect stdout to disk. Archive streaming and its stall watchdog pass Windows subprocess tests. Wired through the opt-in Windows workflow. Live cycle pending. |
| `game_data_pull` | Rust covers full and changed-file pulls, owned sessions, fallback, recovery snapshots and checkpoint publication. The host supplies disk space and UI callbacks. Wired through the opt-in Windows workflow. The workflow smoke covers a fresh pull. Broader pull parity and live verification remain open. |
| `apk_tools` (rewrite, v2 signing) | ported in `hokace-core::apk_tools` (claimed by Claude Wave 4 session 2026-11-28): `sign_v2` (and `sign_v2_with` for a platform signer), `signed_with`, `apk_identity` byte for byte, `rewrite_apk` by entry content and alignment (ADR-023); synthetic APKs from the dump's manifest (v1, foreign, comment, bad, cut, duplicate, not a zip), corrupt signing blocks and both real APKs, 167 calls, match, `apksigner` verifies all 18 Rust rewrites, and the real normal APK's rewrite keeps its 1,625 entries (`build/wave6-apk`, `rust/harness/apk_tap.py`, `examples/apk_replay.rs`, `HOK_APK_REAL`). Wired opt-in: `HOK_APK=native` in `app/apk_tools.py` (`hok_codecs.apk_*`) gives Python's results in all 290 wired checks; the default stays Python until a device cycle clears it |
| `apk_preparation` | Wired through the opt-in Windows workflow. Rust prepares fresh normal and access APKs, verifies reuse from a retired preparation, and records signer-conversion consent and uninstall intent. Setup recovery verifies or reinstalls the saved normal APK without retrying uninstall. The fake-ADB workflow checks the APK role sequence. Live signer-conversion and recovery verification remain open. |
| `translation_payload` | Wired through the opt-in Windows workflow. Rust builds and publishes owned payloads, verifies retained staging receipts before reuse, and validates the expected manifest before applying. Rust can adopt completed outputs after rechecking live input and receipt evidence. The Windows workflow smoke covers fresh payloads. |
| `pristine_layer` | Wired through the opt-in Windows workflow. Rust restores owned build inputs, refuses unproven translated files, and bootstraps a delta from a matching legacy backup. The Windows fixture checks retained delta bytes and stages Remove through the owned build attempt. |
| `patch_session` | `session_tap.py` / `session_replay` matched 1,186 calls and JSON file snapshots in `build/wave6-session-unrestricted`, including real junctions and hard links. The opt-in Windows workflow opens and claims runs in Rust, supports `discard_missing_runs` (`52d2633`), and saves Stop and Close through the active owner. A device cycle remains open. |
| `windows_checkpoints` | Pristine identity, owned attempts, snapshot and build receipts, input reset and APK preparation proof match Python. Session pruning runs after verified completion in the opt-in native Windows workflow. The 1,434-call session replay matched Python, including pruning and its ownership and journal refusals. A device cycle remains pending. |
| `device_transaction` | State machine and locked shell transport wired through the opt-in Windows workflow. The 1,370-call session replay matches Python, including lost replies, rollback, Remove, target refusal, inventory validation and ADB command traces with upload UUIDs normalized. A live device cycle remains pending. |
| `patcher_core` | Rust connects APK setup, snapshot and completed-output reuse, staging, apply, rollback, finalization, `discard_missing_runs` (`52d2633`), and failed-dispatch cleanup. Wired opt-in via `HOK_WINDOWS_WORKFLOW=native`. The fake-ADB workflow matched Python on five startup guards, Install, Remove, Stop and Close followed by recovery. A stalled-worker fixture verifies immediate durable acknowledgement. A live device cycle remains open. |

### Wave 7: PC edition

| Unit | State |
|---|---|
| `wxq_patch.unity_package_installer` (`stage_unity_package`, `capacity_report`, as `build_patch` calls them) | ported in `hokace-core::unity_package_installer` from the runtime bytecode (claimed by Claude Wave 4 session 2026-11-28), and `RuntimeStager` is `build_device_patch`'s `Stager`: the fits, the preceding-slot and global donations, the official chunk metadata, the position-reference updates and insertions, the read-back and the manifest; packages 1, 10 and 1050016095 of both layers of the 2026-11-25 dump, same, grown, random, extended and mixed assets and every refusal, with and without global donations, 156 calls, match with every staged file (`build/wave4-stage`, `rust/harness/stage_tap.py`, `examples/stage_replay.rs`), and the fit-only `build_patch` run matches through it. Only the synthetic metadata builder and `verify_all_unrelated=False` are ported, as the mobile pipeline uses them. Wired with `build_device_patch` (`HOK_PIPELINE=native`) |
| Official PC staging | `HOK_PC_WORKFLOW=native` uses the Rust stager with the game's QtsVFS metadata builder and native read-back. `pc_staging_parity.py` matched Python on three real package 30 cases, including a 32-chunk asset and a slot donation. A missing builder export restored the working directory and produced no stage manifest. Native package hash queries and the internal index update run directly in Rust. The query copies packages into the selected work folder for the DLL. The 42-step transaction replay matches. The full read-only PC selftest passed for both languages, staging seven packages each. The live English install and restore passed on data `1.12.0.3`. |
| `wxq_patch` installers (`pipeline`, `installer`, `combined_installer`, `installation`, `launcher_metadata`) | Active PC jobs use the Rust transaction, launcher-list checks, Windows discovery and QtsVFS stager. The [runtime call inventory](research/wxq-patch-runtime.md) covers the shipped Python entry points. Direct runtime commands for the older install, revert, full Unity stage and catalog generation have no shipped workflow callers and remain in the reference bundle. |
| `engine_hooks` | The PC game ID uses Rust with Python fallback. Six fixtures matched the reference ID, receipt directory and state path. The Python host resolves the selected path and installs the runtime hooks. |
| Native transaction host | `pc_edition::engine::Engine` runs without Python. Both language Check reports and the interrupted-recovery fixture matched the legacy path with the relevant Python callbacks disabled. The standalone Stage run on a package 10 copy matched the report, all 23 replacements and two staged files. The sandbox required the DLLs to be in the workspace for Stage. |
| `pc_catalog` | The opt-in PC workflow builds the per-install catalog entirely in Rust, including package reads, cache validation, atlas and label edits, language-specific redraws, Lua, config bins and stage publication. The full build matched 483 files per language, 81 English and 82 Indonesian patched assets, identical decompressed catalogs and records, logs and cache reuse. The stage comparison used every config cycle candidate. Rust uses its own gzip encoder and publication lock. It rebuilds from unusual cache records it cannot validate and preserves the old stage after failed publication. Updated in sync with Python for S2 Lua layouts (`9a619e4`, `3018403`) and PC S2 faction banners (`5787e95`). |
| PC catalog rendering and text | Rust parses the installed sprite rectangles and renders regioned BC7 atlases, Secret Technique labels and the RGBA32 label texture. On the read-only PC scratch copy, 40 graphics asset hashes per language matched Python along with payload bytes, catalog inputs, refusals and logs. PC Lua and candidate config rewrites matched 41 inputs and entries per language, including output bytes, read locations, hashes and logs. The Python host assembles the catalog entries. |
| PC Check, Install, Switch, Restore | `pc_edition::job::run` owns saved state, receipt lookup, file verification, catalog assembly, partial launcher-update recovery (`48a07c1`), typed `facade::Refusal` variants (`3a23720`), and the Rust transaction. `app/pc_edition.py` routes through one coarse backend seam (`pc_job_native` or the Python reference) with `HOK_PC_WORKFLOW=native`. The standalone `pc_engine job` example and the app entry point matched the reference reports, logs, saved state bytes and game hashes through six Check, English Install, Indonesian Switch and Restore steps on a disposable packages 0 and 10 fixture. Sixteen host fixtures also matched. The earlier opt-in live English cycle passed on data `1.12.0.3`, including launcher acceptance after Restore. |
| `pc_edition` | Process-name filtering, install-state classification, title detection, file hashing, install receipt selection and saved-state reading and publishing are wired through `hok_codecs` with Python fallback. The opt-in path reads both Windows registry views, scans launcher configuration, expands environment and home paths, and snapshots processes through Toolhelp in Rust. The host fixture matched discovery order, excluded account files, retained valid config beside malformed JSON, and confirmed the process guard. Discovery never scans drives. Ten saved-state reads matched. State and job response publishing uses Rust atomic replacement with a unique temporary file. Repeated writes matched Python bytes, and failed replacement cleaned up. `app/patcher_controllers.py` (`PcJobController`, `PcWorkspaceState`) dispatches the child process and handles the job response envelope. |

### Standalone Rust host work before Flutter

| Unit | State |
|---|---|
| Windows phone host entry point and Android diagnostics | done (2026-12-02). Standalone Rust entry point, paired Windows checkpoint and PC job replays, both language baselines, Android JVM parity and 16 KiB APK checks passed. Live Android Root Translate, Switch and Remove passed on a Redmi Note 9 Pro. Full Flutter acceptance remains a release gate. |

### Wave 8: Flutter app and the lift (ADR-009, ADR-015, ADR-016, ADR-018, ADR-019)

| Unit | State |
|---|---|
| Flutter app on the core (Windows and Android) | Done (2026-12-18): bridge, shared Flutter shell, PC edition, Windows USB, and Android workflows shipped; see [Flutter cutover](../docs/features/flutter-cutover.md). |
| Android coordinator and stores into the core | Done (2026-12-18): saved-state fixtures, stores, journals, and the run state machine (`hokace-core::android_host`) are live in the Flutter Android app and verified across Shizuku, Root, Wireless, and Kotlin-to-Flutter upgrade cycles; see [Flutter cutover](../docs/features/flutter-cutover.md). |
| Kotlin plugin: Shizuku, Binder user service, package installer | Done (2026-12-18): `flutter/packages/hokace_android/` plus Rust pairing (`hokace-adb-jni`). |
| Theme, fonts and strings generated from `resources/ui` | Done (2026-12-18): generated via `rust/generators/flutter_ui.py` and checked in CI. |
| Lift: make Python-free builds primary; same `applicationId` and key | Done (2026-12-18): release builds, offline parity, live acceptance, and release lift (`release.yml`) complete; both legacy apps ship as fallback downloads for the first Flutter release. |
| Remaining Rust consolidation after Flutter cutover (ADR-029) | Done (2026-12-19): Flutter stays the UI. Wireless `adbd` shell connections, key checks, and mDNS TLS probing now run through `hokace-adb`/`hokace-adb-jni`, replacing Kotlin `AdbClient`/`AdbKey`/`AdbProtocol` and Conscrypt; dead `WorkerStatus.kt` deleted. Kotlin keeps platform glue and mDNS NSD discovery. |

### What remains non-Rust (ADR-029, ADR-030)

| Area | Status |
|---|---|
| Flutter/Dart UI (`flutter/lib/`) | Core app UI for Windows and Android; intentional, not being ported. |
| Android Kotlin plugin (`flutter/packages/hokace_android/`) | Thin platform glue: Shizuku/Root user service (`PrivilegedDeviceService.kt` and policies/starters), worker binding, foreground service, package installer, notifications, mDNS NSD discovery. Wireless ADB pairing, key, TLS probe, and shell stream are Rust (`hokace-adb-jni`, `libhokace_adb_rs.so`). |
| Windows runner C++ (`flutter/windows/`) | Flutter platform runner; stays C++. |
| Narrow Python scripts | `rust/generators/` (`flutter_ui.py` with `--check` in CI, `pinyin_table.py`, `casefold_table.py`, `json_errors.py`), `tools/ci/check_line_endings.py`, `tools/research/check_s2_lua.py` (decoupled Lupa Lua 5.4 hook compilation/VM execution), and standalone `tools/research/career_atlas/validate_assets.py`. |
| Retired legacy trees | Deleted in Ticket 11 (`14549b2`) and archived at git tag `legacy-final` (`d153a7d`). See [Retire legacy apps](../docs/features/retire-legacy-apps.md). |

### Wave 9: research checks (ADR-011)

**Closed (2026-12-23, ADR-030).** All portable research checks are ported into `hokace-core` and the offline suite runs in `.github/workflows/checks.yml`.

| Unit | State |
|---|---|
| `check_references`, `check_staging_contract`, `check_ui_strings`, `check_btree_split` | Rust binaries and Python parity harness. Fourteen comparisons matched, including a known shard-bound failure on the November 25 pristine dump. Other research checks remain open. |
| `make_language_payloads` | Rust binary reproduces both shipped Indonesian payloads byte for byte and matches Python after changing a preview. Check mode reports changed and missing payloads. The verifier uses disposable output and tests refusal to write inside a catalog. |
| `apply_catalog_fixes` | Rust CLI takes an explicit resource directory. Five offline checks matched Python reports and decompressed JSON, idempotence and missing-rewrite refusal on disposable catalogs. |
| `bc7_corpus` | Rust supports `capture`, `synthetic`, `replay` and `time-build`. Both PC captures matched Python byte for byte across 18,091 records. The timed builds matched the staged catalogs, payloads and reports in both languages and verified cold and warm cache states. Replay matched 20,057 previously saved records and all 2,013 synthetic records. Sixteen parity cases cover seeded and malformed inputs. |
| `check_bc7_native` | `bc7_corpus check-native` matched 414 Python records across all five modes and their decoded pixels, the final block, the mode 7 smoke fixture and four unsupported-mode refusals. The Python checker separately passed extension loading, fallback and invalid-length checks. Rust takes fixed 64-byte block inputs. |
| `check_graphics` | All 111 checks matched Python on the November 25 pristine dump with the table enabled. The two BC7 jobs matched 9,168 and 23,264 encoder calls on the first pass, and zero on each rerun. Parity ignores elapsed time. The dump carries 314 of 398 catalog textures. |
| `check_android_native` | Rust checks ELF load segments in the APK and nested Chaquopy archives. The parity harness matched report bytes for all 88 libraries in the debug APK and aligned and misaligned fixtures, and matched the corrupt load segment refusal. APK ZIP alignment and physical 16 KiB device acceptance are separate checks. |
| `check_android_platform` | Rust verifies the two development APKs, their installed hashes, ABI and page size, and both codec tests. Eight fake-ADB cases matched Python reports and artifact bytes against actual debug APKs and AAPT2. Physical-device execution remains separate. |
| `check_android_process_death` | Rust drives the disposable fixture recovery probe. Ten fake-ADB cases matched Python reports and artifact bytes after normalizing the generated UUID and elapsed time. Two additional checks cover a mismatched armed PID and a fixture APK path that leaves its expected directory. A physical-device run remains unverified. |
| `check_mobile_snapshot` | The Rust check covers the reference's eight scenarios. It exercises updater paths, file and OS-pipe extraction, the entire stream digest, tampering, link refusal, truncation, budget overflow and manifest file selection. |
| `check_unreachable_redownload` | All 15 synthetic Re-download scenarios matched Python for package selection, refusal details, review and saved hashes. The fixtures exercise real B-tree relocation, snapshot verification and retained plan checks. |
| `compare_continuation_controls`, `check_continuation_controls` | The Rust CLI and parity harness produce byte-identical reports for a staged fixture with a changed package asset. Fourteen checks matched comparison results and refusals, including older control reports, invalid source paths and attempts to overwrite or write inside inputs. On Windows the Rust capture refuses all child reparse points. |
| `check_run_artifacts` | The Rust check covers the shared receipt and canonical JSON vectors, all five interrupted publication boundaries with and without an older receipt, byte mutations, link refusals, removal receipts, and tracked source path validation. Python still checks the producer identity of source and frozen Python builds. |
| `check_lineup_cycle` | Rust matches Python's reports on three bins, two languages and both layers of the November 25 inputs. Both report four remaining Chinese strings in override bin `C0C56FEFDCA0EA5D` in both languages. The staged cycle control passes when the summary names the sole changed asset and fails when it omits that asset. |
| `check_pristine_delta` | Rust covers the reference's 17 synthetic checks. On the November 25 dump, Rust and Python produced byte-identical reports. Each language rebuilt 10 of 14 files with exact pristine hashes. Both switches and the English reinstall matched clean-stage bytes. The changed and missing file checks and both builds over an already-English layer refused as expected. |
| `check_append` | On November 25 package 21, Rust and Python appended one asset, appended none on a second pass and read back all 9,484 existing assets unchanged. Nine synthetic calls matched reports, logs and file hashes through real QtsVFS fixtures, including full leaves, an earlier staged copy, incremental appends and encoder refusals. |
| `check_pc_install` | Rust and Python passed both language orders on disposable copies of PC packages 0 and 10. The standalone Rust example copies the source into a fresh work directory, verifies engine order and empty replacements, and checks launcher-listed sizes, repeat Install and the exact restoration of all four package files. |
| `check_windows_remove` | Rust and Python passed offline Install and Remove with the November 25 English and Indonesian staged outputs for packages 1 and 10. Each build changed four files, and Remove restored all four pristine hashes and retired the delta. The Rust checker uses the real payload and transaction code with a local fixture transport. |
| `check_asset_restore` | Ported in `hokace-core` (`bin/check_asset_restore.rs`, `rust/harness/check_asset_restore_parity.py`): offline asset restore over an isolated pristine, staged, and mixed fixture. |
| `check_update_repatch` | Ported in `hokace-core` (`bin/check_update_repatch.rs`, `rust/harness/check_update_repatch_parity.py`): compares Windows and Android repatch decisions on prepared update scenarios. |
| `check_windows_checkpoints` | Ported in `hokace-core` (`bin/check_windows_checkpoints.rs`): offline Windows checkpoint and continuation scenarios. |
| `check_windows_controls` | Ported in `hokace-core` (`bin/check_windows_controls.rs`): offline replay of Windows control and recovery decisions using the production Rust worker, including `discard_missing_runs` (`52d2633`). |
| `check_windows_recovery` | Ported in `hokace-core` (`bin/check_windows_recovery.rs`): offline run ownership and APK recovery probes without starting ADB. |
| `check_windows_repatch` | The Python suite passed all 15 cases. Separate Rust fixtures verify both language switches, restoring an unstaged file, Remove and reinstall, newer-download delta replacement, legacy bootstrap and its refusal, changed inputs, rollback and changed-only and fallback pulls. The pull checks include a 400-file batch split and an ADB failure after the full archive arrives. The suites run independently. |
| `check_windows_file_transaction` | Both implementations passed the shared fake-device scenarios, including seven pre-rename cuts, lost replies, rollback, retry limits, Stop, deletion and finalization recovery. The changed-only pull unit test also verifies that Rust preserves both the pre-action translation and Watchdog without a full pull. The Rust replay models a lost final receipt by resuming from equivalent saved files. |
| `check_windows_signing` | All 18 offline signing and APK preparation scenarios matched Python through the shared fixture, including APK identities with full-file hashes, reuse and refusal cases. |
| `check_bridge_continuation` | Both checkers passed 27 synthetic scenarios. Fifteen compared outputs or case variants, and twelve passed separate assertions in both implementations. Two exact file-open count checks run in Python. |
| `check_watchdog_history` | Rust matches the Python history decoder and checker on malformed slots, invalid dates, strict cutoff filtering and seven synthetic scenarios, including plain and gzip TAR snapshots. The default run passed one check and skipped four because the historic fixtures were absent. |
| `atlas_sprites` | Rust `table` matched three JSON files and three renders. `restore` matched ten crops by pixel and `--check` matched stale and extra reports. Test layouts had the same Career overwrite counts. `labels --check` matches Python for all 40 shipped PNGs and a damaged-art fixture. `labels --out` matches both Career drafts pixel for pixel and generates 32 unhinted title drafts at the original sizes, per ADR-028. `layout` produced byte-identical JSON for 32 titles and 33 card boxes on the November 25 pristine dump. Both checkers agreed the generated fixture was current and the shipped layout differed from that dump. |

**Wave 9 closure (2026-12-23):** All 7 remaining portable checks are ported and active: `research_checks` subcommands `check_pb_text`, `check_lua_edits`, `check_package_mutation`, and `check_pc_catalog` (running offline in `.github/workflows/checks.yml` alongside `check_ui_strings`, `check_staging_contract`, `check_references`, and `check_run_artifacts`), plus standalone `hokace-core` binaries `check_s2_lua`, `check_update_redownload`, and `check_changed_input_controls`. Four core parity fixes landed alongside the ports (`pb_text::walk_strings`, `resource_tokens`, `device_extensions::write_assets` LZ4 guard, and `mobile_graphics::dimensions`). Python-only checks were retired in Ticket 11 (`14549b2`), leaving only the decoupled `tools/research/check_s2_lua.py` for Lupa Lua 5.4 hook compilation and VM execution.

### Already ported, research only

| Unit | State |
|---|---|
| `pixel_diff.outside_ranges` | done: `outside-ranges-rs`, gate passed, diff 455/455 (2026-11-27) |
| `pixel_diff.mean_abs_diff` | done: `mean-abs-diff-rs`, gate passed, diff 254/254 (2026-11-27) |

## Optional source builder

The standalone Rust mobile pipeline accepts `--builder` for command-line compatibility.
`REBUILD_PACKAGES` is empty (repo ADR 0003), so shipped workflows need no mobile package builder.
The Python source tool keeps the optional DLL builder for research. The PC engine uses its
separate official DLL-backed staging path (ADR-021).

Resolved by round 4 (ADR-020 to ADR-028): the runtime's data modules, the game's DLLs, the LZ4
encoder, APK rewriting, `adb.exe`, pairing, the ASTC and BC7 encoders, fonts. Network use: none reached
(`research/wxq-patch-runtime.md`).

## Out of scope

- The one-off research probes (ADR-011).
- `resources/qtsvfs/` (Tencent's DLLs) and `resources/key/`: kept as they are.
