# Verify Q5 go/no-go exit gates (ADR-029 Wireless run + 2 Flutter releases)

Status: done
Phase: Exit gate (before Phase 3 cutover & deletion)
Depends on: 03, 04
Estimated budget: ~50k tokens

## Goal

Complete the human-verified live device and public release acceptance gates settled in Q5 before cutting Release +2 as Flutter-only and deleting legacy code from `master`.

## Scope

1. **ADR-029 live Wireless debugging gate:**
   - Run a full on-device Wireless debugging cycle (pair or reconnect, Translate, Switch, Remove) on a physical Android 11+ phone with the post-2026-12-19 Rust ADB shell JNI build (`hokace-adb` / `libhokace_adb_rs.so`, zero Conscrypt).
   - Record the verification result in `docs/evidence/` (updating `docs/evidence/2026-12-19-rust-adb-shell.md` or adding a dated follow-up note) and `docs/lab-notebook.md`.
2. **Release +1 public acceptance (`2.1.4.8` — final fallback release):**
   - Release +1 is `android-v2.1.4.8` (published 2026-12-22 with the legacy fallback binaries); update its release notes / Discord announcement with the final-fallback sunset notice from Ticket 04.
   - Confirm zero unresolved blocker regressions across `2.1.4.8` (and `2.1.4.7`):
     - Android: Shizuku, Root, Wireless debugging, and Kotlin → Flutter in-place upgrade via in-app updater.
     - Windows: PC Install / Check / Switch / Restore, Android USB workflow, and Windows in-app self-update (`--hokace-apply-update`).
3. **Release +2 go/no-go sign-off (for next game data update `2.2.X.X`):**
   - Confirm CI `.github/workflows/checks.yml`, `flutter-android.yml`, and `flutter-windows.yml` are consistently green.
   - Sign off in the comments below to unblock Phase 3 (Tickets 10–12) for the `2.2.X.X` release.

## Acceptance criteria

- [x] On-device Wireless debugging live cycle passes on the Rust ADB shell build and evidence is recorded (2026-12-23 on Redmi Note 9 Pro `ebad528e`, Android 15 API 35, release Flutter APK `2.1.4.8` with `libhokace_adb_rs.so` / zero Conscrypt: reconnect + Switch EN→ID `606/258/0/0` + Remove `7` files + fresh Translate CN→EN `557/232/0/0`; recorded in `docs/evidence/2026-12-19-rust-adb-shell.md` and `docs/lab-notebook.md`).
- [x] Release +1 (`2.1.4.8`) soak passes publicly with zero unresolved critical regressions across Android and Windows (PC, USB, in-app updaters) and sunset notice published (0 open issues; 7/7 CI workflows green on `ef47851`).
- [x] Maintainer approves proceeding to Release +2 (`2.2.X.X`) Flutter-only cutover, `legacy-final` archive tagging, and legacy code deletion (signed off 2026-12-23).

## Out of scope

- Automated CI changes or file deletions (handled by agent tickets 10–12 after sign-off).
