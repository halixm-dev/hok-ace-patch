# 2026-12-18 — Ticket 13 live acceptance of the Flutter builds

Branch: `feat/flutter-cutover` (base commit `0697ac1` plus the uncommitted Ticket 13 fixes and shared UI refactor described below). Ticket: [13-live-acceptance](../../.scratch/flutter-cutover/issues/13-live-acceptance.md).

## Builds and inputs

| Item | Value |
|---|---|
| Repository `VERSION` | `2.1.4.2` |
| Windows release | `flutter/build/windows/x64/runner/Release/hokace_patcher.exe`, rebuilt after the shared UI refactor; portable zip `artifacts/hok-ace-patch-windows-x64.zip` (681 entries) SHA-256 `D3D71DB0BB6CABC0FD02FA1892653AC4EEB6952D981923A275588E868625ACD9` |
| Android release APK | `artifacts/hok-ace-patch.apk`, `versionCode=314`, `versionName=2.1.4.2`, SHA-256 `4D18E453F4F9FA5391913DBDE7D5B08E82C6A0EF0043D25515751EB1B537E28C`, signer `CN=HOK ACE Patch` SHA-256 `555f2ff48b44a98395f6c305df13f74122545ab4eb57bb8f8d4267bf300b8ae5`. The earlier Shizuku, Root, Wireless, and upgrade cycles below used `versionCode=313`, SHA-256 `FA7929B866910BA65429AF602DB9A96E7C44A9355F8253DA7661FCA2FF662FC2`. |
| Legacy Kotlin app APK | `D:\tmp\ticket13-installed-base.apk` (saved from the phone before the cutover), `versionCode=308`, `versionName=2.1.4.2`, release-signed with the same `CN=HOK ACE Patch` key, SHA-256 `379D9B7BE6D89D5B111C6E8550993795A98DD3DDA94AEB69DCF6D9F7AA22D508` |
| Android phone | Redmi Note 9 Pro `ebad528e`, Android 15 (API 35), game `com.tencent.tmgp.osgame` `versionCode=856397`, `versionName=2.0.1` |
| Phone normal game APK | SHA-256 `ca34e87561a4de19ea4028e9bd5c255458102004a3da89356f8dc0e71c3fac25` |
| PC game | `D:\WXQ`, launcher `C:\Program Files\WXQLauncher\26121.0.2.30004` (updated 2026-12-18 00:37), game data `Version = 2.1.0.1`, `Revision = 876834` |
| PC `LocalFileList.json` | SHA-256 `651BDB57A04F79C36059AF80270361A7D7D20DB3762A31D08E83018E8B9FC9DE` before and after the Flutter install |
| PC working folder | `D:\HOK ACE Patcher Data` (`D:` about 18 GB free before install) |

## Code and test gates before the live run

- `run_store.rs::resolve`: an early Stop with a missing journal no longer fails resolution; `cargo test -p hokace-core --lib`: 302 passed, 0 failed (full `hokace-core` test run: 316 passed, 0 failed).
- `RustWorkerBridge.kt`: canonicalized `privateRoot(context)` so `/data/user/0` symlinks are not treated as reusable link roots (uncommitted, bundled into v313).
- `patch_coordinator/mod.rs`: Root `build_apk` accepts the prepared APK when it resolves through `safe_shared_path(&self.files_dir, &prepared.apk())`; added Unix regression test `root_translates_when_the_saved_game_app_is_a_shared_symlink`. `cargo test -p hokace-core --lib root_translates`: both Root translate tests passed.
- Flutter shared UI refactor: shared surface cards, status pills, notice banners, responsive two-column layout, segmented controls, choice tiles, language selector, dialogs, folder field, error card, log box, activity card, and progress widgets under `flutter/lib/src/ui/shared/`; used by PC, USB, Android, and the shell workspace. Android presentation projection split into pure `android_view_model.dart`; `flutter/test/android_view_model_test.dart` added.
- Flutter gates after the refactor: `flutter analyze` produced only 20 pre-existing/deprecation info diagnostics (0 errors and 0 warnings; exit code 1 only because of those info lints); `flutter test` passed 40 tests with 3 pre-existing opt-in skips. Rechecked after the final edits with the same results.
- Windows release rebuilt after the refactor; zip verified with 681 entries (full hash above).

## PC edition live cycle — install, launcher, Check, screen walk, Remove passed (launcher re-acceptance pending)

