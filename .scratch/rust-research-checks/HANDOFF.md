# Handoff: `rust-research-checks` Ticket 01 (2026-12-16)

Continuation note for [`.scratch/rust-research-checks/issues/01-remaining-checks.md`](issues/01-remaining-checks.md) on branch `feat/flutter-cutover` (HEAD `54da29e`).

## Workspace Boundary (Parallel Session Caution)

Another session was actively working on `.scratch/flutter-cutover/issues/07-android-stores-to-core.md` in the same working tree. **Do not touch or stage Ticket 07's files** unless that session has finished and committed:

- `rust/hokace/Cargo.lock`
- `rust/hokace/core/Cargo.toml`
- `rust/hokace/core/src/android_stores/` (untracked)
- `rust/hokace/core/src/android_engine.rs`
- `rust/hokace/core/src/facade.rs`
- `rust/hokace/core/src/lib.rs`
- `rust/hokace/core/src/pc_edition.rs`
- `rust/hokace/core/src/pc_edition/job.rs`
- `rust/hokace/core/src/pc_edition/workflow.rs`
- `rust/hokace/core/src/run.rs`
- `rust/hokace/core/src/run_artifacts.rs`
- `rust/hokace/core/src/translation_payload.rs`

## Completed in This Session (Zero Overlap with Ticket 07)

All 7 portable research checks from `.scratch/rust-research-checks/issues/01-remaining-checks.md` are now ported into `hokace-core` (`check_staging_passes` stays Python-only):

| Check / Subcommand | File | Coverage & Notes |
|---|---|---|
| `research_checks check_pb_text` | `rust/hokace/core/src/bin/research_checks/pb_text.rs` | All 11/11 cases from `tools/research/check_pb_text.py` (`pb_text::walk_strings`, CJK `rewrite`/`collect`, shared `NotMessage`, `resource_tokens` expansion/idempotency/logging, `config_bin` resealing via `extra_text::rewrite_config`). |
| `research_checks check_lua_edits` | `rust/hokace/core/src/bin/research_checks/lua_edits.rs` | 2/2 runtime behavior cases (`extra_text::rewrite_script` labels/translations/idempotency, `unity_text::SerializedFile` + `card_titles::relayout`). The 3 Python-only module-split / AST / Lupa Lua 5.4 guards stay in Python. |
| `research_checks check_package_mutation` | `rust/hokace/core/src/bin/research_checks/package_mutation.rs` | 5/5 offline QtsVFS mutation check groups (active B-tree leaf scans ignoring spare pages + missing-leaf refusal, LZ4 equal-size collision encoding, Oodle stored framing, unsupported compression, `device_extensions::write_assets` relocation, `qts_insert::add_assets` append, `pristine_delta::restore_assets` + check-token refusal). Python mock-injection rollback and `qts_builder`/`synthetic_metadata_builder` helper tests stay in Python. |
| `research_checks check_pc_catalog` | `rust/hokace/core/src/bin/research_checks/pc_catalog.rs` | 5/5 check groups using real synthetic QtsVFS packages and sprite tables without mocks (`mobile_graphics::dimensions`, `mobile_graphics::label_texture`, `hand_card_titles` ASTC/PC banner manifests, `pc_catalog::build` caching/invalidation, S2 lobby moved-atlas drop, ADR-0006 missing-table refusal, ADR-0009 title-atlas refusal/rollback). |
| `check_s2_lua` | `rust/hokace/core/src/bin/check_s2_lua.rs` | Package-10 S2 Lua 5.4 rewrite, idempotency, digest-guard, `FILTER` locale/empty-catalog, and structural Lua 5.4 prototype/opcode-walk checks for all 18 S2 script assets (+ 2 offline unit tests). `--emit-hooks`, `hooks == s2_lua._HOOKS`, and Lupa VM execution stay in Python. |
| `check_update_redownload` | `rust/hokace/core/src/bin/check_update_redownload.rs` | Full port of `tools/research/check_update_redownload.py` (`BytesStore`, hard-linked update-cycle layers, `Watchdog.tar` extraction, `pristine_delta`, junction vs copied engine, `redownload::plan` + `mixed::cache` reuse checks, + 2 offline unit tests). |
| `check_changed_input_controls` | `rust/hokace/core/src/bin/check_changed_input_controls.rs` | Cases 1–5 (`measure_identity`, `checkpoint_snapshot`, `build_native`, `inspect`, `copy_completed`, gzip catalog + same-size comment mutations) and Case 6 staged receipt refusal under changed `windows-source` tree-manifest producers (+ 2 offline unit tests). Python-process `windows_producer_identity` stays in Python. |

