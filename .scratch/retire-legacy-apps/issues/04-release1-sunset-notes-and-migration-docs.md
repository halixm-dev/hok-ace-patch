# Prepare Release +1 sunset notice & Windows/Android migration docs

Status: done
Phase: 1 (before Release +1)
Depends on: 01
Estimated budget: ~90k tokens

## Goal

Update player-facing release notes and documentation ahead of Release +1 so legacy Android and Windows users have clear notice that Release +1 is the final fallback release and legacy Windows PyInstaller users know how to switch to the Flutter Windows executable.

## Scope

1. **`tools/ci/release_notes.sh`:**
   - Update the `## Previous apps (fallback)` section to state clearly that this is the **final release** shipping `hok-ace-patch-legacy-android.apk`, `hok-ace-patch-legacy-windows-x64.exe`, and `hok-ace-patch-codec-sources.zip` (and that legacy apps are frozen for data updates only).
   - Add concise Windows migration instructions for legacy PyInstaller users (who do not have an in-app updater): download `hok-ace-patch-windows-x64.exe`, point it at the same work folder if keeping existing PC receipts/USB data, and remove the old exe once verified.
   - Remind Android legacy users that the in-app updater already installs the primary Flutter APK in place while preserving saved data and Shizuku permissions.
   - Keep the HTML maintainer comment pointing to both `resources/notices/THIRD_PARTY.md` and legacy `android/native/THIRD_PARTY.md` for Release +1.
2. **`README.md` & `docs/runbooks/release.md`:**
   - Add a brief legacy-sunset note explaining:
     - Legacy code (`app/`, `android/`) is frozen; Release +1 attaches legacy fallbacks only if the data update requires zero legacy code changes (otherwise skip legacy fallback attachment early).
     - Release +2 switches to Flutter-only downloads, tags `legacy-final`, and removes legacy code from `master`.
     - How legacy Windows users migrate to `hok-ace-patch-windows-x64.exe`.

## Acceptance criteria

- [ ] `bash tools/ci/release_notes.sh android-v<current-version>` (or dry-run check) renders clean Markdown (Discord-safe, no tables) with the final-fallback notice and Windows migration guidance.
- [ ] `README.md` and `docs/runbooks/release.md` accurately document the Release +1 freeze rule and Release +2 retirement plan.
- [ ] `research_checks check_references` and `tools/ci/check_line_endings.py` pass.

## Out of scope

- Modifying legacy Kotlin or tkinter UIs to display an in-app deprecation banner (explicitly out of scope per Q4).
- Removing the fallback section from `release_notes.sh` (handled in Ticket 10 at Release +2).
