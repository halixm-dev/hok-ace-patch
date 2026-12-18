# HOK ACE workspace map

Start with the task in [AGENTS.md](AGENTS.md), then open the matching folder guide. The guides point to the code, rules, outputs, and checks for each area.

| Area | Inputs and outputs | Guide |
|---|---|---|
| Primary Flutter app | User requests and game data on Windows (PC/USB) or Android → Rust core (`rust/hokace/`) | [Flutter](flutter/README.md), [Flutter cutover](docs/features/flutter-cutover.md) |
| Windows patcher (legacy/reference) | User requests and game data → USB install or local PC install (Python fallback) | [Windows](app/CONTEXT.md) |
| Android patcher (legacy/reference) | User requests and on-device game data → local mobile install (Kotlin/Chaquopy fallback) | [Android](android/CONTEXT.md) |
| Shared translation | Pristine data, catalogs, art, and optional APK → staged mobile payload or per-install PC catalog | [Translation](tools/CONTEXT.md), [resources](resources/CONTEXT.md) |
| Native code | Python reference behavior and fixtures → native bindings or migration baselines | [Bindings](crates/CONTEXT.md), [migration](rust/CONTEXT.md) |
| Project records | Changes and checks → feature records, decisions, runbooks, evidence, and coverage | [Documentation](docs/CONTEXT.md) |
| Work in flight | Specs, tickets, and design source files | [Scratch workspace](.scratch/CONTEXT.md) |
| Agent memory | Evidence and corrections → reusable lessons | [Memory index](docs/agents/memory/CONTEXT.md) |

The primary release is the Flutter app (`flutter/`) on the shared Rust core (`rust/hokace/`), with no Python at runtime. `app/`, `android/`, and `tools/` stay in the repository as the legacy fallback front ends, reference implementation, and verification harness paths. For ordering inside mobile staging, use the `build_patch` docstring. The folders keep their established names because several independent workflows use them and the build and release entry points depend on their paths.

| Where | What belongs there |
|---|---|
| App, tooling, and resource folders above | Code and build inputs |
| `docs/` | Maintained project records |
| `.scratch/` | Tickets, design sources, and working notes |
| `build/`, `dist/`, `artifacts/` | Local outputs |
| `HOK ACE Patcher Data/` | Local patcher data |
