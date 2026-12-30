---
feature: retire-legacy-apps
status: delivered; legacy trees archived at legacy-final and removed from master
updated: 2026-12-23
---

# Retire legacy apps and Python pipeline

## Report

### What landed

The legacy Python, Kotlin/Chaquopy, and PyO3 layers have been retired from `master`, leaving the Flutter app (`flutter/`) on the shared Rust core (`rust/hokace/`) as the sole supported implementation (ADR-030):

- **Shared assets relocated and notices completed (Ticket 01):** Moved `patcher.lineage` to `flutter/android/signing/`, white UI branding PNGs to `resources/ui/branding/`, and active license texts plus the Flutter/Rust `THIRD_PARTY.md` to `resources/notices/`. Bundled complete third-party notices in both Flutter Windows and Flutter Android releases.
- **Standalone Rust CI checks (Tickets 02–03):** Closed the remaining Rust `research_checks` gaps (`ui_strings.rs` Flutter scanning, `references.rs` retired-path enforcement, moving the `build_patch` staging contract doc comment into `rust/hokace/core/src/build_device_patch.rs`, and `run_artifacts.rs` tracked paths) and extracted standalone Rust-powered [`.github/workflows/checks.yml`](../../.github/workflows/checks.yml) requiring no `pip install`.
- **Two-release sunset and Flutter-only cutover (Tickets 04, 09, 10):** Shipped Release +1 (`2.1.4.8`, 2026-12-22) as the final legacy fallback release with migration notes; verified the ADR-029 live Wireless debugging run and two public Flutter releases; cut `.github/workflows/release.yml` and `tools/ci/release_notes.sh` over to Flutter-only assets (`c6c59bb`); and created annotated archive tag `legacy-final` at `d153a7d`.
- **Rust source of truth and inspection tools (Tickets 05–08):** Promoted `rust/hokace/core/data/extra_text.json`, `rust/hokace/core/src/catalog_updates.rs`, and `rust/hokace/core/data/title_sizes.json` to direct sources of truth; relocated Rust-consumed fixtures to `rust/hokace/core/fixtures/` and `resources/catalog_fixes/`; ported `census_catalog`, `lineup_bins`, `extra_text_candidates`, `browse_assets`, and `render_texture` into `hokace-core` binaries; and decoupled `tools/research/check_s2_lua.py` onto `extra_text.json` and Rust package-10 extraction.
- **Legacy tree deletion (Ticket 11, `14549b2`):** Removed 913 files (~131k lines) across `app/`, `android/`, `crates/`, `rust/{stale-blocks-rs,outside-ranges-rs,mean-abs-diff-rs,harness,PORT_MAP.md,app-cases}`, parity replay examples (`*_replay.rs`), `tools/*.py`, `tools/{block_scan,tests}/`, legacy `tools/research/*.py`, `resources/runtime/`, `.github/workflows/{android,windows}.yml`, legacy `tools/ci/{build_android.ps1,install_debug.ps1}`, and root `setup.bat`/`run.bat`/`build.bat`, and trimmed `requirements.txt` to optional local authoring dependencies.
- **Retained upgrade compatibility and narrow Python tools:** Kept `hokace-core`'s backward-compatible legacy Kotlin and Windows saved-state upgrade readers and sanitized `rust/hokace/core/fixtures/kotlin_saved_state/` fixtures. Retained only `rust/generators/{flutter_ui,pinyin_table,casefold_table}.py`, `tools/ci/check_line_endings.py`, `tools/research/check_s2_lua.py`, and `tools/research/career_atlas/validate_assets.py`. **These were retired on 2026-12-30:** `flutter_ui` and `check_line_endings` are now `hokace-devtools` binaries, `check_s2_lua` is `hokace-luacheck` (Lua 5.4 through `mlua`), and the rest were deleted with their committed output kept.
- **Documentation, ADR-030, and checker closure (Ticket 12):** Recorded `ADR-030` in `rust/DECISIONS.md`, folded Wave 9 closure into `rust/MAP.md`, updated all active docs, context maps, and runbooks to live Rust/Flutter commands, and updated `research_checks check_references` to enforce retired-path hygiene on active docs while exempting historical archives.

## [S1] Problem

