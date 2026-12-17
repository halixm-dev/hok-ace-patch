# Kotlin App Saved-State Inventory & Reopen Fixtures

Recorded for **Ticket 06** ([`06-saved-state-fixtures.md`](../../../../.scratch/flutter-cutover/issues/06-saved-state-fixtures.md)) so Tickets 07 and 08 can port every Android store/journal and reopen decision byte-for-byte into Rust.

Captured on an ARM64 phone (`Redmi Note 9 Pro`, `arm64-v8a`) by [`SavedStateFixturesCaptureTest`](../../../../android/app/src/androidTest/java/dev/halixm/hokacepatcher/SavedStateFixturesCaptureTest.kt) using the real Kotlin stores against an isolated `cacheDir` root, with private identifiers (`ANDROID_ID`, `work_root`, `Build.FINGERPRINT`) replaced by deterministic synthetic values and checksums recomputed via `ArtifactReceipts.identityKey`.

## 1. Atomic Write Mechanism (`DurableFiles`)

- **`DurableFiles.writeAtomic(file, bytes)`** (`DurableFiles.kt`): rejects missing/symlinked parent directories and symlinked base/`.bak`/`.new` siblings, writes via `android.util.AtomicFile` (`startWrite` -> write -> `stream.fd.sync()` -> `finishWrite`), and `fsync`s the parent directory (`Os.open(..., O_RDONLY)` + `Os.fsync`).
- **`DurableFiles.readCommitted(base)`** (`DurableFiles.kt`): pure read; reads `<base>.bak` if present (API 30 backup), otherwise `<base>`.
- **Directory publication** (`SessionJournal`, `FirstSetupJournal`): stages into `.creating-<uuid>/journal.json`, fsyncs, renames to `<uuid>`, and `fsync`s the parent directory.

## 2. Persisted Files (`filesDir`, `noBackupFilesDir`, `cacheDir`)

### `filesDir`

