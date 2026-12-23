# Retire legacy apps and Python pipeline

Status: ready-for-agent

## Problem

The Flutter app (`flutter/`) on the shared Rust core (`rust/hokace/`) is now the primary release for Windows (PC edition and Android USB) and Android (on-device patching) ([Flutter cutover](../../docs/features/flutter-cutover.md)). The legacy PyInstaller Windows app (`app/`), Kotlin/Chaquopy Android app (`android/`), PyO3/JNI glue crates (`crates/`, `rust/*-rs`), duplicate Python translation pipeline (`tools/*.py`), upstream bytecode bundle (`resources/runtime/`), and migration parity harnesses (`rust/harness/`) remain in the repository.

Keeping those legacy layers alive forces double maintenance on game data updates, keeps repository-wide CI checks coupled to the legacy `.github/workflows/android.yml` workflow, and leaves active Flutter build inputs (signing lineage, branding PNGs, and license texts) hosted inside `android/`. Over the next two game update data releases, we want to freeze legacy updates, sunset legacy fallback downloads cleanly, relocate every shared dependency, and remove the legacy code from `master` without losing any game-update tooling, CI coverage, license compliance, or legacy-to-Flutter upgrade safety.

## Implementation decisions

Settled across two design rounds (Q1–Q11):

- **Removal scope (Q1):** Remove Layers 1 + 2: legacy apps and native glue (`app/`, `android/`, `crates/`, `rust/stale-blocks-rs/`, `rust/outside-ranges-rs/`, `rust/mean-abs-diff-rs/`, root `setup.bat`/`run.bat`/`build.bat`, legacy CI workflows `android.yml` and `windows.yml`, legacy `tools/ci/{build_android.ps1,install_debug.ps1}`), plus the Python translation pipeline (`tools/*.py`, `tools/block_scan/`), `resources/runtime/`, and `rust/harness/` + parity replay examples. Keep lightweight standalone build/authoring tools (`rust/generators/{flutter_ui,pinyin_table,casefold_table,json_errors}.py`, standalone `career_atlas/validate_assets.py`, decoupled `check_s2_lua.py`, and active `tools/ci/` scripts).
- **Two-release sunset cadence (Q2):**
  - **Freeze now:** No new feature or bugfix work in legacy apps.
  - **Release +1 (`2.1.4.8`, published 2026-12-22):** Final release attaching `hok-ace-patch-legacy-*` and `hok-ace-patch-codec-sources.zip`; communicate the final-fallback deprecation banner in release notes / Discord. (If any intermediate `2.1.4.x` hotfix is ever needed before `2.2.X.X`, follow the same catalog/supplement-only zero-legacy-code rule.)
  - **Release +2 (next game data update, `2.2.X.X`):** Flutter-only GitHub Release (`hok-ace-patch.apk`, `hok-ace-patch-windows-x64.exe`, `SHA256SUMS`); create annotated archive tag `legacy-final` on the last commit containing legacy code, then delete legacy code from `master`.
- **Keep legacy upgrade compatibility (Q3):** Retain `hokace-core`'s backward-compatible readers for legacy Kotlin Android saved state/journals/receipts, legacy delta promotion, and legacy Windows backup bootstrap, together with their sanitized fixtures (`kotlin_saved_state/`), so late upgraders continue to migrate cleanly.
- **Sunset communication (Q4):** Communicate via GitHub release notes, Discord release announcements, and `README.md` (including explicit guidance for legacy Windows PyInstaller users who have no in-app updater); do not modify legacy UIs to add deprecation banners.
- **Exit gates before deletion (Q5):** Require (1) passing the remaining ADR-029 live Wireless debugging device run (post-2026-12-19 Rust ADB shell JNI swap), (2) two consecutive public Flutter data-update releases with zero unresolved blocker regressions across Android (Shizuku/Root/Wireless, Kotlin→Flutter in-place upgrade) and Windows (PC Install/Switch/Restore, Android USB, Windows in-app self-update), and (3) green Rust-backed `.github/workflows/checks.yml` decoupled from `android.yml`.
- **Shared assets and license notices (Q6):** Relocate `patcher.lineage` to `flutter/android/signing/`, white branding PNGs to `resources/ui/branding/`, and active license texts + fresh Flutter/Rust `THIRD_PARTY.md` to `resources/notices/`. Bundle complete notices (`GPL-3.0.txt`, `oodle/NOTICE.md`, `astcenc/NOTICE`, `rustbcx/*`, `astc/LICENSE-MIT`, `Shizuku-API-MIT.txt`, `Apache-2.0.txt`, `Wireless-debugging-NOTICES.txt`) in both Flutter Windows and Flutter Android builds. Drop `app/make_icon.py`.
- **Rust-powered CI `checks.yml` (Q7):** Extract `.github/workflows/checks.yml` running `cargo test --manifest-path rust/hokace/Cargo.toml`, the Rust `hokace-core` check binaries, `python rust/generators/flutter_ui.py --check`, and `tools/ci/check_line_endings.py` with zero `pip install` (stdlib Python 3.12 only). Close the 4 small Rust check gaps (`ui_strings.rs` Flutter scanning, `references.rs` retired names, moving `build_patch` staging contract docstring to Rust, and `run_artifacts.rs` tracked paths / repatch & continuation coverage) before deleting legacy code.
- **Rust data files as primary source of truth (Q8):** Promote `rust/hokace/core/data/extra_text.json`, `rust/hokace/core/src/catalog_updates.rs`, and `rust/hokace/core/data/title_sizes.json` to direct sources of truth; drop `extra_text_tables.py`, `title_sizes.py`, and the Python-sync unit test.
- **Game-update inspection tools and fixtures (Q9):** Port `census_catalog.py`, `lineup_bins.py`, `extra_text_candidates.py`, `browse_assets.py`, and `render_texture.py` into `hokace-core` binaries; decouple `check_s2_lua.py` (`--emit-hooks` + Lupa Lua 5.4 VM mocks) to target `extra_text.json` + a Rust package-10 extractor; keep standalone `career_atlas/validate_assets.py`; relocate Rust-consumed fixtures out of `tools/research/` into `rust/hokace/core/fixtures/` and `resources/catalog_fixes/`.
- **Cleanups and docs (Q10):** Delete `rust/harness/`, parity replay examples (`*_replay.rs`), and legacy-coupled one-off probes in `tools/research/` (relying on `legacy-final` git tag + `docs/evidence/`); trim `requirements.txt` to minimal optional local authoring deps (`pillow`, `lupa`, `pypinyin`); close `.scratch/rust-research-checks/`; record `ADR-030` in `rust/DECISIONS.md` and update repo docs and `CONTEXT.md` files.

