# 2026-12-19 - Rust wireless ADB shell consolidation

Decision: [ADR-029](../../rust/DECISIONS.md); feature record: [Flutter cutover](../features/flutter-cutover.md).

## Result

After the Flutter cutover the only shipped runtime logic still duplicated outside Rust was the
Kotlin wireless ADB client and a dead Kotlin `WorkerStatus`. Both are now gone from the Flutter
Android plugin; Flutter remains the UI (ADR-029).

- `hokace-adb`: added `AdbClient::open_shell_owned` / `OwnedShell` with a polled read timeout and
  `ShellCloser` handle so another thread can wake a blocked read; `AdbMessage::header_payload_length`
  supports buffered message framing. `ShellStream::read` shares the same message loop.
- `hokace-adb-jni` (`libhokace_adb_rs.so`): kept `nativePair`; added `nativeKeyExists`,
  `nativeAnswersStls`, `nativeOpenShell`, `nativeReadShell`, and `nativeCloseShell`. Shell handles
  stream on a thread-safe table; `nativeReadShell` returns `null` at end of stream and throws
  `IOException` with the Rust error on connection failure. `nativeOpenShell` reports `not_paired: ...`
  for a refused key.
- Flutter Android plugin: added `AdbShellRust.kt` (thin `InputStream`/`PipedOutputStream` pump with
  the original end reasons: `shell exited`, `closed by the patcher`, `connection lost (...)`), rewired
  `WirelessWorkerStarter` and `AdbMdns.answersStls` to Rust, deleted `AdbClient.kt`, `AdbKey.kt`,
  `AdbProtocol.kt`, and `WorkerStatus.kt`, removed `org.conscrypt:conscrypt-android:2.7.0`, and removed
  the obsolete `AdbMessage` and `WorkerStatus` unit tests. Kotlin keeps mDNS NSD discovery, worker
  binding, notifications, Shizuku/Root platforms, and package installer glue.
- Build recipe (`tools/ci/build_flutter_android.ps1`): the APK alignment check now runs the Rust
  `hokace-core` binary `check_android_native` (byte-identical report to `check_android_native.py` on
  the same APK), and the inline Python APK ZIP audit is PowerShell/.NET. Only the
  `rust/generators/flutter_ui.py --check` build-time generator check remains Python.

## Verification

- `cargo test --manifest-path rust/hokace/Cargo.toml -p hokace-adb -p hokace-adb-jni`:
  `hokace-adb` 20 passed (plus 1 doc-test) and `hokace-adb-jni` 5 passed, 0 failed. New tests cover
  an owned loopback shell stream, waking a blocked read via the closer, STLS probing, and the shell
  handle stream/close lifecycle.
- `cargo clippy -p hokace-adb -p hokace-adb-jni --tests`: clean.
- `cargo build -p hokace-bridge -p hokace-adb-jni --release --locked --target aarch64-linux-android`
  with NDK 28.2.13676358: succeeded; `libhokace_adb_rs.so` exports all six `Java_..._AdbPairingRust_*`
  symbols.
- `flutter/android/gradlew.bat -p flutter/android --no-daemon :hokace_android:testDebugUnitTest`:
  `BUILD SUCCESSFUL`.
- `tools/ci/build_flutter_android.ps1` (arm64-v8a release): passed twice, second run using the Rust
  alignment checker and PowerShell ZIP audit. Output:
  `Verified 665 APK entries: libhokace_bridge.so + libhokace_adb_rs.so + 581 engine manifest files present, 0 Python/Chaquopy entries.`,
  4 native libraries all 16 KiB ELF aligned, `zipalign -c -P 16 4` passed, APK SHA-256
  `e516f287f3ae923d1d57eb1267c7912f29bf9f8156d004b119ec5baaa4b5f7be` (debug-signed because
  `ANDROID_RELEASE_KEYSTORE` is unset).
- R8 mapping keeps `AdbPairingRust` and its native method names; `classes.dex` contains all six
  `native*` symbols and no `AdbClient`/`AdbKey`/`AdbProtocol`/`WorkerStatus`/Conscrypt references.
