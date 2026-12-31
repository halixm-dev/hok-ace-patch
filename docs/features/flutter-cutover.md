---
feature: flutter-cutover
status: delivered; offline parity and live acceptance passed, release workflow lifted
updated: 2026-12-18
branch: feat/flutter-cutover
---

# Flutter cutover

## Report

### What landed

One Flutter app (`flutter/`) on the shared Rust core (`rust/hokace/`) is now the primary release for both Windows (PC edition and Android USB) and Android (on-device patching), replacing the PyInstaller Windows executable (`app/`) and the Chaquopy/Kotlin Android APK (`android/`).

- **Bridge and platform plugin:** `flutter_rust_bridge` v2.13.0 exposes the Rust core (`hokace-bridge`) to Dart with streaming progress, logs, and cancellation. A thin Kotlin plugin (`flutter/packages/hokace_android/`) owns Shizuku, Root, and Wireless debugging worker binding, foreground service lifecycle, package-installer intents, mDNS discovery, and the pairing notification, with Rust calling the worker directly over JNI.
- **Rust Android stores, state machine, and ADB pairing:** All Kotlin saved-state formats, journals, receipts, and run orchestration were ported into `hokace-core::android_host` against sanitized device fixtures ([`rust/hokace/core/fixtures/kotlin_saved_state/README.md`](../../rust/hokace/core/fixtures/kotlin_saved_state/README.md)). Wireless-debugging SPAKE2 pairing was ported to Rust (`hokace-adb`, `hokace-adb-jni`, `libhokace_adb_rs.so`), removing the C++/BoringSSL pairing code from both Android builds. On 2026-12-19 the wireless `adbd` shell client, key handling, and mDNS TLS probe also moved into `hokace-adb`/`hokace-adb-jni`, removing the Kotlin `AdbClient`/`AdbKey`/`AdbProtocol` and Conscrypt dependency; Kotlin keeps platform glue and mDNS NSD discovery (ADR-029).
- **Shared Flutter UI and design generation:** Theme tokens, localized English/Indonesian strings, fonts, and branding assets are generated from `resources/ui` and `resources/fonts` via `flutter_ui` (`hokace-devtools`) and checked by `tools/research/check_ui_strings.py`. Shared widgets (`flutter/lib/src/ui/shared/`) and the pure `android_view_model.dart` projection serve PC, USB, and Android workspaces (see [shared design](shared-design.md)).
- **Release pipeline and cutover:** Dedicated [`.github/workflows/release.yml`](../../.github/workflows/release.yml) owns `android-v*` tags, calling `flutter-android.yml`, `flutter-windows.yml`, `android.yml` (repository `checks` plus legacy Android fallback), and `windows.yml` (legacy Windows fallback) in parallel. Primary downloads are `hok-ace-patch.apk` (Flutter arm64, 16 KiB aligned, zero Python) and `hok-ace-patch-windows-x64.exe` (single-file portable exe built by `hokace-bootstrap` from the verified Flutter Windows bundle, which extracts to `%LOCALAPPDATA%\HOK ACE Language Patcher\app` and holds `hokace_patcher.exe`, `hokace-cli.exe`, `hokace_bridge.dll`, VC++ runtime DLLs, `resources/`, and notices). Both Android apps' in-app updaters fetch `hok-ace-patch.apk`, so an existing Kotlin install updates in place to Flutter. The legacy Kotlin APK (`hok-ace-patch-legacy-android.apk`), PyInstaller Windows exe (`hok-ace-patch-legacy-windows-x64.exe`), and `hok-ace-patch-codec-sources.zip` ship beside the first Flutter release as fallback downloads, with fallback instructions in `tools/ci/release_notes.sh` and [the release runbook](../runbooks/release.md).

### Verification

