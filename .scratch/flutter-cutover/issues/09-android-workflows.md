# Connect the Android workflows

Status: ready-for-agent
Blocked by: 02, 04, 08

- [x] Wire the provider picker (Shizuku, Root, wireless debugging with pairing), first setup, Translate, Switch, Remove, Re-download consent, emergency restore, log export and the update prompt to the Rust Android host.
- [x] Drive the foreground-service notification from Rust progress. Wire Stop and Close to the durable run record, and resume eligible work after the app or the worker restarts.
- [ ] Smoke-test both languages from the Flutter APK on a disposable game. Verify that the APK carries no Chaquopy and that no Python starts.

## Progress

- **Slice 1 (Bridge & Service Contract — verified):**
  - Wired Rust `WorkerHost.report` through `android_jni::report_progress` → `RustWorkerBridge.onWorkerProgress` so worker progress/log lines stream over JNI.
  - Added `PatchWorkerService.ACTION_RUN_WORKER` / `PatchWorkerService.runWorker(...)` to run `RustWorkerBridge.runWorker` on the foreground service's own executor (survives Flutter UI teardown, trap T10) and emit `onWorkerFinished`.
  - Exposed `flow`, `startWorkerAction`, `runWorker`, `requestWorkerCancel`, `readWorkerState`, `readDiagnosticTrace`, `getElapsedRealtimeMs`, `getFilesDir`, and `worker_progress` / `worker_finished` events across `HokAceAndroidPlugin.kt` and `hokace_android.dart` with Kotlin + Dart unit tests.
  - Verified (`2026-12-17 08:23`): `cargo test` (`310 passed; 0 failed`), `cargo clippy` (`0` warnings in `android_host`/`android_stores`/`hokace-bridge`), `:hokace_android:testDebugUnitTest` (`13/13` passed), `flutter test` (`4/4` passed).
- **Slice 2 (`AndroidController` & Startup Reopen/Resume Routing — verified):**
  - Added `"op": "reopen"` to Rust `dispatch_flow` in `automatic_flow.rs` returning `evaluate_saved_state`, `RecoveryMaterial::read`, `worker_state`, and flow status (plus unit test `flow_dispatch_reopen_reports_saved_state_and_recovery_material`).
  - Added `flutter/lib/src/android/android_models.dart` and `android_controller.dart` (`AndroidHostClient` seam, `AndroidController` with reopen route derivation, `CONTINUE`/`STOP` launch handling, localized launcher shortcuts, provider/locale busy guards, and live platform event stream handling).
  - Mounted `AndroidController` in `HokAceApp` and `StatusShellScreen` for `TargetPlatform.android` without disturbing existing Windows/shell widget tests.
  - Added `flutter/test/android_controller_test.dart` covering startup routing, auto-resume/stop, `deriveScreenRoute`, platform events, provider switching, and locale sync.
  - Verified (`2026-12-17 08:35` & `08:42`): `cargo test` (`311 passed; 0 failed`), `cargo clippy` (`0` warnings in `android_host`/`android_stores`/`hokace-bridge`), `flutter test` (`21 passed; 0 failed; 3 pre-existing opt-in skipped`).
- **Slice 3 (Android Workspace UI: Provider Picker + Wireless Pairing + First Setup — verified):**
  - Extended `AndroidController` with `choicesLocked`, `pairingBusy`/`pairingStatus`/`pairingError`, `openShizuku`, `requestShizukuPermission`, `openWirelessSettings`, `askForPairingCode`, 6-digit validated `pairWireless`, `forgetWirelessPairing`, and setup-aware `openGame`.
  - Added `flutter/lib/src/ui/android_workspace.dart` covering EN/ID language & provider picker (Wireless debugging with inline 6-digit pairing panel, Shizuku readiness branches, Root), collapsible localized connection guides, busy/pending locks, running progress + `Stop safely`, and First Setup consent + download-wait cards (`_AceCard` backed by `Material`).
  - Routed `StatusShellScreen` on `TargetPlatform.android` to `AndroidWorkspace` when `androidController.rustReady` is true while keeping the hostless fallback intact for `shell_widget_test.dart`.
  - Added `flutter/test/android_workspace_test.dart` (6 widget tests in EN and ID).
  - Verified (`2026-12-17 08:55` & `08:57`): `flutter analyze` (`0` errors, `0` warnings; 11 repo-wide Flutter SDK `deprecated_member_use` info diagnostics), `flutter test` (`27 passed, 0 failed, 3 pre-existing opt-in skipped`).
