# Switch `release.yml` & `release_notes.sh` to Flutter-only & tag `legacy-final`

Status: done
Phase: 3 (at Release +2)
Depends on: 03, 09
Estimated budget: ~110k tokens

## Goal

Cut GitHub Releases over to Flutter-only downloads for Release +2 and preserve an easy-to-find `legacy-final` git archive tag pointing to the last commit that still holds the full legacy codebase before Ticket 11 deletes it.

## Scope

1. **Create archive tag `legacy-final`:**
   - Before deleting any legacy files, create an annotated git tag `legacy-final` on the pre-deletion `master` commit (with a clear message noting it is the final snapshot of the legacy Kotlin/Chaquopy Android app, PyInstaller Windows app, `crates/`, `tools/` Python pipeline, and `resources/runtime/`). Push/coordinate tag publication per release runbook.
2. **Update `.github/workflows/release.yml`:**
   - Remove the `legacy-android` (`./.github/workflows/android.yml`) and `legacy-windows` (`./.github/workflows/windows.yml`) jobs.
   - Keep `checks` (`./.github/workflows/checks.yml`), `flutter-android` (`./.github/workflows/flutter-android.yml`), and `flutter-windows` (`./.github/workflows/flutter-windows.yml`).
   - Update the `release` job to download only `flutter-android-apk` and `flutter-windows-exe`, package `hok-ace-patch.apk`, `hok-ace-patch-windows-x64.exe`, and `SHA256SUMS` (dropping `hok-ace-patch-legacy-android.apk`, `hok-ace-patch-legacy-windows-x64.exe`, and `hok-ace-patch-codec-sources.zip`).
   - Preserve the `android-v*` tag trigger unchanged so existing Android in-app updaters continue working.
3. **Update `tools/ci/release_notes.sh`:**
   - Remove the `## Previous apps (fallback)` section and legacy downgrade instructions.
   - Update the HTML maintainer comment to point only to `resources/notices/THIRD_PARTY.md` (removing `android/native/THIRD_PARTY.md`).
   - Keep the concise Windows portable exe and Android APK install sections (and Discord-safe Markdown without tables).

## Acceptance criteria

- [x] Annotated tag `legacy-final` exists at the pre-deletion commit (`d153a7d`, pushed to `origin`).
- [x] `.github/workflows/release.yml` calls only `checks.yml`, `flutter-android.yml`, and `flutter-windows.yml`, and hashes only `hok-ace-patch.apk` and `hok-ace-patch-windows-x64.exe` into `SHA256SUMS`.
- [x] `bash tools/ci/release_notes.sh android-v<version>` outputs clean Flutter-only release notes with zero references to legacy downloads or `android/native/THIRD_PARTY.md`.
- [x] `android-v*` tag format and `discord-release.yml` remain intact.

## Out of scope

- Deleting legacy directories and `.github/workflows/{android,windows}.yml` (Ticket 11).
- Broad documentation and ADR updates (Ticket 12).
