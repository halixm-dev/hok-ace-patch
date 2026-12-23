# Port texture game-update inspection tools to `hokace-core`

Status: ready-for-agent
Phase: 2 (between Release +1 and Release +2)
Depends on: 05
Estimated budget: ~200k tokens

## Goal

Port the two Python-only texture inspection and diagnosis tools (`tools/research/browse_assets.py` and `tools/research/render_texture.py`) into `rust/hokace/core` binaries so diagnosing untranslated or resized game textures during updates requires zero `tools/*.py`, `resources/runtime/wxq_patch`, or Pillow/codec wheels.

## Scope

Reuse existing `hokace-core` (`qtsvfs`, `qts_relocate::read_raw`, `catalog`, `mobile_graphics`) and `hokace-codecs` (ASTC/BC7/PC texture decode + PNG encode) to implement:

1. **`render_texture`** (`rust/hokace/core/src/bin/render_texture.rs`):
   - Mirrors `tools/research/render_texture.py` CLI (`--hash`, `--game`, `--size`, `--geometry <WxH@BxB>`, `--catalog`, `--out`).
   - Renders catalog payloads (PC BC7/RGBA32 formats) and device ASTC textures (by hash or matching raw byte size at explicit or inferred geometry) to top-down PNG files.
2. **`browse_assets`** (`rust/hokace/core/src/bin/browse_assets.rs`):
   - Mirrors `tools/research/browse_assets.py` CLI (`--game`, `--sizes`, `--diagnose`, `--candidates <size>`, `--package <id> --geometry <WxH@BxB>`, `--guess`, `--index <json>`, `--rebuild-index`, `--out`).
   - Builds/caches the index of `(package, hash, uncompressed size)` across `WXQ_Data/Package/builtin` without reading shards, enumerates plausible ASTC block geometries (respecting aspect ratio bounds), scores coherence for `--guess`, and writes rendered PNGs/contact sheets to `--out`.

## Acceptance criteria

- [ ] Both Rust binaries compile cleanly under `cargo build --locked --manifest-path rust/hokace/Cargo.toml -p hokace-core`.
- [ ] Unit tests cover geometry parsing (`WxH@BxB`), candidate factorization/aspect filtering, synthetic QtsVFS size indexing, catalog payload decoding, ASTC decoding, and PNG output without requiring a local game dump.
- [ ] `cargo test --locked --manifest-path rust/hokace/Cargo.toml -p hokace-core` and `cargo clippy` pass cleanly.

## Out of scope

- Replacing standalone `tools/research/career_atlas/validate_assets.py` (stays standalone Pillow/JSON).
- Deleting the Python originals (Ticket 11).