- **Slice 4 (Remaining Android Workflows & Tools — verified):**
  - Added `AndroidUpdateInfo` in `android_models.dart` and wired `launchFreeSpace`, `openRecoveryApkInstaller`, `verifyRestoredGameApp`, `approveRedownload`, `confirmRedownloadDownloads`, `declineRedownload`, `exportDiagnosticLog` (SAF), `checkForUpdates`, `openUpdateDownload`, and `clearUpdateInfo` in `AndroidController`.
  - Wired the Android workspace tools row (Check for updates, Remove translation confirmation dialog, Free up space, Save log for help), Update Prompt card, Completed Result card (Translate/Switch/Remove with Open game + Start another patch), StopCard, Storage Wait card, Re-download Consent & Wait cards, Emergency Restore card, and collapsible Recovery card in `flutter/lib/src/ui/android_workspace.dart`.
  - Added 3 Slice 4 widget test groups in `flutter/test/android_workspace_test.dart` (9 total workspace tests); added `ensureVisible` before tapping the two First Setup checkboxes after the `10:17` run hit a 600px viewport miss.
  - Verified (`2026-12-17 10:38`): `flutter test` (`30 passed, 0 failed, 3 pre-existing opt-in skipped`).
- **Slice 5 (Rust Progress Foreground Notification — verified):**
  - Wired `RustWorkerBridge.onWorkerProgress` to `PatchWorkerService.reportProgress` so Rust `WorkerHost.report` lines update the foreground-service notification directly even when the Flutter UI is closed/backgrounded (trap T10), hiding the cancel action once stopping begins.
  - Added `rustProgressUpdatesForegroundNotificationWhileWorkingAndHidesCancelWhenStopping` in `ServiceAndInstallerTest.kt`.
  - Verified (`2026-12-17 10:38`): `:hokace_android:testDebugUnitTest` (`14 tests, 0 failures, 0 errors, 0 skipped`).
- **Slices 1–5 Code Review Hardening (queued for runner verification & checkpoint commit):**
  - **Rust (`route.rs`, `automatic_flow.rs`):** added `route::latest_recovery_apk_id` (64-hex recovery `normal.apk` SHA-256), exposed `recovery_apk_id` and `saved_run` in `reopen`, and added `approve_redownload`, `decline_redownload`, `confirm_redownload_downloads`, `confirm_source_downloads`, and `parse_update` (delegating to `update_checker::parse`) ops to `dispatch_flow` with unit tests.
  - **Kotlin & Plugin (`PatchWorkerService.kt`, `HokAceAndroidPlugin.kt`, `hokace_android.dart`):** cleared `isWorking`/`workerBusy` before `RustWorkerBridge.onWorkerFinished` (fixing the `advanceFlow` race), claimed `workerBusy` atomically in `runWorker()`, wired `NewIntentListener` (`launch_shortcut` events) and `getAppVersion`, with unit tests.
  - **Flutter (`android_models.dart`, `android_controller.dart`, `android_workspace.dart`, `status_shell_screen.dart`):** wired real Re-download/Source-download Rust ops, separated `sourceDownloadsWait` from First Setup's `waitingForDownloads`, routed recovery reinstall through `recoveryApkId`, routed update checks through Rust `parse_update` with `getAppVersion`, added guarded polling ticker + pending shortcut dispatch, surfaced non-`result` `FlowEnd` errors + Rust `isDone` statuses, fixed startup `reopen`-before-`choose` order, and added Free-space confirmation dialog & wireless forget-pairing button.
