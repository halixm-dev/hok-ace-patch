# `hokace-core` Primary Data Files

The JSON files in this directory are primary sources of truth edited directly in Rust:

- `extra_text.json`: extra-text allowlists, official fixes, script labels/edits/translations, and S2 Lua hook entries consumed by `hokace_core::extra_text`. Edit directly when updating rules (S2 hook bytecode entries can be regenerated with `tools/research/check_s2_lua.py --emit-hooks`).
- `title_sizes.json`: measured Secret Technique title dimensions consumed by `atlas_sprites layout` (`rust/hokace/core/src/bin/atlas_sprites/layout.rs`). Edit directly when title dimensions change.
- `pinyin.tsv.gz`: generated pinyin phrase and single-character table (`rust/generators/pinyin_table.py`).

Measured catalog table lists (`MODE_TABLE_COPIES`, `SEASON_TABLE_SUCCESSORS`, `EXTRA_TABLES`, and `YAO_ROWS`) live directly in `rust/hokace/core/src/catalog_updates.rs` as the primary source of truth.
