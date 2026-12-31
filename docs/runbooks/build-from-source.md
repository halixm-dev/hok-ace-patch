# Build from source

Set up, run, and build the Flutter + Rust patchers for Windows and Android. See the [Flutter guide](../../flutter/README.md) and [Rust workspace](../../rust/CONTEXT.md).

## Prerequisites

Install:

- **Flutter** (stable channel)
- **Rust** ([rustup](https://rustup.rs)), plus the `aarch64-linux-android` target for Android builds.
  The repo's `cargo --manifest-path rust/hokace/Cargo.toml` commands run from the repo root, where rustup
  uses your default toolchain. To use the pinned one, or if you have no default, set `RUSTUP_TOOLCHAIN` to
  the `channel` in `rust/hokace/rust-toolchain.toml` first.
- **Visual Studio C++ Build Tools** (for Windows builds)
- **Android SDK platform 35 / NDK `28.2.13676358` / JDK 17** (for Android builds)

## Build and run

Run these from the repository root in PowerShell:

| Goal | Command | Result |
|---|---|---|
| Build Flutter Windows release | `.\tools\ci\build_flutter_windows.ps1` | Builds `hokace_bridge.dll`, `hokace-cli.exe`, and the Flutter Windows runner, stages VC++ DLLs and resources, runs `hokace-cli.exe --smoketest`, packages the portable folder zip, and wraps it in the single-file portable exe `artifacts/hok-ace-patch-windows-x64.exe` (extracts to `%LOCALAPPDATA%\HOK ACE Language Patcher\app`) |
| Build Flutter Android release | `.\tools\ci\build_flutter_android.ps1` | Cross-compiles `libhokace_bridge.so` and `libhokace_adb_rs.so`, builds the arm64 APK, verifies 16 KiB alignment and zero Python, and writes `artifacts/hok-ace-patch.apk` |
| Run Flutter UI from source | `flutter run` (in `flutter/`) | Launches the Flutter desktop or Android shell |
| Analyze and test Flutter UI | `flutter analyze --no-fatal-infos` and `flutter test` (in `flutter/`) | Runs static analysis and Dart/widget tests |
| Build `hokace-cli` | `cargo build --release --manifest-path rust/hokace/Cargo.toml -p hokace-cli` | Builds the standalone Rust CLI (`rust/hokace/target/release/hokace-cli.exe`) |
| Test Rust workspace | `cargo test --locked --manifest-path rust/hokace/Cargo.toml` | Runs Rust unit and integration tests |
| Check generated Flutter UI assets | `cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-devtools --bin flutter_ui -- --check` | Verifies generated theme, strings, and branding assets match `resources/` |
| Check FRB bindings | `.\tools\ci\check_bridge_codegen.ps1` | Verifies `flutter_rust_bridge` generated Dart/Rust code is current |

To smoke-test the packaged Flutter Windows release without a phone or game dump, run the extracted `hokace-cli.exe` (after launching `hok-ace-patch-windows-x64.exe` once, or from the portable zip):

```bat
"%LOCALAPPDATA%\HOK ACE Language Patcher\app\hokace-cli.exe" --smoketest <out-dir>
```

The Leviathan decoder's source and license are in its [notice](../../rust/hokace/oodle/NOTICE.md).

## Rust tools and checks

The Cargo workspace in `rust/hokace/` holds the core, CLI, codecs (`hokace-codecs`, `hokace-astcenc`, `hokace-oodle`), PC QtsVFS wrapper (`hokace-qtsvfs`), ADB client (`hokace-adb`, `hokace-adb-jni`), FRB bridge (`hokace-bridge`), Windows bootstrap (`hokace-bootstrap`), repository generators and checks (`hokace-devtools`), and the S2 Lua check (`hokace-luacheck`, which compiles a vendored Lua 5.4).

Invoke `hokace-core` binaries via `cargo run --release --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin <name> -- ...`:

| Binary | What it does |
|---|---|
| `research_checks <subcommand>` | Runs repository checks (`check_references`, `check_ui_strings`, `check_staging_contract`, `check_run_artifacts`, `check_pb_text`, `check_lua_edits`, `check_package_mutation`, `check_pc_catalog`, `check_mobile_snapshot`) |
| `make_language_payloads --check` | Verifies shipped Indonesian catalog payloads |
| `atlas_sprites {table\|restore\|layout\|labels}` | Generates/validates sprite tables, pristine restore crops, layouts, and label art (`labels --check`) |
| `apply_catalog_fixes --resources resources` | Applies sanctioned upstream catalog fix tables in `resources/catalog_fixes/` |
| `census_catalog`, `lineup_bins`, `extra_text_candidates`, `browse_assets`, `render_texture` | Game-update text, config, and texture inspection CLIs (see [Diagnose untranslated](diagnose-untranslated.md)) |
| `port_hand_titles` | Makes the PC edition's Secret Technique hand titles from the phone's (`--phone <dump> --pc <dump>`) |
| `check_graphics` | Verifies texture processing (`--game <dump>` for a dump) |
| `check_pristine_delta` | Synthetic recovery checks; add `--game <pristine-dump> --apk <apk> --work <scratch>` for real recovery and language switches |
| `check_append --game <dump> --apk <apk> [--package <id>]` | Verifies that APK appends keep existing assets |
| `check_btree_split` | Verifies QtsVFS shard B-tree split invariants |
| `check_lineup_cycle --game <dump> --prime <prime-layer>` | Verifies lineup translations in both languages |
| `compare_continuation_controls {capture\|compare\|self-check}` | Captures or compares offline staging reports |
| `check_windows_remove --pristine <builtin-dir> --staged <build-output> --work <empty-directory>` | Exercises Install and Remove on a local stand-in for the phone |
| `check_android_native <apk> --report <json>` | Writes an Android APK's 16 KiB ELF alignment report |
| `bc7_corpus {capture\|synthetic\|replay\|time-build}` | Captures, replays, and benchmarks PC BC7 atlas blocks |
| `cargo run --release --manifest-path rust/hokace/Cargo.toml -p hokace-qtsvfs --example check_pc_install -- --game <pristine-source> --work <new-directory>` | Checks both PC language switches and Restore on a private game copy in the new directory |