| Relative Path | Writer Class & Method(s) | Format & Schema | Atomic Mechanism |
|---|---|---|---|
| `runs/store.lock` | `RunStore.storeLocked` | Empty OS `FileLock` | `RandomAccessFile("rw")` |
| `runs/<uuid>.json` | `RunStore` (`start`, `stop`, `finishVerified`, `beginAttempt`, `recordFailure`, `beginSafetyAttempt`, `restoreOperation`, `rearmSafety`, `requireSourceDownloads`, `confirmSourceDownloads`, `consumeSourceDownloads`, `confirmSourceDownloadsAfterRedownload`, `waitFor`, `rearm`, `proposeRedownload`, `approveRedownload`, `declineRedownload`, `redownloadProgress`, `requireFreshRedownloadConsent`, `confirmRedownloadDownloads`, `bind`, `bindInputs`, `invalidateInputs`, `claim`, `resolve`) | Canonical JSON (`schema: 1`, `id`, `session_id`, `authorization`, `authorization_key`, `continuation`, `stop_requested`, `lifecycle`, `attempts`, `preparation`, `input_identity`, `record_sha256`, optional `last_operation`, `failure`, `waiting`, `source_download`, `redownload`, `redownloaded_packages`) | `DurableFiles.writeAtomic` + canonical read-back |
| `sessions/coordinator.lock` | `RunStore.coordinator`, `EmergencyRestoreStore.begin` | Empty OS `FileLock` (`tryLock`) | `RandomAccessFile("rw")` |
| `sessions/<uuid>/journal.json` (draft `.creating-<uuid>/journal.json`) | `SessionJournal` (`create`, `record`, `resumeConsistent`, `reconcileInstall`, `beginRecoveryNormal`, `recoveryNormalVerified`, `intent`, `outcome`, `closeUnconfirmed`, `recoveryRequired`, `fileCommitted`) | JSON (`schema: 1` or `2`; `id`, `recovery_id`, `engine_id`, `phase`, `created_ms`, `updated_ms`, `normal_verified`, `packages_dirty`, `mutation_intent`, `committed_files`, schema-2 `run_id` + `authorization_key`, `RECORD_KEYS` checkpoints) | `.creating-<uuid>` rename + `DurableFiles.writeAtomic` + byte read-back |
| `sessions/<uuid>/access.apk` | `PatchCoordinator.linkSessionAccess` | Binary APK (hardlink, symlink, or copy) | `Os.link`/`Os.symlink`/copy + `fd.sync` |
| `sessions/<uuid>/snapshot/` (`manifest.json`, `build-receipt.json`, `packages/...`, `Watchdog/...`) & `snapshot-attempts/<attempt>/` | Engine (`android_bridge`) + `PatchCoordinator.snapshotStage` | Snapshot tree + JSON `manifest.json` + schema-1 `build-receipt.json` (`stage: "snapshot"`) | Engine atomic/rename |
| `sessions/<uuid>/build-attempts/<attempt>/result/{build-receipt.json,staged-hashes.json,bridge-summary.json,pristine-delta.bin,out/...}` | Engine (`android_bridge`) + `PatchCoordinator.buildStage` | Staged output + schema-1 `build-receipt.json` (`stage: "staged"`) + `staged-hashes.json` + `pristine-delta.bin` | Engine atomic commit |
| `sessions/<uuid>/build-attempts/<attempt>/finalization-plan.json` & `sealed-final-record.json` | `PristineDelta.seal` | Canonical JSON (`{schema: 1, remove, delta_sha256, staged_hashes, files, redownload_done}` and `{schema: 1, sha256: [...]}`) | `DurableFiles.writeAtomic` + byte read-back |
| `sessions/<uuid>/build-attempts/<attempt>/finalization/{intent.json,previous-delta.bin,previous-staged-hashes.json,final-staged-hashes.json}` | `PristineDelta.finalize` | Canonical JSON `intent.json` + prior `pristine/` backups + sealed hash list | `DurableFiles.writeAtomic` + byte read-back |
| `sessions/<uuid>/redownload-plans/<plan>/{plan.json,staged-hashes.json}` | `RedownloadPlans.planRedownload` + engine | Canonical JSON `plan.json` (`schema: 1, kind: "redownload", ...`) + `staged-hashes.json` | `DurableFiles.writeAtomic` + byte read-back |
| `sessions/<uuid>/applied-manifest.json` | `GameFileTransaction.finishApply` | JSON (`schema: 1`, `files`, `directories`) | `DurableFiles.writeAtomic` + byte read-back |
| `sessions/<uuid>/recovery-policy.json` | `GameFileTransaction.guarded` | JSON (`schema: 1`, `watchdog_absent`, `files`) | `DurableFiles.writeAtomic` |
| `sessions/<uuid>/completion-receipt.json` | `PatchCoordinator.writeCompletion` | Canonical JSON (`schema: 1`, `outcome: "verified_complete" | "stopped_consistent"`, ...) | `DurableFiles.writeAtomic` + byte read-back |
| `sessions/<uuid>/resource-metrics.json` | `RunMetrics.finish` | Pretty JSON (`schema: 1`, `status`, `file_io`, ...) | `DurableFiles.writeAtomic` |
| `pristine/{delta.bin,staged-hashes.json,restore-refused.json,redownload.json}` | `PristineDelta.finalize` + engine (`keepRedownload`, `build_snapshot`) | Binary delta + canonical JSON `{schema: 1, sha256: [...]}` + engine JSON records | `DurableFiles.writeAtomic` + byte read-back |
| `recovery/<sha256>/{normal.apk,identity.json}` | `RecoveryStore.adopt` | Read-only APK + `ApkIdentity` JSON | `.partial` rename + `DurableFiles.writeAtomic` |
| `preparation.lock` | `ApkPreparation` | Empty OS `FileLock` | `RandomAccessFile("rw")` |
| `preparations/<uuid>/{receipt.json,original.apk,apks/access.apk}` | `ApkPreparation` (`prepareRootLocked`, `prepareLocked`, `prepareInto`, `deduplicateApks`) | `receipt.json` (`schema: 1`, `source`, `normal`, `access`, `engine_id`, `label_warning` or `root: true`) + read-only APKs | `DurableFiles.writeAtomic` |
| `first-setups/<uuid>/journal.json` (draft `.creating-<uuid>/journal.json`) | `FirstSetupJournal` (`create`, `beforeUninstall`, `beforeInstall`, `normalInstalled`, `updateFinished`, `interrupted`, `cancelWithOriginal`) | JSON (`schema: 1`, `id`, `preparation`, `engine_id`, `source`, `normal`, `consent_request`, `parent_run`, `data_loss_confirmed`, `normal_verified`, `phase`, `updated_ms`) | `.creating-<uuid>` rename + `DurableFiles.writeAtomic` + byte read-back |
| `setup-requests/{claim.lock,<uuid>.json}` | `FirstSetupRequestStore` (`confirm`, `claim`, `begin`) | JSON (`schema: 1`, `id`, `preparation`, `receipt_sha256`, `source`, `normal`, `access`, `data_loss_confirmed`, `scan_login_confirmed`, `confirmed_ms`, `consumed`, `parent_run`, `claimed_ms`, `started`, `started_ms`) | `DurableFiles.writeAtomic` |
| `emergency-restore.json` | `EmergencyRestoreStore` (`begin`, `verify`) | JSON (`schema: 1`, `id`, `normal`, `status: "verification_pending" | "apk_verified"`, `created_ms`, `verified_ms`) | `DurableFiles.writeAtomic` |
| `worker-state.json` | `PatchWorkerService.state` | UI projection JSON (`status`, `action`, `step`, `steps`, `stopping`, `run`, `flow`, `messages`, `updated_ms`, `reason`, `storage_wait`) | `DurableFiles.writeAtomic` |
| `s2-update.json` & `s2-update-staging/` | `S2Update.waitForDownloads`, `install` | `ApkIdentity` JSON & transient APK staging dir | `DurableFiles.writeAtomic` |
| `engine/<manifest_sha256>/...` | `EngineAssets.prepare` | Extracted read-only engine assets | `.partial` rename |
| `trace.log` & `trace.log.1` | `DiagnosticTrace.write` | Plain-text log (rotates at 1 MiB) | Append + `renameTo` |
| `feasibility.log`, `probe-installed.apk.partial` | `MainActivity` | Debug/probe scratch files | Direct write |

