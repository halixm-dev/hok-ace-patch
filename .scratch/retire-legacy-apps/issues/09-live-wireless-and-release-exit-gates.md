# Verify Q5 go/no-go exit gates (ADR-029 Wireless run + 2 Flutter releases)

Status: ready-for-human
Phase: Exit gate (before Phase 3 cutover & deletion)
Depends on: 03, 04
Estimated budget: ~50k tokens

## Goal

Complete the human-verified live device and public release acceptance gates settled in Q5 before cutting Release +2 as Flutter-only and deleting legacy code from `master`.

## Scope

1. **ADR-029 live Wireless debugging gate:**
   - Run a full on-device Wireless debugging cycle (pair or reconnect, Translate, Switch, Remove) on a physical Android 11+ phone with the post-2026-12-19 Rust ADB shell JNI build (`hokace-adb` / `libhokace_adb_rs.so`, zero Conscrypt).
   - Record the verification result in `docs/evidence/` (updating `docs/evidence/2026-12-19-rust-adb-shell.md` or adding a dated follow-up note) and `docs/lab-notebook.md`.
2. **Release +1 public acceptance (final fallback release):**
   - Publish Release +1 (`android-v<VERSION>`) with the Release +1 sunset notice from Ticket 04 (only attaching legacy fallback binaries if Release +1 needed zero legacy code changes; otherwise skip legacy fallback attachment early).
   - Confirm zero unresolved blocker regressions across:
     - Android: Shizuku, Root, Wireless debugging, and Kotlin → Flutter in-place upgrade via in-app updater.
     - Windows: PC Install / Check / Switch / Restore, Android USB workflow, and Windows in-app self-update (`--hokace-apply-update`).
3. **Release +2 go/no-go sign-off:**
   - Confirm CI `.github/workflows/checks.yml`, `flutter-android.yml`, and `flutter-windows.yml` are consistently green.
   - Sign off in the comments below to unblock Phase 3 (Tickets 10–12) for Release +2.

## Acceptance criteria

- [ ] On-device Wireless debugging live cycle passes on the Rust ADB shell build and evidence is recorded.
- [ ] Release +1 ships publicly with zero unresolved critical regressions across Android and Windows (PC, USB, in-app updaters).
- [ ] Maintainer approves proceeding to Release +2 Flutter-only cutover, `legacy-final` archive tagging, and legacy code deletion.

## Out of scope

- Automated CI changes or file deletions (handled by agent tickets 10–12 after sign-off).
