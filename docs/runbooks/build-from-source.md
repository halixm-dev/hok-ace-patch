# Build from source

Set up, run and build the primary Flutter + Rust patchers, and use the Python reference, verification harness, and legacy fallback paths. See the [Flutter guide](../../flutter/README.md) and the
[legacy Android guide](../../android/README.md).

## Primary Flutter + Rust build

Install Flutter (stable), Rust ([rustup](https://rustup.rs)), Visual Studio C++ Build Tools (for Windows), and Android SDK platform 35 / NDK `28.2.13676358` / JDK 17 (for Android). Run these from the repository root in PowerShell:

| Goal | Command | Result |
|---|---|---|
| Build Flutter Windows release | `.\tools\ci\build_flutter_windows.ps1` | Builds `hokace_bridge.dll`, `hokace-cli.exe`, and the Flutter Windows runner, stages VC++ DLLs and resources, runs `hokace-cli.exe --smoketest`, packages the portable folder zip, and wraps it in the single-file portable exe `artifacts/hok-ace-patch-windows-x64.exe` (extracts to `%LOCALAPPDATA%\HOK ACE Language Patcher\app`) |
| Build Flutter Android release | `.\tools\ci\build_flutter_android.ps1` | Cross-compiles `libhokace_bridge.so` and `libhokace_adb_rs.so`, builds the arm64 APK, verifies 16 KiB alignment and zero Python, and writes `artifacts/hok-ace-patch.apk` |
| Run Flutter UI from source | `flutter run` (in `flutter/`) | Launches the Flutter desktop or Android shell |
| Analyze and test Flutter UI | `flutter analyze --no-fatal-infos` and `flutter test` (in `flutter/`) | Runs static analysis and Dart/widget tests |
| Check generated Flutter UI assets | `.venv\Scripts\python.exe rust\generators\flutter_ui.py --check` | Verifies generated theme, strings, and branding assets match `resources/` |
| Check FRB bindings | `.\tools\ci\check_bridge_codegen.ps1` | Verifies `flutter_rust_bridge` generated Dart/Rust code is current |
| Test `hokace-cli` | `cargo test --manifest-path rust\hokace\Cargo.toml -p hokace-cli` | Runs CLI unit tests |

To smoke-test the packaged Flutter Windows release without a phone or game dump, run the extracted `hokace-cli.exe` (after launching `hok-ace-patch-windows-x64.exe` once, or from the portable zip):

```bat
"%LOCALAPPDATA%\HOK ACE Language Patcher\app\hokace-cli.exe" --smoketest <out-dir>
```

## Python reference, verification harness, and legacy fallback

### Set up

Use **Python 3.12**; the compiled translation runtime does not load on any other version. Run these
commands from the repository root in Windows Command Prompt:

| Goal | Command | Result |
|---|---|---|
| Install dependencies | `setup.bat` | Creates `.venv` and installs `requirements.txt` |
| Run the Windows app | `run.bat` | Opens the GUI from source |
| Build the Windows exe | `build.bat` | Creates `dist\HOK ACE Language Patcher.exe` |
| Build only the native modules | `.venv\Scripts\python.exe app\build_exe.py --native-only` | Creates `hok_bc7.pyd`, `hok_astc.pyd`, `hok_codecs.pyd` and `stale_blocks_rs` under `build\native` |

If `py -3.12` is unavailable, point setup at your Python 3.12 executable:

```bat
set PYTHON=C:\path\to\python3.12.exe
setup.bat
```

`build/`, `dist/` and `.venv/` are generated; recreate them with the commands above. Move any game
data or recovery files stored beside the exe before deleting `dist/`.

To check a built exe without a phone or a game dump, run:

```bat
"dist\HOK ACE Language Patcher.exe" --smoketest <out-dir>
```

It imports the pipeline and runtime, reads both catalogs, runs each codec once and writes
`<out-dir>\smoketest.json`. The **Windows exe** workflow runs it on every push to `master` and every
pull request.

### Native components

`build.bat` also needs Rust ([rustup](https://rustup.rs)). Each native component has a Python
fallback, so source runs work without Rust.

| Component | Source | Without it | Used by |
|---|---|---|---|
| BC7 encoder (PC textures, modes 6, 5, 4 and 7) | `crates/hok_bc7`, with the toolchain pinned in its `rust-toolchain.toml` | Python encoder | Windows app |
| ASTC encoder (phone textures), a byte-identical port of Arm astcenc | `crates/hok_astc`, `rust/hokace/astcenc` | `astc_encoder` wheel | Windows app; the Android app keeps the wheel |
| Stale-block scan (picks which atlas blocks to re-encode), a [rust-anything](https://github.com/erkamyaman/rust-anything) port of `tools/block_scan` | `rust/stale-blocks-rs` | Python scan | Both apps; Android gets a wheel from `android\native\build_rust_wheels.py`, which `tools\ci\build_android.ps1` runs |
| `hok_codecs`: LZ4, Zstandard, Oodle, texture decoding, sprite PNGs, localization tables, QtsVFS index and shard reads | `rust/hokace/` | Python codecs | Both apps, whenever the extension loads |

The Leviathan decoder's source and license are in its [notice](../../rust/hokace/oodle/NOTICE.md).

### Runtime switches

Environment variables choose between the Rust and Python paths. The whole-unit switches stay on
Python by default until a device cycle clears them.

| Variable | Values | Effect |
|---|---|---|
| `HOK_BC7_ENCODER` | `native`, `python` | Require the native or Python BC7 encoder |
| `HOK_ASTC_ENCODER` | `native`, `python` | Require the native ASTC encoder or the wheel |
| `RUST_ANYTHING_MODE` | `new`, `old` | Require the native stale-block scan, or turn it off |
| `HOK_CODECS` | `native`, `python` | Require the `hok_codecs` extension, or use the Python path |
| `HOK_PIPELINE` | `native` | Run the staging pipeline (`build_patch`) in Rust |
| `HOK_APK` | `native` | Run APK rewrite and signing in Rust |
| `HOK_STORAGE` | `native` | Run the Android build-storage estimate in Rust |
| `HOK_SNAPSHOT` | `native` | Run Android snapshot extraction (from a saved archive or pipe) and retained snapshot verification in Rust |
| `HOK_SUMMARY` | `native` | Count Android build results in Rust |
| `HOK_REMOVAL` | `native` | Stage removal in Rust |
| `HOK_BUILD_CHECKPOINT` | `native` | Publish checkpoints in Rust |
| `HOK_WINDOWS_WORKFLOW` | `native` | Run the phone workflow in Rust through the existing UI; Python stays the default while full replay and a phone cycle are pending |
| `HOK_PC_WORKFLOW` | `native` | Run Check, Install, Switch and Restore for the PC edition in Rust through the existing app; Python stays the default pending a live cycle |

For the Android app's direct Rust startup probe, see the [JNI build instructions](../../android/README.md).

## Rust work

Start with [the Rust migration map](../../rust/MAP.md) and [handoff](../../rust/HANDOFF.md). The
Cargo workspace in `rust/hokace/` holds the core, the codecs and the Leviathan decoder. The Windows
BC7 extension and the Rust codec crate share their search implementation.

The Rust pipeline also builds as standalone commands:

- `rust\hokace\target\release\build_device_patch.exe` takes the arguments of
  `tools\build_device_patch.py`;
- `build_mobile_patch.exe` takes the arguments of `tools\build_mobile_patch.py`, for the standalone
  one-package build.

### Rust tools and checks

| Command | What it does |
|---|---|
| `rust/harness/pipeline_case.py` | Compares pipeline output with the baselines in `rust/app-cases/` |
| `bc7_corpus capture --game <copy> --work <dir>` | Records atlas blocks from a disposable PC game copy |
| `bc7_corpus time-build --game <copy> --work <dir>` | Times cold and warm catalog builds on a disposable PC game copy |
| `atlas_sprites labels --out <dir>` | Generates label drafts (title drafts use unhinted font outlines) |
| `atlas_sprites labels --check` | Verifies the approved label art |
| `research_checks check_mobile_snapshot` | Checks snapshot paths and archive streaming offline |
| `research_checks check_run_artifacts` | Checks receipt integrity and interrupted publication offline |
| `compare_continuation_controls --help` | Captures or compares offline staging reports |
| `check_lineup_cycle --game <dump> --prime <prime-layer>` | Verifies lineup translations in both languages |
| `check_pristine_delta` | Runs the synthetic recovery checks; add `--game <pristine-dump> --apk <apk> --work <scratch>` for real recovery and language switches |
| `check_append --game <dump> --apk <apk> [--package <id>]` | Verifies that APK appends keep existing assets |
| `cargo run --release --manifest-path rust/hokace/Cargo.toml -p hokace-qtsvfs --example check_pc_install -- --game <pristine-source> --work <new-directory>` | Checks both PC language switches and Restore on a private game copy in the new directory |
| `check_android_platform --adb <adb.exe> --serial <serial> --output <new-directory>` | Checks installed development APKs against the local builds and runs their codec probes; add `--install` to install them first |
| `check_android_process_death --adb <adb.exe> --serial <serial> --output <new-directory>` | With the development instrumentation and its disposable fixture installed, stops the idle development patcher at the fixture boundary, then checks file rollback and fixture integrity; `--recover-case <uuid>` resumes a retained case in a fresh output directory |
| `check_windows_remove --pristine <builtin-dir> --staged <build-output> --work <empty-directory>` | Exercises Install and Remove on a local stand-in for the phone |
| `cargo run --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin check_android_native -- <apk> --report <json>` | Writes an Android APK's ELF alignment report |

### Parity harnesses

Each harness compares a Rust binary with the Python reference. Run them with Python 3.12:

| Command | Compares |
|---|---|
| `rust/harness/windows_file_transaction_parity.py <check_windows_file_transaction.exe>` | Windows transaction and rollback, against the offline reference fixture |
| `rust/harness/windows_signing_parity.py <check_windows_signing.exe>` | Windows APK signing and preparation, against the offline reference fixture |
| `rust/harness/check_bridge_continuation_parity.py <check_bridge_continuation.exe>` | Android continuation, on offline fixtures |
| `rust/harness/check_graphics_parity.py --bin <check_graphics.exe>` | Graphics checks and encoder counts; add `--game <clean-game> --table` to check a pristine dump |
| `rust/harness/check_unreachable_redownload_parity.py <check_unreachable_redownload.exe> --scratch build` | Offline Android Re-download planning and refusals |

`tools/research/check_graphics.py` runs its byte comparisons natively once `rust-anything build` has
built `rust/outside-ranges-rs` and `rust/mean-abs-diff-rs`, and in Python otherwise.