### `noBackupFilesDir` and `cacheDir`

| Root & Relative Path | Writer Class & Method(s) | Format | Write Mechanism |
|---|---|---|---|
| `noBackupFilesDir/adb/adbkey.pk8` | `AdbKey.load` (directory from `WirelessDebugging.keyDirectory`) | DER PKCS#8 RSA-2048 private key | `.new` + `renameTo` |
| `cacheDir/fetch-update-*.apk`, `cacheDir/update-<uuid>.apk` | `AppUpdatePrompt.download`, `AppUpdateDownload.download` | Transient downloaded update APK | Temp file -> `Files.move` |
| `cacheDir/diagnostic*.txt` | `DiagnosticLogExport` | Transient diagnostic export text | `File.createTempFile` |

## 3. SharedPreferences (`shared_prefs/<name>.xml`)

| File | Key | Type & Values | Writer Class & Method(s) | Commit Mode |
|---|---|---|---|---|
| `shared_prefs/shell-provider.xml` | `provider` | `String`: `"wireless"` \| `"shizuku"` \| `"root"` (default: `"wireless"` on API >= 30, else `"shizuku"`) | `ShellProvider.set` | `.commit()` |
| `shared_prefs/worker-starter.xml` | `own:<Build.FINGERPRINT>:<Shizuku.getVersion()>:<shizukuAppLongVersionCode>` | `Boolean` (`true` if own starter succeeded) | `ShizukuWorkerStarter.connected` | `.clear().putBoolean(...).apply()` |
| `shared_prefs/wireless-debugging.xml` | `paired` | `Boolean` (also requires `noBackupFilesDir/adb/adbkey.pk8` to exist) | `WirelessDebugging.pair`, `forget` | `.commit()` |
| `shared_prefs/patch-language.xml` | `language` | `String`: `"en"` \| `"id"` (default `"en"`) | `PatchLanguage.set` | `.commit()` |
| `shared_prefs/notifications.xml` | `permission_asked` | `Boolean` | `RunNotification.askOnce` | `.apply()` |