- **Rust ADB pairing (2026-12-17):** Paired against real `adbd` on Redmi Note 9 Pro (Android 15) and Mi 10T Pro (Android 12/MIUI 14); `cargo test -p hokace-adb -p hokace-adb-jni` passed (20 passed, 0 failed); Flutter arm64 release APK verified with `libhokace_bridge.so` + `libhokace_adb_rs.so`, 16 KiB ELF/ZIP alignment, and 0 Python/Chaquopy entries. See [2026-12-17 Rust ADB pairing evidence](../evidence/2026-12-17-rust-adb-pairing.md).
- **Rust ADB shell consolidation (2026-12-19):** Wireless shell streams, key checks, and mDNS TLS probes moved to `hokace-adb`/`hokace-adb-jni`; `cargo test -p hokace-adb -p hokace-adb-jni` passed (20 + 5 passed), `:hokace_android:testDebugUnitTest` passed, and a full `build_flutter_android.ps1` release build passed with the Rust alignment checker and PowerShell ZIP audit. On-device wireless run remains the live gate. See [2026-12-19 Rust ADB shell evidence](../evidence/2026-12-19-rust-adb-shell.md).
- **Offline parity (2026-12-17):** `build_flutter_windows.ps1` passed `hokace-cli.exe --smoketest` (`ok: true`, including `catalogs` and `catalog supplement`) and zip verification (0 forbidden/Python entries); paired Python-vs-release-Rust pipeline runs on clean 2.1.0.1 Android dump matched `identical` in both `en` and `id` after porting the 3 S2 card dictionary chunk keys and native chunk expansion (`cargo test -p hokace-core`: 313 passed, 0 failed). See [2026-12-17 offline parity evidence](../evidence/2026-12-17-offline-parity.md).
- **Live acceptance (2026-12-18):** Full PC live cycle (Install, launcher acceptance, Check, user-confirmed English screens, Remove, launcher re-acceptance without repair, restored Chinese) passed on `D:\WXQ` (launcher `26121.0.2.30004`, data `2.1.0.1`). Full Android live cycles passed on Redmi Note 9 Pro (Android 15) across Shizuku, Root, and Wireless debugging (including fresh notification pairing, Translate, Switch, Remove, and Stop safely recovery), plus in-place upgrade from release-signed Kotlin `versionCode=308` stopped at `STAGED` to Flutter `versionCode=313` continuing the saved run without re-prompting Shizuku, and Free up space / Stop safely verification on Flutter `versionCode=314`. See [2026-12-18 live acceptance evidence](../evidence/2026-12-18-flutter-live-acceptance.md) and the [lab notebook](../lab-notebook.md).
- **Final Ticket 14 release-lift checks (2026-12-18):** `build_flutter_windows.ps1` passed with all `hokace-cli --smoketest` checks `ok`, a `683`-entry Windows zip with `0` forbidden/Python entries, and a single-file exe extraction + GUI launch smoke test (SHA-256 `5DE1EE7E...FA52C3C`); `check_references.py`, `check_staging_contract.py`, `check_bridge_codegen.ps1`, Flutter UI/string checks, `flutter test` (`62` passed, `4` skipped), `flutter analyze --no-fatal-infos`, and targeted Rust tests all passed. See [2026-12-18 release lift evidence](../evidence/2026-12-18-flutter-release-lift.md) and the [lab notebook](../lab-notebook.md).
- **Windows PC in-app updates (2026-12-18):** Added the Windows release parser, masthead overflow menu (`Check for updates`, `Report to Discord`, `GitHub source`), update card, verified download (size and optional SHA-256), and single-file bootstrap `--hokace-apply-update` self-replacement helper. Rebuilt artifacts (SHA-256 `bf9901c6...4ba6e959f` exe), `flutter test` (`70` passed, `4` skipped), Rust tests, static checks, GUI launch, and helper swap/relaunch smoke all passed. See [2026-12-18 PC in-app update evidence](../evidence/2026-12-18-pc-in-app-updates.md) and the [lab notebook](../lab-notebook.md).

### Journey log

