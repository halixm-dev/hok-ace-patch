# Move the Android stores and journals into the core

Status: done (verified 2026-12-16: 55/55 `android_stores`, 3/3 `run_artifacts`, 0 Ticket 07 clippy warnings)
Blocked by: 06

The Kotlin app persists its work in `RunStore`, `SessionJournal`, `FirstSetupJournal`, `FirstSetupRequestStore`, `PatchRequestStore`, `ArtifactReceipts`, `PristineDelta`, `RecoveryStore`, `EmergencyRestoreStore` and the shell-provider and worker-starter preferences. These are file formats, not platform calls, so they move to Rust.

- [x] Port each store so it reads and writes the existing formats byte for byte, with the same atomic replacement. Implemented in `rust/hokace/core/src/android_stores/` (`durable_files`, `run_store`, `session_journal`, `first_setup_journal`, `first_setup_request_store`, `patch_request_store`, `receipts`, `pristine_delta_store`, `recovery_store`, `emergency_restore_store`, `redownload_consent`, `preferences`, `policy`, `error`).
- [x] Read the two `SharedPreferences` keys once at first start of the Flutter app and keep them in a Rust-owned record. A downgrade to the Kotlin app must still find them. Implemented in `android_stores::preferences::AndroidPreferencesStore` and verified against real `shared_prefs/{shell-provider,worker-starter}.xml` fixtures across all 12 boundaries.
- [x] Load every ticket 06 fixture and the shared `run_artifacts` vectors. Carry the matching JVM unit tests over as Rust tests, or record why one is dropped. Covered by `android_stores::boundary_fixtures` (all 12 `tools/research/fixtures/kotlin_saved_state/boundaries/` entries), `run_artifacts::tests::shared_vectors_match_canonical_paths_and_strict_json` (`vectors.json`), and the JVM unit-test port record in `.scratch/flutter-cutover/HANDOFF.md`.
