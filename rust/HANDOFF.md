# Handoff

Where the migration stands, for the next session. `MAP.md` holds the plan and each unit's state;
this file holds what is not in it.

## Wave 0 (2026-11-27)

- **Workspace:** `rust/hokace/` (Cargo workspace, toolchain 1.99.1 with `aarch64-linux-android`,
  `unsafe_code = "forbid"`). One member so far, `core` (`hokace-core`). The rust-anything crates in
  `rust/*-rs` stay outside it, each with its own lockfile and toolchain pin.
- **Pinyin table:** `rust/generators/pinyin_table.py` writes `rust/hokace/core/data/pinyin.tsv.gz`
  (89,034 lines; `--check` proves it current). The Rust port of `extra_text.pinyin_name` still needs
  pypinyin's mmseg cut over the `P` lines (wave 3).
- **App case:** `rust/harness/pipeline_case.py` records an offline pipeline run as a manifest of each
  output file's size and SHA-256 plus the staging summary, and compares two. The baselines are
  `rust/app-cases/pipeline/en.json` and `id.json`, on the 2026-11-25 dump with its normal APK
  (`D:\HOK ACE Patcher Data\update-20261125`, not in the repo). Each was run twice and compared
  identical, so a Rust run is held to them byte for byte. `--command` runs another pipeline with the
  same arguments.
- **Android wheels:** `android/native/build_rust_wheels.py` cross-builds the crates in its `CRATES`
  for `aarch64-linux-android` against Chaquopy's `libpython3.12.so`, with
  16 KiB load alignment, as `cp312-cp312-android_24_arm64_v8a` wheels. `tools/ci/build_android.ps1`
  runs it; `android/app/build.gradle.kts` installs the wheel in the full-codec build. A new unit
  crate the Android app loads joins `CRATES` and the Gradle pip block.

## Not done in wave 0

- App cases for `--selftest`, `--smoketest` and `--pc-selftest`: not recorded. `--selftest` covers
  what the pipeline case covers; the other two join with waves 6 and 7.
- The `stale_blocks_rs` wheel is in the debug APK (`requirements-common.imy`, 16 KiB aligned) but not yet run on a phone: the first device
  cycle (ADR-007) checks that `tools/block_scan` loads it there rather than falling back to Python.
- The Android workflow installs the toolchain `rust/stale-blocks-rs` pins; a second crate with
  another pin needs its own install step.

## Watch out

- `rust-anything enable` after `record` leaves the recording stale (the fingerprint covers the
  switch-on block). Re-record with `RUST_ANYTHING_MODE=old` and `--inputs <crate>/test-inputs.jsonl`.
- A running pipeline holds `rust/stale-blocks-rs/python/stale_blocks_rs/_native.pyd` open, so
  `rust-anything build` and `gate` fail with "Access is denied" until it exits.

## Wave 1, offline checkpoint passed (2026-11-27)

- `hokace-codecs` uses `lz4_flex`, `lz4-pure-rs` HC 12, `ruzstd`, `texture2ddecoder` and `png`.
  `cargo run --release -p hokace-codecs --example corpus -- <index> lz4 zstd stored` matched Python
  on 14,215 LZ4 chunks (including HC 12 bytes), 151 zstd and 2 stored. The index is
  `D:\scratch\rust-port\corpus.jsonl`. `lz4-pure-rs` 0.1.2 has 293 `unsafe` occurrences in its
  source. Its `libc` import in `sys.rs` supplies C type aliases. The workspace's own code forbids unsafe.
- `cargo run --release -p hokace-codecs --example tap -- <tap-dir> ...` replays texture decodes,
  LZ4 writes and PNGs. English is at `D:\scratch\rust-port\tap-en` and the fresh Indonesian recording
  uses the baseline's `clean-game`. The ASTC decoder matches all 124 synthetic HDR fixtures from
  `codec_tap.py --astc-hdr <dir>`, including rounding and signed endpoint deltas. The PNG decoder
  matches all 105 repo PNGs from `codec_tap.py --png <dir>`. See [texture replay evidence](research/texture-codecs.md).
