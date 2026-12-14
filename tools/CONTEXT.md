# Translation pipeline

## Inputs

- Working inputs are the pristine game data and, for mobile prime-only content, the cached APK. Read [resources](../resources/CONTEXT.md) before editing catalogs or art.
- Start in [build_device_patch.py](build_device_patch.py) and read the `build_patch` docstring before a mobile pipeline change. Update it in the same edit. For the PC catalog, start in [pc_catalog.py](pc_catalog.py) and [engine_hooks.py](engine_hooks.py) and read the [PC rules](../app/CONTEXT.md#pc-edition-rules).

## Process

1. Use the `build_patch` docstring for the order and gating of mobile passes. See [languages.py](languages.py) and [terminology.py](terminology.py) for catalog selection and naming.
2. Use the entry point for the pass you are changing.

| Pass | Entry points |
|---|---|
| Package append, relocation, or optional builder | [qts_insert.py](qts_insert.py), [qts_relocate.py](qts_relocate.py), [package_rebuild.py](package_rebuild.py), [qts_builder.py](qts_builder.py) |
| Textures | [mobile_graphics.py](mobile_graphics.py), [device_extensions.py](device_extensions.py), [sprite_table.py](sprite_table.py), [block_scan](block_scan/) |
| Lua and config | [extra_text.py](extra_text.py), [lua_edits.py](lua_edits.py), [pb_text.py](pb_text.py), [unity_text.py](unity_text.py), [lineup_codes.py](lineup_codes.py), [config_bin.py](config_bin.py) |

## Outputs

- The mobile run returns the staging summary and writes staged payloads in the chosen output directory. The PC catalog feeds the Windows child job.

## Check

- Run `tools/research/check_staging_contract.py` for the staging contract. For texture changes, run `.venv\Scripts\python.exe tools\research\check_graphics.py` with an optional `--game <game-dir>`. For native parity, use [crates](../crates/CONTEXT.md) and [Rust ports](../rust/CONTEXT.md).
- Run offline staging from the root against a dump. Include `--apk` for prime-only content. The builder is needed only if `REBUILD_PACKAGES` names a package.

```bat
.venv\Scripts\python.exe tools\build_device_patch.py --runtime resources\runtime --game <game-dir> ^
    --catalog resources\catalog --work <work-dir> --output <out-dir> ^
    --apk <path>\installed.apk
```

## Text and asset rules

- **Catalog only**: the text pass stages the catalog's tables and nothing else (`_drop_uncatalogued_tables`). A mode's copy of catalog tables joins them only once measured onto `catalog_updates.MODE_TABLE_COPIES` (ACE Quick Match's two card tables), admitted as the catalog loads. ([prime-only-append](../docs/features/prime-only-append.md))
- **Allowlist**: a config bin is translated only once a device cycle clears it onto `extra_text.SAFE_ASSETS` (two today, the Official recommendation lineup bin and the Super Weekend room perks bin). `--cycle-asset` enables one `CANDIDATE_ASSETS` hash per run; `tools/extra_text.py` records each withdrawn hash with its failing screen. ([ADR 0004](../docs/adr/0004-the-allowlist-is-the-only-gate-for-config-bins.md), [extra-text-cycles](../docs/features/extra-text-cycles.md))
- **Uncatalogued config bins** are never rewritten, not even re-pointed at identical length. ([ADR 0005](../docs/adr/0005-never-rewrite-an-uncatalogued-config-bin.md))
- **Card dictionaries** keep their chunk size and gain chunks only with keys in `device_extensions.NATIVE_CHUNK_KEYS`; unknown layouts are refused and reported. No text table gains rows past its existing chunks. ([prime-only-append](../docs/features/prime-only-append.md))
- **Both data layers**: check the override layer and the prime layer before calling an asset unreachable. ([diagnose-untranslated](../docs/runbooks/diagnose-untranslated.md))
- **Aliases**: an entry joins `mobile_graphics.DEVICE_REVISIONS` only on a measured match, never by guess. ([texture-translation](../docs/features/texture-translation.md))

## Pipeline rules

- **Append, not rebuild**: `REBUILD_PACKAGES` stays empty (package `21` in particular); prime-only content reaches the override layer by append. ([ADR 0003](../docs/adr/0003-reach-prime-only-content-by-append-not-rebuild.md))
- **Append pass** rewrites nothing it did not add, keeps the read-back through `QtsPackage`, stays idempotent, and reports a full B-tree leaf (`TreeFull`) in `append_skipped` instead of failing the run. A new asset kind it may carry goes into `package_rebuild.make_transform`. ([prime-only-append](../docs/features/prime-only-append.md))
- **APK gating**: without the APK a run still succeeds and leaves prime-only content Chinese; check the log for the `added from the APK` lines. ([prime-rebuild](../docs/features/prime-rebuild.md))
- **Reading chunks**: `qts_relocate.read_raw` follows each chunk's own framing, not the entry's compression id. A rebuild omits entries with no bytes (`entries_without_bytes`) but aborts on bytes that will not decode. ([prime-rebuild](../docs/features/prime-rebuild.md))
- **Regioned atlas**: placed by the device's sprite table; a missing table or a resized region refuses the texture, a region whose sprite the table dropped is left out, and nothing falls back to the PC offsets. ([ADR 0006](../docs/adr/0006-place-a-regioned-atlas-by-the-sprite-table.md), [texture-translation](../docs/features/texture-translation.md))
- **Skipped textures**: a texture `english_raw` cannot handle returns `None` and counts as skipped, never raised. `splice_label` stays idempotent. ([texture-translation](../docs/features/texture-translation.md))
- **Counters**: the GUI shows untranslated counts beside `count_translated`'s `(text tables, textures)` (see the staging contract).
- **Terminology table**: one game keyword reads one way, the default name (`夺取` is *Steal*, never the community *Plunder*). It applies in memory as the catalog loads. Add a term only with its variants measured on both catalogs. ([terminology-table](../docs/features/terminology-table.md))
- **Tokens**: `{Energy}`/`{LordExp}`/`{LordHp}` are expanded in the staged replacements by `resource_tokens.expand_tokens`; the catalog keeps the tokens. ([resource-token-expansion](../docs/features/resource-token-expansion.md))
- **Update strings**: strings a data update adds come from the supplement (`resources/catalog_supplement/texts.json`, one section per update, loaded by `tools/catalog_supplement.py`), only where the catalog has no entry, and must pass `adaptive.validate_translation`.
