# Kotlin saved-state capture for Flutter cutover 06

The debug app, disposable fixture and instrumentation APKs build with `android\gradlew.bat -p android :app:assembleDebug :fixture:assembleDebug :app:assembleDebugAndroidTest`. Use a dedicated test phone. Capture each case before reopening Kotlin, then record what Kotlin actually does on reopen. The cases below describe evidence to collect.

| App-private path | Kotlin writer |
|---|---|
| `files/runs/<id>.json` and any `.new` or `.bak` sibling | `RunStore` |
| `files/sessions/<id>/journal.json`, `build-attempts/<id>/result/build-receipt.json`, `redownload-plans/<id>/` | `SessionJournal`, `PatchCoordinator`, `ArtifactReceipts`, `RedownloadPlans` |
| `files/recovery/<sha256>/{normal.apk,identity.json}` | `RecoveryStore` |
| `files/preparations/<id>/receipt.json` and its referenced files | `ApkPreparation` |
| `files/first-setups/<id>/journal.json`, `files/setup-requests/` | `FirstSetupJournal`, `FirstSetupRequestStore` |
| `files/pristine/` including `delta.bin`, `staged-hashes.json`, `restore-refused.json`, `redownload.json` when present | `PristineDelta` |
| `files/emergency-restore.json` and any AtomicFile companions | `EmergencyRestoreStore` |
| `shared_prefs/shell-provider.xml` key `provider` | `ShellProvider` |
| `shared_prefs/worker-starter.xml` with its device-specific boolean key | `ShizukuWorkerStarter` |
| `shared_prefs/patch-language.xml`, `wireless-debugging.xml`, `notifications.xml` when present | `PatchLanguage`, `WirelessDebugging`, `RunNotification` |

| Capture | Verify before capture | Record after opening Kotlin |
|---|---|---|
| Idle | No active run | First screen and selected provider |
| Translate after snapshot | `SNAPSHOT_READY` in the session journal | Resume or recovery route and first operation |
| After staging | `STAGED` and the sealed build receipt | Whether the sealed build is reused |
| After apply, before verification | Staged game files have been written and `patch_payload_verified` is false or absent | Recovery route, payload verification, final normal APK hash |
| Stop pending | The durable Stop intent is saved | First recovery action and final verdict |
| Close pending | The durable Close intent is saved | First recovery action and final verdict |
| Remove interrupted | Journal shows Remove and its latest durable mutation | First recovery action and restored layer hashes |
| Re-download pending | Pending plan, journal, and staged hashes are linked | What consent is requested and which plan resumes |
| Emergency restore armed | `verification_pending` in `emergency-restore.json` | Verification route and final normal APK hash |

For the debug build, set a line breakpoint at `android/app/src/main/java/dev/halixm/hokacepatcher/PatchCoordinator.kt:764`, on `transaction.finishApply(hashes, verified)`. Use a disposable workflow and check that the breakpoint is hit after the loop over `changed`. For a signed build, use an explicit test-only barrier at the same boundary. Confirm both conditions with the fixture before using the same boundary for the two signed handoffs in ticket 13. Record the exact build hash and breakpoint or barrier for both apps alongside the capture. A timed force-stop alone does not establish the boundary.

Preview the attached device, then copy this PowerShell 7.4+ example. Use a fresh output directory outside the repo. `run-as` requires a debuggable installed Kotlin build. Preserve an installed signed build and its data if Android refuses replacement.

```powershell
$adb = (Resolve-Path '.\resources\adb\adb.exe').Path
& $adb devices -l
$serial = 'TEST_DEVICE_SERIAL'
$fixtureRoot = 'D:\hokace-private-fixtures'
New-Item -ItemType Directory -Force -Path $fixtureRoot | Out-Null
$package = 'dev.halixm.hokacepatcher'
$case = 'after-staging'
$selection = 'for f in files/runs files/sessions files/recovery files/preparations files/first-setups files/setup-requests files/pristine files/emergency-restore.json* shared_prefs/shell-provider.xml shared_prefs/worker-starter.xml shared_prefs/patch-language.xml shared_prefs/wireless-debugging.xml shared_prefs/notifications.xml; do if [ -e "$f" ]; then printf "%s\n" "$f"; fi; done | tar -cf - -T -'
& $adb -s $serial exec-out "run-as $package sh -c '$selection'" > "$fixtureRoot\$case.tar"
if ($LASTEXITCODE -ne 0) { throw 'Capture failed' }
tar -tf "$fixtureRoot\$case.tar"
Get-FileHash -Algorithm SHA256 "$fixtureRoot\$case.tar"
```

Keep the raw archive private. Share only synthetic, sanitized fixture records and synthetic referenced bytes. Exclude game APKs, live game payloads, keys, device IDs and pairing data. Keep internal hashes and links consistent with sanitized bytes so tickets 07 and 08 can verify the fixtures. Add the sanitized results beside `tools/research/fixtures/run_artifacts`.

