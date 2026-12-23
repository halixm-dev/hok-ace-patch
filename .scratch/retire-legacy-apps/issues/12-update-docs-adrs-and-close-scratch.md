# Update docs, ADRs, context maps & close `.scratch/rust-research-checks/`

Status: ready-for-agent
Phase: 3 (final cleanup)
Depends on: 11
Estimated budget: ~190k tokens

## Goal

Update all repository documentation, context guides, runbooks, and ADRs to reflect the Flutter + Rust-only repository layout, close `.scratch/rust-research-checks/`, promote this spec to `docs/features/retire-legacy-apps.md`, and pass `research_checks check_references` with zero broken links.

## Scope

1. **Record `ADR-030` in `rust/DECISIONS.md`:**
   - Document the retirement of the legacy Kotlin/Chaquopy Android app, PyInstaller Windows app, PyO3/JNI glue crates, Python translation pipeline, `resources/runtime/`, and Python CI checks (with `legacy-final` archive tag, Rust-powered `checks.yml`, relocated `flutter/android/signing/`, `resources/ui/branding/`, `resources/notices/`, and retained legacy-upgrade readers in `hokace-core`).
2. **Update top-level & area guides:**
   - `AGENTS.md` and `CONTEXT.md`: remove rows/rules pointing to deleted `app/`, `android/`, `crates/`, `tools/build_device_patch.py`; point the staging contract rule at `rust/hokace/core/src/build_device_patch.rs`; describe the Flutter + Rust core layout and minimal optional Python authoring tools.
   - `README.md` & `SECURITY.md`: reflect Flutter-only releases, `resources/notices/THIRD_PARTY.md`, `flutter/android/signing/patcher.lineage`, and Rust-based dev/check commands.
   - `docs/CONTEXT.md`, `tools/CONTEXT.md`, `rust/CONTEXT.md`, `resources/CONTEXT.md`, `rust/MAP.md`, and `docs/features/flutter-cutover.md` (clear its `### Still owed` items).
3. **Update runbooks (`docs/runbooks/`):**
   - `release.md`: Flutter-only `release.yml`, `checks.yml`, two release assets (`hok-ace-patch.apk`, `hok-ace-patch-windows-x64.exe`) + `SHA256SUMS`.
   - `verify-changes.md`: replace Python `tools/research/check_*.py` commands with `cargo test` and Rust `hokace-core` check binary invocations; remove legacy PyInstaller `--selftest` commands.
   - `build-from-source.md`, `device-cycle.md`, `pc-cycle.md`, `diagnose-untranslated.md`: remove `setup.bat`/`run.bat`/`build.bat` and Python pipeline commands, pointing to `hokace-cli` and Rust inspection binaries (`census_catalog`, `lineup_bins`, `extra_text_candidates`, `browse_assets`, `render_texture`).
4. **Close finished `.scratch/` work:**
   - Fold final Wave 9 closure notes into `rust/MAP.md`, delete `.scratch/rust-research-checks/`, and update `.scratch/CONTEXT.md`.
   - Promote `.scratch/retire-legacy-apps/` to `docs/features/retire-legacy-apps.md` following `docs/agents/issue-tracker.md` (`## Report`, `## [S1] Problem`, `## [S2] Design`, `## [S3] Out of Scope`) and remove `.scratch/retire-legacy-apps/` in the closing commit.

## Acceptance criteria

- [ ] `ADR-030` recorded in `rust/DECISIONS.md`.
- [ ] `research_checks check_references` passes with zero broken links and zero references to retired files.
- [ ] `research_checks check_staging_contract`, `check_ui_strings`, `check_run_artifacts`, `python rust/generators/flutter_ui.py --check`, and `python tools/ci/check_line_endings.py` all pass.
- [ ] `.scratch/rust-research-checks/` is closed and `.scratch/retire-legacy-apps/` is promoted to `docs/features/retire-legacy-apps.md`.
- [ ] Full `.github/workflows/checks.yml` command list passes cleanly locally.

## Out of scope

- Rewriting historical dated evidence entries in `docs/evidence/` or `docs/lab-notebook.md` (leave historical evidence intact; add any necessary `RETIRED_NAMES` exemptions only if historical links are explicitly intentional).
