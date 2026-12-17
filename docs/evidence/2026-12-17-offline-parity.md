# 2026-12-17 — Ticket 12 offline parity of the Flutter builds

Branch: `feat/flutter-cutover` (`a4b98fd` at start; Ticket 12 Slice 1 committed as `7ca9e16`, bridge codegen comment sync as `ee2a40f`). Ticket: [12-offline-parity](../../.scratch/flutter-cutover/issues/12-offline-parity.md).

## Toolchain and inputs

| Item | Value |
|---|---|
| Rust | `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `cargo 1.99.1 (5f94df478 2026-08-27)` |
| Flutter / Dart | Flutter 3.50.1 (revision `ae9b586f34`), Dart 3.14.0 |
| Python | 3.12.10 (`.venv\Scripts\python.exe`) |
| Android SDK | NDK `28.2.13676358`; build-tools `34.0.0`, `35.0.0`, `35.0.1`, `36.0.0` |
| Bridge codegen | `flutter_rust_bridge_codegen 2.13.0` (pinned 2.13.0 in Cargo.toml and pubspec.yaml) |
| MSVC | `14.51.36231` (Visual Studio 18 Community) |
| Repository `VERSION` | `2.1.4.2` |
| Installed PC edition | `D:\WXQ`, `state.json` version `2.1.3.2`, language `en` (already patched; receipt originals restored packages 0/10) |
| Windows release zip | `artifacts/hok-ace-patch-windows-x64.zip` SHA-256 `b8bee0d8c257ab97ddd215300af2b46b2828e07317dd640f41286f80a5fb910a` |
| Android release APK | `artifacts/hok-ace-patch.apk` (debug-signed; `ANDROID_RELEASE_KEYSTORE` unset) SHA-256 `ec328fbb8892ebd2970626257df659ba874ddad5c22837df97153891cbdd632c` |
| Android dumps | `artifacts/dump-2.0.2.4/installed.apk` and `artifacts/dump-2.1.0.1/installed.apk` (identical, SHA-256 `ca34e87561a4de19ea4028e9bd5c255458102004a3da89356f8dc0e71c3fac25`); `artifacts/HOK-ACE-S2-2.0.1-update.apk` SHA-256 `8822bea3fec323818b0907949498d21b3813ba29d5d075f890bcfd49bfcaf620` |
| App-case baseline inputs | **missing**: `D:\HOK ACE Patcher Data\update-20261125\clean-game` and `...\normal.apk` (game data 1.12.0.1) are not present anywhere on `C:`, `D:` or `G:` |

All Gradle/Flutter runs used `TEMP`/`TMP=D:\tmp\gradle-temp` and `GRADLE_USER_HOME=D:\tmp\gradle-home` because `C:` has about 2 GB free. The unpacked release used by the harnesses is `D:\tmp\hokace-win-release\HOK ACE Language Patcher` (extracted from the zip above).

## Slice 1 — release packaging, CLI and release-build seams

| Command | Exit | Result |
|---|---|---|
| `cargo test --manifest-path rust\hokace\Cargo.toml -p hokace-cli` | 0 | 4 passed, 0 failed (`--build-patch` parsing, supplement resolution, smoketest JSON) |
| `cargo clippy --manifest-path rust\hokace\Cargo.toml -p hokace-cli --tests` | 0 | 1 pre-existing `redundant_closure` warning at `cli/src/main.rs:286`; no new warnings |
| `flutter test` (in `flutter\`) | 0 | 34 passed, 3 opt-in skipped |
| `flutter analyze --no-fatal-infos` (in `flutter\`) | 0 | 11 pre-existing SDK `deprecated_member_use` info diagnostics |
| `.venv\Scripts\python.exe -m py_compile` on the 4 harness scripts; `--help` | 0 | syntax ok; `--release-dir` present in all 3 Flutter harnesses |
| `.\tools\ci\build_flutter_windows.ps1` | 0 | release built; staged VC++ DLLs; temp-CWD `--smoketest` passed `catalogs` and `catalog supplement`; zip verified 680 entries with all required resources/notices and 0 forbidden/Python entries |
| Extracted `hokace-cli.exe --build-patch` with missing args | 2 | clear `build-patch argument error: missing required option ...` (no-args and missing `--output` both exit 2) |

The Windows package stages `VERSION`, `resources/{adb,catalog,catalog_id,sprites,catalog_supplement}`, `resources/key/{cert.der,key.pk8}` and `notices/` (GPL-3.0, Oodle, rustbcx), excludes `resources/runtime`, `resources/qtsvfs` and `hok-ace-english.jks`, and verifies the zip with .NET `System.IO.Compression.ZipFile` only (no Python).

## Slice 2 — baselines, PC cycle and phone parity

### App-case pipeline baselines — FAIL (blocked on missing inputs)

`rust/app-cases/pipeline/{en,id}.json` are tied to game data 1.12.0.1 revision 0 from `D:\HOK ACE Patcher Data\update-20261125` (`clean-game` + `normal.apk`). Both paths are absent from this host; searches on `C:`, `D:` and `G:` found no `update-20261125`, `clean-game` or `normal.apk`. `D:\WXQ` is the newer PC edition (`2.1.3.2`), and the two `artifacts/dump-*/installed.apk` files are identical 2.x APKs with no matching clean-game dump, so none can match the 1.12.0.1 baselines. Per the Slice 2 plan the cross-version substitute was not run against the baselines (it would fail with no parity signal). Commands to run once the inputs are restored:

```powershell
.venv\Scripts\python.exe rust\harness\pipeline_case.py run --lang en `
  --game "D:\HOK ACE Patcher Data\update-20261125\clean-game" `
  --apk "D:\HOK ACE Patcher Data\update-20261125\normal.apk" `
  --work D:\tmp\pipeline-work-en --out D:\tmp\pipeline-out-en `
  --manifest D:\tmp\pipeline-en-release.json `
  --command "D:\tmp\hokace-win-release\HOK ACE Language Patcher\hokace-cli.exe" --build-patch
.venv\Scripts\python.exe rust\harness\pipeline_case.py compare `
  rust\app-cases\pipeline\en.json D:\tmp\pipeline-en-release.json

