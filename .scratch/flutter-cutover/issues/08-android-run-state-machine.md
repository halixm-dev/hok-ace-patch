# Move the Android run state machine into the core

Status: done (Slices 1–2 committed as `9547e84`; Slices 3–6 committed on `feat/flutter-cutover`, verified on desktop, ARM64 on-device lib tests, and ARM64 phone JNI probe against a live KernelSU root worker)
Blocked by: 01, 07

`PatchCoordinator`, `AutomaticFlow`, `FirstSetupCoordinator`, `FirstSetupPackagePolicy`, `RedownloadConsent`, `RedownloadPlans`, `GameFileTransaction`, `SessionCleanup`, `StorageBudget`, `ApkIdentity`, `InstalledGameVerifier`'s checks, `AppUpdateChecker` and the routing and status types decide what a run does. Rust already does the staging, checkpoints, Re-download planning and APK preparation under them.

- [x] Port the run state machine to a Rust Android host: first setup, Translate, Switch, Remove, Re-download consent, Stop, Close, continuation, emergency restore and the update check. It calls the worker through ticket 02's JNI trait.
- [x] Take over what Kotlin still supplies to the native switches: the platform clock for delta metadata, live game-file evidence, readiness, installed-APK and producer evidence, Re-download approval and deletion, and the final journal.
- [x] From each ticket 06 fixture, reach the same next step the Kotlin app takes. All 12 pass in `android_host::boundary_reopen_tests`.
- [x] Carry the JVM unit tests (routing, idle Stop, stop card, worker status, Re-download consent, result state, progress steps) over as Rust tests, or record why one is dropped. Run end to end on the desktop fake worker and the ARM64 probe with the Kotlin coordinator out of the call path and Python stopped.

## Progress

Slice 3 (2026-12-16) ports the coordinators to `rust/hokace/core/src/android_host/`: `patch_coordinator/`, `first_setup_coordinator.rs`, `automatic_flow.rs`, and `worker_actions.rs` for the action switch in `PatchWorkerService.kt`. They reach the phone only through the `AndroidWorker` and `CoordinatorPlatform` traits. `coordinator_tests.rs` runs whole actions on the fake worker: Translate, Switch, Remove, first setup, Re-download, a storage wait, Stop, recovery, emergency restore and Root. Its translation and APKs are stand-ins; the journals, snapshots, checkpoints, delta and Re-download plans are the real code.

Slice 4 (2026-12-16) connects them to Android:

- `rust/hokace/bridge/src/android_worker.rs` implements `AndroidWorker`, `PackageMetadataProvider` and `AndroidSystem` over `RustWorkerBridge`. `RustBridgeContractTest` (JVM) checks every method name and signature Rust calls.
- `android_platform.rs` implements `CoordinatorPlatform`. The file work is in the core, with desktop tests: `saved_apks.rs` (from `ApkPreparation.kt`), `engine_assets.rs` (from `EngineAssets.kt`) and `worker_stream.rs`. Only APK parsing, the device id, free space, the clock, the installed patcher's paths and the asset bytes come from Kotlin.
- A storage shortage now also shares identical saved APKs, which Slice 3 left out.
- Two faults in ticket 02's `android_jni.rs` are fixed. It looked the bridge class up by name, which fails on a thread Rust started, and it left a Java exception pending after a failed call.

Slice 5 (2026-12-16) ports the rest of the worker, so a new Translate runs from Rust alone on the fake worker:

- `preparation.rs` is `ApkPreparation.kt`'s `prepare` and `prepareRoot`. `game_signer.rs` is `GameSigner.kt`: it signs with the stable key in the engine folder, without Java.
- `s2_update.rs` is `S2Update.kt`.
- `worker_service.rs` is the rest of `PatchWorkerService.kt`: the check against the saved Start, Stop, a lost provider, the foreground timeout and `worker-state.json`.
- `RustWorkerBridge.runWorker(request, provider)` is the Android entry point. It runs one action on the real worker over JNI and returns its record. Nothing calls it yet.