- **Install (`Reapply translation` on the rebuilt Flutter patcher, PID 18148):** completed `SUCCESS — Translation added` in `5:01` (`pc-v313-install-success.png`). Receipt `D:\HOK ACE Patcher Data\pc\receipts\dd68449755176798c59093de\1797529951878363100-6f9349bd\receipt.json`: `state: complete`, `action: install`, 14 files with before/after hashes; `pc/dd68449755176798c59093de/state.json` reports `language: en`. `LocalFileList.json` was unchanged (`651BDB57...`).
- **Launcher:** started from the updated `26121.0.2.30004` launcher folder with the translated files in place; reached the home screen and `启动游戏` start button with no repair or file-check prompt (`pc-v313-launcher-start.png`, `pc-v313-launcher-home.png`). The launcher banner reports `v2.1.1`.
- **Check:** after closing the launcher, clicking **Check** showed `Installed: English` and `Translation installed` (`pc-v313-check-installed-en.png`). The stale bottom activity line still showed the older `CHECKED: replaced_by_update (en)` line; the current card and state report `installed`.
- **User screen walk:** passed — on 2026-12-18 the user confirmed after WeChat/QQ login that the PC game shows the English result. The translation remains installed on `D:\WXQ`.
- **Remove:** passed on 2026-12-18 — the user confirmed **Remove translation** completed successfully. The launcher has not yet been started again to confirm it accepts the restored files without a repair.

## Android device cycle — Shizuku (Flutter APK v311)

The phone was on prefs `shell-provider=shizuku`; Shizuku was running as shell uid 2000. Evidence archives are under `D:\tmp\ticket13-evidence\shizuku-v311-*` and `v311-early-stop-*`.

- **Translate (en):** `shizuku-v311-translate-en` — run `1708c96a-e74a-471d-a525-f3f2f679921c`, `complete`, `authorization {action: translate, language: en, provider: shizuku}`, counts `text_tables: 553`, `applied_textures: 232`, `skipped_tables: 0`, `skipped_textures: 0`; game APK unchanged `ca34e875...`.
- **Switch (en -> id):** `shizuku-v311-switch-id` — run `ed6c5e4a-83bd-4102-8fba-d66e8a46aa82`, `complete`, `authorization {action: translate, language: id, provider: shizuku}`, counts `553` text tables, `257` textures; last line `Kept the pristine delta for the next language switch`; game APK unchanged `ca34e875...`.
- **Remove:** `shizuku-v311-remove` — run `299697dc-048f-4397-9266-a021fd4de5cd`, `complete`, `action: remove`, `removed: 6`; last line `The original game files are back; no pristine delta is kept`; game APK unchanged `ca34e875...`.
- **Interruption and recovery (early Stop safely):** `v311-early-stop-recovered` — run `090c430b-825e-4f4a-bf23-fd1ad2688f72`, `status: stopped_consistent`, `phase: CANCELLED`, `stop_requested: true`, messages `Stopping safely` -> `Normal game APK verified; interrupted session recovered` -> `Stopped safely; the game files and app are consistent`. Evidence also includes `interrupt-recovery-shizuku-state.json`, `interrupt-run.json`, and `remove-shizuku-final-state.json`.

## Android device cycle — Root (Flutter APK v313)

All Root runs used the release-signed Flutter APK v313 and left the installed normal game APK unchanged at `ca34e87561a4de19ea4028e9bd5c255458102004a3da89356f8dc0e71c3fac25`. Evidence archives are under `D:\tmp\ticket13-evidence\root-v313-*`.

- **Earlier defect and fix:** an earlier Root attempt on v312 failed with `Links/reparse points are not reusable` when the saved game APK was a shared symlink. `RustWorkerBridge.privateRoot` now canonicalizes `/data/user/0`, and `patch_coordinator/mod.rs` accepts the shared preparation symlink through `safe_shared_path`; the Unix regression test `root_translates_when_the_saved_game_app_is_a_shared_symlink` passes.
- **Translate (id, first v313 run):** `root-v313-translate-id` — run `6075b792-aa54-48a9-b686-99a23a824e91`, `complete`, `root: true`, `authorization {action: translate, language: id, provider: root}`, counts `553` text tables, `257` applied textures; game APK unchanged.
- **Remove (en):** `root-v313-remove-en` — run `6acb6036-efb2-4b2e-91b1-ae0e47e57c93`, `complete`, `root: true`, `action: remove`, `removed: 6`; last line `The original game files are back; no pristine delta is kept`; game APK unchanged.
- **Translate (en, clean from removed state):** `root-v313-translate-en` — run `b1413f74-aae5-4968-9258-b987c8e5dc77`, `complete`, `root: true`, `authorization {action: translate, language: en, provider: root}`, counts `553` text tables, `232` applied textures; last line `Kept the pristine delta for the next language switch`; game APK unchanged.
- **Switch (en -> id):** `root-v313-switch-id` — run `e816beeb-77f3-4fec-bed9-52d54414c1ee`, `complete`, `root: true`, `authorization {action: translate, language: id, provider: root}`, counts `553` text tables, `257` applied textures; worker logged `Rebuilt 6 files from the pristine delta` and `Kept the pristine delta for the next language switch`; game APK unchanged.
- **Remove (id):** `root-v313-remove-id` — run `5be58aaf-7262-4607-96a9-bdd57ab46794`, `complete`, `root: true`, `authorization {action: remove, language: id, provider: root}`, `removed: 6`; last line `The original game files are back; no pristine delta is kept`; game APK unchanged.
- **Interruption and recovery (Stop safely after work began):** `root-v313-early-stop-id-work` — run `488dc7de-9126-4b18-a2ed-01ec6ea998fa`, tapped `Hentikan dengan aman` while saving the snapshot; `status: stopped_consistent`, `phase: CANCELLED`, `root: true`, `authorization {action: translate, language: id, provider: root}`; messages `Stopping safely` -> `Checking the installed game app` -> `Game app verified; interrupted session recovered` -> `Stopped safely; the game files and app are consistent`; game APK unchanged. (An earlier stop before work began resolved as `cancelled` with `Stopped before work started`, archived as `root-v313-early-stop-id`.)

