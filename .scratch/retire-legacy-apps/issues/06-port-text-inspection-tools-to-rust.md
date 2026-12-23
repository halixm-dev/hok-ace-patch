# Port text/config game-update inspection tools to `hokace-core`

Status: done
Phase: 2 (between Release +1 and Release +2)
Depends on: 05
Estimated budget: ~220k tokens

## Goal

Port the three Python-only text and config-bin game-update analysis tools (`tools/research/census_catalog.py`, `tools/research/lineup_bins.py`, and `tools/research/extra_text_candidates.py`) into `rust/hokace/core` binaries so game data updates never depend on `tools/*.py` or `resources/runtime/wxq_patch`.

## Scope

Reuse existing `hokace-core` modules (`qtsvfs`, `qts_relocate::read_raw`, `catalog`, `config_bin`, `lineup_codes`, `extra_text`, `pb_text`, `package_rebuild::extract_prime`, `languages`, `terminology`, `catalog_supplement`, `catalog_updates`) to implement:

1. **`census_catalog`** (`rust/hokace/core/src/bin/census_catalog.rs`, or subcommand under a single `inspect_data` binary):
   - Mirrors `tools/research/census_catalog.py` CLI (`--game`, `--apk`, `--work`, `--output`, optional `--overlay`).
   - Counts untranslated Chinese strings across catalogued text tables and allowed Official recommendation lineups (`0xF79FB1A213A9DA90`), excluding creator nicknames (`Provider`/`Author`) and reporting `unknown`, `chinese`, `lineups`, `tables`, and `refused` per language (`en`, `id`).
2. **`lineup_bins`** (`rust/hokace/core/src/bin/lineup_bins.rs`):
   - Mirrors `tools/research/lineup_bins.py` CLI (`--game`, `--prime`, `--out`).
   - Inspects the three lineup share-code config bins (`F79FB1A213A9DA90`, `6A2B886E5DCF22DC`, `C0C56FEFDCA0EA5D`) across prime and override layers, decodes `OSProto.OneLineup` share codes, checks deflate/base64 round trips and derived hashes, and emits `lineup-strings.json` and `lineup-bins.json`.
3. **`extra_text_candidates`** (`rust/hokace/core/src/bin/extra_text_candidates.rs`):
   - Mirrors `tools/research/extra_text_candidates.py` CLI (`--game`, optional `--candidate <hex>`).
   - Measures candidate config assets from `hokace-core::extra_text` against a game dump: locating packages, counting fields/distinct/covered/rewritten/planned strings without mutating any game or catalog files.

## Acceptance criteria

- [x] All three Rust binaries compile cleanly under `cargo build --locked --manifest-path rust/hokace/Cargo.toml -p hokace-core`.
- [x] Unit tests cover synthetic QtsVFS packages, lineup share-code decoding/round-trips, nickname exclusion, and candidate measurement (with zero external game dump required in CI).
- [x] If a local game dump is available during implementation, run a spot-check comparing Rust output JSON/report against the Python originals before closing. _(Verified offline with synthetic QtsVFS packages, synthetic APK prime layer, and synthetic config/lineup bins; no live game dump required in workspace.)_
- [x] `cargo test --locked --manifest-path rust/hokace/Cargo.toml -p hokace-core` and `cargo clippy` pass with zero warnings on the new binaries.

## Out of scope

- Porting `browse_assets.py` and `render_texture.py` (Ticket 07).
- Deleting the Python originals (Ticket 11).
