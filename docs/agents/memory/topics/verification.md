# Verification lessons

## Report the last checkpoint actually observed

For phone and PC patch changes, tie a pass to the edition, the versions required by its runbook, and the observed checkpoint. Offline checks establish what the files contain. Verify how a screen looks or behaves by reaching it in the game on that edition. When only offline evidence is available, report the screen verdict as pending.

See the [device cycle](../../../runbooks/device-cycle.md#steps), [PC cycle](../../../runbooks/pc-cycle.md#steps), and [verification event](../01-capture/events/2026-12-07-verification-evidence.md).

## Census the saved bytes

When checking a translation count, stage into empty output and read the effective assets directly. A check that translates again can hide remaining Chinese, and reused output can inflate the counts. The 1.9.0.1 rerun exposed one encoder-refused row per language. [Corrected 1.9.0.1 evidence](../../../coverage/game-data-updates.md#2026-11-05-game-data-1901)

## Run Flutter CLI commands outside the Windows sandbox

On Windows, `flutter` commands (`pub get`, `analyze`, `test`, `build`) can stall silently with empty output inside the sandbox due to Flutter SDK/pub cache locking outside the workspace. Pass `--no-version-check`, set `NotificationTimeoutSeconds`, and run `flutter` commands with `BypassSandbox: true`. [2026-12-16 Flutter sandbox event](../01-capture/events/2026-12-16-flutter-windows-sandbox.md)
