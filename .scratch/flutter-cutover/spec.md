# Flutter cutover

Status: ready-for-agent

## Goal

One Flutter app, on the shared Rust core, replaces both shipped front ends: the Kotlin Android app (`android/`, Chaquopy) and the tkinter Windows exe (`app/hok_patcher.py`, PyInstaller). Users of either keep every workflow they have today, in English and Indonesian, and a phone upgrades in place with its saved work intact.

The cutover is done when all of these hold:

1. **No Python at runtime.** The Android APK carries no Chaquopy and the Windows build no PyInstaller. Both apps start, patch and recover with no Python process or import. Python stays in the repo as the reference and the verification harness.
2. **Workflow parity.** Android: Shizuku, Root and wireless-debugging providers, first setup, Translate, Switch, Remove, Re-download consent, Stop and Close with continuation, emergency restore, log export, update check. Windows: phone over USB (Install, Remove, Stop, Close and continuation) and the PC edition (Check, Install, Switch, Restore). The release builds match the available workflow fixtures and both languages' pipeline baselines.
3. **In-place upgrade.** Same application ID `dev.halixm.hokacepatcher`, the same lineage-signed key, a versionCode above the installed one. A phone that upgrades mid-recovery keeps its runs, journals, receipts, pristine delta, preferences and Shizuku permission.
4. **One design source.** Theme, strings and fonts are generated from `resources/ui` and `resources/fonts`. `check_ui_strings.py` covers the Dart sources, and `DESIGN.md` describes the Flutter implementation.
5. **Live gates passed.** The Android cycle for each provider, the Windows USB cycle, the PC cycle, and a signed Kotlin → Flutter → Kotlin recovery test pass on the release builds. Record the verdicts in the lab notebook.
6. **Safe release.** Ship the legacy Windows app and a same-signed Kotlin fallback APK beside the first Flutter release. The fallback installs over Flutter without uninstalling and can recover work Flutter left behind. Document how to install it, and reserve a higher versionCode for the next Flutter APK. Retire the old apps later.

## Problem

The Rust port milestone closed on 2026-11-30. The core now runs the pipeline, staging, apply, recovery, APK preparation and the PC job, and the existing apps reach it through opt-in switches (`HOK_*=native`) or the standalone entry points. The front ends still ship Python. On Android, about 7,300 lines of Kotlin orchestration and state (coordinator, stores, journals, policies) sit above the core. The Windows GUI is tkinter. Two UIs share one design but are built twice.

## Implementation decisions

