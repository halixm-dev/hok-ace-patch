# Promote Rust data files to source of truth & relocate Rust fixtures

Status: ready-for-agent
Phase: 2 (between Release +1 and Release +2)
Depends on: 02
Estimated budget: ~160k tokens

## Goal

Sever every compile-time, test-time, and generator dependency that `rust/hokace/` and `rust/generators/` currently have on `tools/*.py`, `tools/research/fixtures/`, `tools/research/catalog_*.json`, and `resources/runtime/`, while preserving all legacy-upgrade compatibility readers and fixtures in `hokace-core`.

## Scope

1. **Promote Rust data files to direct primary sources of truth (Q8):**
   - `rust/hokace/core/data/extra_text.json`: remove `rust/generators/extra_text_tables.py` (which imported `tools/{extra_text,lua_edits,s2_lua}.py` + `resources/runtime/`). Add a short README/comment explaining that `extra_text.json` is edited directly (with `check_s2_lua.py --emit-hooks` updating S2 hook bytecode after Ticket 08).
   - `rust/hokace/core/src/catalog_updates.rs`: remove the `measured_tables_match_the_python_lists` unit test that reads `tools/catalog_updates.py`; keep all behavior and table-admission unit tests intact.
   - `rust/hokace/core/data/title_sizes.json`: remove `rust/generators/title_sizes.py` (which imported `tools/research/atlas_sprites.py`); keep `title_sizes.json` as primary data consumed by Rust `atlas_sprites`.
   - Keep the 4 standalone Python generators that have zero legacy imports: `rust/generators/flutter_ui.py`, `pinyin_table.py`, `casefold_table.py`, and `json_errors.py`.
2. **Relocate Rust-consumed fixtures out of `tools/research/` (Q9):**
   - Move `tools/research/fixtures/kotlin_saved_state/` → `rust/hokace/core/fixtures/kotlin_saved_state/` (preserving all 12 sanitized Kotlin-to-Flutter upgrade/downgrade fixtures per Q3) and update `rust/hokace/core/src/android_stores/boundary_fixtures.rs`.
   - Move `tools/research/fixtures/run_artifacts/vectors.json` → `rust/hokace/core/fixtures/run_artifacts/vectors.json` and update `include_str!` / path lookups in `rust/hokace/core/src/run_artifacts.rs`, `rust/hokace/core/src/android_stores/receipts.rs`, and `rust/hokace/core/src/bin/research_checks/run_artifacts.rs`.
   - Move `tools/research/fixtures/` graphics binaries (`*.bin`, `*_rects.json`) → `rust/hokace/core/fixtures/graphics/` and update `rust/hokace/core/src/bin/check_graphics.rs`.
   - Move `tools/research/catalog_{additions,rewrites,english_fixes}.json` → `resources/catalog_fixes/` and update `rust/hokace/core/src/bin/apply_catalog_fixes.rs` (plus `tools/research/apply_catalog_fixes.py` path if still present before Ticket 11).
3. **Verify legacy-upgrade compatibility preservation (Q3):**
   - Confirm all Kotlin saved-state boundary tests (`android_stores::boundary_fixtures`), legacy delta promotion tests, and legacy Windows backup bootstrap tests pass unchanged.
4. **Convert the 6 remaining Python-harness suites to standalone offline Rust checks:**
   - Replace the 6 suites still running in `.github/workflows/android.yml`'s `legacy-checks` job (`check_append` synthetic tests and the 5 `check_windows_*` parity binaries: `check_windows_checkpoints`, `check_windows_controls`, `check_windows_file_transaction`, `check_windows_recovery`, `check_windows_signing`) with standalone offline Rust tests or zero-arg checks in `.github/workflows/checks.yml` before Ticket 11 deletes `android.yml`.

## Acceptance criteria

- [ ] `grep` across `rust/hokace/core/src/` and `rust/generators/` shows zero references to `tools/*.py`, `tools/research/fixtures/`, `tools/research/catalog_*.json`, or `resources/runtime/` (outside the check binaries explicitly scheduled for Ticket 11's path cleanup: `check_android_platform.rs`, `check_changed_input_controls.rs`, `check_update_redownload.rs`, and `research_checks/{ui_strings,references}.rs`).
- [ ] `rust/generators/extra_text_tables.py` and `rust/generators/title_sizes.py` are deleted; `flutter_ui.py`, `pinyin_table.py`, `casefold_table.py`, and `json_errors.py` remain intact.
- [ ] `cargo test --locked --manifest-path rust/hokace/Cargo.toml` passes (including all 12 `kotlin_saved_state` fixtures and `run_artifacts` vectors).
- [ ] Rust binaries `apply_catalog_fixes`, `check_graphics`, `atlas_sprites labels --check`, and `research_checks check_run_artifacts` all pass.
- [ ] Standalone offline Rust tests or zero-arg checks in `.github/workflows/checks.yml` cover the 6 remaining suites (`check_append` synthetic tests and `check_windows_{checkpoints,controls,file_transaction,recovery,signing}`) before Ticket 11 deletes `android.yml`.

## Out of scope

- Porting the 5 game-update inspection tools (Tickets 06–07).
- Decoupling `check_s2_lua.py` (Ticket 08).
- Deleting `tools/*.py` or `resources/runtime/` (Ticket 11).
