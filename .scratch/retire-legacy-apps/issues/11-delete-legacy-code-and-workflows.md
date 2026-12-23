# Delete legacy code trees, legacy CI workflows, harnesses & trim `requirements.txt`

Status: done
Phase: 3 (after Ticket 10)
Depends on: 06, 07, 08, 10
Estimated budget: ~240k tokens

## Goal

Remove all retired Layer 1 + Layer 2 legacy code, workflows, PyO3/JNI glue crates, migration parity harnesses, legacy-coupled probes, and root batch wrappers from `master`, update Rust check binaries to drop deleted legacy paths, and verify that the entire Rust + Flutter build and test suite passes cleanly.

## Scope

1. **Delete retired directories and files (verify `legacy-final` tag exists first):**
   - Legacy apps & root wrappers: `app/`, `android/`, `setup.bat`, `run.bat`, `build.bat`.
   - Legacy native glue & unit crates: `crates/` (`hok_bc7`, `hok_astc`, `hok_codecs`, `hok_android`), `rust/stale-blocks-rs/`, `rust/outside-ranges-rs/`, `rust/mean-abs-diff-rs/`, and any stale `rust/PORT_MAP.md` / rust-anything bridge metadata if unused.
   - Legacy CI workflows & scripts: `.github/workflows/android.yml`, `.github/workflows/windows.yml`, `tools/ci/build_android.ps1`, `tools/ci/install_debug.ps1`.
   - Legacy Python translation pipeline & upstream bytecode: `tools/*.py`, `tools/block_scan/`, `resources/runtime/`.
   - Migration parity scaffolding: `rust/harness/`, `rust/hokace/core/examples/*_replay.rs`, `rust/hokace/codecs/examples/{tap,corpus,bc7}.rs`, `rust/hokace/qtsvfs/examples/native_replay.rs` (check `Cargo.toml` for any `[[example]]` entries referencing them).
   - Legacy-coupled `tools/research/` scripts & probes: delete all Python check scripts, fixtures already moved in Ticket 05, and legacy-coupled one-off probes under `tools/research/`, **keeping** only decoupled `tools/research/check_s2_lua.py` and standalone `tools/research/career_atlas/` (and `tools/capture_ui_screenshots.ps1` + active `tools/ci/` scripts).
2. **Update Rust check binaries to remove deleted legacy path scans:**
   - `rust/hokace/core/src/bin/research_checks/ui_strings.rs`: remove `app/` and `android/` scanning; scan `flutter/lib/` against `resources/ui/strings.json`.
   - `rust/hokace/core/src/bin/research_checks/run_artifacts.rs`: change `git ls-files -z -- ...` to `flutter rust resources` (dropping `app` and `tools`).
   - `rust/hokace/core/src/bin/research_checks/references.rs`: drop deleted `app/`, `android/`, `tools/build_device_patch.py`, and `.bat` entries from `EXTRA_FILES`, and add retired legacy roots to `RETIRED_NAMES` as appropriate.
   - `rust/hokace/core/src/bin/research_checks/staging_contract.rs`: validate `rust/hokace/core/src/build_device_patch.rs` exclusively.
   - Audit `check_android_platform.rs`, `check_changed_input_controls.rs`, and `check_update_redownload.rs` for any remaining hardcoded paths into `android/app/build/...` or `resources/runtime/` and update them to Flutter APK paths / explicit CLI args (or retire any legacy-Chaquopy-only binary).
3. **Trim `requirements.txt`:**
   - Strip PyInstaller, codec wheels, cryptography, tkinter, and test-only legacy deps down to minimal optional local authoring deps (`pillow`, `lupa`, `pypinyin`) with a brief header comment explaining that Flutter CI requires only Python 3.12 stdlib (zero `pip install`).

## Acceptance criteria

- [x] `legacy-final` tag verified present before deletion (`d153a7d`).
- [x] All listed legacy trees (`app/`, `android/`, `crates/`, `rust/*-rs`, `tools/*.py`, `resources/runtime/`, `rust/harness/`, legacy workflows, root `.bat`) are removed from git.
- [x] `cargo test --locked --manifest-path rust/hokace/Cargo.toml` passes (including all legacy Kotlin/Windows saved-state upgrade compatibility tests).
- [x] All Rust check binaries invoked by `.github/workflows/checks.yml` (except `check_references` if doc link cleanup belongs to Ticket 12 — note any remaining doc-link failures explicitly for Ticket 12) pass cleanly.
- [x] `python rust/generators/flutter_ui.py --check`, `flutter analyze --no-fatal-infos`, and `flutter test` pass.
- [x] `tools/ci/build_flutter_windows.ps1` and `tools/ci/build_flutter_android.ps1` (at least dry/verify steps or full local build) succeed with zero missing-path errors.

## Out of scope

- Full documentation, ADR, and `CONTEXT.md` rewrite (Ticket 12).
- Deleting `resources/key/` or `resources/qtsvfs/`.
