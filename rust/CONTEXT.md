# Rust workspace

The `rust/hokace/` Cargo workspace is the sole implementation of the patcher core, codecs, Android/Windows hosts, CLI, and offline verification checks (ADR-030).

## Layout

| Path | Role |
|---|---|
| [`rust/hokace/`](hokace/README.md) | Cargo workspace (`core`, `cli`, `bridge`, `bootstrap`, `codecs`, `astcenc`, `oodle`, `qtsvfs`, `adb`, `adb-jni`, `devtools`, `luacheck`) |
| `rust/hokace/devtools/` | Generators and checks that need no game code: `flutter_ui` (Flutter theme, strings, fonts, branding) and `check_line_endings`; both run in CI |
| `rust/hokace/luacheck/` | `check_s2_lua`: S2 hook sources and game API mocks (`lua/`), compiled and run in a vendored Lua 5.4 |
| [`rust/DECISIONS.md`](DECISIONS.md) | Architecture Decision Records (ADR-001 to ADR-030) |
| [`rust/MAP.md`](MAP.md) | Historical migration ledger and Wave 9 check closure |
| [`rust/GLOSSARY.md`](GLOSSARY.md), [`rust/HANDOFF.md`](HANDOFF.md), `rust/research/` | Historical migration notes and codec/architecture research |

## Primary sources of truth in `hokace-core`

- Staging contract: `build_patch` doc comment in [`rust/hokace/core/src/build_device_patch.rs`](hokace/core/src/build_device_patch.rs)
- Extra-text allowlists, Lua hooks, and config candidates: `rust/hokace/core/data/extra_text.json`
- Mode table copies: `rust/hokace/core/src/catalog_updates.rs`
- Secret Technique title sizes: `rust/hokace/core/data/title_sizes.json`
- Sanitized legacy Kotlin saved-state upgrade fixtures: [`rust/hokace/core/fixtures/kotlin_saved_state/README.md`](hokace/core/fixtures/kotlin_saved_state/README.md)

## Check

- Run `cargo test --locked --manifest-path rust/hokace/Cargo.toml` and the `hokace-core` verification binaries listed in [Verify changes](../docs/runbooks/verify-changes.md) (mirrored by [`.github/workflows/checks.yml`](../.github/workflows/checks.yml)).
