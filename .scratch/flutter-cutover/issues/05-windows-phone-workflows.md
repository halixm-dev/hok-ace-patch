# Connect the Windows phone workflows

Status: done (all checklist items verified; consumed by Ticket 12 offline parity)
Blocked by: 04

- [x] Wire phone selection over `adb.exe` (ADR-024), the USB driver installer, the disk-space check, the re-sign consent and the operator prompts to `run_process`.
- [x] Wire Install, Remove, Stop and Close, and continue a saved run after restart from the run registry.
- [x] Match the fake-ADB Windows smoke (five startup guards, Install, Remove, Stop, and Close then recovery) and the 28 paired checkpoint scenarios from the Flutter entry point (`rust/harness/flutter_windows_phone_smoke.py`, `rust/harness/flutter_windows_checkpoints.py`, `flutter/test/usb_workspace_test.dart`).