- `check_references.py`: `all references resolve`; `check_staging_contract.py`: contract in place.

## Limits and follow-up

- No phone was attached for this pass. The on-device wireless path (discovery, connect, shell start,
  and worker loss/refusal handling) still needs a live wireless run on a paired phone before the next
  release gate.
- The legacy `android/` fallback app and `tools/research/check_android_native.py` were intentionally
  left untouched as reference/legacy code.

## Live wireless verification on device (2026-12-19)

Phone: Redmi Note 9 Pro `ebad528e`, Android 15 (API 35), Flutter APK `versionCode=2010406`
`versionName=2.1.4.6`, SHA-256 `e516f287f3ae923d1d57eb1267c7912f29bf9f8156d004b119ec5baaa4b5f7be`, installed with
`adb install -r` over the previously installed build (`firstInstallTime` unchanged). Game APK
`com.tencent.tmgp.osgame` stayed `ca34e87561a4de19ea4028e9bd5c255458102004a3da89356f8dc0e71c3fac25`.

- **Connect + shell + full run (wireless):** tapped Start on the Wireless debugging provider. Trace:
  `mDNS names port 40681 / 37811 ... nothing listens there; ignored`, `Connecting to wireless debugging on
  port 40507`, `Started the app's own worker starter over ADB after 184 ms`, `Worker binder from app's own
  starter after 1082 ms, binder alive true`, `worker attached as uid 2000`, then a complete English run
  (`Rebuilt 7 files from the pristine delta`, `Restoring normal game APK`, `Kept the pristine delta ...`).
  Worker state `status: complete`, `counts: {text_tables: 555, applied_textures: 232, skipped_tables: 0,
  skipped_textures: 0}`; the UI showed `Translation added` / `Done`.
- **Stop safely over wireless:** started another run and tapped `Stop safely`; trace `Stopping safely` ->
  `Restoring normal game APK` -> `Normal game APK verified; interrupted session recovered` -> `Stopped
  safely; the game files and app are consistent`; worker state `stopped_consistent`, `phase: CANCELLED`.
- **Refused key (`AdbNotPaired` path):** replaced `no_backup/adb/adbkey.pk8` with an unpaired key and tapped
  Start. `nativeOpenShell` mapped the TLS `CertificateUnknown` refusal to `AdbNotPaired`; trace logged
  `Wireless debugging refused the key`, the pref `paired` flipped to `false`, and the UI showed the
  `Pair the patcher with wireless debugging first...` message (the `REFUSED` refusal). The next Start
  refused locally with the same message. Restored the original key and `paired=true`; the job still in
  memory kept the refused result until force-stop, after which the app returned to `Ready when you are`
  with no error. `adb devices` still shows the phone on USB.
- **Cleanup:** original `adbkey.pk8` restored (SHA-256 `8f4608a4...`), original `wireless-debugging.xml`
  (`paired=true`) restored, temporary files under `/data/local/tmp` removed.
- **Note (pre-existing, not caused by this change):** the Android completed card/notification always
  uses `completed_no_counts*` (the Dart model ignores the `counts` field), so the UI reads `result counts
  are unavailable` even though `worker-state.json` carries `555/232/0/0`. The adapter's `counts` are
  correct; wiring them into the card is a follow-up if wanted.

## Review follow-up and second live pass (2026-12-19, later)

Gemini Web review (`gemlatch`, task `task_20261219_162023_b25f1d`, Neon) returned `CHANGES_REQUESTED`:

- Blocker: `OwnedShell::read` did not retry `io::ErrorKind::Interrupted` (EINTR), which would end the
  shell stream under ART signal/GC on Android. Fixed in `rust/hokace/adb/src/client.rs`; also switched the
  shutdown flag to `Release`/`Acquire`, added an empty-buffer guard, bounded the `A_OPEN`/`A_OKAY`
  exchange with `HANDSHAKE_TIMEOUT`, and added a loopback TLS `open_shell_owned` test
  (`hokace-adb` now 21 tests).
