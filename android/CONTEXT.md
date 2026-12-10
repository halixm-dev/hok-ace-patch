# Android patcher and mobile install rules

## Inputs

- Working inputs are the selected language, the installed game, and the device's current update and patch state.
- Start in [app](app/) for the Android implementation and [native](native/) for wheel builds. Read the [build instructions](README.md#build-on-windows) and the [shell provider record](../docs/features/android-shell-providers.md) for Shizuku and Root behavior.
- Changes to shared staging start in [tools](../tools/CONTEXT.md). The Windows USB path starts in [app](../app/CONTEXT.md) and uses the same mobile install rules below.

## Process

1. Choose the shell provider and check the in-game update state.
2. Reconstruct the pristine layer and stage the translation.
3. Install through the provider's approved route and verify the result before recording the pristine delta.

## Outputs

- The device receives the translated override layer. The app owns its pristine delta and run state.
- Gradle produces the patcher APK. Debug builds can also produce the fixture and instrumentation APKs.

## Check

- Use the [Android build and device checks](README.md) for the affected boundary and the [device cycle](../docs/runbooks/device-cycle.md) for a game install. For user-facing string changes, run `tools/research/check_ui_strings.py` from the root.

## Mobile install rules

- **Install path**: re-sign, install the access APK, write the override layer, reinstall the normal APK. The access APK never stays installed, nor is it cached as the normal APK. ([ADR 0001](../docs/adr/0001-install-through-a-temporary-access-apk.md)) The Root shell provider, in flight, writes the override layer directly as uid 0 and installs no APK. ([ADR 0007](../docs/adr/0007-on-a-rooted-phone-write-the-override-layer-directly.md), [android-shell-providers](../docs/features/android-shell-providers.md))
- **Update timing**: write the translation only after the in-game update finishes. ([ADR 0002](../docs/adr/0002-write-the-translation-after-the-in-game-update.md))
- **Normal APK**: the game's own file with only `AndroidManifest.xml` rewritten (debug flag, launcher name `APP_NAME`); any further edit needs a device cycle. The rename must never fail a run. ([standalone-patcher-app](../docs/features/standalone-patcher-app.md), [device-cycle](../docs/runbooks/device-cycle.md))
- **Pristine delta**: after a verified install each patcher keeps the pristine bytes it overwrote (`tools/pristine_delta.py`), and a later run rebuilds the pristine layer from it before building. A run that can neither rebuild nor read the layer as pristine refuses before any game file is written. The delta always points at pristine; the two patchers never share one. ([language-switch](../docs/features/language-switch.md))
- **Mixed packages**: the Android patcher restores carried-over modified assets into a copy from the delta's kept bodies, and every package it cannot take falls back to Re-download. ([ADR 0008](../docs/adr/0008-restore-a-carried-over-translated-asset.md), [asset-restore](../docs/features/asset-restore.md))
- **Login**: re-signing breaks direct WeChat/QQ login; users log in via *Scan to login*, as expected. A Root run installs no APK, so a game app that was never re-signed keeps direct login (user's report, 2026-11-19).
