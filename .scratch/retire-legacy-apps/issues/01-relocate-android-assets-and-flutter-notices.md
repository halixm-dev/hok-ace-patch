# Relocate shared assets out of `android/` & close Flutter notice gaps

Status: done
Phase: 1 (before Release +1)
Depends on: none
Estimated budget: ~140k tokens

## Goal

Remove every active build and packaging dependency that `flutter/`, `rust/hokace/`, `rust/generators/flutter_ui.py`, and `tools/ci/` currently have on paths inside `android/`, and ensure both Flutter Windows and Flutter Android release builds bundle complete third-party and GPL-3.0 notices. Legacy Android builds must stay green for Release +1.

## Scope

1. **Android v3 signing lineage:**
   - Move `android/signing/patcher.lineage` to `flutter/android/signing/patcher.lineage` (or copy if anything in `android/app/build.gradle.kts` hardcodes the old path; verify first).
   - Update the default `$Lineage` parameter in `tools/ci/sign_android.ps1` (line 6) to `flutter/android/signing/patcher.lineage` so both `build_flutter_android.ps1` and legacy `build_android.ps1` use the shared relocated path.
   - Update path mentions in `SECURITY.md`.
2. **Branding PNGs for `flutter_ui.py`:**
   - Copy `android/app/src/main/res/drawable-nodpi/hok_ace_logo_white.png` and `honor_of_kings_ace_wordmark.png` into `resources/ui/branding/` (keeping the copies in `android/` intact until Ticket 11 so the Release +1 legacy Android APK still builds).
   - Update `rust/generators/flutter_ui.py` to read both PNGs from `resources/ui/branding/` instead of `android/app/src/main/res/drawable-nodpi/`.
   - Update `flutter/README.md` branding path mention.
3. **Shared notices directory (`resources/notices/`) & Flutter notice bundling:**
   - Create `resources/notices/` containing:
     - `GPL-3.0.txt`
     - `Shizuku-API-MIT.txt`
     - `Apache-2.0.txt`
     - `Wireless-debugging-NOTICES.txt`
     - `THIRD_PARTY.md` — a clean Flutter/Rust-only third-party inventory covering `hokace-oodle` (GPL-3.0-or-later), `hokace-astcenc` (Apache-2.0), `rustbcx`/`bc7enc_rdo` (Apache-2.0 + MIT/Unlicense), `codecs/src/astc` (MIT), Shizuku API/provider (`MIT`) & ported `AdbMdns.kt` (`Apache-2.0`), interface fonts (`SIL OFL 1.1`), Windows VC++ runtime DLLs, and Android Platform Tools `adb` — with zero legacy Chaquopy/CPython/Conscrypt/PyInstaller entries.
   - Update `tools/ci/build_flutter_windows.ps1` to stage notices from `resources/notices/` instead of `android/native/licenses/GPL-3.0.txt`, and add `rust/hokace/astcenc/NOTICE`, `rust/hokace/codecs/src/astc/LICENSE-MIT`, and `resources/notices/THIRD_PARTY.md` alongside `oodle/NOTICE.md` and `rustbcx/*`.
   - Bundle the Flutter Android notices (`GPL-3.0.txt`, `THIRD_PARTY.md`, `oodle/NOTICE.md`, `astcenc/NOTICE`, `rustbcx/*`, `astc/LICENSE-MIT`, `Shizuku-API-MIT.txt`, `Apache-2.0.txt`, `Wireless-debugging-NOTICES.txt`) into the Flutter APK (via `flutter/android/app/build.gradle.kts` asset staging or `flutter/assets/notices/`) and assert their presence in `tools/ci/build_flutter_android.ps1`'s APK audit.
   - Update comment/doc pointers in `rust/hokace/oodle/NOTICE.md`, `rust/hokace/oodle/src/lib.rs`, and `flutter/packages/hokace_android/android/src/main/kotlin/dev/halixm/hokacepatcher/AdbMdns.kt` to reference `resources/notices/` instead of `android/native/`.

## Acceptance criteria

- [ ] `flutter/android/signing/patcher.lineage` exists and `tools/ci/sign_android.ps1` defaults to it; `grep` confirms no Flutter CI/build script reads `android/signing/`.
- [ ] `resources/ui/branding/` holds both logo/wordmark PNGs and `.venv\Scripts\python.exe rust\generators\flutter_ui.py --check` passes without reading `android/`.
- [ ] `resources/notices/` contains all required license files and Flutter/Rust-only `THIRD_PARTY.md`.
- [ ] `tools/ci/build_flutter_windows.ps1` stages complete notices from `resources/notices/` and `rust/hokace/` (zero `android/` references) and its zip/smoke check passes.
- [ ] Flutter Android APK bundles complete notices and `tools/ci/build_flutter_android.ps1` verifies them (zero `android/` references).
- [ ] `.venv\Scripts\python.exe tools\research\check_references.py` passes with zero broken links.

## Out of scope

- Deleting anything from `android/` (kept until Ticket 11 so Release +1 legacy fallback still builds).
- Deleting `app/make_icon.py` (handled in Ticket 11).
