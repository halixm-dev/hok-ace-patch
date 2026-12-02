# Flutter cutover

Status: ready-for-agent

## Problem

The Rust port milestone is closed. Windows and Android still ship the existing front ends. Move both to one Flutter app using the shared Rust core, and retain the existing apps until the release gates pass.

## Implementation decisions

- Use `flutter_rust_bridge` v2 for Rust calls, progress, logs and cancellation. Close the remaining Python host dependencies before wiring the Flutter workflows.
- Keep Shizuku, the Binder user service and the package installer in a thin Kotlin plugin. Carry forward Android pairing interoperability as a cutover dependency.
- Generate the Flutter theme and strings from `resources/ui` and ship the existing fonts. Preserve English and Indonesian workflows, receipts and recovery.
- Keep Android application ID `dev.halixm.hokacepatcher` and the existing signing identity for in-place upgrades. Offer the existing Android and Windows apps alongside the first Flutter release. Preserve the Python reference and verification harnesses.
- The live English PC cycle passed on launcher `26111.0.4.30004` and data `1.12.0.3`. Both languages passed offline. Android device instrumentation passed on disposable data. Live phone acceptance remains a release gate.

## Tickets

| # | Ticket | Depends on |
|---|---|---|
| 01 | [Standalone Rust app interface](issues/01-standalone-rust-interface.md) | |
| 02 | [Android platform plugin and pairing](issues/02-android-platform-plugin.md) | |
| 03 | [Shared Flutter shell and assets](issues/03-flutter-shell.md) | 01 |
| 04 | [Connect Windows and Android workflows](issues/04-wire-workflows.md) | 01, 02, 03 |
| 05 | [Verify parity and live recovery](issues/05-acceptance.md) | 04 |
| 06 | [Package and lift the release](issues/06-release-lift.md) | 05 |
| 07 | [Carry forward remaining research checks](issues/07-research-checks.md) | |

## Out of scope

Translation expansion, changes to the game signing key, and retiring the first-release fallback downloads. Research-only ports remain independent of the release, except for checks needed to prove ticket 05.

See [Rust migration decisions](../../rust/DECISIONS.md), [port map](../../rust/MAP.md) and [handoff](../../rust/HANDOFF.md).