- **Bridge, plugin, and saved-state foundations (Tickets 01–02, 06–08):** Pinned `flutter_rust_bridge` v2.13.0; built the thin Kotlin Shizuku/worker/installer/pairing plugin; captured sanitized Kotlin saved-state fixtures on an ARM64 phone; ported Android stores, journals, receipts, and the run state machine into `hokace-core::android_host`.
- **Shared Flutter shell and workflows (Tickets 03–05, 09):** Generated theme, strings, and fonts from `resources/ui` and `resources/fonts`; wired PC edition, Windows USB, and Android workflows on the Rust core.
- **Rust ADB pairing (Ticket 10):** Ported SPAKE2 + TLS 1.3 pairing into `hokace-adb` and `hokace-adb-jni`, verified on two physical phones, and removed C++/BoringSSL pairing from both Android builds.
- **Release build pipeline and offline parity (Tickets 11–12):** Added `build_flutter_windows.ps1`, `build_flutter_android.ps1`, and CI workflows; caught and fixed a 2-file S2 card-dictionary chunk-layout divergence (`1/1.db`, `1/1_0.db`) so release `hokace-cli.exe` matched Python byte-for-byte on 2.1.0.1 in both languages.
- **Live acceptance and UI polish (Ticket 13):** Fixed Root shared-symlink canonicalization (`RustWorkerBridge.privateRoot` and `patch_coordinator/mod.rs`), refactored shared desktop/Android UI widgets, fixed `space_freed` terminal handling in `automatic_flow.rs` and `route.rs`, and passed all PC, Android (Shizuku/Root/Wireless), and Kotlin-to-Flutter upgrade live gates.
- **Release lift (Ticket 14):** Promoted Flutter workflows into `.github/workflows/release.yml`, added the `hokace-bootstrap` single-file portable Windows exe, kept legacy Kotlin/PyInstaller builds as first-release fallback downloads while the legacy Android in-app updater still fetches the primary Flutter APK, updated `tools/ci/release_notes.sh` and contributor/release documentation, and promoted this record.
- **Force closes after 2.1.4.2 (2026-12-30):** Users reported the patcher closing in the middle of a patch on
  every Flutter release. Reading the code against the Kotlin app found three connections the port had lost:
  the next step was started from the background, where Android 12 and later refuse it; a destroyed service no
  longer told Rust to stop; and the log (then *Save log for help*, now *Send log*) no longer held Android's exit reasons or memory readings.
  All three are restored. See the [memory event](../agents/memory/01-capture/events/2026-12-30-patcher-force-close.md).
- **What a log could not show (2026-12-31):** A log from 2.2.2.2 held Android's exits for the patcher only, no phone
  start time, and a logcat that was nine tenths `jni` trace lines, so it could not say whether the game had crashed.
  The log now holds the game's exits, the game app's version and the phone's start time, and the Rust bridge logs
  warnings and errors only. The "force closed" report that led here is still open: that log was not the player's.
  See the [memory event](../agents/memory/01-capture/events/2026-12-31-force-close-log-gaps.md).

- **A blocked install read as a dead end (2026-12-31):** A player on 2.2.1.2 saw Android's raw
  `INSTALL_FAILED_USER_RESTRICTED` text above *Restore interrupted patch*. The Kotlin app explained that code; the
  port showed the worker's error unchanged. The stop card now says the phone blocked the installation and names the
  button *Try installation again*, also after a restart. The button is still `recover`, which installs the game app
  again and then continues the saved patch. The log keeps Android's own wording.
- **Windows hid the same refusal (2026-12-31):** A USB run replaced the phone's refusal with a general APK error, then
  its automatic retry replaced that with *Automatic retry stopped*. `install_prepared` now keeps
  `error_install_blocked` and `error_play_protect_blocked`, and `continue_run` does not retry them on its own: the run
  already asked the phone twice. Windows shows the same message and *Try installation again*, which is `recover`. After a
  restart the card shows its usual recovery button, because the saved record holds no install error.
- **A Windows log said nothing about the phone (2026-12-31):** A player on 2.3.1.1 installed the USB driver and sent
  the log 12 seconds later, before any run. Nothing in it said whether Windows saw the phone. The log now holds what
  adb sees each time that changes and once more after the driver installer (`phone missing`, `phone unauthorized`,
  `adb cannot run: …`), never a serial number. The Setup card names a phone that does not respond and an ADB that
  cannot run; both had read *Not connected*. It offers the driver only while ADB runs and sees no phone. Lines adb
  prints while its server starts were read as phones, so the first check could say *More than one phone*.
- **A log without a story (2026-12-31):** That log also gave no hint of what the player saw. *Send log* now asks what
  went wrong and what the player did before that; *Send* stays off until each has an answer. The phone's model is not
  asked: the log now holds it as soon as a phone allows USB debugging (`phone device (SM S928B)`), not only after Start.
  A phone that adb cannot see leaves no model. The answers lead the log as `== Player report ==`, one line each, so
  typed text cannot pass for a log line. A pasted row of `adb devices` keeps its tab, by which `maskPhones` finds the
  serial number. The answers stay in the dialog until a log with them is sent; what is written during a send stays too.
- **Several phones (2026-12-31):** Windows told the player to disconnect all but one. The Setup card now lists them by
  model (`adb devices -l`) and serial number, and Start works on the chosen one. The run always waits for the phone on
  screen. When the chosen phone is gone, the one left does not take its place: the player picks again. *Remove
  translation* is hidden until then, like Start is off, because a run locks the list.

