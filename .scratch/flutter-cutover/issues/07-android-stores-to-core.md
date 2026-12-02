# Move the Android stores and journals into the core

Status: ready-for-agent
Blocked by: 06

The Kotlin app persists its work in `RunStore`, `SessionJournal`, `FirstSetupJournal`, `FirstSetupRequestStore`, `PatchRequestStore`, `ArtifactReceipts`, `PristineDelta`, `RecoveryStore`, `EmergencyRestoreStore` and the shell-provider and worker-starter preferences. These are file formats, not platform calls, so they move to Rust.

- [ ] Port each store so it reads and writes the existing formats byte for byte, with the same atomic replacement.
- [ ] Read the two `SharedPreferences` keys once at first start of the Flutter app and keep them in a Rust-owned record. A downgrade to the Kotlin app must still find them.
- [ ] Load every ticket 06 fixture and the shared `run_artifacts` vectors. Carry the matching JVM unit tests over as Rust tests, or record why one is dropped.