- Blocker: the PowerShell manifest check treated an empty JSON object (`{}`) as truthy, unlike the
  removed Python check. Fixed by counting map properties and requiring a numeric `schema == 1` plus
  non-empty `files` and `producer_inputs`.
- Warning: `WirelessWorkerStarter.close()` could race `start()` and leave a newly opened shell running.
  `start()`/`close()` now coordinate through a lock/closed flag: a shell that finishes opening after
  `close()` is closed immediately and the run fails with `Worker starter was closed`.
- Warning: `check_android_native` now runs from `rust/hokace` with `--locked` and explicit absolute paths.

Re-verification after the fixes:

- `cargo test -p hokace-adb -p hokace-adb-jni`: 21 + 5 passed, 0 failed; `cargo clippy` clean; `rustfmt` clean.
- `:hokace_android:testDebugUnitTest`: `BUILD SUCCESSFUL`.
- `tools/ci/build_flutter_android.ps1` passed: 665 APK entries, 4 native libraries all 16 KiB aligned,
  ZIP alignment passed, 0 Python/Chaquopy entries; APK SHA-256
  `7ffd432b46d92644088b6b4dda0ab16a6401c1083b472555a81c6f7f236c3d16` (debug-signed).
- Installed with `adb install -r`; the rebuilt APK connected over wireless (`Started the app's own worker
  starter over ADB after 77 ms`, `worker attached as uid 2000`), the pref already said `paired=true`, so
  Launching Start pressed ahead through `Opening game data access` and replaced the game app with the
  access APK. Tapping Stop did not register (the running card's button only exists in the scrolled layout),
  so the run continued. This was watched through to completion: `Rebuilt 7 files from the pristine delta`
  -> `Restoring normal game APK` -> `Kept the pristine delta for the next language switch`,
  `status: complete`, counts `555/232/0/0`, and the installed game APK returned to the normal
  `ca34e875...`. That also exercised the shell stream for a full ~6.4 minute run.
- Cleanup: the `paired=true` pref was behind an already-deleted `no_backup/adb` key, so the app was
  returned to its natural unpaired state (`no_backup/adb` removed, pref cleared to `paired=false` by
  the launch, UI shows `Pair`). The next pair through the notification will recreate the key. Game APK
  `ca34e87561a4de19ea4028e9bd5c255458102004a3da89356f8dc0e71c3fac25`, wireless debugging enabled.

## Wrap-up

- Final APK (after review fixes): SHA-256 `7ffd432b46d92644088b6b4dda0ab16a6401c1083b472555a81c6f7f236c3d16`
  (`versionCode=2010406`, `versionName=2.1.4.6`, debug-signed), installed on `ebad528e`.
- Phone left in its natural state: game APK `ca34e87561a4de19ea4028e9bd5c255458102004a3da89356f8dc0e71c3fac25`,
  wireless debugging enabled, app waiting on the `Pair` action (the patcher key was removed with
  `no_backup/adb`; the stale `paired=true` pref is only honoured when the key file exists, so the
  next notification pair starts clean). Temporary files under `/data/local/tmp` from this run removed.

## Android completed-card result counts fix (2026-12-20)

Problem (pre-existing, found during live wireless pass): the Android completed card and completion
notification always showed `completed_no_counts*` ("result counts are unavailable") even though
`worker-state.json` carried `counts: {text_tables, applied_textures, skipped_tables, skipped_textures}`;
the Dart `AndroidWorkerRecord` model ignored `counts`/`removed`/`redownloaded`/`root`.

Fix (Gemini Web via GemLatch, task `task_20261220_165255_0d27ba`):

- `AndroidWorkerRecord` now parses typed `AndroidWorkerCounts` (all four count fields required as
  numbers; partial/invalid counts yield `null`), plus `root`, `removed`, `redownloaded`.
- `formatAndroidCompletionText` (`android_controller.dart`) is shared by the completed card and the
  completion notification: patch with counts -> `completedCounts` / `completedCountsRoot`; patch
  without counts -> `completedNoCounts` / `completedNoCountsRoot` (unchanged); remove unchanged
  (`removalVerified` / `removalVerifiedRoot`). Root is taken from the record (`root: true`) and falls
  back to the provider.
- `_buildCompletedCard` shows the summary line plus `Finished in`, then the four count lines as
  `AceMetricRow` rows (same style as Windows USB and Space freed); the code that still shows
  `result counts are unavailable` only remains for records without counts.
- Tests added in `android_workspace_test.dart` and `android_controller_test.dart` (EN/ID counts card,
  root counts, invalid-counts fallback, notification text for patch/root/fallback/remove).

Verification: `flutter test` (all 79 passed, 4 skipped), `flutter test test/android_workspace_test.dart
test/android_controller_test.dart` (40 passed), `flutter analyze --no-fatal-infos` (only pre-existing
deprecation infos), `python rust/generators/flutter_ui.py --check` OK, `check_ui_strings.py` OK.
`strings.json` and generated files were not modified.

## On-device attempt for the counts UI (2026-12-20)

Installed the rebuilt Flutter APK (`versionCode=2010406`, `versionName=2.1.4.6`, SHA-256
`64247e0e89d952a4f85897145dfb0e7beba3a0c3b0c748054b0a6c39cc8c49e2`) on `ebad528e`. On launch the
reopen route shows `Ready when you are` even with a completed `worker-state.json` on disk, because
`deriveScreenRoute` only routes to the completed card when the last flow step is `end/result`;
a fresh process has no last step. The completed card stays verified by the widget tests (`flutter
test` 79 passed / 4 skipped) and the Dart analyze pass; no live completed-card capture was taken.
The patcher on the phone is unpaired again (the key was regenerated by a pairing at 00:04 while the
build was being made; wireless debugging is on, `paired=true`).

## Encyclopedia → Diamond Frenzy → Starting Lineup check (2026-12-20)

Reached on `ebad528e` after the full patch run (game APK `ca34e87561a4de19ea4028e9bd5c255458102004a3da89356f8dc0e71c3fac25`,
`versionName=2.0.1`): Lobby → Lineup (bottom-right) → `Encyclopedia` (top-right) → `Diamond Frenzy` tab →
`Starting Lineup` tab.

Findings: the header `逆天改命卡包` and every cover's hero label (百里玄策, 沈梦溪, 狄仁杰, 铠, 马可波罗,
米莱狄, 安琪拉, 姬小满, 赵云, 大乔, 马超, 貂蝉, 孙膑, 蒙犽, 芈月, 老夫子, …) are still Chinese in the
patched build. This matches the recorded withdrawn cycle (`9E45602F1857539D` in `tools/extra_text.py`,
`docs/features/card-pack-covers-cycle.md`): the 60-string covers bin is prime-only and not in
`SAFE_ASSETS`, so a stock full run leaves it Chinese; the English side panel / Related text renders in
English. The rest of the Diamond Frenzy Encyclopedia tabs (Gameplay Intro tab and the
`Starting Lineup` list) and the lobby/menu text are English as expected.

