# 2026-12-18 — Windows PC in-app update and masthead links

Branch: `feat/flutter-cutover`. Feature records: [PC edition](../features/pc-edition.md), [Android update checker](../features/android-update-checker.md), [shared design](../features/shared-design.md). This records the Windows desktop update check, verified self-replacement, masthead support/source links, and the rebuilt single-file artifacts.

## Release artifacts

| Item | Value |
|---|---|
| Flutter Windows single-file exe | `artifacts/hok-ace-patch-windows-x64.exe`, `53,765,632` bytes, SHA-256 `bf9901c6341e1b7ec047edec96918f10dee61d87b34859dec39d56a4ba6e959f` |
| Flutter Windows portable zip | `artifacts/hok-ace-patch-windows-x64.zip`, `53,491,714` bytes, `683` entries, SHA-256 `e6b345200436236b077108bb8ba7b74093d889e2947e0288049adf31becd5dc6` |
| Windows checksums file | `artifacts/windows-SHA256SUMS` matches both artifacts |

These rebuilt artifacts supersede the earlier Ticket 14 hashes in [2026-12-18 release lift evidence](2026-12-18-flutter-release-lift.md).

## Implementation gates

- **Shared release parsing:** `hokace_core::android_host::update_checker` now parses both the Android APK asset and the Windows `hok-ace-patch-windows-x64.exe` asset through `parse_for_asset`/`parse_windows`. Outcome codes keep the Android `parse_update` contract (`available`, `up_to_date`, `newer_installed`, `no_apk`, `invalid`); `automatic_flow.rs` reuses `outcome_code`.
- **Flutter bridge and UI:** FRB exposes `parseWindowsUpdateRelease`; the Flutter app adds `DesktopUpdateController`, the masthead overflow menu (`Check for updates`, `Report to Discord`, `GitHub source`), the gold update-dot badge, the update card with changelog/progress/errors, and `HostPlatform.openUrl` via Win32 `ShellExecuteW` restricted to `https://`.
- **Verification and replacement:** The Windows download enforces the GitHub release URL prefix, redirect host allowlist, 1 GiB cap, byte count, and optional GitHub SHA-256 digest. When launched from the single-file bootstrap (`HOKACE_BOOTSTRAP_EXE`), the app copies the bootstrap to `%LOCALAPPDATA%\HOK ACE Language Patcher\updates\`, launches `--hokace-apply-update <replacement> <target>`, closes the window, and the helper retries the atomic rename until the old bootstrap exits, relaunches the new bootstrap, and the new bootstrap cleans old helper executables. Outside the bootstrap it opens the verified GitHub release URL instead.
- **Strings and docs:** 5 new Windows-specific strings added in English and Indonesian (`533` strings total); updated PC edition, Android update checker, shared design, and release runbook records.

## Test and smoke results

- **Rust tests:** `cargo test -p hokace-core android_host::update_checker` passed `12` tests; `cargo test -p hokace-core android_host::automatic_flow` passed `6` tests; `cargo test -p hokace-bootstrap` passed `4` tests; `cargo test -p hokace-cli` passed `4` tests.
- **Flutter tests:** `flutter test` passed `70` tests with `4` opt-in skips, including `desktop_update_test.dart` (8 tests covering controller, download verification/helper launch, digest failure, fallback, and widget/menu behavior in English and Indonesian). `flutter analyze --no-fatal-infos` exited `0` with only the existing `material.dart` deprecation infos.
- **Static and generation checks:** `rust/generators/flutter_ui.py --check` matched `18` files; `check_ui_strings.py` passed `533` strings; `check_references.py` and `check_staging_contract.py` passed; `flutter_rust_bridge_codegen generate` produced identical generated files before and after.
- **Windows release build:** `pwsh -NoProfile -ExecutionPolicy Bypass -File .\tools\ci\build_flutter_windows.ps1` passed, including all `hokace-cli --smoketest` checks, `683`-entry zip verification with `0` forbidden/Python entries, and single-file extraction plus CLI smoketest.
- **GUI launch smoke:** launched `artifacts/hok-ace-patch-windows-x64.exe` with a temporary `LOCALAPPDATA`; the extracted runner opened `HOK ACE Language Patcher` (PID `12772`) and closed cleanly via `CloseMainWindow`.
- **Self-replacement helper smoke:** copied the built bootstrap into a temporary `%LOCALAPPDATA%\HOK ACE Language Patcher\updates\update-helper-smoke-1.exe` and a target directory, ran `--hokace-apply-update` with a marker-appended replacement, and confirmed the helper exited `0`, the target was replaced with the expected size (`53,765,656` bytes), the new bootstrap launched `hokace_patcher.exe` (PID `18000`), and the helper executable was cleaned up.

## Verdict

- **Windows PC in-app update and masthead links: PASS.** Parsing, download verification, helper self-replacement/relaunch, localized UI, rebuilt single-file artifacts, and smoke gates all passed. A live GitHub release download over the network remains to be exercised once a newer `android-v<VERSION>` release is published.
