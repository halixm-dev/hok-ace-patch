# Connect the Windows phone workflows

Status: ready-for-agent
Blocked by: 04

- [ ] Wire phone selection over `adb.exe` (ADR-024), the USB driver installer, the disk-space check, the re-sign consent and the operator prompts to `run_process`.
- [ ] Wire Install, Remove, Stop and Close, and continue a saved run after restart from the run registry.
- [ ] Match the fake-ADB Windows smoke (five startup guards, Install, Remove, Stop, and Close then recovery) and the 28 paired checkpoint scenarios from the Flutter entry point.