Screenshot: `C:\Users\M1n3r4I5\AppData\Local\Temp\opencode\enc-diamond-starting-lineup.png` (raw
2400x1080 landscape); no repo copy was added.

## Full ADR-029 live wireless exit-gate cycle (2026-12-23)

Phone: Redmi Note 9 Pro `ebad528e`, Android 15 (API 35), release-signed Flutter APK `versionName=2.1.4.8`
(`versionCode=2010408`, SHA-256 `7042f34dbdc87105cc5060d472b158a44019683f38879095a4f33682e5100572`,
APK native libs: `libapp.so`, `libflutter.so`, `libhokace_bridge.so`, `libhokace_adb_rs.so`; zero
Conscrypt, zero Python/Chaquopy). Game APK `com.tencent.tmgp.osgame` `versionName=2.0.1`
(`versionCode=856397`, SHA-256 `ca34e87561a4de19ea4028e9bd5c255458102004a3da89356f8dc0e71c3fac25`).
Wireless debugging paired (`paired=true`, `no_backup/adb/adbkey.pk8` present) and connected on port
`38465` for all three operations, with stale mDNS ports `40681`/`37811` ignored cleanly via Rust
STLS probe.

1. **Reconnect + Switch (English -> Bahasa Indonesia):**
   - Session `5ed6062e-dbdc-4e18-a829-35a35354cca5` (`action: patch`, `status: complete`, `phase: COMPLETE`).
   - Trace: prepare connected over wireless ADB (`158 ms`, binder `651 ms`); patch connected (`123 ms`,
     binder `669 ms`, `worker attached as uid 2000`), rebuilt 7 files from the pristine delta, applied
     `1/1.db` and `1/1_0.db`, restored normal game APK (`ca34e875...`), kept pristine delta, and closed
     cleanly (`closed by the patcher` after `399,544 ms`).
   - Counts: `text_tables: 606`, `applied_textures: 258`, `skipped_tables: 0`, `skipped_textures: 0`.
   - Live UI completed card rendered all four counts (`Tabel teks diterapkan: 606`, `Gambar diterapkan: 258`,
     `Tabel teks dilewati: 0`, `Gambar dilewati: 0`, `Selesai dalam 6:48`).