`coordinator_tests.rs` now runs every action through `run_worker` and the real preparation. Only the APK contents and the translation are stand-ins.

Slice 6 (2026-12-16 to 2026-12-17) wires `AutomaticFlow` over JNI and adds the on-device ARM64 JNI probe:

- `rust/hokace/bridge/src/android_flow.rs` and `RustWorkerBridge.flow(commandJson)` expose `AutomaticFlow` (`status`, `choose`, `start`, `advance`, `stop`, `reset`) over JNI.
- `flutter/packages/hokace_android/example/android/app/src/androidTest/kotlin/dev/halixm/hokacepatcher/RustWorkerProbeTest.kt` runs `RustWorkerBridge.init`, `flow`, `runWorker`, and `onCancelRequested` inside the `hokace_android` example app with no Kotlin coordinator and no Python runtime (`-PrustBridgeSo=<path/to/libhokace_bridge.so>`).
- Verified on desktop (`152` `android_host`, `309` core+bridge, clippy clean, `13` JVM contract/unit tests), on-device ARM64 Rust lib tests (`53` passed on Android 15 / `arm64-v8a`), and on-device ARM64 JNI probe against a live KernelSU root worker (`3` passed: `jniInitAndFlowRoundTrip`, `runWorkerFreeSpaceOnRealProvider`, `preQueuedCancelSignalReachesRunWorker`; worker attached as `uid 0`, ran `free_space`, persisted `worker-state.json`, and exited cleanly with status `0`; `flowStartAndAdvanceDrivesRunWorker` skipped by design because `probeRealPrepare=true` was not passed so the game stayed untouched).

Remaining notes for Ticket 09 / follow-up:

- **UI & notifications:** Ticket 09 owns the Flutter screens and notification copy driven by `RustWorkerBridge.flow` and `runWorker`.
- **On-device coverage:** live `root` worker + JNI + `free_space` + pre-queued cancel are verified; `probeRealPrepare=true` (real `prepare` against the game) and `shizuku`/`wireless` live providers were not exercised here. `RustWorkerProbeTest` can also be tightened to assert a non-error status on `runWorkerFreeSpaceOnRealProvider` so a refused provider fails the test.
- **Thin Kotlin bridge inputs:** the clock, free space, APK parsing, installed package paths, asset bytes, and device id remain thin framework calls behind `RustWorkerBridge`.

Differences from Kotlin:

- A cancelled coordinator only records the reason. The running call writes the journal; Kotlin also wrote it from the interrupting thread.
- After a foreground timeout, `runWorker` returns the record on disk, not the later result that was dropped.
- `resource-metrics.json` has no memory, thermal or battery samples. Those need the Android framework.

JVM tests for item 4:

| JVM test | Rust |
|---|---|
| `IdleStopRoutingTest` | `route` for the decisions; `coordinator_tests` for an idle Stop, a Stop that must recover first and a stopped action that cannot be closed. Dropped: `taskFailureStillDropsNestedTaskAndReleasesBusyAfterUiDelivery` and the busy-task delivery asserts, which test the Kotlin `UiTaskRunner`. |
| `StopCardTest` | `stop_card`, all 18 |
| `WorkerStatusTest` | `worker_status` and `apk_verifier`. Dropped: `theOriginalsProgressLinesAreTranslated`, which is UI copy. |
| `RedownloadConsentTest`, `RedownloadSourceAnswerTest`, `AutomaticRedownloadTest` | `android_stores::redownload_consent`, all 19 |
| `ResultStateTest` | `worker_status` and `route` for the Root rules. Dropped: the result lines, which are UI copy and belong to the Flutter screens. |
| `ProgressStepTest` | `worker_status` for step numbers and carried messages. Dropped: the English and Indonesian step lines, for the same reason. |
| `StorageWaitTest`, `StorageWaitReclaimTest`, `ShortageReclaimTest` | `storage_budget`, `session_cleanup`, `session_journal`, `coordinator_tests` |
