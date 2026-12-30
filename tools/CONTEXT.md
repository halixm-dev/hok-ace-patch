# Build, CI, and remaining tooling

The translation pipeline now lives in [`rust/hokace/core/`](../rust/hokace/core/) (ADR-030; see [Rust workspace](../rust/CONTEXT.md)). `tools/` holds CI build/signing scripts, UI screenshot capture, and the remaining narrow research helpers.

## Contents

| Path | Role |
|---|---|
| `tools/capture_ui_screenshots.ps1` | Renders the Flutter desktop PC, USB, Android, and shell UI states into `flutter/build/ui_screenshots/index.html` |
| `tools/ci/build_flutter_windows.ps1` | Builds, smoke-tests, and packages the Flutter Windows single-file portable exe (`artifacts/hok-ace-patch-windows-x64.exe`) |
| `tools/ci/build_flutter_android.ps1` | Cross-compiles Rust libraries, builds the arm64 Flutter Android APK (`artifacts/hok-ace-patch.apk`), and verifies 16 KiB ELF/ZIP alignment and zero Python entries |
| `tools/ci/sign_android.ps1` | Signs an Android APK with the v3 release keystore and `flutter/android/signing/patcher.lineage` |
| `tools/ci/android_version_code.ps1` | Derives the numeric Android `versionCode` from `VERSION` |
| `tools/ci/check_bridge_codegen.ps1` | Verifies `flutter_rust_bridge` generated bindings are current |
| `tools/ci/check_line_endings.py` | Verifies LF/CRLF line-ending hygiene in CI |
| `tools/ci/release_notes.sh` | Seeds draft release notes from commits since the previous `android-v*` tag |
| `tools/log_relay/` | Cloudflare Worker that passes a log from the app's *Send log* (Android and Windows) to a Discord channel; see its [README](log_relay/README.md) |
| `tools/research/` | Decoupled Lua 5.4 VM hook check (`check_s2_lua.py`) and Career-atlas authoring assets (`career_atlas/`); see [Research](research/CONTEXT.md) |

## Pipeline rules (owned by `rust/hokace/core/`)

Before editing the mobile pipeline, read the `build_patch` doc comment in [`rust/hokace/core/src/build_device_patch.rs`](../rust/hokace/core/src/build_device_patch.rs) and update it in the same edit.

- **Catalog only**: the text pass stages the catalog's tables and nothing else. A mode's copy of catalog tables joins them only once measured onto `rust/hokace/core/src/catalog_updates.rs`. ([prime-only-append](../docs/features/prime-only-append.md))
- **Allowlist**: a config bin is translated only once a device cycle clears it onto `SAFE_ASSETS` in `rust/hokace/core/data/extra_text.json`. `--cycle-asset` enables one `CANDIDATE_ASSETS` hash per run. ([ADR 0004](../docs/adr/0004-the-allowlist-is-the-only-gate-for-config-bins.md), [extra-text-cycles](../docs/features/extra-text-cycles.md))
- **Uncatalogued config bins** are never rewritten, not even re-pointed at identical length. ([ADR 0005](../docs/adr/0005-never-rewrite-an-uncatalogued-config-bin.md))
- **Append, not rebuild**: `REBUILD_PACKAGES` stays empty (package `21` in particular); prime-only content reaches the override layer by append. ([ADR 0003](../docs/adr/0003-reach-prime-only-content-by-append-not-rebuild.md))
- **Regioned atlas**: placed by the device's sprite table; a missing table or a resized region refuses the texture, a region whose sprite the table dropped is left out, and nothing falls back to the PC offsets. ([ADR 0006](../docs/adr/0006-place-a-regioned-atlas-by-the-sprite-table.md), [texture-translation](../docs/features/texture-translation.md))
- **Terminology table**: one game keyword reads one way, the default name (`夺取` is *Steal*, never the community *Plunder*). ([terminology-table](../docs/features/terminology-table.md))
- **Tokens**: `{Energy}`/`{LordExp}`/`{LordHp}` are expanded in staged replacements; the catalog keeps the tokens. ([resource-token-expansion](../docs/features/resource-token-expansion.md))
- **Update strings**: strings a data update adds come from `resources/catalog_supplement/texts.json`, only where the catalog has no entry.

## Check

- Run the repository checks in [Verify changes](../docs/runbooks/verify-changes.md) (mirrored by [`.github/workflows/checks.yml`](../.github/workflows/checks.yml)).
