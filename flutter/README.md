# hokace_patcher

Primary Flutter UI shell for the HOK ACE Language Patcher (Windows PC, Windows USB, and Android), backed by the shared Rust core (`rust/hokace/`). See the [Flutter cutover record](../docs/features/flutter-cutover.md) and the [release runbook](../docs/runbooks/release.md).

## Common commands

Run these from `flutter/`:

```powershell
flutter run
flutter test
flutter analyze --no-fatal-infos
```

## Generated font and branding assets

Font files in `flutter/assets/fonts/*.ttf` are generated and gitignored. The two UI branding PNGs
in `flutter/assets/branding/*.png` are synced and `--check`ed by the generator and tracked in git so
clean checkouts pass `flutter pub get` and CI without a prior generation step. The sources of truth
are `resources/fonts/` and `resources/ui/branding/`. The Android adaptive launcher
icon artwork lives under `flutter/android/app/src/main/res/drawable-nodpi/`. Regenerate generated
outputs from the repository root with:

```powershell
cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-devtools --bin flutter_ui
```

## Release builds and signing

Run these from the repository root in PowerShell:

```powershell
.\tools\ci\check_bridge_codegen.ps1
cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-devtools --bin flutter_ui -- --check
.\tools\ci\build_flutter_windows.ps1
.\tools\ci\build_flutter_android.ps1
```

- `build_flutter_windows.ps1` builds `hokace_bridge.dll`, `hokace-cli.exe`, and the Flutter Windows runner, stages VC++ runtime DLLs and `resources/`, runs `hokace-cli.exe --smoketest`, packages the portable zip, and wraps it with `hokace-bootstrap` into the single-file portable exe `artifacts/hok-ace-patch-windows-x64.exe` (extracts to `%LOCALAPPDATA%\HOK ACE Language Patcher\app` on first launch).
- `build_flutter_android.ps1` cross-compiles `libhokace_bridge.so` and `libhokace_adb_rs.so` for `aarch64-linux-android`, builds the arm64 release APK with `versionCode` derived from `VERSION` (`2.1.4.3` -> `2010403`), verifies 16 KiB ELF/ZIP alignment and zero Python/Chaquopy entries, and writes `artifacts/hok-ace-patch.apk`. Pass `-VersionCode <N>` to override the derived install number. Set `ANDROID_RELEASE_KEYSTORE`, `ANDROID_RELEASE_STORE_PASSWORD`, `ANDROID_RELEASE_KEY_ALIAS`, and `ANDROID_RELEASE_KEY_PASSWORD` to sign with the v3 lineage release key (`tools/ci/sign_android.ps1`); without them the APK stays debug-signed.
- See the [release runbook](../docs/runbooks/release.md) for tagged CI releases and version numbering.

## UI screenshot gallery (opt-in)

Plain `flutter test` skips screenshot generation so routine test runs stay fast. To render every
desktop PC, USB, Android, and fallback shell state with bundled fonts into a browsable HTML gallery:

```powershell
.\tools\capture_ui_screenshots.ps1
```

Optional flags:

- `-OutDir <path>` to write output elsewhere (default: `flutter/build/ui_screenshots/`).
- `-Filter "<test name>"` to capture a subset via `flutter test --plain-name`.
- `-Open` to open `index.html` in your default browser after capture.

The script writes PNGs into `pc`, `usb`, `android`, and `shell` subdirectories plus `manifest.json` and a
self-contained `index.html` at `flutter/build/ui_screenshots/index.html`.
