# 2026-12-16 — Flutter CLI stalls inside Windows sandbox

- **Symptom**: `flutter --no-version-check pub get --offline` and `flutter --no-version-check analyze` hung indefinitely (`RUNNING`, empty log) when executed inside the Windows sandbox (`BypassSandbox: false`).
- **Cause**: The Flutter CLI attempts to acquire locks and read/write SDK/Pub caches outside the workspace, which stalls silently in the Windows sandbox.
- **Scope**: Windows host runs of `flutter` CLI commands (`pub get`, `analyze`, `test`, `build`).
- **Remedy**: Pass `--no-version-check`, set `NotificationTimeoutSeconds` so a hang is never silent, and run `flutter` commands with `BypassSandbox: true` (after verifying once).
- **Source**: Observed in Ticket 02 verification (`flutter/packages/hokace_android/example/`).
