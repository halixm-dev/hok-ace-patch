# Close Rust `research_checks` parity gaps & move staging contract to Rust

Status: done
Phase: 1 (before Release +1)
Depends on: none
Estimated budget: ~180k tokens

## Goal

Bring the Rust `hokace-core` repository-only check binaries to full parity with the 17 Python checks currently run in `.github/workflows/android.yml`, so Ticket 03 can extract a Rust-powered `.github/workflows/checks.yml` with zero loss of test coverage.

## Scope

1. **UI strings check (`rust/hokace/core/src/bin/research_checks/ui_strings.rs`):**
   - Port `_check_flutter` from `tools/research/check_ui_strings.py` (lines 197–229) so the Rust checker validates `flutter/lib/` string keys and placeholders against `resources/ui/strings.json` (and matches Python's `app/*.py` file list while `app/` still exists; legacy `app/`/`android/` scans will be dropped in Ticket 11).
   - Verify identical pass/fail behavior against `tools/research/check_ui_strings.py` on the current repo and on a synthetic broken-key test.
2. **References check (`rust/hokace/core/src/bin/research_checks/references.rs`):**
   - Sync the 3 missing `RETIRED_NAMES` entries from `tools/research/check_references.py` (`docs/agents/memory/README.md`, `docs/agents/memory/verification.md`, `docs/agents/memory/events/`).
   - Confirm output matches `tools/research/check_references.py` on the current repo.
3. **Staging contract docstring in Rust (`rust/hokace/core/src/build_device_patch.rs` + `research_checks/staging_contract.rs`):**
   - Add the canonical `build_patch` staging contract doc comment to `rust/hokace/core/src/build_device_patch.rs` (matching the exact sections/invariants checked by `check_staging_contract`).
   - Update `rust/hokace/core/src/bin/research_checks/staging_contract.rs` to validate the Rust `build_device_patch.rs` contract directly (and keep parity with `tools/build_device_patch.py` while it exists).
4. **Verify coverage for the remaining CI checks (`check_windows_repatch`, `check_continuation_controls`, `check_run_artifacts`):**
   - Audit `tools/research/check_windows_repatch.py` (15 cases) against existing Rust unit/integration tests in `hokace-core` and add any missing offline scenario assertions so `cargo test -p hokace-core` covers 100% of them.
   - Audit `tools/research/check_continuation_controls.py` against `rust/hokace/core/src/bin/compare_continuation_controls.rs` and add a self-check mode/test if any normalization/refusal cases are not yet executed by `cargo test` or the binary.
   - Update `research_checks/run_artifacts.rs` tracked-path ASCII check so it also checks `flutter/` and `rust/` (and make `app/`/`tools/` conditional or cleanly switchable in Ticket 11).

## Acceptance criteria

- [ ] `cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin research_checks -- check_ui_strings` scans `flutter/lib/` and matches `tools/research/check_ui_strings.py`.
- [ ] `research_checks check_references` includes all `RETIRED_NAMES` from Python and passes on the repo.
- [ ] `research_checks check_staging_contract` validates the staging contract in `rust/hokace/core/src/build_device_patch.rs` and passes.
- [ ] `research_checks check_run_artifacts` passes and checks ASCII paths across `flutter/`, `rust/`, `resources/` (plus `app/`/`tools/` while present).
- [ ] All offline scenarios from `check_windows_repatch.py` and `check_continuation_controls.py` are verified covered by `cargo test --manifest-path rust/hokace/Cargo.toml` and/or Rust check binaries.
- [ ] `cargo test --manifest-path rust/hokace/Cargo.toml` passes with 0 failures.

## Out of scope

- Creating `.github/workflows/checks.yml` (Ticket 03).
- Removing `app/`/`android/`/`tools/` checks from `ui_strings.rs` or `references.rs` (Ticket 11).
