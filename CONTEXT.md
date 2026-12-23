# HOK ACE workspace map

Start with the task in [AGENTS.md](AGENTS.md), then open the matching folder guide. The guides point to the code, rules, outputs, and checks for each area.

| Area | Inputs and outputs | Guide |
|---|---|---|
| Flutter app | User requests and game data on Windows (PC/USB) or Android → Rust core (`rust/hokace/`) | [Flutter](flutter/README.md), [Flutter cutover](docs/features/flutter-cutover.md) |
| Rust core and CLI | Pristine data, catalogs, art, and optional APK → staged mobile payload, per-install PC catalog, checks, and inspection CLIs | [Rust](rust/CONTEXT.md), [hokace](rust/hokace/README.md) |
| Shared resources | Catalogs, supplements, sprite art, UI tokens/strings/branding, fonts, notices, key, and optional QTS builder | [Resources](resources/CONTEXT.md) |
| Tooling and CI | Build/signing scripts, screenshot capture, line-ending check, Career atlas validation, and Lua 5.4 VM hook check | [Tools](tools/CONTEXT.md), [Research](tools/research/CONTEXT.md) |
| Project records | Changes and checks → feature records, decisions, runbooks, evidence, and coverage | [Documentation](docs/CONTEXT.md) |
| Work in flight | Specs, tickets, and design source files | [Scratch workspace](.scratch/CONTEXT.md) |
| Agent memory | Evidence and corrections → reusable lessons | [Memory index](docs/agents/memory/CONTEXT.md) |

The Flutter app (`flutter/`) on the shared Rust core (`rust/hokace/`) is the sole supported implementation, with no Python at runtime (ADR-030; see [Retire legacy apps](docs/features/retire-legacy-apps.md)). For ordering inside mobile staging, read the `build_patch` doc comment in `rust/hokace/core/src/build_device_patch.rs`.

| Where | What belongs there |
|---|---|
| App, tooling, and resource folders above | Code and build inputs |
| `docs/` | Maintained project records |
| `.scratch/` | Tickets, design sources, and working notes |
| `build/`, `dist/`, `artifacts/` | Local outputs |
| `HOK ACE Patcher Data/` | Local patcher data |