## 4. Captured Boundaries & Expected Reopen Step

Each directory under [`boundaries/`](boundaries/) contains `files/`, `shared_prefs/`, and `expected-reopen.json` (indexed in [`manifest.json`](manifest.json)). A folder that was empty on the phone holds a `.gitkeep`, because git does not store empty folders; leave it out when copying a boundary, as `copy_dir_recursive` in `boundary_fixtures.rs` does.

| Boundary | `AutomaticRoute.onLaunch` | `AutomaticRoute.choose` | `StopCard.savedWait` | Next Step Taken by Kotlin App on Reopen |
|---|---|---|---|---|
| `01-idle` | `NONE` | `PREPARE` *(on Start tap)* | `null` | Starts nothing; Home shows **Ready when you are** with **Start**. |
| `02-translate-snapshot` | `CONTINUE` | `CONTINUE_RUN` | `null` | Auto-resumes `translate`; `continueExisting` reuses verified snapshot and runs `buildStage`. |
| `03-translate-staged` | `CONTINUE` | `CONTINUE_RUN` | `null` | Auto-resumes `translate`; `continueExisting` reuses snapshot + staged `build-receipt.json` and runs apply. |
| `04a-translate-mid-apply` | `CONTINUE` | `CONTINUE_RUN` | `null` | Auto-resumes `translate`; `dirtyPackages=true` enters `recoverWithNormalFallback` rollback before continuing. |
| `04b-translate-post-apply` | `CONTINUE` | `CONTINUE_RUN` | `null` | Auto-resumes `translate`; `patch_payload_verified=true` and `applied-manifest.json` present causes `recoverLocked` to finish forward (restore normal APK + finalize). |
| `05-stop-pending` | `STOP` | `RECOVER_PATCH` | `null` | Auto-starts Stop flow: `RECOVER_PATCH` rolls back dirty files and restores normal APK, then `RESOLVE_STOPPED` marks run `stopped`. |
| `06-remove` | `CONTINUE` | `CONTINUE_RUN` | `null` | Auto-resumes `remove`; `continueExisting` reuses snapshot and finishes Remove (dropping `pristine/delta.bin` on finalize). |
| `07a-redownload-consent` | `CONTINUE` | `CONTINUE_RUN` | `REDOWNLOAD_ANSWER` | `MainActivity.resumeSavedAction` returns early (`redownload.needsAnswer`); Home shows Re-download review card. |
| `07b-redownload-approved` | `CONTINUE` | `CONTINUE_RUN` | `null` | Auto-resumes `translate`; approved Re-download enters `redownloadStage` to delete damaged files. |
| `07c-redownload-deleted` | `CONTINUE` | `CONTINUE_RUN` | `REDOWNLOAD_DOWNLOAD` | `MainActivity.resumeSavedAction` returns early (`redownload.state == "deleted"`); Home shows **Open game** + **Downloads finished**. |
| `08-emergency-restore` | `NONE` | `VERIFY` | `null` | Starts nothing at launch; Home shows **Finish your game safely** with **Check restored game app** (`Step.VERIFY`). |
| `09-first-setup-waiting` | `CONTINUE` | `WAIT_FOR_DOWNLOADS` | `null` | Auto-launches `WAIT_FOR_DOWNLOADS` confirmation dialog while parent `translate` run may continue. |
