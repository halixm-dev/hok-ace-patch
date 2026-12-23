# HOK ACE Language Patcher

Installs English or Indonesian for 王者万象棋 on Windows or Android. The primary release is the Flutter app (`flutter/`) on the shared Rust core (`rust/hokace/`): Windows supports the PC edition and USB installs to Android, and Android runs the phone pipeline on-device. Python stays in the repository as the reference implementation, verification harness, and legacy fallback toolchain.

## Start here

| Task | Read first |
|---|---|
| Primary Flutter app (Windows PC, Windows USB, Android) | [Flutter guide](flutter/README.md), [Flutter cutover](docs/features/flutter-cutover.md), [Release](docs/runbooks/release.md) |
| Find how the pieces fit | [Workspace map](CONTEXT.md) |
| Legacy/reference Windows GUI, USB workflow, PC install or restore, PyInstaller exe | [Windows patcher (legacy/reference)](app/CONTEXT.md) |
| Legacy/reference Kotlin Android app, Shizuku, Root, APK build, mobile install rules | [Android patcher (legacy/reference)](android/CONTEXT.md) |
| Translation staging, tables, Lua, config bins, textures, QTS | [Translation pipeline](tools/CONTEXT.md) |
| Catalog imports, translations, sprite art, UI resources, runtime | [Shared resources](resources/CONTEXT.md) |
| Native bindings, codec parity | [Native bindings](crates/CONTEXT.md) |
| Rust migration or standalone Rust ports | [Rust work](rust/CONTEXT.md) |
| Probes and offline checks | [Research checks](tools/research/CONTEXT.md) |
| Feature records, decisions, runbooks, coverage | [Project docs](docs/CONTEXT.md) |
| Tickets, specs, triage | [Work in flight](.scratch/CONTEXT.md) |

## Agent memory

- Open the [memory index](docs/agents/memory/CONTEXT.md) at the start of a new session. Follow the route relevant to the task.
- Before closing or handing off work, use the index to capture discoveries or checkpoints that would change a future session.

## Repo-wide rules

- Use Python **3.12 only** for this repo. See [setup and commands](README.md).
- Before editing the pipeline, read the `build_patch` doc comment in [`rust/hokace/core/src/build_device_patch.rs`](rust/hokace/core/src/build_device_patch.rs). Update the doc comment with the code when the staging contract changes.
- Use a module docstring, `from __future__ import annotations`, type hints, and `pathlib.Path` in Python modules. Name constants `UPPER_CASE` and private helpers `_name`. Raise `PatchError` for user-facing failures.
- Use [GLOSSARY.md](GLOSSARY.md) when naming a concept. Read [PRODUCT.md](PRODUCT.md) for UI or copy changes and [DESIGN.md](DESIGN.md) for UI changes.
- Read the relevant ADR and feature record before changing a pass. Update the record with the change. For doc moves or renames, run the checks in [project docs](docs/CONTEXT.md).
- Follow this file and the task's folder guide when an older record disagrees. Use a run's own summary for its counts.
- Use conventional commits (`feat:`, `fix:`, `chore:`, `docs:`). Update [README.md](README.md) when commands or layout change.
- Follow the two-agent handoff protocol in [.scratch/HANDOFF.md](.scratch/HANDOFF.md) when delegating shell tests to another agent/session and reporting results back here.