## Android device cycle — Wireless debugging (Flutter APK v313)

Evidence archives are under `D:\tmp\ticket13-evidence\wireless-*`.

- **Fresh pairing through the app's Rust pairing path:** wireless prefs and `no_backup/adb/adbkey.pk8` were removed at 01:24, the app was relaunched on the Wireless debugging provider, and the pairing code was requested from Settings (`Wireless debugging -> Pair device with pairing code`). The code was entered through the patcher's notification action (`Enter pairing code`); the notification reported `Paired with wireless debugging`, the trace logged `Pairing with wireless debugging on port 38057` then `Paired with wireless debugging` at 01:29:32, `wireless-debugging.xml` became `paired=true`, a new key was created, and `shell-provider.xml` was `wireless` (`wireless-v313-pairing.txt`, `wireless-pair-notification.png`). An earlier direct submit failed with `No pairing service` because returning to the app closed the pairing dialog; the notification reply kept the pairing dialog open and paired on the first try.
- **Translate (id, from removed state):** `wireless-v313-translate-id` — run `f2f17d25-d461-4650-8b2c-02d5a81ecf8d`, `complete`, `authorization {action: translate, language: id, provider: wireless}`, counts `553` text tables, `257` applied textures, `skipped_tables: 0`, `skipped_textures: 0`; worker attached as uid 2000 over the app's own wireless ADB connection, restored the normal game APK (`Restoring normal game APK`), and the normal APK hash was unchanged `ca34e875...`.
- **Switch (id -> en):** `wireless-v313-switch-en` — run `9b4c07d1-04f4-4aba-8c4b-9507b67fd5e5`, `complete`, `authorization {action: translate, language: en, provider: wireless}`, counts `553` text tables, `232` applied textures; worker logged `Rebuilt 6 files from the pristine delta` and `Kept the pristine delta for the next language switch`; normal APK restored and unchanged `ca34e875...`.
- **Remove (en):** `wireless-v313-remove-en` — run `2ffb9f36-c320-47cd-85ff-b46f9420fe15`, `complete`, `authorization {action: remove, language: en, provider: wireless}`, `removed: 6`; last line `The original game files are back; no pristine delta is kept`; normal game APK restored and unchanged `ca34e875...`.
- **Interruption and recovery (Stop safely after work began):** `wireless-v313-early-stop-en-work` — run `11ea485a-7645-49b5-8602-a052c8114266`, tapped `Stop safely` while saving the snapshot; `status: stopped_consistent`, `phase: CANCELLED`, `authorization {action: translate, language: en, provider: wireless}`; messages `Stopping safely` -> `Restoring normal game APK` -> `Normal game APK verified; interrupted session recovered` -> `Stopped safely; the game files and app are consistent`; normal APK restored and unchanged `ca34e875...`.

## Android upgrade replay — Kotlin app stopped at STAGED, Flutter APK v313 installed over it

Evidence archives are under `D:\tmp\ticket13-evidence\kotlin-boundary-v313-*` and `upgrade-v313-continued-*`.