### Still owed

- A phone run of the blocked install on MIUI or HyperOS: refuse the install request, tap *Try installation again*,
  accept it, and check that the patch finishes. Do the same from Windows over USB.
- A phone run of the 2026-12-31 log changes: start an action after a game crash, send a log, and check the
  `Previous game process exits` line under Shizuku, Wireless debugging and Root.
- A phone run of the 2026-12-30 fixes: leave the app during Prepare on Android 12 or later, return, and check
  that Patch starts; then send a log and check its exit list.
  *Send log* reached Discord from the Redmi Note 9 Pro (Android 15) on 2026-12-30.
- Nothing from the cutover itself. The first Flutter releases shipped, the final legacy fallback release (`2.1.4.8`) closed out the sunset window, and legacy fallback downloads, workflows, and trees were retired in [Retire legacy apps](retire-legacy-apps.md) (archived at git tag `legacy-final`).

## [S1] Problem

The Rust port milestone closed on 2026-11-30. The core ran the pipeline, staging, apply, recovery, APK preparation, and the PC job, and the existing apps reached it through opt-in switches (`HOK_*=native`) or standalone entry points. Both shipped front ends still embedded Python: about 7,300 lines of Kotlin orchestration and state plus Chaquopy on Android, and tkinter plus PyInstaller on Windows. Two UIs shared one design but were built twice.

The cutover replaces both shipped front ends with one Flutter app on the shared Rust core while preserving:

1. **No Python at runtime.** No Chaquopy in the Android APK and no PyInstaller in the Windows build; Python stays in the repository as the reference and verification harness.
2. **Workflow parity.** Android (Shizuku, Root, Wireless debugging, first setup, Translate, Switch, Remove, Re-download consent, Stop/Close with continuation, emergency restore, log export, update check) and Windows (Android USB and PC edition Check, Install, Switch, Restore) in English and Indonesian.
3. **In-place upgrade.** Same application ID (`dev.halixm.hokacepatcher`), same lineage-signed key, higher `versionCode`, preserving runs, journals, receipts, pristine delta, preferences, and Shizuku permission across upgrades.
4. **One design source.** Theme, strings, and fonts generated from `resources/ui` and `resources/fonts`, covered by `tools/research/check_ui_strings.py` and documented in `DESIGN.md`.
5. **Live gates passed.** Phone cycle, PC cycle, and mid-recovery in-place upgrade verified and recorded.
6. **Safe release.** First Flutter release ships the legacy apps beside it as fallback downloads with documented fallback steps.

## [S2] Design

- Use `flutter_rust_bridge` v2 pinned to one version across Dart, Rust, and codegen (ADR-015). Progress, logs, and cancellation cross as streams; paths cross the bridge rather than large byte arrays.
- Keep a thin Kotlin plugin (`flutter/packages/hokace_android/`) for Shizuku, the Binder user service and worker, foreground-service lifecycle, package-installer intents, mDNS, and the pairing notification (ADR-016). Rust calls the worker over JNI so runs do not require a live Dart isolate.
- Move Android orchestration, stores, and journals into `hokace-core` while reading every on-disk format and preference key written by the Kotlin app unchanged.
- Replace C++ pairing with Rust SPAKE2 (`hokace-adb`, `hokace-adb-jni`) once real-device pairing passes (ADR-016, ADR-025).
- Generate theme, strings, and fonts from `resources/ui` and `resources/fonts` (ADR-018), keeping `PRODUCT.md`'s voice unchanged.
- Preserve `applicationId`, signing identity, `MainActivity` component name, provider authorities, and `minSdk` 29; check 16 KiB ELF and ZIP alignment on every release build.
- Ship the existing Android and Windows apps beside the first Flutter release (ADR-019) and retain Python reference code and verification harnesses in the repository.

## [S3] Out of Scope

Translation expansion, changes to the game signing key, a UI redesign beyond `DESIGN.md`, and retiring the first-release fallback downloads. Moving the worker's shell scripts into a Rust executable changes the worker protocol and stays out. Remaining research-check ports stay in their own effort, separate from the Flutter release.

See [Rust migration decisions](../../rust/DECISIONS.md), [port map](../../rust/MAP.md), [handoff](../../rust/HANDOFF.md), and [Flutter research](../../rust/research/flutter-app.md).
