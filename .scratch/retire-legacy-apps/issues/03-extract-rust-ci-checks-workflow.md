# Extract standalone Rust-powered `.github/workflows/checks.yml`

Status: done
Phase: 1 (before Release +1)
Depends on: 01, 02
Estimated budget: ~130k tokens

## Goal

Move repository-wide CI checks out of legacy `.github/workflows/android.yml` into a dedicated, Rust-powered `.github/workflows/checks.yml` workflow that runs with zero `pip install`, and wire `.github/workflows/release.yml` to gate on it directly.

## Scope

1. **Create `.github/workflows/checks.yml`:**
   - Triggers: `push` (`master`), `pull_request`, `workflow_dispatch`, `workflow_call`.
   - Runner: `windows-2022` (matching `flutter-windows.yml`, with Rust toolchain + Cargo cache + Python 3.12 stdlib only — zero `pip install -r requirements.txt`).
   - Run all repository-only verification steps (collecting failures across checks before exiting non-zero, matching the current `android.yml` ergonomics):
     - `cargo test --locked --manifest-path rust/hokace/Cargo.toml`
     - Rust check binaries (built once via `cargo build --locked --manifest-path rust/hokace/Cargo.toml -p hokace-core --bins` or targeted `--bin` list, then executed):
       - `research_checks check_ui_strings`
       - `research_checks check_staging_contract`
       - `research_checks check_references`
       - `research_checks check_run_artifacts`
       - `research_checks check_pb_text`
       - `research_checks check_lua_edits`
       - `research_checks check_package_mutation`
       - `research_checks check_pc_catalog`
       - `make_language_payloads --check`
       - `atlas_sprites labels --check`
       - `check_pristine_delta`
       - `check_btree_split`
       - `check_append`
       - `check_windows_checkpoints`
       - `check_windows_controls`
       - `check_windows_file_transaction`
       - `check_windows_recovery`
       - `check_windows_signing`
       - `check_graphics`
       - `compare_continuation_controls` (or its self-check subcommand from Ticket 02)
     - `python rust/generators/flutter_ui.py --check`
     - `python tools/ci/check_line_endings.py`
2. **Update `.github/workflows/release.yml`:**
   - Add `checks: uses: ./.github/workflows/checks.yml` and include `checks` in `release.needs` (alongside `flutter-android`, `flutter-windows`, and the temporary Release +1 `legacy-android`/`legacy-windows` jobs).
3. **Clean up `.github/workflows/android.yml`:**
   - Keep `android.yml`'s legacy `build` job untouched for Release +1; remove its duplicated `checks` job (or document clearly that `checks.yml` is now the authoritative repo-checks gate).

## Acceptance criteria

- [ ] `.github/workflows/checks.yml` exists, installs no pip packages, and runs all listed Rust tests/binaries plus `flutter_ui.py --check` and `check_line_endings.py`.
- [ ] Every command in `checks.yml` is verified locally (same invocation order) and passes.
- [ ] `.github/workflows/release.yml` calls `checks.yml` directly in `needs`.
- [ ] `flutter-android.yml` and `flutter-windows.yml` remain green; `android.yml` still builds the Release +1 legacy APK cleanly.
- [ ] `research_checks check_references` passes.

## Out of scope

- Dropping `legacy-android` or `legacy-windows` from `release.yml` (Ticket 10, at Release +2).
- Deleting `android.yml` or `windows.yml` (Ticket 11).
