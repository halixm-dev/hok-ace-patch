# Move the Android run state machine into the core

Status: ready-for-agent
Blocked by: 01, 07

`PatchCoordinator`, `AutomaticFlow`, `FirstSetupCoordinator`, `FirstSetupPackagePolicy`, `RedownloadConsent`, `RedownloadPlans`, `GameFileTransaction`, `SessionCleanup`, `StorageBudget`, `ApkIdentity`, `InstalledGameVerifier`'s checks, `AppUpdateChecker` and the routing and status types decide what a run does. Rust already does the staging, checkpoints, Re-download planning and APK preparation under them.

- [ ] Port the run state machine to a Rust Android host: first setup, Translate, Switch, Remove, Re-download consent, Stop, Close, continuation, emergency restore and the update check. Use ticket 01's worker interface with the fake worker and ticket 02's JNI adapter.
- [ ] Treat service timeout as an interruption eligible for recovery. Persist recovery intent before game writes so a lost worker reply or process death before timeout acknowledgement still leaves a recoverable run. Test that case and check that reopening does not start a second writer.
- [ ] Take over what Kotlin still supplies to the native switches: the platform clock for delta metadata, live game-file evidence, readiness, installed-APK and producer evidence, Re-download approval and deletion, and the final journal.
- [ ] From each ticket 06 fixture, reach the same next step the Kotlin app takes.
- [ ] Carry the JVM unit tests (routing, idle Stop, stop card, worker status, Re-download consent, result state, progress steps) over as Rust tests, or record why one is dropped. Run end to end on the desktop fake worker. Ticket 09 runs the release APK against the JNI adapter.
