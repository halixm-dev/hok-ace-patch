# Release

How CI builds the patchers, how to cut a release, and how patch versions are numbered.

## Automated builds and releases

| Trigger | Result |
|---|---|
| Push to `master`, pull request, or **Actions → Flutter Android APK → Run workflow** | Primary Flutter Android APK (arm64, 16 KiB aligned, zero Python), Flutter analyze/test, and FRB/UI checks |
| Push to `master`, pull request, or **Actions → Flutter Windows Release → Run workflow** | Primary Flutter Windows single-file portable exe (`hok-ace-patch-windows-x64.exe`, plus its portable zip), `hokace-cli` smoke test, bootstrap extraction smoke test, and Flutter analyze/test |
| Push to `master`, pull request, or **Actions → Android APK → Run workflow** | All repository checks (`checks` job) and legacy Kotlin/Chaquopy fallback APK with check reports |
| Push to `master`, pull request, or **Actions → Windows exe → Run workflow** | Legacy PyInstaller Windows fallback exe build and smoke test |
| Push a tag matching `VERSION`, such as `android-v2.1.4.3` | [Release workflow](../../.github/workflows/release.yml) runs all four workflows in parallel, gates on `checks`, and drafts one GitHub release with primary Flutter Android APK (`hok-ace-patch.apk`), primary Flutter Windows single-file portable exe (`hok-ace-patch-windows-x64.exe`), legacy fallback assets (`hok-ace-patch-legacy-android.apk`, `hok-ace-patch-legacy-windows-x64.exe`, `hok-ace-patch-codec-sources.zip`), and combined `SHA256SUMS` |
| Publish an `android-v` release draft | Discord post with the release title, link and notes, sent to the `DISCORD_WEBHOOK_URL` repository secret ([workflow](../../.github/workflows/discord-release.yml)); skipped with a warning when the secret is unset. To resend the post for a published release, run `gh workflow run discord-release.yml -f tag=android-v<version>` |

- CI runs Flutter analyze (`--no-fatal-infos`), Flutter tests, FRB/UI codegen checks, `hokace-cli` tests and `--smoketest`, Android 16 KiB ELF/ZIP alignment, zero-Python verification, and signer verification, alongside the legacy Android/Windows fallback checks.
- A separate `checks` job runs every repository-only check in [Verify changes](verify-changes.md) on
  each push and pull request. A tagged release (`release.yml`) calls `android.yml` so it waits for those checks and all four platform builds.
- `SHA256SUMS` covers all five release files (`hok-ace-patch.apk`, `hok-ace-patch-windows-x64.exe`, `hok-ace-patch-legacy-android.apk`, `hok-ace-patch-legacy-windows-x64.exe`, and `hok-ace-patch-codec-sources.zip`). The Windows exe is the `hokace-bootstrap` single-file wrapper around the verified Flutter portable folder; on first launch it extracts to `%LOCALAPPDATA%\HOK ACE Language Patcher\app` and runs `hokace_patcher.exe`. Native alignment and runtime dependency reports stay in the run's artifacts.
- Artifacts expire after 14 days; draft release attachments stay.
- A draft's notes start from `tools/ci/release_notes.sh`: a player-facing changelog seeded with the
  `feat:` and `fix:` subjects since the previous `android-v` tag. Rewrite it for players before
  publishing.
- To publish a preview build, mark the draft as a pre-release when publishing
  (`gh release edit <tag> --draft=false --prerelease`). The in-app updater reads GitHub's latest
  stable release, so pre-releases are for manual testing and are ignored by the update prompt.

Review every release draft before publishing. Live Flutter PC and Android acceptance is recorded in [2026-12-18 live acceptance](../evidence/2026-12-18-flutter-live-acceptance.md); review [Flutter dependency notices](../../resources/notices/THIRD_PARTY.md) for primary builds and legacy [Android dependency notices](../../android/native/THIRD_PARTY.md) while fallback downloads remain attached, and read [signing and security](../../SECURITY.md) (signing lineage: `flutter/android/signing/patcher.lineage`) before changing signing keys.

### Legacy sunset, fallback, and tag format