- Use `flutter_rust_bridge` v2, pinned to one version across the Dart package, crate and codegen (ADR-015, trap T1). Progress and logs are streams that can reattach by job ID. Stop and Close update the durable run record. Paths cross the bridge (T15).
- A thin Kotlin plugin keeps Shizuku, the Binder user service and worker, the foreground-service lifecycle, the package-installer intent, mDNS and the pairing notification (ADR-016). Rust calls the worker through JNI, not through Dart, so a run does not need a live isolate (T10).
- The Kotlin orchestration and file stores move into the core (ADR-016's "the rest in Rust"). Both apps read and write the same saved formats. Rust accesses the existing provider and worker-starter preferences through the plugin so both apps see the latest selection (T6).
- Today's C++ pairing stays until a Rust SPAKE2 passes on real devices (ADR-025).
- Generate the theme and strings from `resources/ui` and ship the existing fonts (ADR-018). `PRODUCT.md`'s voice is unchanged.
- Keep the application ID, signing identity, `MainActivity` component name and provider authorities (T5). Keep `minSdk` at 29 (T4). Check 16 KiB alignment on every release (T14).
- Keep the PC job in a Rust `hokace-cli --pc-job` child and use the core's mutation lock and pending-file recovery (ADR-019 and the Windows research). Preserve the Python reference and the verification harnesses.
- Layout and build steps follow [the Flutter research](../../rust/research/flutter-app.md#recommended-layout): `flutter/` for the app, `flutter/packages/hokace_android/` for the plugin, bridge and codegen crates in the `rust/` workspace.

## Plan

Five phases. A ticket starts when the tickets it depends on are done, so tickets in different phases can overlap.

| Phase | Tickets | Exit criterion |
|---|---|---|
| 1. Foundations | 01, 02, 06, 07, 08, 10 | The core is callable from Dart, and the Windows entry points run without Python. The Kotlin plugin binds Shizuku and the worker from a bare Flutter host. The core reads the Kotlin app's saved state and drives an Android run with no Kotlin coordinator. |
| 2. Shell and packaging | 03, 11 | One Flutter app builds and launches on Windows and Android with the generated theme, strings and fonts. Signed, aligned release artifacts build in CI. |
| 3. Workflows | 04, 05, 09 | Every workflow in Goal item 2 runs from the Flutter app. The PC edition comes first, as the end-to-end slice that needs no phone. |
| 4. Acceptance | 12, 13 | Offline parity holds on the release builds. The live cycles and both directions of the signed Android handoff pass and are recorded. |
| 5. Lift | 14 | The Flutter artifacts become the primary release. The old apps ship beside them. |

Start the phone fixtures in 06 alongside the bridge in 01. The Android state work runs through 06 → 07 → 08 → 09, with the plugin and PC slice also gating 09. Windows USB and release packaging must also land before 12 → 13 → 14. Ticket 10 blocks nothing.

Risks:

- **SPAKE2.** If ticket 10 never pairs with a real `adbd`, the C++ pairing ships in the Flutter APK under ADR-025's exception. This does not block the cutover.
- **Shizuku `newProcess`** may be removed upstream (T8). The plugin does not widen its use.
- **The 6-hour `dataSync` limit** (T11). The plugin signals interruption and stops within Android's deadline, even if Rust or the worker stalls. The durable journal must support recovery if the process dies before the job can acknowledge the signal.
- **Upgrade and fallback mid-recovery.** Ticket 06 captures all recovery boundaries. Ticket 13 tests both directions on signed APKs after game files have changed, before verification.

## Tickets

| # | Ticket | Depends on |
|---|---|---|
| 01 | [Expose the core to Dart](issues/01-bridge-api.md) | |
| 02 | [Kotlin platform plugin](issues/02-kotlin-platform-plugin.md) | 01 |
| 03 | [Shared Flutter shell](issues/03-flutter-shell.md) | 01 |
| 04 | [PC edition workflows, the first end-to-end slice](issues/04-pc-edition-workflows.md) | 03 |
| 05 | [Windows phone workflows](issues/05-windows-phone-workflows.md) | 04 |
| 06 | [Saved-state fixtures for in-place upgrade](issues/06-saved-state-fixtures.md) (human) | |
| 07 | [Android stores and journals in the core](issues/07-android-stores-to-core.md) | 06 |
| 08 | [Android run state machine in the core](issues/08-android-run-state-machine.md) | 01, 07 |
| 09 | [Android workflows](issues/09-android-workflows.md) | 02, 04, 08 |
| 10 | [Rust ADB pairing](issues/10-rust-adb-pairing.md) (blocks nothing) | |
| 11 | [Release build pipeline](issues/11-release-build-pipeline.md) | 03 |
| 12 | [Offline parity](issues/12-offline-parity.md) | 05, 09, 11 |
| 13 | [Live acceptance](issues/13-live-acceptance.md) (human) | 12 |
| 14 | [Lift the release](issues/14-release-lift.md) | 13 |

## Out of scope

Translation expansion, changes to the game signing key, a UI redesign beyond what `DESIGN.md` already describes, and retiring the first-release fallback downloads. Moving the worker's shell scripts into a Rust executable changes the worker protocol and stays out. The remaining research-check ports are their own effort ([rust-research-checks](../rust-research-checks/spec.md)), except for checks ticket 12 needs.

See [Rust migration decisions](../../rust/DECISIONS.md), [port map](../../rust/MAP.md), [handoff](../../rust/HANDOFF.md) and [Flutter research](../../rust/research/flutter-app.md).