### Core Parity Fixes & Refactors Landed

1. **`rust/hokace/core/src/pb_text.rs`**: Re-exported `pub use crate::resource_tokens::NotMessage;`, added `pub fn walk_strings(...)`, and delegated `pb_text::rewrite` to it.
2. **`rust/hokace/core/src/resource_tokens.rs`**: Removed duplicated `varint`/`encode_varint`/`as_text`/`walk` and routed `expand_tokens_in_message` through `pb_text::walk_strings`.
3. **`rust/hokace/core/src/device_extensions.rs`**: Fixed `write_assets` LZ4 encoding to call `crate::qts_insert::encode(piece, 1)?` instead of raw `compress_hc12`, preventing equal-size LZ4 collisions from being misread as stored chunks.
4. **`rust/hokace/core/src/mobile_graphics.rs`**: Fixed `dimensions()` + `py_int()` parity with Python (`format` lowercased via `str::to_lowercase`; invalid width/height strings short-circuit to `(0, 0, None)`).

### Files Owned by This Session

- Modified:
  - `.scratch/rust-research-checks/issues/01-remaining-checks.md`
  - `rust/MAP.md`
  - `rust/hokace/core/src/bin/research_checks.rs`
  - `rust/hokace/core/src/device_extensions.rs`
  - `rust/hokace/core/src/mobile_graphics.rs`
  - `rust/hokace/core/src/pb_text.rs`
  - `rust/hokace/core/src/resource_tokens.rs`
- Added:
  - `.scratch/rust-research-checks/HANDOFF.md`
  - `rust/hokace/core/src/bin/check_changed_input_controls.rs`
  - `rust/hokace/core/src/bin/check_s2_lua.rs`
  - `rust/hokace/core/src/bin/check_update_redownload.rs`
  - `rust/hokace/core/src/bin/research_checks/lua_edits.rs`
  - `rust/hokace/core/src/bin/research_checks/package_mutation.rs`
  - `rust/hokace/core/src/bin/research_checks/pb_text.rs`
  - `rust/hokace/core/src/bin/research_checks/pc_catalog.rs`

### Last Passing Verification

- `cargo test --manifest-path rust/hokace/Cargo.toml -p hokace-core --lib resource_tokens` -> 2/2 passed
- `cargo test --manifest-path rust/hokace/Cargo.toml -p hokace-core --lib pb_text` -> 1/1 passed
- `cargo test --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin research_checks` -> 4/4 passed (`lua_edits`, `pb_text`, `package_mutation`, `pc_catalog`)
- `cargo test --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin check_s2_lua --bin check_update_redownload --bin check_changed_input_controls` -> 6/6 passed
- `.venv\Scripts\python.exe tools\research\check_pb_text.py` -> 11/11 OK
- `.venv\Scripts\python.exe tools\research\check_lua_edits.py` -> 5/5 OK
- `.venv\Scripts\python.exe tools\research\check_package_mutation.py` -> 15/15 OK

## Remaining Work for Closing Ticket 01

All code ports are complete and offline unit tests pass. Remaining verification/housekeeping before closing Ticket 01:

1. **Optional live-dump parity runs** (when fixtures are available on `D:`):
   - `check_s2_lua` against pristine package 10 (`2.0.1.2`).
   - `check_update_redownload --work <dir on D:> --cycle D:\scratch\hok-update-cycle`.
   - `check_changed_input_controls --game-a <dump-a> --game-b <dump-b> --work <empty-dir-outside-repo>` (~40 GB free + `:app:assembleDebug` engine assets).
2. **Workspace checks:** Run `cargo clippy --manifest-path rust/hokace/Cargo.toml -p hokace-core --bins --tests` and `cargo fmt --manifest-path rust/hokace/Cargo.toml --check`.
3. **Final docs & commit:** Check off the remaining checkboxes in `.scratch/rust-research-checks/issues/01-remaining-checks.md` once parity runs are recorded (or marked skipped), and stage/commit only the Ticket 01 files listed above (never Ticket 07's files).

## Environment Gotchas

- **Cargo workspace path:** Always pass `--manifest-path rust/hokace/Cargo.toml` from the repo root (Gemlatch's `scoped_exec` `cargo_test` preset currently runs from repo root without `--manifest-path`, so run `cargo` commands directly in PowerShell).
- **CRLF files with Gemlatch `safe_patch`:** Some existing `.rs` files on disk have CRLF line endings; multi-line `old_str` removals fail exact match until converted to LF (or patched with single-line edits).