## Tickets

Every ticket is sliced for a single subsystem and balanced comfortably under a 300k-token execution budget.

### Phase 1 — Prep before Release +1 (safe now; keeps legacy fallback buildable)

| # | Ticket | Status | Depends on | Est. budget |
|---|---|---|---|---|
| 01 | [Relocate shared assets out of `android/` & close Flutter notice gaps](issues/01-relocate-android-assets-and-flutter-notices.md) | `done` | — | ~140k |
| 02 | [Close Rust `research_checks` parity gaps & move staging contract to Rust](issues/02-rust-checks-parity-and-staging-contract.md) | `done` | — | ~180k |
| 03 | [Extract standalone Rust-powered `.github/workflows/checks.yml`](issues/03-extract-rust-ci-checks-workflow.md) | `done` | 01, 02 | ~130k |
| 04 | [Prepare Release +1 sunset notice & Windows/Android migration docs](issues/04-release1-sunset-notes-and-migration-docs.md) | `done` | 01 | ~90k |

### Phase 2 — Prep between Release +1 and Release +2 (decouple `tools/*.py` & `resources/runtime/`)

| # | Ticket | Status | Depends on | Est. budget |
|---|---|---|---|---|
| 05 | [Promote Rust data files to source of truth & relocate Rust fixtures](issues/05-rust-source-of-truth-and-fixture-relocation.md) | `ready-for-agent` | 02 | ~160k |
| 06 | [Port text/config game-update inspection tools to `hokace-core`](issues/06-port-text-inspection-tools-to-rust.md) | `ready-for-agent` | 05 | ~220k |
| 07 | [Port texture game-update inspection tools to `hokace-core`](issues/07-port-texture-inspection-tools-to-rust.md) | `ready-for-agent` | 05 | ~200k |
| 08 | [Decouple `check_s2_lua.py` onto `extra_text.json` & Rust package-10 extract](issues/08-decouple-s2-lua-authoring-tool.md) | `ready-for-agent` | 05 | ~140k |

### Human exit gate (before Phase 3 cutover & deletion)

| # | Ticket | Status | Depends on | Est. budget |
|---|---|---|---|---|
| 09 | [Verify Q5 go/no-go exit gates (ADR-029 Wireless run + 2 Flutter releases)](issues/09-live-wireless-and-release-exit-gates.md) | `ready-for-human` | 03, 04 | ~50k |

### Phase 3 — Release +2 cutover, code deletion & documentation cleanup

| # | Ticket | Status | Depends on | Est. budget |
|---|---|---|---|---|
| 10 | [Switch `release.yml` & `release_notes.sh` to Flutter-only & tag `legacy-final`](issues/10-flutter-only-release-cutover-and-archive-tag.md) | `ready-for-agent` | 03, 09 | ~110k |
| 11 | [Delete legacy code trees, legacy CI workflows, harnesses & trim `requirements.txt`](issues/11-delete-legacy-code-and-workflows.md) | `ready-for-agent` | 06, 07, 08, 10 | ~240k |
| 12 | [Update docs, ADRs, context maps & close `.scratch/rust-research-checks/`](issues/12-update-docs-adrs-and-close-scratch.md) | `ready-for-agent` | 11 | ~190k |

## Out of scope

- Changing the `android-v<VERSION>` GitHub tag format (required by existing Android in-app updaters).
- Modifying legacy Kotlin or tkinter UIs to display deprecation banners.
- Removing `resources/key/` (game APK signing key) or `resources/qtsvfs/` (optional Tencent DLLs).
- Porting `rust/generators/{flutter_ui,pinyin_table,casefold_table,json_errors}.py`, `tools/research/career_atlas/validate_assets.py`, or Lupa Lua 5.4 VM execution in `check_s2_lua.py` to Rust.
- Removing `hokace-core`'s backward-compatible readers for legacy Kotlin/Windows saved state.