- **Kotlin base:** `D:\tmp\ticket13-installed-base.apk` SHA-256 `379D9B7BE6D89D5B111C6E8550993795A98DD3DDA94AEB69DCF6D9F7AA22D508`, `versionCode=308`, `versionName=2.1.4.2`, same release signer. Installed in place with `adb install -r -d`; `firstInstallTime=2026-12-16 07:22:20` and UID stayed; prefs were `shell-provider=shizuku`, `patch-language=en`; Shizuku server was running as uid 2000.
- **Stop at STAGED:** Kotlin `Start patching` created run/session `fb082cc6-df48-4cdb-b864-0b828cc393d2`; watched journal phases `PREPARED` -> `SNAPSHOT_ACCESS_INSTALLED` -> `SNAPSHOT_READY` -> `BUILDING` -> `STAGED`, then force-stopped at 02:13:55. Stabilized journal phase remained `STAGED`, `mutation_intent: null`; run authorization `{action: translate, language: en, provider: shizuku}`. At that boundary the temporary access APK was installed (`55688ae28ad81019e4b7c639cda37cf257c95e1cb8a51e3b083a7da6b9a7d87b`) as expected for the snapshot; the normal app is restored by the continued run.
- **Upgrade over it:** installed `artifacts/hok-ace-patch.apk` (v313) with `adb install -r`; `firstInstallTime` stayed `2026-12-16 07:22:20`, `lastUpdateTime` became `02:14:11`, versionCode `313`. Launching Flutter automatically continued the saved run: the screen showed `03 / IN PROGRESS`, and the trace logged `Shell provider shizuku`, `Connecting worker ... Shizuku 13 uid 2000 ... ping true`, `Worker binder from Shizuku user service after 609 ms`, and `Continuing the saved action from its verified checkpoints` without a new Shizuku permission prompt or dialog.
- **Continuation result:** the same run `fb082cc6-df48-4cdb-b864-0b828cc393d2` reached `complete`, `phase: COMPLETE`, `authorization {action: translate, language: en, provider: shizuku}`, counts `553` text tables, `232` applied textures. Because the engine binary changed between Kotlin 308 and Flutter 313, the saved build input identity no longer matched: the worker logged `Inputs changed since the saved checkpoint; reusing only what still matches` and `The saved build no longer matches its inputs; building again`, reusing the verified snapshot rather than the staged output, then applied the package files and restored the normal game APK. Final game APK was the normal APK `ca34e87561a4de19ea4028e9bd5c255458102004a3da89356f8dc0e71c3fac25`.
- **Earlier failed attempt (superseded):** the pre-v313 attempt failed with `Links/reparse points are not reusable`, which led to the `RustWorkerBridge.privateRoot` canonicalization and `patch_coordinator/mod.rs` shared-symlink fixes verified here.

## Android Free up space and Stop safely fix (Flutter APK v314)

- **Defect:** in Flutter Android, Free up space launched through `AutomaticFlow` could leave the running card (and then *Stopping safely*) on screen: `space_freed` was not treated as terminal by `route::finished`, `AutomaticFlow::follow`, `continue_stop`, or `stop`. Fixed in `automatic_flow.rs` and `route.rs` with regression tests; Flutter now shows the legacy Space freed result card (heading, kept/removed summary, decimal Freed/Free now amounts, Start action), the freed-size storage-wait detail, and posts no completion notification for Space freed.
- **Gates:** Flutter `flutter test` 47 passed, 4 skipped; `flutter analyze --no-fatal-infos` info-only deprecation diagnostics; `tools/research/check_ui_strings.py` OK (518 strings); `cargo test -p hokace-core --lib` 304 passed; full screenshot capture regenerated all 47 scenarios including `android_space_freed_en`.
- **Build and install:** `artifacts/hok-ace-patch.apk`, `versionCode=314`, `versionName=2.1.4.2`, SHA-256 `4D18E453F4F9FA5391913DBDE7D5B08E82C6A0EF0043D25515751EB1B537E28C`, same release signer; installed with `adb install -r` on `ebad528e` (lastUpdateTime 2026-12-18 08:56:34).
- **Free up space:** kebab -> Free up space -> Free space; worker `free_space` ended `status: space_freed` (`freed_bytes: 0`, `free_bytes: 18279845888`); the UI left the running card and showed `03 / DONE`, `Space freed`, `Freed: 0 MB`, `Free now: 18.2 GB`, `Start`.
- **Stop safely during Free up space:** started Free up space again and tapped Stop safely while `Preparing verified recovery material` was showing; the worker logged `Stopping safely` and ended `status: space_freed`; the UI resolved immediately to the same Space freed result card with no stuck loading or *Stopping safely*.
- **Stop safely during Translate (incidental):** tapping Start on the result card started a Translate run; Stop safely resolved to `stopped_consistent` with `Stopping safely` -> `Restoring normal game APK` -> `Stopped safely; the game files and app are consistent`, and the UI returned to the ready screen.
- **Evidence archive:** `D:\tmp\ticket13-evidence\free-space-v314\` (`worker-state-space-freed.json`, `trace-tail.txt`, `package.txt`).

## Verdict status

- **Android and upgrade gates:** passed as recorded above.
- **PC gate:** install, launcher start, launcher file acceptance, Check (`Installed: English`), the human in-game screen walk (user confirmed English result), and Remove translation all passed; only the post-Remove launcher re-acceptance (no repair prompt) remains pending, so the PC cycle and Ticket 13 do not yet have a final pass verdict.
