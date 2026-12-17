# Verify offline parity of the Flutter builds

Status: ready-for-agent
Blocked by: 05, 09, 11

- [ ] Compare both languages' app-case results and payload hashes from the release builds against the pipeline baselines.
- [ ] Run the writable PC Install, repeat Install, Switch and Restore on a disposable copy, and the Windows phone fake-ADB fixtures, from the release builds.
- [ ] Run any research check that this proof needs and that the Python reference still owns. Record the toolchain, game versions and any failure.

## Plan & Slices

### Pre-requisite Packaging Gap Found
- `tools/ci/build_flutter_windows.ps1` currently bundles only `hokace_bridge.dll`, `hokace-cli.exe`, and the VC++ runtime DLLs — it omits `VERSION`, `resources/{adb,catalog,catalog_id,sprites,catalog_supplement}`, `resources/key/{cert.der,key.pk8}`, and third-party `notices/`, runs `--smoketest` from `$root` (masking missing bundled resources), and lacks a zero-Python/PyInstaller zip check.

### Slice 1 — Self-Contained Release Packaging & Release-Build Harness Seams
- **Windows release bundle (`tools/ci/build_flutter_windows.ps1`):** stage `VERSION`, `resources/{adb,catalog,catalog_id,sprites,catalog_supplement}`, `resources/key/{cert.der,key.pk8}`, and `notices/` (excluding `resources/runtime`, `resources/qtsvfs`, and all Python/PyInstaller files); run `hokace-cli.exe --smoketest` from a temp CWD outside `$root` asserting `catalogs` and `catalog supplement` pass; assert required files and zero Python/PyInstaller entries inside `artifacts/hok-ace-patch-windows-x64.zip`.
- **Release CLI pipeline hook (`rust/hokace/cli/src/main.rs`):** add `--build-patch` accepting `tools/build_device_patch.py` flags (`--runtime`, `--game`, `--catalog`, `--work`, `--output`, `--apk`, `--fit-only`, `--builder`, `--cycle-asset`) so `rust/harness/pipeline_case.py run --command <release>\hokace-cli.exe --build-patch` drives the packaged Windows release binary directly against `rust/app-cases/pipeline/{en,id}.json`.
- **Release-build test seams:**
  - Support optional `HOKACE_BRIDGE_DLL` in `flutter/lib/src/bridge/bridge_client.dart` (`LiveBridgeClient._openExternalLibrary`) and `HOK_PC_FIXTURE_RESOURCES` in `flutter/test/pc_six_step_fixture_test.dart`.
  - Add `--release-dir` to `rust/harness/flutter_pc_six_step.py`, `rust/harness/flutter_windows_phone_smoke.py`, and `rust/harness/flutter_windows_checkpoints.py`.
  - Add a **repeat Install** step (`install en` twice) to `flutter_pc_six_step.py` so the disposable PC cycle covers **Install, repeat Install, Switch, Restore**, plus interrupted-job recovery.
- **Verification & inventory:** run `cargo test -p hokace-cli`, rebuild `artifacts/hok-ace-patch-windows-x64.zip` via `build_flutter_windows.ps1`, record exact toolchain versions (`rustc`, `cargo`, `flutter`, `dart`, `python`, NDK, build-tools), and inventory local offline dumps on `D:\` (`update-20261125`, installed PC game root, `build/native/hok_codecs.pyd`).
- **Status: done.** All Slice 1 seams implemented and verified: `cargo test -p hokace-cli` 4 passed, clippy clean, `flutter test` 34 passed / 3 opt-in skipped, `flutter analyze --no-fatal-infos` exit 0, harness `--release-dir` help + `py_compile` ok, `build_flutter_windows.ps1` exit 0 (zip 680 entries, required resources/notices present, 0 forbidden/Python entries, `--smoketest` from temp CWD passes `catalogs` + `catalog supplement`), release `hokace-cli.exe --build-patch` bad-args exits 2. Toolchain: rustc/cargo 1.99.1, Flutter 3.50.1, Dart 3.14.0, Python 3.12.10, NDK 28.2.13676358, build-tools 34.0.0/35.0.0/35.0.1/36.0.0. Inventory: `D:\WXQ` installed PC game root present; `build/native/hok_codecs.pyd` present (11,410,432 bytes); `D:\HOK ACE Patcher Data\update-20261125` (`clean-game`, `normal.apk`) **missing** from this machine (blocks Slice 2 app-case runs).

### Slice 2 — App-Case Baselines, PC Disposable Cycle & Windows Phone Fake-ADB Parity
- Run `rust/harness/pipeline_case.py` (`en` and `id`) using the unpacked Windows release `hokace-cli.exe --build-patch` against the `update-20261125` dump + `normal.apk`, and verify `pipeline_case.py compare` reports `identical` against `rust/app-cases/pipeline/{en,id}.json`.
- Verify `artifacts/hok-ace-patch.apk` `assets/engine/` payloads (`catalog`, `catalog_id`, `sprites`, `catalog_supplement`, `key/{cert.der,key.pk8}`) match `resources/` byte-for-byte (with `manifest.json` SHA-256 verification).
- Run `flutter_pc_six_step.py --release-dir <unpacked-release>` (Install, repeat Install, Switch, Restore, interrupted-job recovery) and `hokace-cli.exe --pc-selftest` against the installed PC game root (read-only source copied to disposable temp dir).
- Run `flutter_windows_phone_smoke.py --release-dir <unpacked-release>` (5 startup guards, Remove, Stop, Close+recovery, Install, SetupConsent) and `flutter_windows_checkpoints.py --release-dir <unpacked-release>` (28 paired Rust/Python checkpoints + Flutter entry-point continuations).

### Slice 3 — Remaining Python-Owned Research Checks & Evidence Record
- Run remaining Python-owned reference checks: `check_ui_strings.py`, `check_staging_passes.py`, `check_staging_contract.py`, `check_references.py`, `check_s2_lua.py`, `check_lua_edits.py`, `check_bc7_native.py`, `check_android_native.py` (on `artifacts/hok-ace-patch.apk`), plus `tools/ci/check_bridge_codegen.ps1`, `rust/generators/flutter_ui.py --check`, and `cargo test --manifest-path rust/hokace/Cargo.toml -p hokace-core`.
- Record toolchain versions, game versions, release artifact SHA-256 hashes, and every pass/skip/failure in a dated file under `docs/evidence/` indexed from `docs/lab-notebook.md`.
- Check off Ticket 12 items, update Status, and commit cleanly.