- `hokace-oodle` decodes checksum-free Leviathan and writes stored blocks. The
  `framing` example matched decoded bytes on all 60,684 dump and 108,118 APK chunks.
  The APK index is `D:\scratch\rust-port\wave1-oodle\oodle-apk.jsonl`. See
  [Oodle replay and provenance](research/compression-codecs.md#6-leviathan-port-replay).
- BC7 encoding matched 76,535 PC catalog blocks across both languages and 2,013 synthetic blocks
  byte for byte. The rebuilt Python extension passed the existing 20,057-case replay with
  `--final`. See [BC7 replay evidence](research/texture-codecs.md#6-experiments).
- **ASTC encoding is ported (ADR-026).** `hokace-astcenc` translates the wheel's Arm astcenc
  ([port notes](research/astcenc-port.md)). `cargo run --release -p hokace-astcenc --example replay --
  <tap-dir> --threads 12` matched every encode call of `tap-en` (1,272) and `tap-id-clean` (1,275)
  byte for byte, also at 1 and 3 threads. Speed on the English calls: 13.4 s at 12 threads and
  49 s at one (Indonesian: 13.2 s and 48 s), against the AVX2 wheel's 12.4 s and 32.8 s. The
  first port took 25 s and about 120 s. On x86_64 the 4-lane layer runs SSE2 kernels through
  `safe_arch` (`astcenc/src/lanes.rs`), each tested against the scalar definition. On the first
  20 calls at one thread it takes 12.2 s, against Arm's own builds' 10.8 s (SSE2) and 7.1 s
  (AVX2). Most of the gain came from inlining the bilinear infill closures. aarch64 runs the
  plain-Rust lanes, which LLVM vectorizes: on a Redmi Note 9 Pro
  (`rust/harness/phone_astc_timing.py`), the English tap takes 97.6 s on one fast core, against
  91.3 s for Arm's NEON build and 102.3 s for its scalar build, both with the Android wheel's
  flags. It takes 38.7 s at 8 threads, and every call matches the Windows bytes. NEON kernels
  would gain at most about 7%, and they need `unsafe`, which the workspace forbids. Going past
  AVX2-wheel parity at one thread needs 8-wide loops and runtime CPU dispatch.
- `hokace-codecs` encodes ASTC through it (`astc_encode::AstcEncoder`). The encoder keeps one
  context per footprint, as `mobile_graphics._contexts` does, and refuses input whose size isn't
  `width * height * 4`. `cargo run --release -p hokace-codecs --example tap -- <tap-dir>` now
  replays `encode_astc` too. Every codec call matched in both taps: English 1,272 encodes, 26
  ASTC and 1,200 PC decodes, 466 LZ4 writes; Indonesian 1,275 encodes and 469 LZ4 writes. 
- The Windows app encodes ASTC through it: `crates/hok_astc` (PyO3) wraps `AstcEncoder`,
  `app/build_exe.py` builds it into `build/native/hok_astc.pyd`, and `mobile_graphics._encode_astc`
  uses it when it loads and the wheel otherwise (`HOK_ASTC_ENCODER=native|python` forces one).
  Through `_encode_astc` both taps match (1,272/1,272 and 1,275/1,275), `check_graphics.py` passes
  with native forced, and the frozen `--smoketest` checks it loaded and matches the wheel. Speed is
  the wheel's (16.5 s against 16.1 s on the English tap). Android installs it since 2026-12-02:
  the Mi 10T Pro cycle passed with the same applied bytes as the wheel. See the
  [phone timing](../docs/features/patch-speed.md#rust-astc-encoding-2026-12-02-one-run-per-build).
- Both offline app cases pass with `HOK_ASTC_ENCODER=native` and `HOK_BC7_ENCODER=native`: the
  English and Indonesian runs on the 2026-11-25 dump compare identical to `rust/app-cases/pipeline/`
  (143 s and 223 s, against the baselines' 178 s and 490 s on a busier machine).
- `android/native/build_rust_wheels.py` also builds `crates/hok_astc` as
  `hok_astc-0.1.0-cp312-cp312-android_24_arm64_v8a.whl` (`hok_astc.abi3.so` at the top level, 16 KiB
  aligned, `PyInit_hok_astc` exported, linked only to `libpython3.12.so`, libdl, libm, libc).
  Since 2026-12-02 `build.gradle.kts` installs it, with the `astc_encoder` wheel kept as the
  fallback. The wheel carries astcenc's Apache-2.0 text and NOTICE.
- Upstream quirk kept: `compress_block`'s `static` overshoot is set by the first block the process
  compresses and reused by every later context (`ERRORVAL_OVERSHOOT`). A replay must run its calls
  in the tap's order in one process.
- `crates/hok_codecs` exposes LZ4, zstd, Oodle, ASTC/BC7 decoding, BC7 encoding and PNG decoding. The Python
  patchers select it through `tools/codec_backend.py`. In the binary runtime, `engine_hooks.install`
  redirects the LZ4 calls in the four modules that use it. The app keeps its Python codec
  fallbacks. `HOK_CODECS=native` exposes codec refusals and `HOK_CODECS=python` selects the reference.
  The Windows PC edition uses the full Rust BC7 encoder with the native search selected. The older
  `hok_bc7` extension and etcpak candidate still support source runs without `hok_codecs`.
- The forced-native graphics check found an invalid ASTC weight grid in its unrelated-art fixture.
  The decoder validates block parameters and marks invalid blocks magenta, so the splice can
  refuse the texture. Encoder weight initialization also uses the same arithmetic in debug and
  release builds.
- The ARM64 `hok_codecs` wheel builds, exports `PyInit_hok_codecs`, has 16 KiB load alignment, and
  links to Chaquopy's Python, libdl, libm and libc. Gradle includes it in the full-codec APK.
  Android diagnostics report the active backend. The ASTC encoder wheel remains a separate device
  gate.
- Workspace format, Clippy, Windows tests and Android ARM64 `cargo check` passed. The Python
  apps still drive both pipelines.
- Both forced-native offline app cases matched their baselines. Manifests are
  `D:\scratch\rust-port\wave1-wired\en.json` and `id.json`. In each summary, three
  `source_package` paths record the fresh scratch directory. Replacing those paths with the
  baseline's gave the expected SHA-256 for the summary and every other output already matched.
  The decoder fix also matched all 26 recorded ASTC calls per language.
- The rebuilt Windows exe passed `--smoketest`, including the full Rust BC7 encoder through mode
  7. The forced-native graphics check and BC7 extension replay passed. The Android
  `assembleDebug` and `testDebugUnitTest` tasks passed, and the debug APK passed ELF and ZIP
  alignment checks. The APK contains the exact `hok_codecs` wheel binary and its notices.
  See the [lab notebook](../docs/evidence/2026-11-26-to-30.md#2026-11-27--wave-1-codec-checkpoint).
- The user approved Wave 2 under ADR-007.

## Wave 2 in progress (2026-11-27)

- The bytecode oracle `rust/harness/runtime_tap.py` records generated wire cases, a read-only game
  scan in each language, catalog validation, QtsVFS readers and PC package hash lookup. It forces
  the Python backend. The Rust workspace's `runtime_replay` example checks the result, error class,
  field bytes and count order each case captures. Generated recordings are under `build/wave2-*`.
- `hokace-core` now reads protobuf varints, localization fields and I18N records. The native table
  translator uses Rust validation and keeps the original field bytes when it carries a field over.
  Cases matched on both game scans (2,578 wire cases and 238 translation calls per language),
  3,676 generated wire cases and 78,258 validation pairs. The PyO3 bridge prepares the text view
  after Python finishes the language-specific catalog edits. The Python scanner and staging code
  still own package discovery, I/O and writes. Source runs fall back when `hok_codecs` is absent.
  The Rust varint encoder accepts unsigned inputs up to 128 bits. All game fields fit.
- The Rust QtsVFS index and slot readers run through the existing engine hook. They use a buffered
  file handle to stay within Android's memory budget. All 21 game database cases matched. Position
  reference search and insertion matched ten synthetic cases, including failed insertion and an
  earlier page retained after a later insertion failed. These helpers remain in the core while the
  installers use the Python implementation. The PC package hash parser matched 17 cases on the
  installed game's read-only internal index and generated fixtures.
- Fully staged English and Indonesian on the 2026-11-25 dump with its normal APK and native readers,
  translator and codecs. Each produced 16 files matching its baseline. The only change was three
  scratch paths in each summary. The manifests are `build/wave2-en-pipeline.json` and
  `build/wave2-id-pipeline.json`. The summary hashes were checked by substituting just those paths
  in the verified Wave 1 summary bytes. No game or phone files were written.
- The rebuilt Windows exe passed `--smoketest`, including a Rust table rewrite and the QtsVFS hook.
  The ARM64 wheel rebuilt and matched the copy in the debug APK. The Gradle build and JVM tests
  passed, as did the APK and ELF alignment checks. No on-device run was made.
- The native reader now extracts stored and LZ4 assets and selects live B-tree slots. All 200 cases
  matched in `build/wave2-qts-extract`, `build/wave2-qts-staged` and `build/wave2-qts-pc`.
  The existing Python selection resolves ties and reports unreadable trees. The package writers
  still use the Python implementation.
- With extraction and slot selection active, all 16 file hashes per language matched after
  substituting the three scratch paths in each summary. See `build/wave2-qts-en-pipeline.json`
  and `build/wave2-qts-id-pipeline.json`.
- The Windows exe passed the extraction smoke check. The Android debug build and JVM test task
  passed. The APK contains the rebuilt ARM64 wheel binary, and its ELF and ZIP alignment checks
  passed. A phone device cycle is pending.
- `hokace-core::catalog` ports the runtime's `Catalog.__init__`, `Catalog.lookup` and `load_catalog`
  (gzip, JSON with key order kept, `int(h, 16)` as Python parses it). `runtime_tap.py --catalog`
  records the runtime's loader on both shipped catalogs, `Catalog(data)` on both as the apps build
  them after `engine_hooks`' supplement, admissions, glossary and English updates, 78 generated
  shapes (every error the runtime raises on purpose, the `KeyError`/`TypeError`/`ValueError` a
  wrong catalog meets, 22 hash spellings, each as a table hash and a graphic hash) and 2,698 lookups: all 2,783 matched
  (`build/wave2-catalog`). `int()` trims Unicode spaces but keeps `\x1c`-`\x1f`, unlike
  `str.strip()`. The port refuses catalog text in a non-string JSON type and Unicode digits
  other than ASCII in a hash, both of which the runtime would accept; the shipped catalogs have
  neither. Nothing calls it yet: `scan` reads the Python catalog until it moves.
- `build/wave2-qts-staged` named a staged output in a temporary folder that no longer exists, so it
  cannot be replayed, and was deleted on 2026-11-27; `build/wave2-qts-staged-scratch` re-records the
  same cases on `D:\scratch\rust-port\out` (86 calls, 0 mismatches). The Wave 1 forced-native runs'
  staged output under `D:\scratch\rust-port\wave1-wired` was deleted the same day; their manifests
  `en.json` and `id.json` remain.
- `hokace-core::scan` ports `adaptive.discover`, `adaptive.scan` and `apply_graphic_payload`, plus
  `QtsPackage.__init__` and the slot map `qts_relocate.install_btree_slot_map` installs (stock map,
  first slot per chunk; a single shard's stale chunks repointed through its B-tree; an unreadable
  B-tree keeps the stock map and is reported with Python's `struct.error` or `RuntimeError` text,
  as `BTREE_FALLBACKS` records it). `scan` takes the catalog already loaded (`CatalogData`, plus
  `text_view()` for the translator), since the apps' `load_catalog` is `engine_hooks`' edited one.
  `runtime_tap.py --scan-runtime <dir> <work> [<game> <catalog>] ...` records the runtime with its
  catalog as the input blob and the staged files as hashes. All 30 calls matched (`build/wave2-scan`):
  `clean-game` with both catalogs and both `materialize` values (709 unreadable assets, 118 tables,
  202,078 strings, every package fingerprint), and 8 synthetic games under `build/wave2-scan/fixtures`
  (folder sort and `isdecimal`, `<id>_*.db` matched case-insensitively and sorted so `3_10.db` comes
  before `3_2.db`, each skip reason, four B-tree fallbacks, a repointed chunk, patch ranges, and every
  error the scan lets out). The 2026-11-25 dump's B-trees all read, so its fallbacks list is empty.
  The port's own behaviour: non-ASCII decimal folder names and two live slots for one chunk are
  refused, and an `OSError` other than a missing file or refused permission, or an LZ4 block that
  will not decompress, carries Rust's text (no recording has either). Nothing calls it yet: wiring it
  means returning `QtsPackage` objects in the plans, and falling back to Python on a refusal.
- `hokace-core` now depends on `sha2` (fingerprints), so `crates/hok_codecs/Cargo.lock` was refreshed.
- Drive D had 1.4 GB free on 2026-11-27, not 7 GB. The materialized scans write their replacements to
  the `<work>` given to `--scan-runtime`. Point it at drive C.
- `hokace-core::run` ports `adaptive.run` and `_run`; `hokace-core::transaction` ports the receipts,
  `commit`, `recover`, `recover_pending`, `pending_recovery`, `find_restore`, `prune_stale_state`,
  `clear_watchdog_state` and `mutation_lock`; `hokace-core::launcher` ports `launcher_metadata`'s
  `stage_local_file_list` and `local_file_list_mismatches`. `hokace-core::pyos` holds the Windows
  `pathlib` and `os` behaviour they lean on (`resolve`, case-blind path equality and sort, glob,
  `OSError` text, text-mode CRLF, `json.dump` at `indent=2` and the launcher's inline layout,
  `casefold` from a generated table) and `hokace-core::pyjson` words a refused document as
  `json.loads` does (2,145 vectors from Python in `core/tests/json_errors.jsonl`). `scan`, the
  DLL-backed `stage_unity_package`, `query_package_hash` and `stage_package_hash_metadata_batch`,
  `receipt_root` and `_assert_game_stopped` stay behind `RunHost`.
  `rust/harness/run_tap.py <dir> <live-base> [<cross-volume-work>]` stubs those calls, runs eight
  synthetic PC installations through 42 steps and records each step's host calls, report (less
  `seconds`), error and tree; `cargo run --release -p hokace-core --example run_replay -- <dir>`
  rebuilds each pre-state at its recorded paths and replays it. All 42 matched, twice
  (`build/wave2-run`, cases under `%LOCALAPPDATA%\Temp\hokace-wave2-run`, the cross-volume work under
  `D:\scratch\rust-port\run-xvol`). The port's own: the mutation lock covers the whole lock file
  where the runtime locks byte 0 (each still shuts the other out); receipts are read as UTF-8 where
  the runtime uses the locale's encoding (receipts are ASCII); a receipt folder's random suffix
  comes from `RandomState`, not `uuid4`; `rmtree` clears read-only files; a document serde refuses
  that Python accepts (`NaN`, a lone surrogate) keeps serde's text. No recording reaches the
  rollback of a commit that fails mid-swap (only an `OSError` can), the `Recovery refused` checks,
  the backup and staged-copy verification failures or a Watchdog error. Nothing calls it yet:
  wiring it means a PyO3 `RunHost` over the Python scan and DLL calls.
- `hokace-core::package_metadata` now ports `query_package_hash`, `stage_package_hash_metadata` and
  `_batch`, and `hokace-core::native_verify` ports `verify_staged_package` with its structural
  check (`_verify_structural`, `_verify_changed_positions`). Both call QtsVFS through the
  `Loader`/`QtsVfs` traits. The new crate `rust/hokace/qtsvfs` (`hokace-qtsvfs`) implements them over
  the game's `QtskDB.dll` and `QtsVFS.dll` with `libloading`, as `installer._load_qtsvfs` loads them:
  the DLL folder is added with `AddDllDirectory`, initializers run, and libraries are never unloaded.
  It is the workspace's one crate with `unsafe`, and every block is documented. `rust/harness/pc_native_tap.py
  <dir> <game> <work> [<cross-volume-work>] [--stage <catalog-folder>]` records the runtime on the
  installed game (read only; copies and staged output go under `<work>`).
  `cargo run --release -p hokace-qtsvfs --example native_replay -- <dir>` replays a fresh tap's
  recording. All matched: 36 calls in `build/wave2-pcnative` (work under
  `%LOCALAPPDATA%\Temp\hokace-wave2-pcnative`, cross-volume copy on `D:\scratch\rust-port\pcnative-xvol`),
  and 41 in `build/wave2-pcstage` with `--stage resources\catalog`, including the five verifications
  staging packages 15, 19, 20, 21 and 30 makes. That work, 8.4 GB in
  `%LOCALAPPDATA%\Temp\hokace-wave2-pcstage`, is safe to delete; the replay then needs a fresh tap.
  Measured: only `read_source` is inside `_verify_contents`' `try`. A staged asset QtsVFS cannot
  read raises `NativeReadError` and stops the run. A source asset it cannot read runs the structural
  check once and is listed in `source_read_fallbacks`. No recording reaches that fallback, because
  the installed game's sources all read. `{error}` in the messages is `VFS_GetLastError()`'s int
  (open 5, read 20, mount 143). `query_package_hash` on package `0` raises `FileExistsError`,
  because it copies `0` twice. A new hash that leaves an old byte in place is refused ("changed bytes
  outside hash fields"). The port's own: a hash that is a bool or a fractional float raises its own
  `TypeError`, and a DLL that will not load raises `OSError` with the loader's text.
- The PC job now hooks `adaptive.query_package_hash`, `adaptive.stage_package_hash_metadata_batch`
  and `native_verify.verify_staged_package` to the Windows `hok_codecs` exports. A missing export
  keeps the runtime function. A DLL error is raised as the original Python exception class,
  including the runtime's own `NativeReadError`.
- The `pc_native_tap.py --hooks` recording matched all 36 Python calls on a scratch copy of PC
  data version 1.11.0.2 after replacing the random temporary folder name in the package 0 error.
  Rust verification releases its QtsVFS mounts on success and failure. The hooked tap deletes
  each verification work directory immediately after the call.
  Recordings, the passing frozen `--smoketest` report and the aligned ARM64 wheel build report are
  under `build/wave2-pc-wire`. Clippy passed for the bridge.
- The rebuilt exe passed `--pc-selftest` in English and Indonesian on the scratch copy.
  The report is `build/wave2-pc-wire/selftest-d/pc_selftest.json`.
- `check_pc_install.py` passed both language orders on the scratch copy. Repeat installs kept
  the package hashes, both switches used receipts, and each restore returned every package to
  its original bytes. The launcher list and listed sizes matched throughout. The log is
  `build/wave2-pc-wire/install-permitted.log`.
- The PC scan now uses Rust through `engine_hooks._scan_hook`. It takes the text view of the
  catalog after the patcher's edits and uses the PC edition's stock slot map. Python rebuilds
  the staging objects and expands resource tokens. A refusal retries Python after clearing any
  partial replacements from the native attempt.
- `runtime_tap.py --pc-hooks --stock-slots --scan-runtime` matched all 30 recorded calls on the
  PC scratch copy and synthetic fixtures. This includes materialized files, fingerprints, counts,
  and skip reports in English and Indonesian. The hook also matched 24 synthetic calls with the
  B-tree slot map. The Rust core replay still matches all 30 original calls on the mobile dump and
  fixtures. Recordings are under `build/wave2-scan-wire`.
- The rebuilt exe passed `--smoketest` with the scan hook and `--pc-selftest` with seven packages
  staged in each language. Counts, package results and skipped atlases matched the previous
  frozen build. See `build/wave2-scan-wire/pc_selftest-final.json`. The Android ARM64 wheel
  also rebuilt with 16 KiB alignment.
- Windows PC jobs now call the Rust `run` through `engine_hooks.install`. The bridge uses the
  app's receipt folder, running-game check, scan and per-package staging calls, and the existing Rust
  package hash hooks. The Rust transaction checks that install or restore will preserve
  `LocalFileList.json` and its listed sizes before committing.
- `rust/harness/pc_run_replay.py` replayed all 42 recorded steps through the actual Windows hook.
  It compared callbacks, reports and files, including across volumes, with the original Python
  recording. A separate case confirmed that the app rejects a listed size change before commit.
  The replay log is under `build/wave2-run-wire`.
- The rebuilt EXE passed smoke and staged seven packages per language, with the same counts,
  package results and skips as the previous build. The game-copy install test passed both
  language orders and repeat installs. Each restore recovered the original SHA-256 of every
  package file. The launcher list and listed sizes held throughout. See
  `build/wave2-run-wire/selftest/pc_selftest.json` and `build/wave2-run-wire/install-cycle.log`.
- The glossary data has no active caller and follows ADR-020. Wave 2 is still open under ADR-007.

## Wave 3 in progress (2026-11-28)

- The user started Wave 3 with Wave 2's live PC cycle still open (ADR-007).
- `rust/harness/leaves_tap.py <dir> --replacements <folder> --apk <apk> --broken-list <db>
  --config-bins <folder> --titles <folder>` records the leaves. Beside it, `axml_cases.py` builds
  the manifest and BrokenList cases, `lineup_cases.py` builds the config-bin, protobuf-text,
  share-code and Unity cases, and `title_cases.py` builds the sprite-table, card-title and hand-card
  cases (it also runs alone into its own folder). `cargo run --release -p hokace-core --example
  leaves_replay -- <dir>` replays them. The recording used for the results below is
  `build/wave3-leaves` (170 MB). Its inputs:
  - the replacements under `D:\scratch\rust-port\work\scan\replacements`;
  - the 2026-11-25 dump's `normal.apk`, `access.apk` and `mixed-repair-evidence\Watchdog\BrokenList.db`;
  - `build/wave3-inputs` (41 MB): the three lineup bins of both layers as `<layer>-<HASH>.bin`, and
    under `config/` the 1,185 package-1 config bins of `D:\scratch\rust-port\work\prime`, and
    under `titles/` (16 MB) the 38 package-19 assets the title passes read and the 32 package-15
    hand cards, as `<layer>/<package>/<HASH>.bin`, from the dump's `clean-game` and `game`.

  All 46,429 calls matched.
- `languages`, `terminology`, `catalog_supplement`, `catalog_updates` and `resource_tokens` are in
  `hokace-core`. Each shipped catalog through the hook's order (supplement, admitted tables,
  glossary, update rows) matches the Python-edited catalog byte for byte. The supplement reads
  `resources/catalog_supplement/` from a folder the caller names (`Supplement::load`), refusing a
  repeated key as `_unique_keys` does.
- The glossary's patterns run on `fancy-regex` (lookarounds). Python's `\w` is exactly
  `[\p{L}\p{N}_]` on Unicode 15.0 (measured over every code point), unlike Rust's, so
  `terminology::python_classes` rewrites `\b` and `\w` into it. Without that, the English
  catalog's "④chess player" was rewritten where Python leaves it. `pystr` holds Python's
  `isspace` (with `\x1c`-`\x1f`) and `isdigit` (superscript and circled digits) tables.
- `axml` ports both manifest edits and their string pool codec, and `broken_list` the updater's
  record. The errors are Python's class and text in the same place (`struct.error`, `IndexError`
  with its `bytes` or `bytearray` wording, `UnicodeDecodeError` from both codecs, `StopIteration`),
  because `manifest_to_install` catches only `ValueError`. The port's own: a chunk of size 0,
  where Python's walk spins forever, is refused with a `ValueError` (the tap leaves those inputs
  out). A UTF-16 pool string outside the BMP does not round-trip, in both: `build_string_pool`
  writes the code-point count.
- `config_bin`, `pb_text`, `lineup_codes` and `unity_text` are in `hokace-core`.
  - Values and errors: a config-bin field keeps Python's int-or-bytes value, and Python's
    `TypeError` and `OverflowError` texts are kept. `reseal` can put bytes or an int on any wire
    type, and `rewrite_bin` lets those errors through.
  - Deflate: a share code is compared byte for byte, and neither Rust deflater gives zlib's
    stream (miniz_oxide 6 and zlib-rs 0 of the 132 shipped codes). So `pyzlib` ports zlib 1.3.1's
    `deflate_slow` (level 6, memLevel 8) and `trees.c` line for line, in safe code. It keeps zlib's
    `Freq`/`Code` and `Dad`/`Len` unions as shared arrays, and it does not compare `scan[2]`.
  - Inflate: `pyzlib`'s inflater refuses what zlib's `inflate` refuses, with zlib's message.
  - Base64: `binascii`'s non-strict decoder. Padding ends the input, and its two error texts are kept.
  - `unity_text` reads offsets as Python's unbounded ints, negative `struct` offsets included.
- `axml`'s `pack_into` past the end of the buffer now gives Python 3.12's "pack_into requires …"
  text. The old "offset … out of range" text is only for a negative offset. No recorded case
  reached that branch.
- `sprite_table`, `card_titles` and `hand_card_titles` are in `hokace-core`.
  - Both dumps hold the same package-19 and package-15 bytes, with the titles already moved, so
    the real layout moves nothing there. `title_cases.py` therefore writes a third layer,
    `titles/inverted`: Python's `relayout` with each title's `was` and `now` swapped, then each
    card's `Title` box set back to its own `was`. The real layout moves all 35 assets of that
    layer back to the dump's bytes, byte for byte.
  - `relayout` returns the errors `_guarded` lets through: `KeyError` from the layout, the
    `ValueError` of an `int(…, 16)` or of unpacking a `now` outside a move, and `OverflowError`
    from a float `struct` cannot pack as `f`. A move's `UnsupportedFile`, `ValueError` and
    `struct.error` are a refusal (None). The layout is read at its shipped JSON types.
  - `unity_text`'s `align`, `unpack` and `pack` are now `pub(crate)` for `card_titles`.
- Nothing is wired yet: the apps still call the Python. `asset_fingerprints` waits for
  `qts_relocate.read_raw` (wave 4). All the other Wave 3 leaves are ported.
- The format check reports diffs in `native_verify.rs` and `package_metadata.rs` from the
  uncommitted Wave 2 work; Wave 3 left them alone.

## Wave 4 in progress (2026-11-28)

- The user asked to finish the rewrite (`/goal`), which this session took as the go-ahead for Wave 4
  with the Wave 2 live PC cycle and the Wave 3 checkpoint still open (ADR-007).
- `rust/harness/relocate_tap.py <dir> --work <scratch> --layer <game> ... [--prime <folder>
  [--only-insert]]` records `qts_relocate`, `asset_fingerprints` and (with `--prime`) `qts_insert`;
  `cargo run --release -p hokace-core --example relocate_replay -- <dir> <scratch>` replays them.
  Recordings: `build/wave4-relocate` (3,329 calls, 23 MB) and `build/wave4-insert` (12), on the
  2026-11-25 dump's `clean-game` and `game` and the prime packages under
  `D:\scratch\rust-port\work\prime`. Set `HOK_CODECS=python` for the reference.
  - A shard case is a copy of one shard driven through generated ops; payloads are
    SHA-256(f"{seed}:{i}") cut to length, so the recording stays small. Shards over 80 MB (15, 19,
    20) are left out of the op scripts but read whole by `read_raw`.
  - Python's dict order for a slot map's chunks is first-seen order in the shards; the Rust slot
    map is a `BTreeMap`, so `unreachable_slots` rebuilds that order from `iter_chunk_slots`.
  - `bytearray` slice assignment past the end inserts rather than fails; `Shard` and `write_assets`
    keep that (`assign`, `assign_word`).
- `rust/harness/extensions_tap.py` records `device_extensions`' non-texture passes;
  `--example extensions_replay` replays `build/wave4-extensions` (56 calls). The dump's card
  dictionaries already sit at the native size, so the tap's `resize` writes a staged package 1
  whose dictionaries' records name 0x80000, which is what makes `repair_card_dictionaries` work.
- `ChunkSlot` now derives `Clone`. `hokace-core` depends on `hokace-oodle` (stored blocks, decode).
- `rust/harness/delta_tap.py <dir> --work <scratch>` records `pristine_delta`;
  `--example delta_replay -- <dir> <scratch>` replays `build/wave4-delta` (149 calls). The tap
  copies packages 1, 10, 21 and 1050016095 from the dump into `<scratch>`, so keep that folder
  (`%LOCALAPPDATA%\Temp\hokace-wave4-delta`) for the replay.
  - The delta's body is `zlib.compress(body, 6)`: `pyzlib::compress` gives the same bytes, and
    `pyzlib::decompressobj` keeps `eof` and `unused_data` and zlib's error texts.
  - The header is `json.dumps(..., separators=(",", ":"))`, `pyos::Layout::Compact`.
- `rust/harness/artifacts_tap.py <dir> --work <scratch>` records `run_artifacts` and
  `patch_summary`; `--example artifacts_replay -- <dir>` replays `build/wave4-artifacts` (364
  calls). Scripts run at the root path each call records.
  - The strict reader refuses duplicate keys through its own serde visitor; the link count comes
    from `winapi-util` (a new Windows-only dependency of `hokace-core`).
  - Not ported: `windows_producer_identity`, which hashes the Python process; the Rust producer
    kind belongs to Wave 6. `replace_file` renames, retrying on errors 5 and 32, then syncs the
    target, where Python passes `MOVEFILE_WRITE_THROUGH`.
- `rust/harness/snapshot_tap.py <dir> --work <scratch>` records `mobile_snapshot`;
  `--example snapshot_replay -- <dir>` replays `build/wave4-snapshot` (248 calls). The tars live
  in `<scratch>/tars`.
  - `hokace-core` depends on `tar` (no default features). The extraction reads its source in
    `tarfile`'s 10,240-byte blocks, so a stream budget overrun and a member budget overrun come in
    Python's order. It reads the raw type flag, because the crate reports an old `\0` entry as `0`.
  - `tarfile`'s header texts (`empty file`, `truncated header`, `bad checksum`, `invalid header`)
    are mapped from the crate's. Past the first header, a bad or short header ends the archive
    silently, as `tarfile` does.
  - `pyos::Layout::Indent2Sorted` is `json.dump(indent=2, sort_keys=True)`.
- The texture taps (`graphics_tap.py`, `port_graphics_tap.py`, `extend_graphics_tap.py`,
  `rebuild_tap.py`) take `--work <scratch> --layer <game> ... --catalog resources\catalog
  --catalog resources\catalog_id`; set `HOK_CODECS=python` and `HOK_ASTC_ENCODER=python` for the
  reference. Each replay runs in the recorded order in one process, because the ASTC encoder's
  first block sets a process-wide quirk.
  - Every tap must call `qts_relocate.install_btree_slot_map()` first, as `build_patch` does;
    without it Python reads a different slot map and the recording is not the app's.
  - Recordings: `build/wave4-graphics` (1,923 calls), `build/wave4-portgraphics` (44),
    `build/wave4-extendgraphics` (8), `build/wave4-rebuild` (24; its replay runs at the tap's
    `--work`, `%LOCALAPPDATA%\Temp\hokace-wave4-rb`, which holds 639 MB of prime copies).
- `rust/harness/extra_text_tap.py` records `extra_text`; `--example extra_text_replay` replays
  `build/wave4-extratext` (11,568 calls). Its tables come from
  `rust/hokace/core/data/extra_text.json` (edited directly as the primary source of truth).
  - `extra_text::slot_order` rebuilds Python's first-seen slot order, which the plans follow.
  - Pinyin is pypinyin's strict mmseg cut (`no_non_phrases=True`) over its phrase prefixes, then
    the single-character table, NFKC, capitalised, `ü` to `u`.
- `hokace-core::pyzip` reads the APK: the `zip` crate refuses zipalign's `0xD935` extra field.
- `build_device_patch::build_patch` takes the runtime's in-place stager as a `Stager` trait, as the
  PC engine takes `RunHost`. `rust/harness/stage_bridge.py` is a Python stager over a pipe (the
  replay's default, `Bridge::start()`); `unity_package_installer::RuntimeStager` is the Rust one
  (`HOK_STAGER=rust`).
  - `rust/harness/build_patch_tap.py <dir> --work <scratch> --apk <normal.apk> --layer <game> ...
    --catalog ...` records `build_device_patch`; `--example build_patch_replay -- <dir>` replays
    `build/wave4-buildpatch` (241 calls: `confirm_retry_proofs`, 10 `build_patch` runs and every
    metadata-builder call). Its work folder is `%LOCALAPPDATA%\Temp\hokace-wave4-bp`.
  - `rust/harness/stage_tap.py` records the stager alone; `--example stage_replay -- <dir>`
    replays `build/wave4-stage` (156 calls, 13 MB with the replacement folders under `inputs/`).
  - The stager follows the runtime bytecode (no source on disk; ADR-003). `attribute_failure`
    reads the stager frame's `file_hash` local, which four loops assign and the inlined
    comprehensions restore; the port carries it as `local: &mut Option<u64>`. Writes through the
    mapped shard persist when a pass fails, so the Rust `Mapped` writes back either way.
  - Python's `KeyError` text is a repr with quotes and names the module's `PACKAGE_ID` ("19"), not
    the staged package. Replacement names pass in any case (`stem.upper()` against the hash).
  - Deviations: B-tree fallbacks are read from the scan's report only; the `mkdtemp` folder name is
    not CPython's random one (it is left empty either way); `fs::copy` does not keep mtimes.
  - Without global donations the stager patches only the slots of the window's other assets
    (`original.file_hash != plan["file_hash"]`); the planned asset keeps the fit it was given.
    The fit-only run is the only recording where this matters: another asset's window shifts a
    slot, and its refit then fails with Python's "Chunk 0 needs ... donor slack".
  - `build_patch_replay` also takes `HOK_REPLAY_ONLY=<case>` and `HOK_REPLAY_DUMP=<dir>` (writes
    `<line>.want.json` and `.have.json`).
- The pipeline CLI is `rust/hokace/core/src/bin/build_device_patch.rs`
  (`target/release/build_device_patch.exe`), with `tools/build_device_patch.py`'s arguments. It
  reads the supplement from `<runtime>\..\catalog_supplement` and uses `RuntimeStager`.
  - App cases: `rust/harness/pipeline_case.py run --command <absolute exe path> ...` then
    `compare`. Both baselines (`rust/app-cases/pipeline/en.json`, `id.json`) ran with
    `--work D:\scratch\rust-port\work`. `compare` replaces the record's work folder with `<work>`
    in the summary, and compares `device_patch_summary.json` by content, not file hash. Both cases
    are identical (`build/wave4-pipeline/en-rust.json`, `id-rust.json`).
- Wiring (ADR-019): `crates/hok_codecs` gained `mobile_build_patch` (`src/mobile.rs`) and
  `apk_rewrite`, `apk_sign_v2`, `apk_sign_v2_with`, `apk_signed_with`, `apk_identity`
  (`src/apk.rs`); `python_error` moved to `src/errors.rs`. After a change, `cargo build --release`
  there and copy `target/release/hok_codecs.dll` to `build/native/hok_codecs.pyd`.
  - `HOK_PIPELINE=native|python` (default python) in `tools/build_device_patch.py`: the native
    `build_patch` takes the log callback and returns the summary and metrics as JSON. Its app
    case is identical (`build/wave4-pipeline/en-wired.json`).
  - `HOK_APK=native|python` (default python) in `app/apk_tools.py`. Every function, the
    `rsa_signer` adapter included, gives Python's result on the tap's inputs (290 checks). Both
    switches stay off until a device cycle clears them.
- `apk_tools` (Wave 6, done here because the pipeline's callers need it):
  `rust/harness/apk_tap.py <dir> --apk <access.apk> --apk <normal.apk>` records it, and
  `--example apk_replay -- <dir> [<apksigner.bat>]` replays `build/wave6-apk` (167 calls).
  `HOK_APK_REAL=<apk>` also rewrites a real APK in the system temp folder (two copies of 2 GB;
  D has no room).
  - RSA is RustCrypto `rsa` 0.10 (PKCS#1 v1.5, SHA-256); `pkcs7_certificates` is a minimal DER
    walker.
  - The rewrite copies compressed bytes (ADR-023). It is held to the entry listing, `apksigner`
    and a device cycle, not to Python's bytes.
  - `apksigner` is `%LOCALAPPDATA%\Android\Sdk\build-tools\36.0.0\apksigner.bat`. It cannot judge
    an APK without a manifest, so the replay skips verifying those.
  - Python's `contents_end` is unbounded: a corrupt block size fails at the `<I` pack
    (`struct.error`), not at a seek.
- Not ported in Wave 4: `package_rebuild.rebuild_package` (the open `--builder` question;
  `REBUILD_PACKAGES` is empty).

## Wave 6 session state and checkpoint receipts

- From the repo root, record with `.venv\Scripts\python.exe rust\harness\session_tap.py build/wave6-session`.
  Replay with `cargo run --manifest-path rust/hokace/Cargo.toml -p hokace-core --example session_replay -- build/wave6-session`.
  The replay matched 1,186 results and JSON snapshots using fixed UUIDs, timestamps and PID.
  An unrestricted run in `build/wave6-session-unrestricted` also matched all 1,186, including
  actual junctions and hard links.
- The tap restores the prior journal after recording a rejected update that persists invalid
  data, so later setup and recovery cases run against a valid journal.
- Windows inherited lock handles and ISO week dates are pending, along with app wiring.
- The expanded unrestricted run matched 1,264 cases. Add `--apk build/wave6-apk/inputs/v1.apk`
  to the tap command to include APK preparation proofs. It builds a small signed fixture with
  ASCII entry names so a valid proof can be published and verified.
- `windows_checkpoints` covers active pristine knowledge, owned attempts, snapshot and build
  receipt publication and verification, pristine input reset, and manifest-only APK proofs.
  Completed-cache adoption and session pruning are pending. The device transaction module
  currently provides the local durable copy and journal publication helpers.
- The 1,352-call replay checks the device transaction journal, retained files, and mutation
  traces using a simulated `FileTransport`. It covers lost write replies, rollback, reapply,
  normal APK verification failure, repeated finalization, and a full Remove transaction.
  The 1,370-call replay adds the locked shell protocol, checking inventory refusals and the
  commands sent to a fake ADB client. Random upload IDs are normalized.
- The expanded 1,396-call replay matches the Rust ADB adapter's commands, selected serial and
  user, Stop boundary, APK identity audit and install verification using a scripted process.
  File reads redirect stdout to disk with the subprocess timeout and report bytes written.
  Windows subprocess tests cover streamed bytes, child failures and stalled reads killed by
  the watchdog. Inherited lock handles, app wiring and the live device cycle are pending.
- `game_data_pull` now streams the Windows full pull and keeps the full wire archive. The
  changed-file path hashes each reused file and checks each fetched member against the phone's
  inventory. Focused tests cover inventory refusals and full archive extraction with exact
  backup bytes. Owned sessions select a prior pull for the same target, fall back to a full
  pull, and publish a checkpoint after Rust pins recovery bytes. The recovery snapshot compares
  the package copy with the live inventory, checks host-reported disk space, copies originals
  durably, and checks the inventory again before publishing. The Watchdog extraction test
  verifies that it accepts an inventoried member and refuses extra files. App wiring and Python
  parity replay are pending. Tar decode errors
  currently use the Rust reader's messages. Extraction rejects backslashes and trailing-dot or
  trailing-space path components on Windows.
- The scripted ADB runner exercises an owned pull from invalid partial inventory through full
  fallback, two live inventory checks and durable recovery publication. The test requires
  Windows atomic replacement for the run registry and passes outside the sandbox.
- Rust payload publication moves finished package outputs into the committed attempt,
  proves any deletion against retained deltas, and writes the complete expected layer.
  A Windows test covers restoration without a new translation delta. The Rust build entry
  point uses the native pipeline. The apply entry point binds delta material and validates
  the expected manifest before writing to the phone. Build Stop errors prevent publication
  but are returned after the native builder finishes. Python parity replay and app wiring
  are pending.
- `pristine_layer` restores the owned build input from saved deltas and checks the
  first-install text signal. A Windows fixture proves a legacy backup can create the delta
  and rebuild the input while retaining the recovery copy. Fresh staging handles both
  Install and Remove, with a disk-space check and recorded build attempt. The fixture
  verifies Remove commits the original bytes without running the translation builder.
  Python parity replay and app wiring are pending. Bootstrap requires unique regular tar members.
- The Remove fixture verifies a retained staged receipt can be reused without staging space
  and that a changed payload forces a fresh attempt. The stage/apply entry point checks Stop
  before staging and again before file apply. Transaction finalization now takes a bound APK
  adapter and checks the normal identity before promoting delta metadata. The Rust
  `RecoveryApks` adapter uses the bound Windows ADB client and the retained APK pair.
  It persists access cycle IDs and install intent, then checks the installed identity
  after dispatch or a lost reply. Rust also reads and edits the binary manifest,
  signs manifest-only rewrites, and checkpoints fresh access APKs. Rewrite progress
  can stop before signing. Fresh normal preparation pins the observed source, verifies
  the pull against the live APK and checkpoints the prepared normal. Signer conversion
  records consent for the exact APK pair before uninstall. Recovery checks the live
  APK before reinstalling and never dispatches uninstall. The download acknowledgement
  verifies the normal APK again. A pre-mutation preparation can be retired and its
  normal APK reused only after the pinned source and preparation receipt match.
  Ordinary access installs use a persisted retry scope. If the access receipt fails
  verification, regeneration runs in a separate owned attempt and must match the
  pinned access identity before the retained APK can be used.
- Rust `patcher_core` dispatches the APK preparation branches of the saved-run gate.
  The application supplies approval, download acknowledgement, disk space and progress.
  The gate checks saved APK evidence first, then validates any file transaction against
  the run, phone and session before choosing the file stage. Final-install recovery
  verifies the saved result and transaction material before device work. It hands off
  to the bound APK finalizer and completion publisher without a new build. Rollback
  recovery reuses the staged payload only after checking its receipt against the current
  producer. If the build must be restaged, Rust can retire the rolled-back child,
  restore the normal APK and carry a verified snapshot to a fresh child. The owned-run
  dispatcher connects access install, snapshot pull or reuse, stage, apply and finalization.
  Failed dispatch now runs recovery against the saved phase. It rolls back partial
  file writes, restores normal after temporary access, and keeps verified work for
  final-install recovery. Completed output can be copied into a new owned build
  after verifying live input, the prior terminal receipt, staged artifacts, APK
  lineage and final metadata. The Rust entry point discovers and claims pending
  work before selecting a phone for a fresh run. Recovery-only returns immediately
  when no pending run exists. A retry guard binds transient transport retries to
  recorded operation progress. An explicit retry rearms only idempotent operations.
  The Windows app can opt in with `HOK_WINDOWS_WORKFLOW=native` via the
  `hok_codecs.windows_mobile_run` binding. The offline
  `windows_workflow_smoke.py <hok_codecs.dll>` check compares both app entry
  points on empty recovery and calls the compiled binding with no ADB.
  The smoke check also compares refusal of unowned legacy recovery data and
  verifies that Rust respects the Python owner's lock on a saved Remove run
  with Stop requested. Both refusals preserve the saved state and need no ADB.
  Native Install, Remove, Stop execution and interrupted-run parity replay are pending.
  Rust checks live controls before dispatching saved work. If Stop or Close
  interrupts a transport retry, dispatch saves the control and runs recovery
  before returning. Safe cancellation publishes the session retention record.
  Rust treats withdrawn continuation as Stop at the apply and finalization gates.
  Python's corresponding transaction gates check only the explicit Stop flag.
  The offline fixture covers both controls and a disconnect after a rollback
  write, then verifies the restored package and Watchdog inventory by hash.
  The native owner saves Stop and Close immediately, including while the
  workflow is blocked in a host callback.
  Python parity replay, Windows workflow
  wiring and a device cycle are pending. The Rust completion publisher rechecks the
  retained journals and final metadata, writes completion and retention receipts, and
  flushes queued Stop before the terminal transition through a caller-supplied callback.
  The Windows control-saver lock and completion recovery still need workflow wiring.

### Windows session cleanup (2026-11-28)

`windows_checkpoints::prune_sessions` runs after verified completion while the native
Windows workflow holds both ownership locks. It keeps the current session, the newest
group per device target, and unfinished or unknown work. It preserves groups with
overlapping references. For each eligible group, it checks every member before
publishing the invalidation, then deletes the directory with the retention record last.
The 1,434-call session replay in `build/wave6-retention` matched the Python results and
file snapshots. The live Windows workflow cycle is still pending.

## Android packaging checkpoint

- Rebuilt the ARM64 wheel with the Rust storage estimator, pristine-copy estimate and summary
  counters. The debug APK contains the exact wheel binary and passes the 16 KiB ELF and APK
  alignment checks. Gradle assembled the APK and treated the JVM tests as up to date.
  `NativeDependencyProbeTest#testRustStorageAndSummaryBindings` passed on the Redmi Note 9 Pro
  using the Android bridge with Python and Rust enabled in turn. Both paths agreed on the
  removal storage estimate for missing and synthetic deltas and on all four summary counts.
  A full build and removal cycle still needs verification.

## Rust port closeout

The Rust port milestone closed on 2026-11-30 after the live English PC cycle passed. The
[Flutter cutover record](../docs/features/flutter-cutover.md) documents the standalone host work,
tracking Android pairing, device acceptance, and research checks. Keep the existing apps available
until the Flutter acceptance and release gates pass.

### Standalone host work (2026-12-02)

- Windows phone hosts call `hokace_core::patcher_core::run_process` with paths to ADB, resources,
  work and the run registry. The host supplies phone selection, disk-space checks and operator
  prompts. The core owns saved-run discovery, ADB, staging, apply and recovery. The current
  Python UI uses this same entry point.
- `WorkflowHost` receives progress and run events. During registration it can share an
  `OwnedControl` handle with the UI thread. Stop asks the worker to restore consistency.
  Close preserves the authorized run for later continuation. Both requests use the durable
  run record. The ADB boundary callback polls host control during long reads.
- The Android native host uses the Rust preflight for the advanced engine diagnostic and the
  Rust AXML parser for APK role diagnostics. The desktop JVM verified normal and access
  manifests and malformed-input refusal. The standalone JNI replay also passed startup,
  snapshot and receipt checks, three staging cases and eleven Re-download cases.
- The Rust workspace tests passed. Standalone staging matched the November 25 English and
  Indonesian manifests, with scratch paths normalized. All 28 paired Windows checkpoint
  scenarios passed across replays. The changed-producer case verified the regenerated access
  APK against the pinned bytes while reusing the saved snapshot. The fake-ADB workflow matched
  Python on Install, Remove, Stop, and continuation after Close.
- The six-step standalone PC replay matched the Python reports, logs, state and game hashes
  on copies of packages 0 and 10. The Android ARM64 debug and test APKs built. All 89 native
  libraries passed 16 KiB ELF checks and the APK passed ZIP alignment. Verification logs and
  manifests are in `build/rust-closeout-verification/`.
- On the Redmi Note 9 Pro, the Android native host passed the live Root cycle. English and
  Indonesian reached their translated login screens, the switch completed through a USB disconnect,
  and Remove restored all 804 package hashes to baseline. The installed game APK kept its original
  hash. The user also checked the lobby manually. Full Flutter release acceptance remains open.

#### Cutover ticket 01 progress

Moved from the Flutter cutover's first ticket on 2026-12-02, when the tickets were re-sliced. The completed cutover is recorded in [Flutter cutover](../docs/features/flutter-cutover.md).

The complete Rust PC catalog build is wired into the opt-in PC workflow. It matched 483 files per language and warm cache reuse using the restored game as a read-only source.

Registry and launcher discovery and the Toolhelp process guard are implemented in the Rust Windows host. The application fixture verified both paths with the equivalent Python callbacks disabled.

The Rust PC job owns saved state, observed-file verification and interrupted-run recovery. The standalone executable passed the six-step Check, English Install, Indonesian Switch and Restore fixture on copies of packages 0 and 10. Reports, logs, state bytes and game-file hashes matched the reference.

Android checkpoint input auditing, receipt publication, inspection, completed-output copy, attempt reset and kept-delta publication run in Rust. The combined native switches run fresh Translate and Remove checkpoints in Rust, including the update guard, kept-delta rebuild, mixed-package cache, scratch staging, pending delta and elapsed time. The existing app supplies local time for delta metadata and receives mixed-package counters. The real-staging desktop fixture matched English, Indonesian switch and Remove with Python staging disabled.

Rust measures the reusable checkpoint identity from verified files and the coordinator's evidence. The 16 identity cases matched Python, including changed snapshots, changed engines and invalid kept records.

Rust also measures the Android Re-download plan, reads its kept evidence and publishes the completion marker. Eleven private fixtures matched Python. Kotlin still owns approval, deletion and recovery.

The Android preparation bridge can use Rust for the normal and access APKs and v2 signing. The Java signer owns RSA. All 14 desktop cases matched the Python bridge, including signing failures. The actual Java callback still needs a phone run.

Rust checks both Android catalogs and the five codecs at startup. The core entry point needs only the two catalog files. Desktop parity passed with the Python diagnostic and catalog helpers disabled. The current bridge still verifies imports for the hybrid application's fallback paths.

The Kotlin coordinator can now call startup directly through JNI. A plain JVM produced the same report as the native bridge and checked Unicode paths, catalog errors and immutability. The opt-in coordinator and APK preparation use Rust preflight directly. APK preparation also rewrites and signs both APK roles in Rust through the existing Java signer. The private ARM64 probe matched Python's entries and stable signer and verified cleanup after a signing failure.

The opt-in coordinator also streams the snapshot into Rust through JNI and calls Rust for its receipt and owned-attempt reset. Desktop parity covered the extracted files, manifest, stream digest, receipt, unsafe reset refusals and provider I/O errors. The coordinator still owns the Android pipe, live verification and journal. The private ARM64 startup and snapshot probes passed.

The coordinator now inspects saved builds, copies completed output, computes Translate and Remove finalization plans, and counts results through direct Rust calls. The JVM matched the Python bridge on copied bytes and receipts, plans, results and refusals. Direct Rust also measures checkpoint identity and both storage budgets using the coordinator's live evidence. The JVM matched the identities and budgets. Fresh Translate and Remove use the direct checkpoint call with a platform clock and diagnostics callback.

The private ARM64 staging probe matched the desktop Python hashes and reopened the receipts for English, an Indonesian switch and Remove with Python stopped. The private ARM64 Re-download probe matched the reference review and kept marker for a combined Watchdog and texture failure. Fresh Translate and Remove also promoted or cleared the legacy delta through Rust. Live game apply and recovery remain separate gates.

The [runtime call inventory](research/wxq-patch-runtime.md) identifies the shipped installer callers. The Rust PC path covers their transaction, launcher-file checks, discovery and QtsVFS staging. The older runtime commands stay in the reference bundle.

Windows phone hosts can call `hokace_core::patcher_core::run_process` directly. The current Python UI uses the same entry point. The Android native host calls Rust for the engine and APK role diagnostics. See the [host contract and replay evidence](#standalone-host-work-2026-12-02).

### Android removal and repository checks

- `HOK_ENGINE_PREFLIGHT=native` runs the Android startup checks for LZ4, Oodle stored, Zstandard decode, ASTC and BC7 in Rust. The direct entry point needs only the English and Indonesian catalog files. `android_engine_preflight_smoke.py <hok_codecs.pyd>` matched both catalog counts and 398 textures against Python, confirmed read-only operation and verified six refusals. The current host still checks the Python fallback imports. `EngineProbeTest` runs both paths on a complete-codec phone build.
- The existing Kotlin coordinator can call Rust startup before Python starts with `-PnativeEngineHost=true`. Build the ARM64 library using `android/native/build_rust_host.py` and the [Android build instructions](../android/README.md). The opt-in coordinator and APK preparation use Rust preflight directly. `android_host_smoke.py <hok_codecs.pyd> <dll-dir> --jdk <JDK>` matched the native Python bridge in a plain JVM, including a Unicode catalog path and both catalog refusals. `EngineProbeTest` also compares the JNI and native bridge reports when the library is packaged.
- The same switch uses JNI for snapshot extraction, attempt creation, receipt publication and inspection, and reset of owned snapshot or staged attempts. Kotlin owns the pipe endpoints, compares both stream hashes and sizes, checks the live files through the provider and records the rename. The desktop JNI harness matched the Python stream result, extracted tree, manifest and receipt. It passed budget rejection, Java provider failure, wrong owner, damaged receipt and idempotent reset. `SnapshotProbeTest` passed private archive extraction through this entry point on ARM64 Android 15.
- The opt-in coordinator also calls Rust directly to stage fresh Translate and Remove builds, inspect a saved build, adopt completed output under the current run, count its summary and compute its finalization plan. The JVM harness matched Python's inspection report, copied output and receipt bytes, both Translate and Remove plans, and counts. It checks that the copy can be inspected under its own owner and that a wrong owner or changed staged file is refused. Kotlin supplies local time for the fresh build, audits the live state before reuse and owns finalization writes.
- The same host measures checkpoint identity and estimates storage before staging. The JVM matched the reference's Translate and Remove identities, both language estimates and the nonzero Remove copy budget. It checked no-producer fallback, changed source and engine evidence, a damaged delta and unfinished downloads. The storage estimate left the input files unchanged. Kotlin supplies the live evidence and makes the actual disk-space check.
- Direct JNI staged fresh English, an Indonesian switch and Remove on the desktop JVM and in `NativeCheckpointProbeTest` on ARM64 Android 15. The phone matched the reference file hashes, reopened each receipt and kept Python stopped. The private fixture comes from `android_host_smoke.py --device-fixture <new-dir>`. The probe does not apply a patch to the game.
- `HOK_APK_PREPARATION=native` uses Rust to prepare the normal and access APKs, publish signed files and remove partial output. The Android app supplies its existing Java stable-key signer. `android_apk_preparation_smoke.py <hok_codecs.pyd> --apk <normal.apk> --apksigner <apksigner>` matched Python in 14 cases, including byte-identical reuse and signing, label failure, and cleanup after an access signing failure. Both roles passed Android SDK signature verification. With `-PnativeEngineHost=true`, APK preparation calls Rust directly with the same Java signer. `SigningProbeTest#testDirectRustApkPreparation` passed on ARM64 using the Python fixture from `--device-fixture`. Both roles matched their reference entries and the Android SDK verified the stable signer. A failure on the second signing call returned the original Java exception and removed all output. Python stayed stopped.
- `HOK_BUILD_CHECKPOINT=native` also measures the identity used to decide whether a previous build may be reused. Rust verifies the snapshot against independently measured game files, checks the producer against the engine tree and reads the normal APK and kept delta identities. Kotlin still supplies readiness, installed APK evidence and producer evidence. The 16 identity measurements in `android_checkpoint_smoke.py` matched Python, including the non-reusable result for an absent producer and the damaged-delta error cause.
- `HOK_REDOWNLOAD=native` runs exact Re-download planning, retained evidence and post-completion marker publication in Rust. It measures both catalogs' texture targets against the verified snapshot and checks recoverable packages in disposable copies. `android_redownload_smoke.py <hok_codecs.pyd>` matched 11 cases against Python, including a mixed refusal, a combined Watchdog and texture failure, a successful private delta rebuild, a stale relocation marker and a failure that publishes no deletion scope. It compares the review, staged hash and summary files, and kept marker while verifying the snapshot stays unchanged. With `-PnativeEngineHost=true`, JNI uses the same Rust decision cache for Re-download, Translate and Remove. The JVM matched all 11 Re-download cases through JNI. On ARM64, the private combined Watchdog and texture case matched Python's review and kept marker, and the three staging cases promoted or cleared their legacy kept deltas with Python stopped. Kotlin owns approval, deletion and rollback. Live game apply and recovery remain separate gates.
- `HOK_REMOVAL=native` uses Rust for Android removal staging and checks unfinished downloads, Re-download claims and Watchdog failures before restoring anything. With `HOK_MIXED=native`, native translation and removal use the same decision cache directly, confirm the mixed verdict and compute the restored file hashes in Rust. The host supplies the clock and records metrics. The 23 removal and 14 translation cases matched Python with the mixed restore callback disabled. The modified November 25 package 10 also matched with native translation and the Python mixed decision selected.
- `HOK_BUILD_CHECKPOINT=native` uses Rust to audit pinned build inputs, verify and publish the checkpoint, produce the finalization plan and inspect or copy completed attempts. `android_checkpoint_smoke.py` matched all 18 cases with the Python audit, manifest and reuse helpers disabled on the Rust path. Both Translate and Remove copied byte-identical receipts under the new owner without staging or altering the source. Wrong owners, changed build inputs, changed readiness, damaged source and changed output refused. Rust verifies the copied bytes against the old receipt before publishing and refuses a changed old receipt. The finalization probe checks exact JSON, changed payload refusal, invalid claim size and suppression of claims from copied output.
- With `HOK_MIXED=native` and the relevant native staging switch (`HOK_SCRATCH` or `HOK_REMOVAL`), Rust also handles fresh checkpoint staging, pristine verification, unreachable-slot evidence and elapsed time. The existing app supplies local time for delta metadata and receives mixed-package counters. The independent switches still allow the reference stager for replay. The same smoke harness matched English, Indonesian switch and Remove using the real stagers on a private fixture, with Python staging helpers disabled on the Rust path. It compared payload bytes, delta bytes, staged hashes, plans and summaries with attempt IDs normalized, and verified each receipt including its own timing record.
- The same switch uses Rust for snapshot attempt creation, receipt publication, owned attempt reset and kept-delta publication after device verification. All 11 reset and snapshot attempt cases passed in both modes. Reset preserves snapshot links' targets and any receipt, including a damaged receipt, and refuses unreadable attempt trees. Kept-delta publication validates the Re-download claim before changing kept files and rechecks the marker before removing it. The probe covers a changed marker, a copied result, a changed payload, a matching marker and Remove deleting the old delta. ARM64 cross-check passed.
- `HOK_SCRATCH=native` uses Rust for session ownership, the shared update guard, kept-delta rebuild, overlay links and verified-input control, scratch staging, staged hashes and pending delta finalization. `android_scratch_smoke.py <extension>` matched nine cases with Python staging disabled on the native path. `android_translation_smoke.py <extension> --real-pristine <builtin>` matched 14 cases, including first English, an Indonesian switch that carries a rebuilt index into the output, an accepted mixed replacement, a stale delta and mixed asset restore using the November 25 package 10 fixture. It compares summary, staged files, hashes, control, logs and pending delta bytes, verifies snapshot and kept-file hashes, and checks update and translated-text refusals. The bridge supplies engine preflight and the clock. The Rust relocation error preserves the path, key and offset for the bridge's Re-download evidence handler. The translation ARM64 wheels passed 16 KiB alignment in `build/android-native-translation/wheels/`.
- `android_mixed_cache_smoke.py <extension>` matched 23 desktop cases with Python measurement and cache operations disabled on the Rust path. The Rust cache is shared across plans and builds, holds four verified snapshots, and remeasures the engine, snapshot manifest and kept records before reusing a decision. It recomputes after changes, eviction or worker restart and leaves decisions without complete evidence uncached. A build recreates copies after a successful Re-download planning decision. Relocation failure markers use the same evidence format and passed the 15 `check_unreachable_redownload.py` cases in both modes. The Rust walker treats an unreadable engine subtree as incomplete evidence.
- The ARM64 wheels with direct mixed restore and checkpoint finalization passed 16 KiB ELF alignment. The build report is `build/android-native-direct-mixed/wheels/rust-build-report.json`. This build has desktop replay and wheel packaging evidence. Its phone cycle remains pending.
- On 2026-11-30 the rebuilt ARM64 wheel passed alignment and Gradle assembled the debug and instrumented-test APKs. The JVM tests passed. Both APKs passed ZIP alignment, and the debug APK contains the exact rebuilt `hok_codecs` binary. Rust and Python ELF reports matched for all 88 libraries. This APK has desktop and packaging evidence. Phone verification is pending.
- `tools/research/verify_rust_checks.py` compares the Rust binaries with Python for repository references, the staging contract, UI strings and B-tree splits. Fourteen comparisons matched. On the November 25 pristine dump, both B-tree checkers reported the existing `3 bound 4` failure on `21/21_0.db`.
- `tools/research/verify_rust_language_payloads.py` checks the Rust `make_language_payloads` binary. Both Indonesian payloads matched the shipped bytes and matched Python again with a modified preview. The verifier covers changed and missing payloads and refuses an output directory inside a catalog.
- The Rust `apply_catalog_fixes` binary requires `--resources`. Its verifier matched Python on five checks using disposable catalogs, including both language edits, the no-write second pass, and refusal when an upstream rewrite key disappeared.
- Rust `bc7_corpus replay --work <dir> --final` matched 20,057 saved records, including the winning blocks and search counts. The parity harness passed 16 cases. `synthetic` matched all 2,013 records and `replay --timing` reports the median of three runs.
- `rust/harness/bc7_native_reference.py --work <new-directory>` records the Python smoke fixture plus the reference inputs from `check_bc7_native.py`. `bc7_corpus check-native --work <directory>` matched all 414 blocks in five modes and the final search, covered four unsupported mode/index pairs and refused a missing corpus. The Python reference checker separately passed its extension fallback and invalid-length cases. Rust's encoder takes fixed 64-byte arrays.
- On a disposable PC copy, `capture --game <copy> --work <dir>` matched Python byte for byte on 9,070 English and 9,021 Indonesian records. The native encoder records its initial winner as `initial` in the metadata. Both captures passed `replay --final`. `time-build --game <copy> --work <dir> --runs 2` matched the payloads, decompressed catalogs and stage reports for 465 files per language on each cold build. It also confirmed one warm cache hit per language. Both commands refuse reused work subfolders and work inside the game copy.
- Rust `check_android_native <apk> --report <path>` matches Python's report bytes for the rebuilt debug APK's 88 ELF libraries, including the libraries in Chaquopy archives. `android_alignment_parity.py` also matches an aligned fixture, a misaligned fixture and a corrupt ELF refusal. The APK behavior replay still matches all 167 calls after sharing the ZIP reader with the checker.
- `check_watchdog_history_parity.py` matched the Rust and Python watchdog history tools on decoder edge cases and seven synthetic checker scenarios. The default check passed one assertion and skipped four because the historic fixtures were absent.
- `research_checks check_mobile_snapshot` exercises the same eight scenarios as `check_mobile_snapshot.py`. It creates disposable TARs, verifies normal and streamed extraction with an OS pipe, checks the full archive identity and confirms refused inputs leave no partial snapshot.
- `compare_continuation_controls capture` records input and staged hashes, the normalized summary and the pristine delta. `compare` checks two saved reports. `rust/harness/continuation_controls_parity.py <binary> --work-parent build` checks byte-identical capture, including a retained asset body, and 14 compare and refusal cases. On Windows the Rust capture refuses all child reparse points.
- `research_checks check_run_artifacts` checks the shared receipt vector, both prior-receipt states at all five publication boundaries, file mutations, link refusals and tracked source paths. Both checkers passed on Windows with hard links and symlinks enabled. The source and frozen Python producer probes stay in the reference checker.
- `check_lineup_cycle --game <dump> --prime <prime-layer>` verifies lineup field order, text, sealing, retained nicknames and that a second pass makes no changes. `rust/harness/lineup_cycle_parity.py <binary> --game <dump> --apk <apk> --work-parent build` matched twelve real layer and language checks. Both checkers report four remaining Chinese strings in November 25 override bin `C0C56FEFDCA0EA5D` in both languages. The disposable cycle control passed when the summary named the changed asset and failed when the summary omitted it.
- `check_pristine_delta` covers the reference's 17 synthetic checks. For real data pass `--game <pristine-dump> --apk <apk> --work <scratch>` from the repo root. Rust and Python produced byte-identical `pristine-delta-check.json` reports on the November 25 clean dump and normal APK. Both languages rebuilt 10 of 14 files, with four already pristine and exact pristine file hashes. Both switches and the English reinstall matched clean-stage bytes. The changed and missing file checks and both builds over an English layer refused as expected. The report is the only retained output of the Rust check.
- `hokace-qtsvfs --example check_pc_install` runs both PC language orders using the standalone Rust job. Pass `--game <pristine-source> --work <new-directory>` from the repo root. The checker copies the source into that directory and retains the copy for inspection. Rust and Python passed both orders on disposable copies of packages 0 and 10. Rust observed the same engine call order, verified empty replacements, preserved the launcher list and listed sizes, and restored all four package files to their starting hashes.
- `check_android_platform --adb <adb.exe> --serial <serial> --output <new-directory>` checks the two development APKs and the codec instrumentation. `--install` explicitly opts into development APK installation after both package identities and ELF alignment pass. `android_platform_parity.py <check_android_platform.exe> <aapt2.exe>` matched Python reports (excluding elapsed time) and inventory and log bytes across eight fake-ADB cases using the built APKs with 89 libraries. Malformed ELF input is logged using the Rust error message.
- `check_android_process_death --adb <adb.exe> --serial <serial> --output <new-directory>` arms the disposable development fixture and verifies file rollback after the patcher process stops. `--recover-case <uuid>` resumes a retained case. `rust/harness/android_process_death_parity.py <check_android_process_death.exe>` matched ten fake-ADB cases, including fresh and resumed recovery, idle guards, invalid receipts and fixture integrity failures. Rust restricts the APK path to shell-safe characters and disallows traversal segments. It cleans up only the local ADB child if the arm fails. The two guards have separate tests. The physical-device run is unverified.
- `check_windows_remove --pristine <builtin-dir> --staged <build-output> --work <empty-directory>` runs Install and Remove on a local stand-in for the phone. Repeat `--staged` to check both languages. Rust matched Python on November 25 packages 1 and 10 in English and Indonesian. Each Install changed four files that matched the staged hashes. Each Remove restored those four files to their pristine hashes and retired the delta. The Rust check exercises the payload, reconstruction, journal and finalization code through a local file transport instead of the ADB process. It clears successful scratch cases.
- `cargo test --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin check_windows_remove` checks an English → Indonesian → English switch, Remove, reinstall, and replacing the delta after a newer download. It checks the restored bytes, the unstaged texture, both delta files and refusal to Remove without a record. Core tests cover retained-session bootstrap, its refusal, 400-file pull batches and an ADB failure after a complete archive arrives. The independently run Python repatch suite passed all 15 cases.
- `rust/harness/windows_file_transaction_parity.py <check_windows_file_transaction.exe>` runs 21 transaction cases through the shared fake device. Rust supplies the run journal, ShellTransport, delta, file application and rollback. The lost final receipt uses equivalent saved files to exercise native resume. The separate `changed_pull_pins_watchdog_and_previous_translation` Rust unit test verifies the changed-only pull without a full-device archive. Neither check touches a phone or game installation.
- `rust/harness/windows_signing_parity.py <check_windows_signing.exe>` matched all 18 Python signing and APK preparation scenarios using the same offline APK fixtures. It compares consent, rewrite, install and uninstall counts, preparation state, and the exact APK identities including full-file hashes.
- `rust/harness/check_bridge_continuation_parity.py <check_bridge_continuation.exe>` checks offline Android continuation. Both implementations passed 27 synthetic scenarios. Fifteen compared outputs or case variants. The Python suite also checks exact file-open counts in two cases.
- `rust/harness/check_graphics_parity.py --bin <check_graphics.exe> --game <clean-game> --table` matched all 111 checks on the November 25 pristine dump, including the per-texture report for its 314 catalog textures. Both implementations recorded 9,168 Career and 23,264 title encodes on the first pass and zero on reruns. The comparison ignores elapsed time. The Python reference used its native BC7 encoder.
- `rust/harness/check_unreachable_redownload_parity.py <check_unreachable_redownload.exe> --scratch build` matched all 15 Python scenarios. It compares the plan, the refusal, review and saved hashes while checking that the source snapshots remain unchanged. The fixture uses an unreachable B-tree slot and synthetic retained data.
- `check_append --game <dump> --apk <apk> [--package <id>]` runs both append passes over a disposable stage and reads back every existing asset. Rust and Python matched on November 25 package 21 (one append and 9,484 existing assets unchanged). `rust/harness/append_check_parity.py <rebuild_replay-binary> --work-parent build` checks nine synthetic calls through actual package indexes and shards.

### Mobile staging and Windows workflow

- The Rust `build_mobile_patch` binary runs the standalone one-package staging pass using the stock slot map. It accepts the original `--runtime` argument for CLI compatibility. On a synthetic package, `rust/harness/one_package_smoke.py` matched stdout, both JSON reports and all staged package bytes with both full and fit-only staging. Both modes also matched Python's capacity refusal on the November 25 package 1 copy.
- The fake-ADB Windows smoke matched Python on five startup guards, Install, Remove, Stop, and Close followed by recovery. Install used package 1 from the November 25 dump. The fixture checks the APK role sequence, shard bytes, Watchdog state, completion receipt, and retained delta.
- `windows_control_smoke.py` verified durable Stop and Close while the worker was stalled, with matching Remove, Stop and Close/resume outcomes. The completion-boundary probe verified that Stop before the final drain records `stopped_consistent` and Stop after it returns false and leaves `verified_complete`. All 23 Python control tests passed.
- The Android debug and test APKs built with the fresh ARM64 wheel for removal and checkpoint orchestration. The debug APK contains the exact wheel binary, all 88 ELF libraries passed the 16 KiB alignment check, and APK ZIP alignment passed. The snapshot, delta restore and removal checkpoint fixture matched Python and Rust on desktop and passed on the Redmi Note 9 Pro on 2026-11-29. The Android run used disposable data and left the game untouched. The live game cycle remains pending.
- Rust `atlas_sprites table` matched three JSON files and renders. The `restore` verifier matched ten crops by pixel and confirmed `--check` reports stale and extra files. Both tested layouts produced the same Career overwrite counts. `labels --check` matched all 40 shipped PNGs and a damaged-art fixture. `layout` uses the dimensions stored in `rust/hokace/core/data/title_sizes.json` per ADR-028. JSON matched byte for byte for 32 titles and 33 card boxes on the November 25 pristine dump. Both tools agreed the generated fixture was current and the shipped layout differed from that dump.
- `atlas_sprites labels --out <dir>` writes 34 drafts outside the approved art tree. Both Career labels match Python pixel for pixel. The 32 title drafts use unhinted outlines. They match the reference dimensions and differ by at most one pixel in visible bounds. The parity harness's `--case drafts` checks the output, the silhouette overlap and refusal to write inside approved art.

### PC workflow

- `HOK_PC_WORKFLOW=native` calls the Rust PC job for Check, Install, language switch and Restore. Rust owns saved state, receipts and observed-file verification. The app entry point with Python workflow callbacks disabled and the standalone `pc_engine job` executable matched the reference reports, logs, saved state bytes and game hashes in six steps on disposable copies of packages 0 and 10. The launcher file list stayed byte-identical, and Restore returned the copy to its initial hashes. To repeat, pass the extension, source installation and `pc_engine.exe` to `rust/harness/pc_workflow_smoke.py --jobs`. The 16 mocked workflow cases still match. The earlier opt-in path passed the live English cycle on 2026-11-30.
- The opt-in transaction engine now loads and edits the catalog, scans package data, expands resource tokens, finds receipts, checks pending recovery and stages through QtsVFS in Rust. It repeats the app's broader process check at the mutation boundary. Explicit recovery uses the same mutation lock as Install and Restore. The recovery fixture matched the reference receipt bytes and restored file with Python runtime callbacks disabled. The standalone scanner reports read errors in cases where the older bridge could retry through the reference scanner.
- `pc_workflow_smoke.py <extension> <game>` compared English and Indonesian Check on data `1.12.0.3` with the Python runtime callbacks disabled. The reports matched apart from elapsed time. The standalone `hokace-qtsvfs` example `pc_engine stage <game> <catalog> <work> <supplement>` ran without Python on a copy of packages 0 and 10 and the installed DLLs. The old scan bridge matched its report, 23 replacement files and both staged package files by SHA-256. The copy's source hashes stayed unchanged. The sandbox denied direct staging in the live installation's DLL directory.
- The Windows host reads registry installation records and launcher configs in Rust and uses WinSafe's Toolhelp snapshot for the process guard. The same smoke harness compared discovery order, remembered-folder priority, exclusion of account files and discovery beside a malformed config. Both guards detected a disposable `WxQNativeGuardProbe.exe` process. The native check disabled Python registry enumeration and the ctypes process snapshot.
- The per-install catalog uses Rust for stage publication, cache identity, stamps and redraw hashes. The fixtures matched Python payloads, decompressed JSON, reuse decisions and timestamps. Rust's gzip byte stream differs. Failed publication retains the previous stage.
- Rust rendering for regioned atlases and label textures matched 40 asset hashes per language on the PC scratch copy, plus the exact payloads, catalog, inputs, refusals and logs.
- The Rust Lua and config bindings use the existing catalog translations after the load hooks. On the same scratch copy, 41 inputs and 41 entries matched per language, including payload bytes, hashes, source packages and logs.
- The opt-in PC workflow builds and publishes the per-install catalog entirely in Rust. `rust/harness/pc_catalog_text_smoke.py <extension> <game> --full` matched 483 staged files per language, including the decompressed catalog bytes, the stage record and every payload. The restored PC game was read-only. With every config cycle candidate enabled in the fixture, 81 English and 82 Indonesian patched assets matched. Logs and warm cache reuse also matched. The reader checks matched package selection, missing and malformed indexes, extraction failures, log callback failures and stamp refresh. The Rust build treats cache records it cannot validate as stale.
- With `HOK_PC_WORKFLOW=native`, the PC transaction uses the Rust official stager. Its package metadata comes from the installed QtsVFS DLL and it verifies replacements through that DLL before writing the stage manifest. `pc_staging_parity.py` matched three package 30 cases, including a 32-chunk asset and a slot donation. The missing-export refusal restored the working directory. The mobile synthetic path still matches.
- The native transaction calls the Rust package hash query and internal index update directly. It places the DLL's isolated package copies on the selected work drive. The 42-step PC replay matched. The three package 30 fixtures also match the Python metadata reports and staged index bytes with the Python callbacks disabled. The retry after the C: space failure passed for both languages with scratch on D:. The read-only PC selftest staged seven packages and reported 506 tables per language in `build/pc-pre-cutover/pc_selftest.json`. Counts, skipped atlases and package results matched both saved successful selftests.

## PC cycle result

The offline staging selftest passed for both languages. The full offline PC cycle ended with `OK`
using `HOK_PC_WORKFLOW=native` on the disposable game copy. Both language orders passed, repeated
installs preserved package hashes, both restores returned the package files to their original hashes,
and the launcher list stayed unchanged. The log is `build/pc-pre-cutover-install-cycle-retry.log`.
After the launcher updated the game to `1.12.0.3`, both languages passed staging on a fresh
copy. The English-to-Indonesian Install, Switch and Restore cycle ended with `OK` and matched the
original package hashes after Restore. The log is `build/pc-live-preflight-1.12.0.3/cycle.log`.
The [live PC cycle](../docs/runbooks/pc-cycle.md) uses launcher `26111.0.4.30004` and English for its
first test on `1.12.0.3`. The install reported Installed, and the user confirmed on 2026-11-30 that
the launcher opened normally, the lobby was in English, and the card, Career and match checks were
fine. Post-launch Check reported Installed English. Restore matched all 598 original package
hashes and preserved the launcher list and all 1,256 listed file sizes. The final Check reported
Not installed. The user reopened the launcher after Restore and confirmed it reached Start without
a repair prompt. The live English cycle passed. The live job results are in
`build/pc-live-1.12.0.3/`.

## Remaining non-Rust consolidation (2026-12-19)

ADR-029 keeps Flutter as the single UI for Windows and Android and finishes the remaining Rust
consolidation instead of a pure-Rust UI. A file-level inventory (Gemini Web recon plus local
verification) found no runtime-critical unported logic: translation, codecs, patch/recovery,
PC/USB hosts, and wireless pairing already run in `rust/hokace/`. The only duplicated runtime logic
left in the Flutter Android plugin was the Kotlin wireless ADB client, and `WorkerStatus.kt` was dead
(already ported to `hokace-core::android_host::worker_status`; no main-source callers).

Done:

- `hokace-adb` gained `open_shell_owned` / `OwnedShell` / `ShellCloser` (polled read timeout, closer
  wakes a blocked read) and shared message framing via `AdbMessage::header_payload_length`.
- `hokace-adb-jni` now exports `nativePair`, `nativeKeyExists`, `nativeAnswersStls`, `nativeOpenShell`,
  `nativeReadShell`, and `nativeCloseShell`; shell handles stream through a thread-safe table and map
  `AdbClientError::NotPaired` to `not_paired: ...`.
- Flutter Android plugin: `AdbShellRust.kt` pumps the Rust shell into the original `InputStream`
  contract with the same end reasons (`shell exited`, `closed by the patcher`,
  `connection lost (...)`); `WirelessWorkerStarter` and `AdbMdns.answersStls` use Rust; deleted
  `AdbClient.kt`, `AdbKey.kt`, `AdbProtocol.kt`, `WorkerStatus.kt`, the Conscrypt dependency, and the
  obsolete Kotlin tests. Kotlin keeps mDNS NSD discovery, worker binding, notifications,
  Shizuku/Root platforms, and package installer glue.
- `tools/ci/build_flutter_android.ps1` now runs the Rust `check_android_native` binary and a
  PowerShell/.NET ZIP audit; only `rust/generators/flutter_ui.py --check` remains Python in the
  Flutter release scripts.

Verification:

- `cargo test --manifest-path rust/hokace/Cargo.toml -p hokace-adb -p hokace-adb-jni`: 20 + 5 passed,
  0 failed (1 doc-test passed); `cargo clippy` clean; NDK `aarch64-linux-android` release build of
  `hokace-bridge` + `hokace-adb-jni` succeeded and the `.so` exports all six JNI symbols.
- `flutter/android/gradlew.bat -p flutter/android --no-daemon :hokace_android:testDebugUnitTest`:
  `BUILD SUCCESSFUL`.
- `build_flutter_android.ps1`: passed with 665 APK entries, 4 native libraries all 16 KiB aligned,
  ZIP alignment passed, 0 Python/Chaquopy entries; APK SHA-256
  `e516f287f3ae923d1d57eb1267c7912f29bf9f8156d004b119ec5baaa4b5f7be` (debug-signed). R8 mapping and
  `classes.dex` keep all six native names and contain no Kotlin ADB client, `WorkerStatus`, or
  Conscrypt references.
- `check_references.py` and `check_staging_contract.py` pass. Evidence:
  `docs/evidence/2026-12-19-rust-adb-shell.md`.

Still owed: a live on-device wireless run (discovery, connect, shell start, worker loss/refusal) on a
paired phone. No phone was attached for this pass. Legacy `android/` and `tools/` stay untouched.
