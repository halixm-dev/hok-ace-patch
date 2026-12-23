# Decouple `check_s2_lua.py` onto `extra_text.json` & Rust package-10 extract

Status: ready-for-agent
Phase: 2 (between Release +1 and Release +2)
Depends on: 05
Estimated budget: ~140k tokens

## Goal

Decouple `tools/research/check_s2_lua.py` (`--emit-hooks` Lua 5.4 bytecode compilation and Lupa VM mock execution) from `tools/*.py` and `resources/runtime/wxq_patch`, so S2/S3 Lua hook authoring continues working smoothly after legacy Python pipeline deletion.

## Scope

1. **Rust package-10 Lua script extractor helper:**
   - Extend `rust/hokace/core/src/bin/check_s2_lua.rs` with a `--dump-scripts <pkg10-dir> --out <dir>` mode (or emit JSON/raw Lua bytecode files per script hash) using `hokace-core`'s `qtsvfs` + `qts_relocate::read_raw` and `extra_text::s2_lua`, so Python never imports `wxq_patch.qtsvfs` or `tools/qts_relocate.py`.
2. **Refactor `tools/research/check_s2_lua.py`:**
   - Remove all `sys.path` insertions for `tools/` and `resources/runtime/`, and remove imports of `lua_edits`, `s2_lua`, `engine_hooks`, `qts_relocate`, and `wxq_patch`.
   - Read current hook hex blobs and script asset hashes directly from `rust/hokace/core/data/extra_text.json`.
   - Update `--emit-hooks` (and add `--write-extra-text` or print clean JSON entries) to emit hook bytecode directly in `rust/hokace/core/data/extra_text.json` format, verifying round-trip consistency against `extra_text.json`.
   - For package-10 live verification in Lupa, accept pre-extracted script files or invoke `cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin check_s2_lua -- --dump-scripts ...` automatically.
3. **Verify standalone authoring scripts:**
   - Confirm `tools/research/career_atlas/validate_assets.py` runs with zero imports from `tools/` or `resources/runtime/` (already standalone Pillow/JSON; add a quick check note).

## Acceptance criteria

- [ ] `tools/research/check_s2_lua.py` has zero imports from `tools/`, `app/`, or `resources/runtime/`.
- [ ] `.venv\Scripts\python.exe tools\research\check_s2_lua.py --emit-hooks` (with `lupa` installed) matches the hook bytecode currently stored in `rust/hokace/core/data/extra_text.json`.
- [ ] `cargo test --locked --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin check_s2_lua` passes, including the new script-extraction helper test on a synthetic package.
- [ ] `tools/research/career_atlas/validate_assets.py` passes standalone smoke check.

## Out of scope

- Porting Lua 5.4 bytecode compilation or Lupa VM execution to Rust.
- Deleting `tools/s2_lua.py` or `tools/lua_edits.py` (Ticket 11).