After the [Flutter cutover](flutter-cutover.md), the Flutter app (`flutter/`) on the shared Rust core (`rust/hokace/`) became the primary release for Windows (PC edition and Android USB) and Android (on-device patching), while the legacy PyInstaller Windows app (`app/`), Kotlin/Chaquopy Android app (`android/`), PyO3/JNI glue crates (`crates/`, `rust/*-rs`), duplicate Python translation pipeline (`tools/*.py`), upstream bytecode bundle (`resources/runtime/`), and migration parity harnesses (`rust/harness/`) stayed in the repository.

Keeping those legacy layers alive forced double maintenance on game data updates, kept repository-wide CI checks coupled to the legacy `.github/workflows/android.yml` workflow, and left active Flutter build inputs (signing lineage, branding PNGs, and license texts) hosted inside `android/`. The goal was to freeze legacy updates, sunset legacy fallback downloads cleanly across two releases, relocate every shared dependency, and remove the legacy code from `master` without losing game-update tooling, CI coverage, license compliance, or legacy-to-Flutter upgrade safety.

## [S2] Design

- **Removal scope:** Remove legacy apps and native glue (`app/`, `android/`, `crates/`, `rust/*-rs`, root `.bat` launchers, legacy workflows `android.yml` and `windows.yml`, legacy `tools/ci/{build_android.ps1,install_debug.ps1}`), the Python translation pipeline (`tools/*.py`, `tools/block_scan/`, `tools/tests/`), `resources/runtime/`, and `rust/harness/` + parity replay examples. Keep lightweight standalone build/authoring tools (`rust/generators/{flutter_ui,pinyin_table,casefold_table}.py`, `tools/ci/check_line_endings.py`, standalone `tools/research/career_atlas/validate_assets.py`, decoupled `tools/research/check_s2_lua.py`, and active `tools/ci/` scripts).
- **Two-release sunset cadence:** Freeze legacy code; ship Release +1 (`2.1.4.8`) as the final fallback release with sunset notices; switch Release +2 (`c6c59bb`) to Flutter-only downloads (`hok-ace-patch.apk`, `hok-ace-patch-windows-x64.exe`, `SHA256SUMS`), create annotated archive tag `legacy-final` (`d153a7d`), and delete legacy code from `master`.
- **Retained legacy upgrade compatibility:** Keep `hokace-core`'s backward-compatible readers for legacy Kotlin Android saved state/journals/receipts, legacy delta promotion, and legacy Windows backup bootstrap alongside their sanitized `kotlin_saved_state/` fixtures.
- **Exit gates before deletion:** Require passing the ADR-029 live Wireless debugging run, two consecutive public Flutter releases with zero unresolved blocker regressions across Android and Windows, and green Rust-backed `.github/workflows/checks.yml` decoupled from `android.yml`.
- **Shared assets and notices:** Relocate `patcher.lineage` to `flutter/android/signing/`, white branding PNGs to `resources/ui/branding/`, and active license texts + Flutter/Rust `THIRD_PARTY.md` to `resources/notices/`.
- **Rust source of truth and tooling:** Promote `extra_text.json`, `catalog_updates.rs`, and `title_sizes.json` to direct sources of truth; port game-update inspection tools into `hokace-core` binaries; decouple `check_s2_lua.py`; relocate Rust-consumed fixtures out of `tools/research/`; and close `.scratch/rust-research-checks/` into `rust/MAP.md`.

## [S3] Out of Scope

- Changing the `android-v<VERSION>` GitHub tag format (required by existing Android in-app updaters).
- Modifying legacy Kotlin or tkinter UIs to display deprecation banners.
- Removing `resources/key/` (game APK signing key) or `resources/qtsvfs/` (optional Tencent DLLs).
- Porting the remaining Python scripts to Rust (done later, on 2026-12-30).
- Removing `hokace-core`'s backward-compatible readers for legacy Kotlin/Windows saved state.

See [ADR-030](../../rust/DECISIONS.md#adr-030-retire-legacy-python-kotlin-and-pyo3-trees-rust--flutter-is-the-sole-implementation), [Rust migration map](../../rust/MAP.md), and [Flutter cutover](flutter-cutover.md).
