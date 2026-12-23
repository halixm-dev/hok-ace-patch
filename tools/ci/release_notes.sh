#!/usr/bin/env bash
# Print the player-facing notes for a new Android and Windows draft release.
#
# Usage: tools/ci/release_notes.sh android-v1.7.1.2
#
# "What's new" is seeded with the feat: and fix: subjects since the previous android-v tag, which the
# maintainer rewrites for players before publishing (PRODUCT.md, Voice). The HTML comments do not render.
set -euo pipefail

tag="$1"
previous=$(git describe --tags --abbrev=0 --match 'android-v*' "${tag}^" 2>/dev/null || true)
range="${previous:+$previous..}$tag"
changes=$(git log --no-merges --format='%s' "$range" \
    | sed -nE 's/^(feat|fix)(\([^)]*\))?!?: (.*)$/- \u\3/p')
if [ -z "$changes" ]; then
    changes="- No changes players will notice."
fi
version="${previous#android-v}"
# Discord shows the notes too, and it cannot draw tables, so downloads are links in plain sections.
repo="${GITHUB_REPOSITORY:-$(gh repo view --json nameWithOwner --jq .nameWithOwner)}"
download="https://github.com/${repo}/releases/download/${tag}"

cat <<EOF
<!--
Before publishing:
- Rewrite each line under What's new for players: what changed, and what they now see or do.
  Drop lines players will not notice.
- Review both resources/notices/THIRD_PARTY.md (primary Flutter builds) and legacy
  android/native/THIRD_PARTY.md while fallback downloads are attached for Release +1.
-->

## What's new

${changes}

## Install

### Android

**[Download hok-ace-patch.apk](${download}/hok-ace-patch.apk)**

Primary Flutter app (ARM64). Install on Android 10+ with Shizuku or root, or Android 11+ with Wireless debugging. The existing app's in-app update installs this Flutter build in place; installing over ${version:-the previous version} keeps your translation and saved files.

### Windows

**[Download hok-ace-patch-windows-x64.exe](${download}/hok-ace-patch-windows-x64.exe)**

Primary Flutter app in one portable exe. Run it directly; it unpacks its runtime to \`%LOCALAPPDATA%\\HOK ACE Language Patcher\\app\` on first launch. For the PC game, finish the game update, close the game and launcher, then select **PC** and your language. Select **Android USB** to patch a connected phone.

## Previous apps (fallback)

**Final fallback release:** This is the final release shipping \`hok-ace-patch-legacy-android.apk\`, \`hok-ace-patch-legacy-windows-x64.exe\`, and \`hok-ace-patch-codec-sources.zip\`. The legacy Kotlin Android and PyInstaller Windows apps are frozen (data updates only) and will be removed in the next release.

- **[hok-ace-patch-legacy-android.apk](${download}/hok-ace-patch-legacy-android.apk)** (previous Android app)
- **[hok-ace-patch-legacy-windows-x64.exe](${download}/hok-ace-patch-legacy-windows-x64.exe)** (previous Windows exe)
- **[hok-ace-patch-codec-sources.zip](${download}/hok-ace-patch-codec-sources.zip)** (legacy Android codec sources)

**Migrating to the primary Flutter apps:**

- **Legacy Windows users (no in-app updater):** Download [hok-ace-patch-windows-x64.exe](${download}/hok-ace-patch-windows-x64.exe) above, point it at the same working folder under **Setup** if you want to keep existing PC receipts or Android USB saved data, and remove the old executable once verified.
- **Legacy Android users:** Your existing app's in-app updater already installs the primary Flutter APK (\`hok-ace-patch.apk\`) in place while preserving your saved data and Shizuku permissions.

Finish or remove active patching work before switching back. On Android, install the legacy APK over the Flutter app with \`adb install -r -d hok-ace-patch-legacy-android.apk\`, or uninstall the Flutter app first (uninstalling clears patcher-saved data).

Check your download against [SHA256SUMS](${download}/SHA256SUMS).
EOF