2. **Reconnect + Remove (restore original Chinese):**
   - Triggered from the overflow menu (`Hapus terjemahan`) and confirmed in the dialog.
   - Session `571934c5-16a9-4e2a-a898-0bd644a50ec7` (`action: remove`, `status: complete`, `phase: COMPLETE`,
     `removed: 7`).
   - Trace: prepare connected (`202 ms`, binder `875 ms`); remove connected (`93 ms`, binder `783 ms`,
     `worker attached as uid 2000`), rebuilt and restored all 7 original game files (`1/1.db`, `1/1_0.db`,
     `10/10.db`, `10/10_0.db`, `1050016095/1050016095_0.db`, `15/15_0.db`, `19/19_0.db`), restored normal
     game APK (`ca34e875...`), cleared `pristine/delta.bin`, and closed cleanly (`closed by the patcher`
     after `276,202 ms`).
   - Live UI completed card showed `Terjemahan dihapus` / `Selesai dalam 4:44`.

3. **Reconnect + fresh Translate (original Chinese -> English):**
   - Switched language back to English, tapped `Start another patch` -> `Start patching`.
   - Session `d64d1033-c907-412b-868c-e1e2d3bbb49c` (`action: patch`, `status: complete`, `phase: COMPLETE`).
   - Trace: prepare connected (`193 ms`, binder `520 ms`); patch connected (`80 ms`, binder `719 ms`,
     `worker attached as uid 2000`), logged `No pristine delta for this phone: built from the game files as
     they are`, applied all 7 package files (`1/1.db`, `1/1_0.db`, `10/10.db`, `10/10_0.db`,
     `1050016095/1050016095_0.db`, `15/15_0.db`, `19/19_0.db`), restored normal game APK (`ca34e875...`),
     saved fresh `pristine/delta.bin` (`74,523,441` bytes), and closed cleanly (`closed by the patcher`
     after `375,770 ms`).
   - Counts: `text_tables: 557`, `applied_textures: 232`, `skipped_tables: 0`, `skipped_textures: 0`.
   - Live UI completed card rendered all four counts (`Text tables applied: 557`, `Images applied: 232`,
     `Text tables skipped: 0`, `Images skipped: 0`, `Finished in 6:23`).

- **Verdict:** **PASS** — ADR-029 live Wireless debugging exit gate (Ticket 09 item 1) satisfied end-to-end
  (reconnect, Switch, Remove, fresh Translate, normal APK verification, and completed-card counts). Phone
  left in its English-patched state (`language=en`, `provider=wireless`, `paired=true`, `pristine/delta.bin`
  held, game APK `ca34e875...`, `/data/local/tmp/ui.xml` removed).
