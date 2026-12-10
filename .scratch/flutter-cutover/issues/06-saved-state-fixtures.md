# Record the Kotlin app's saved state for in-place upgrade

Status: ready-for-human

A phone can upgrade to the Flutter app at any point, including mid-recovery (trap T6). The core must read every record the Kotlin app writes under `filesDir`, and its preferences, unchanged.

- [ ] List every persisted path and key with its writer: `sessions/`, `runs/`, `recovery/`, `preparations/`, the pristine delta, receipts, first-setup journal, emergency restore, and the `shell-provider/provider` and `worker-starter` preferences.
- [ ] On a test phone, capture fixtures at each durable boundary: idle, mid-Translate after snapshot, after staging, after apply before verification, Stop and Close pending, mid-Remove, Re-download pending, and emergency restore armed. Strip anything private, then add them beside `tools/research/fixtures/run_artifacts`.
- [ ] For each fixture, record the next step Kotlin takes when it reopens. Include a repeatable way to stop after apply and before verification for ticket 13's signed handoff in both directions. Ticket 07 checks both apps can read saved records, and ticket 08 checks the next step.
