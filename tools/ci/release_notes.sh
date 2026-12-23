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
- Review resources/notices/THIRD_PARTY.md to verify third-party notices remain current.
-->

## What's new

${changes}

## Install

### Android

**[Download hok-ace-patch.apk](${download}/hok-ace-patch.apk)**

Install on Android 10+ with Shizuku or root, or Android 11+ with Wireless debugging. The existing app's in-app update installs this build in place; installing over ${version:-the previous version} keeps your translation and saved files.

### Windows

**[Download hok-ace-patch-windows-x64.exe](${download}/hok-ace-patch-windows-x64.exe)**

One portable exe. Run it directly; it unpacks its runtime to \`%LOCALAPPDATA%\\HOK ACE Language Patcher\\app\` on first launch. For the PC game, finish the game update, close the game and launcher, then select **PC** and your language. Select **Android USB** to patch a connected phone.

Check your download against [SHA256SUMS](${download}/SHA256SUMS).
EOF
