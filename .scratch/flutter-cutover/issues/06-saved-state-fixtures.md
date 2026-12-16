# Record the Kotlin app's saved state for in-place upgrade

Status: done (captured and verified on ARM64 phone `Redmi Note 9 Pro`)

A phone can upgrade to the Flutter app at any point, including mid-recovery (trap T6). The core must read every record the Kotlin app writes under `filesDir`, and its preferences, unchanged.

- [x] List every persisted path and key with its writer: `sessions/`, `runs/`, `recovery/`, `preparations/`, the pristine delta, receipts, first-setup journal, emergency restore, and the `shell-provider/provider` and `worker-starter` preferences. See [`tools/research/fixtures/kotlin_saved_state/README.md`](../../../tools/research/fixtures/kotlin_saved_state/README.md).
- [x] On a test phone, capture fixtures at each durable boundary: idle, mid-Translate after snapshot, after staging, after apply before verification, Stop and Close pending, mid-Remove, Re-download pending, and emergency restore armed. Strip anything private, then add them beside `tools/research/fixtures/run_artifacts`. Saved in [`tools/research/fixtures/kotlin_saved_state/boundaries/`](../../../tools/research/fixtures/kotlin_saved_state/boundaries/) and indexed in [`manifest.json`](../../../tools/research/fixtures/kotlin_saved_state/manifest.json).
- [x] For each fixture, record the next step the Kotlin app takes when it reopens. Ticket 07 loads them, ticket 08 must reach the same next step, and ticket 13's live upgrade repeats one boundary on a phone. Recorded in each boundary's `expected-reopen.json`, `manifest.json`, and `README.md`.
