# Android patcher update checker

> **Release status (2026-12-18):** The Flutter Android and Windows apps ([Flutter cutover](flutter-cutover.md)) are now the primary releases and both share this `android-v<VERSION>` release-tag contract (`hok-ace-patch.apk` on Android and `hok-ace-patch-windows-x64.exe` on Windows via `hokace_core::android_host::update_checker`); the legacy Kotlin and Python apps ship alongside the first Flutter release as fallback downloads.

## Report

The patcher checks for updates when the home screen opens. A newer APK adds a gold badge to
the top-right menu, changes its entry to **Update available**, and highlights that menu text in
the warning color. Startup failures stay quiet.
The menu and launcher shortcut still support a manual check. Checks and downloads use a
separate executor. The in-app download shows progress and can be cancelled.

On 2026-12-10 the debug build, lint, and update tests passed. The live `android-v2.1.2.2`
release supplied the expected APK name, size and SHA-256, and its asset redirected to
`release-assets.githubusercontent.com`. A signed in-app upgrade on a physical phone
remains to be verified.

On the connected Xiaomi running Android 12, the separate `.phonecheck` build reported
2.1.2.2 on launch and downloaded that APK in the app over Wi-Fi. The download reached
APK verification, which refused the release APK for the temporary package name. The
phone kept its existing release-signed 2.1.2.2 installation.

**2026-12-11 — changelog before download.** The update dialog now shows the newer release's notes
above Download update. The parsing is covered by `AppUpdateCheckerTest`, but this machine had no JDK,
so Gradle tests, lint and the build were not run. Run the command above before release.

On 2026-12-13 the branch incorporated the release changelog from PR #74. Manual checks
refresh the release metadata. Pending patch, first-setup, or emergency recovery records
block the download and installer, including when a recovery record cannot be read.
The debug APK built, the UI string check passed, and unit tests reported 178 passes
and two skips. No device was connected for the signed upgrade check.

**2026-12-24 — Flutter Android in-app download, verification, and installer launch.**
Wired the Flutter Android app to stream `hok-ace-patch.apk` into private cache on a dedicated
`updateExecutor` (`AppUpdateDownloader.kt`), enforce GitHub download-host redirects, published size,
optional SHA-256, package name, release version, strictly higher `longVersionCode`, and compatible
`SigningInfo` history, check `canRequestPackageInstalls()` with resume-after-settings continuation,
and hand off verified `update-<uuid>.apk` files to the pinned system package installer
(`ACTION_INSTALL_PACKAGE` + `MATCH_SYSTEM_ONLY` + `EXTRA_RETURN_RESULT` with post-result cache
cleanup) instead of opening the GitHub URL in an external browser. Verified with
`:hokace_android:testDebugUnitTest`, `flutter test`, and `flutter analyze lib test`; a signed
in-app upgrade on a physical device remains to be verified.

**2026-12-30 — One update attempt at a time.** A second tap during the first checks started a competing
download, and Cancel after the file was verified still opened the installer. One attempt now owns the
download and the installer, and a late Cancel deletes the file. *Close* during the first checks also ends the attempt, and a patch that
starts during the install permission check stops the installer. When an update fails, the card announces the
error and also offers *Download in browser*.

**2026-12-30 — Update messages follow the language.** The update card kept the language of the last check
after the player changed the translation. Android and Windows now look up each message when they show it.
A test on a phone confirmed the *latest version* message in both languages.

## [S1] Problem

Android users need to find newer patcher releases from inside the app without interrupting
the translation workflow. Patcher versions have four numeric components, so string comparison
would incorrectly rank revision 10 below revision 9.

## [S2] Design

| Area | Behavior |
|---|---|
| Trigger | Silent startup check and manual check from the top-right menu or launcher shortcut |
| Source | Unauthenticated HTTPS GET to the repository's latest-release endpoint |
| Version | Compare four numeric components. Normalize older five-component tags first. |
| Stable releases | Refuse draft, prerelease, unrelated tags and malformed metadata |
| Download | Stream the exact HTTPS release asset into private cache. Accept redirects only to GitHub release hosts. Verify the byte count and SHA-256 when GitHub supplies one. |
| Changelog | Show the release notes as plain text under **What's new** before download. Keep the published language and cap the text at 4,000 characters. Show a fallback when the release has no notes. |
| Installation | Verify package name, release version, a higher Android version code and compatible signing history before opening the system installer. Android prompts for approval and checks the APK again. |
| Busy patcher | Require an unfinished patch, setup or emergency restore to finish before downloading or opening the installer. The saved normal game APK alone does not block, because it stays after every patch without root |
| Failures | Explain offline, timeout, rate limit, missing release/APK or invalid response; allow retry |
| Limits | 10-second metadata connect/read timeouts and 1 MiB metadata cap. Downloads use a 15-second read timeout and stop at the published APK size, up to 1 GiB. |

The endpoint and public unauthenticated access follow the official
[GitHub latest-release documentation](https://docs.github.com/en/rest/releases/releases#get-the-latest-release).
The request sets the recommended Accept header, API version and a product User-Agent. No token
is embedded. INTERNET is a normal Android permission and needs no runtime prompt. Download links
use the specific returned tag, avoiding a moving latest/download target after a check.

## [S3] Out of Scope

Silent installation, release publication, version bumps and in-game updates.
