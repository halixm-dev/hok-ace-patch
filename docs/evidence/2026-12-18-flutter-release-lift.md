# 2026-12-18 — Ticket 14 Flutter release lift and release smoke results

Branch: `feat/flutter-cutover` (base commit `a638286`, Ticket 13). Feature record: [Flutter cutover](../features/flutter-cutover.md). This records local release-lift validation; the first `android-v<VERSION>` tag and CI-drafted GitHub release have not been pushed yet.

## Release artifacts and inputs

| Item | Value |
|---|---|
| Repository `VERSION` | `2.1.4.2` |
| Flutter Windows single-file exe | `artifacts/hok-ace-patch-windows-x64.exe`, `53,687,808` bytes, SHA-256 `5DE1EE7EF53A3442816AADDE65053B4CCE6DB0385098DC8F80C53BC01FA52C3C` |
| Flutter Windows portable zip | `artifacts/hok-ace-patch-windows-x64.zip`, `53,428,220` bytes, `683` entries, SHA-256 `6A99800D52988652FC0000F155B06C26C01E582FDAC0F0F47383933868402656` |
| Flutter Android APK | `artifacts/hok-ace-patch.apk`, `versionCode=314`, `versionName=2.1.4.2`, `62,039,873` bytes, SHA-256 `4D18E453F4F9FA5391913DBDE7D5B08E82C6A0EF0043D25515751EB1B537E28C` (built and verified in Ticket 13; unchanged by the release lift) |
| Windows checksums file | `artifacts/windows-SHA256SUMS` lists both Windows artifacts above |
| Release notes dry run | `tools/ci/release_notes.sh android-v2.1.4.2`, exit `0`, `2248` characters; includes `hok-ace-patch.apk`, `hok-ace-patch-windows-x64.exe`, both legacy fallback downloads, `hok-ace-patch-codec-sources.zip`, the legacy in-app update note, and fallback instructions |

## Build and smoke gates

- **Windows release build:** `pwsh -NoProfile -ExecutionPolicy Bypass -File .\tools\ci\build_flutter_windows.ps1` passed. It rebuilt `hokace_patcher.exe`, staged `msvcp140.dll`, `vcruntime140.dll`, and `vcruntime140_1.dll`, ran `hokace-cli.exe --smoketest` with every check `ok` (`core configuration`, `lz4`, `oodle`, `zstandard`, `astc round trip`, `bc7 round trip`, `png`, `pc_edition engine`, `catalogs`, `catalog supplement`), and verified the `683`-entry Windows zip with all required resources/notices present and `0` forbidden/Python entries.
- **Single-file bootstrap smoke:** `build_flutter_windows.ps1` built `hokace-bootstrap` with the verified zip embedded, extracted `artifacts/hok-ace-patch-windows-x64.exe --hokace-extract-only` into a temporary `LOCALAPPDATA`, confirmed `HOK ACE Language Patcher\app\hokace_patcher.exe` and `hokace-cli.exe`, and ran the extracted `hokace-cli.exe --smoketest` successfully.
- **GUI launch smoke:** launched the single-file exe with a temporary `LOCALAPPDATA`; the extracted runner started with window title `HOK ACE Language Patcher` (`PID 16572`), closed cleanly via `CloseMainWindow`, and both runner and wrapper exited.
- **Release scripting:** `bash -n tools/ci/release_notes.sh` passed and the release-notes dry run above exited `0`; Python PyYAML parsed every `.github/workflows/*.yml` file successfully.
- **References and docs:** `tools/research/check_references.py` reported `all references resolve` after `.scratch/flutter-cutover/` was deleted; `tools/research/check_staging_contract.py` confirmed the staging contract docstring and `AGENTS.md` link; `rust/generators/flutter_ui.py --check` matched all `18` generated Flutter UI files; `tools/research/check_ui_strings.py` passed with `528` strings in both `en` and `id`.
- **Bridge codegen:** `tools/ci/check_bridge_codegen.ps1` reported `FRB version pins match: 2.13.0` and `Bridge codegen is reproducible and up to date.`
- **Flutter tests and analysis:** `flutter test` passed (`62` passed, `4` opt-in skips); `flutter analyze --no-fatal-infos` exited `0` with only pre-existing deprecation infos.
- **Rust tests:** `cargo test -p hokace-cli` passed `4` tests; `cargo test -p hokace-bootstrap` passed `1` test; `cargo test -p hokace-core android_host::update_checker` passed `9` tests (`295` filtered out).
- **Worktree hygiene:** `git diff --check` reported no whitespace errors; generated FRB Dart/Rust files were restored and confirmed unchanged after the codegen check.

## Cutover state

- `.github/workflows/release.yml` is the tag-release entry point and calls `flutter-android.yml`, `flutter-windows.yml`, `android.yml` (checks plus legacy Android fallback), and `windows.yml` (legacy Windows fallback) in parallel.
- Windows primary download is the single-file `hok-ace-patch-windows-x64.exe`; Android primary download is the Flutter `hok-ace-patch.apk`. Both legacy apps and `hok-ace-patch-codec-sources.zip` ship beside the first Flutter release as fallbacks.
- The legacy Kotlin in-app updater continues to fetch `hok-ace-patch.apk`, so existing installs update in place to the Flutter build; `hok-ace-patch-legacy-android.apk` is only for switching back manually.
- `.scratch/flutter-cutover/` was deleted and the record promoted to [docs/features/flutter-cutover.md](../features/flutter-cutover.md).

## Verdict

- **Ticket 14 local release-lift gates: PASS.** Release build, single-file Windows smoke, GUI launch, tests, reference/staging/UI/release-notes checks all passed. Remaining release action: push the first `android-v<VERSION>` tag and publish the CI-drafted release after review.