- Keep the `android-v<VERSION>` tag format so the Android in-app updater continues to recognize releases.
- Both Android apps' in-app updaters fetch the primary `hok-ace-patch.apk`, which is the Flutter build; an existing Kotlin install therefore updates in place to Flutter when it downloads and installs that asset. The Flutter Windows app's in-app updater fetches `hok-ace-patch-windows-x64.exe` from the same `android-v<VERSION>` release and self-replaces the running bootstrap executable via `--hokace-apply-update`. Legacy PyInstaller Windows installs have no in-app updater; users migrate manually by downloading `hok-ace-patch-windows-x64.exe`, pointing it at their existing working folder if keeping prior PC receipts or USB data, and removing the old executable once verified.
- **Release +1 (freeze and final fallback rule):** Legacy code (`app/`, `android/`) is frozen for features and bugfixes. Attach legacy fallback downloads (`hok-ace-patch-legacy-android.apk`, `hok-ace-patch-legacy-windows-x64.exe`, and `hok-ace-patch-codec-sources.zip`) in Release +1 **only** if the data release is catalog/supplement-only and requires zero legacy code changes; otherwise skip legacy fallback attachment early.
- **Release +2 (Flutter-only cutover and archive tag):** Switch `release.yml` and `release_notes.sh` to Flutter-only downloads (`hok-ace-patch.apk`, `hok-ace-patch-windows-x64.exe`, `SHA256SUMS`), create the annotated archive tag `legacy-final` on the last commit containing legacy code, and remove legacy code from `master`.
- To fall back from Flutter to the legacy apps while fallback binaries remain attached, finish or remove active patching work first. On Android, install the legacy APK over Flutter with `adb install -r -d hok-ace-patch-legacy-android.apk` or uninstall Flutter first (uninstalling clears patcher-saved data).

## Patch versions

The root `VERSION` file sets the version of both the Windows and Android patchers.

A patch version is the **in-game version label** (`Major.Minor.DataVersion`, shown in the game UI
as e.g. `V 2.0.4`), plus a patch release number that starts at `1`:

| In-game version | `1.info` data version | Patch version |
|---|---|---|
| `V 2.0.4` | `2.0.2.4` | `2.0.4.X` |

Note that `packages/1/1.info` and `NewVersionInfo.json` carry a 4-part data version
(`Major.Minor.Revision.DataVersion`, such as `2.0.2.4`) that includes the internal
`Revision_Number`; the patch version follows the 3-part in-game label (`2.0.4`), not the 4-part
`1.info` string.

> **Transition floor (`2.1.3.2`):** Because earlier releases used `2.1.x.y` (up to `2.1.3.2`) and
> the Android in-app updater compares version numbers strictly (`AppUpdateChecker.compareVersions`),
> versions must stay strictly increasing above `2.1.3.2` so existing installs still see updates.
> While the in-game label is `V 2.0.x`, keep the second segment at `1` (`2.1.<DataVersion>.<X>`,
> e.g. `2.1.4.1` for `V 2.0.4`) until the in-game label catches up (`V 2.1.5+`, `V 2.2.x`, or
> `V 3.0.x`).
>
> The label reached `V 2.1.1` (data `2.1.0.1`) below that floor: `2.1.1.1` would sort under the
> released `2.1.4.1`. While the label is `V 2.1.1` to `V 2.1.4`, increase only `X` from `2.1.4.1`
> (`2.1.4.2` is the first patch for `V 2.1.1`).

Increase `X` with each patch release, and reset it to `1` when the in-game version changes:

| Change | Example version |
|---|---|
| First patch for in-game `V 2.0.4` | `2.0.4.1` |
| Next patch for the same game version | `2.0.4.2` |
| First patch after a game update to `V 2.0.5` | `2.0.5.1` |

Edit `VERSION` before building a release, and use the matching Android tag, such as
`android-v2.0.4.1`. The version only labels the game version the patch targets; the patcher does
not check it against the phone's data version.

Android's numeric `versionCode` is separate and must increase across releases, including when the
patch release number resets. CI derives it from the four-part patch version with two decimal digits
for each lower component: `major * 1,000,000 + minor * 10,000 + data * 100 + revision` (for example
`2.1.4.3` becomes `2010403`). The build scripts derive it automatically and reject an APK whose
manifest does not match; local builds can still override it with `-VersionCode <number>` or
Gradle `-PpatchVersionCode=<number>`.