.venv\Scripts\python.exe rust\harness\pipeline_case.py run --lang id `
  --game "D:\HOK ACE Patcher Data\update-20261125\clean-game" `
  --apk "D:\HOK ACE Patcher Data\update-20261125\normal.apk" `
  --work D:\tmp\pipeline-work-id --out D:\tmp\pipeline-out-id `
  --manifest D:\tmp\pipeline-id-release.json `
  --command "D:\tmp\hokace-win-release\HOK ACE Language Patcher\hokace-cli.exe" --build-patch
.venv\Scripts\python.exe rust\harness\pipeline_case.py compare `
  rust\app-cases\pipeline\id.json D:\tmp\pipeline-id-release.json
```

Note: `resources/catalog_supplement` gained entries after the 2026-11-25 baseline (2.0.1.2 through 2.1.0.1), so a restored dump should be compared with Python and with the release binary to distinguish baseline drift from Rust/Python divergence.

### Android APK engine assets vs `resources/` — PASS

A Python 3.12 `zipfile`/`hashlib` check opened `artifacts/hok-ace-patch.apk`, asserted `assets/engine/manifest.json` schema 1 and `producer_scope == "installed-apks-and-verified-engine"`, and compared all payloads under `assets/engine/` (each renamed `.payload` by `flutter/android/app/build.gradle.kts`):

- 581 payload entries (`catalog`, `catalog_id`, `sprites`, `catalog_supplement`, `key/{cert.der,key.pk8}`) match `resources/` byte-for-byte.
- Manifest `files` has the same 581 keys and every SHA-256 equals the payload digest; all `producer_inputs` also match the working tree (no stale producers).
- Exit `0`: `OK: 581 APK assets/engine/*.payload files match resources/ byte-for-byte and manifest.json SHA-256.`

### PC cycle from the release build — PASS (with pre-patched source caveat)

`D:\WXQ` is already patched (`en`, `2.1.3.2`), so the first attempt without `--originals` failed in the Python reference at `app/pc_edition.py` `install` (expected: no pristine originals). Re-ran with the receipt originals `D:\HOK ACE Patcher Data\pc\receipts\dd68449755176798c59093de\1797262169605004600-5aefb3c7\originals`:

```powershell
.venv\Scripts\python.exe rust\harness\flutter_pc_six_step.py `
  --source D:\WXQ `
  --originals "D:\HOK ACE Patcher Data\pc\receipts\dd68449755176798c59093de\1797262169605004600-5aefb3c7\originals" `
  --extension build\native\hok_codecs.pyd `
  --release-dir "D:\tmp\hokace-win-release\HOK ACE Language Patcher"
```

- Exit `0`. All 7 steps matched the Python reference on reports, logs, `state.json` and game hashes: status en, install en, status en, **repeat install en** (byte-identical hashes), install id (Switch), status id, restore id; pristine `LocalFileList.json`; interrupted-job pending recovery passed.
- Each of the 8 `flutter.bat test` invocations passed (`+1 ~1`): the 7 ordered steps ran the step fixture and the 8th ran the interrupted-job recovery fixture; the other opt-in test in the file is skipped on each run.
- `hokace-cli.exe --pc-selftest D:\WXQ D:\tmp\pc-selftest-out`: exit `0`, `ok: true`, both `en` and `id` scanned (680 tables / 804,491 records each; 6 unreadable assets, 1 unrecognized table; en already-English 627,760 with 17 changed graphics; id 201 unknown, 25 graphics). `state: "foreign"` because `D:\WXQ` is an already-patched 2.1.3.2 PC install. The run is read-only on `--game` (status path); no disposable full copy was needed.

### Windows phone fake-ADB smoke — PASS (Install skipped)

```powershell
.venv\Scripts\python.exe rust\harness\flutter_windows_phone_smoke.py `
  --extension build\native\hok_codecs.pyd `
  --release-dir "D:\tmp\hokace-win-release\HOK ACE Language Patcher"
```

- Exit `0`: Python `windows_workflow_smoke.py` baseline PASS; 9 Flutter scenarios PASS (Guards 1-5, Remove uninterrupted/Stop safely/Close+recovery, SetupConsent declined).
- **Skipped:** the mobile Install step (needs a mobile package-1 dump via `--game`; none is present, and `D:\WXQ` is a PC-format root so it was not passed).

### 28 paired checkpoints + Flutter continuations — PASS

Built `check_windows_checkpoints.exe` release (`cargo build --manifest-path rust\hokace\Cargo.toml -p hokace-core --bin check_windows_checkpoints --release`, exit 0, 8,157,696 bytes), then:

```powershell
.venv\Scripts\python.exe rust\harness\flutter_windows_checkpoints.py `
  rust\hokace\target\release\check_windows_checkpoints.exe `
  --release-dir "D:\tmp\hokace-win-release\HOK ACE Language Patcher"
```

- Exit `0`: `28 Rust fixtures passed the paired Python checkpoint scenarios`; `28 paired Rust/Python checkpoint scenarios: PASS`.
- 3 Flutter continuation checkpoints PASS: official consent declined, stop before official setup, stop with unknown installed bytes.

## Slice 3 — remaining Python-owned research checks

| Command | Exit | Result |
|---|---|---|
| `.venv\Scripts\python.exe tools\research\check_ui_strings.py` | 0 | `OK: 518 strings, each in en and id; both patchers resolve to them; the stop card's refusal starts match the bridge.` |
| `.venv\Scripts\python.exe tools\research\check_staging_passes.py` | 0 | 3 tests OK (2.269 s) |
| `.venv\Scripts\python.exe tools\research\check_staging_contract.py` | 0 | staging contract matches docstring/AGENTS |
| `.venv\Scripts\python.exe tools\research\check_references.py` | 0 | all references resolve |
| `.venv\Scripts\python.exe tools\research\check_s2_lua.py artifacts\dump-2.1.0.1\WXQ_Data\Package\builtin\10 --pc-native` | 1 | **FAIL (missing input):** the script requires pristine package 10 of data 2.0.1.2; only 2.1.0.1 package 10 is on this host. As a smoke against 2.1.0.1 it passed 13 assets then hit `AssertionError` at `check_s2_lua.py:364` (`new is not None and new != raw`). No 2.0.1.2 package exists on `C:`/`D:`. |
| `.venv\Scripts\python.exe tools\research\check_lua_edits.py` | 0 | 5 tests OK (0.327 s) |
| `.venv\Scripts\python.exe tools\research\check_bc7_native.py` | 0 | 414 blocks x 5 modes PASS; native and Python backends match (170 mode-7 searches each) |
| `.venv\Scripts\python.exe tools\research\check_android_native.py artifacts\hok-ace-patch.apk --report D:\tmp\android-native-report.json` | 0 | `Inspected 5 native libraries; 0 lack 16 KB ELF alignment` (static ELF check only) |
| `powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools\ci\check_bridge_codegen.ps1` | 1 -> 0 | First run failed only on stale generated comment in `flutter/packages/hokace_bridge/lib/src/rust/api/windows_phone.dart` (missing current trait methods `apply_start`, `apply_done`, `step`). Regenerated comment committed as `ee2a40f`; rerun exit 0 `Bridge codegen is reproducible and up to date.` |
| `.venv\Scripts\python.exe rust\generators\flutter_ui.py --check` | 0 | `OK: 16 generated Flutter UI files match resources/ui and resources/fonts.` |
| `cargo test --manifest-path rust\hokace\Cargo.toml -p hokace-core` | 0 | 313 passed, 0 failed across 33 test binaries (301 in lib + 2+2+2+1 in bins + 4 research checks + 1 json_errors) |

## Failures and limits

- **App-case baselines (blocked):** `update-20261125` (`clean-game` + `normal.apk`, game data 1.12.0.1) is missing; EN/ID `pipeline_case.py compare` against `rust/app-cases/pipeline/{en,id}.json` was not run.
- **`check_s2_lua.py` (blocked):** pristine package 10 of data 2.0.1.2 is missing; the available 2.1.0.1 package 10 is not the version the S2 hook checks target.
- **Phone smoke Install step:** skipped without a mobile package-1 dump; all other phone fake-ADB scenarios passed.
- **PC source:** `D:\WXQ` was already patched (2.1.3.2); the disposable cycle used the saved receipt originals for packages 0 and 10, and `--pc-selftest` reported `state: foreign` as expected for an installed copy.
- **Android signing:** the inspected `artifacts/hok-ace-patch.apk` is debug-signed because `ANDROID_RELEASE_KEYSTORE` was unset during the build; release v3 lineage signing was not verified here.
- **Static checks only:** `check_android_native.py` checks ELF load-segment alignment, not ZIP alignment or on-device 16 KB acceptance.
- **UI/runtime:** no phone or live game was launched for this record; the Flutter builds were verified through offline harnesses and the unpacked Windows release.
