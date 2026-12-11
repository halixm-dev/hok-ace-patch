# Android patcher update checker

## Report

The manual update checker opens from the icon next to the installed version in the Android
masthead. Its accessible label, progress state, and result dialogs support English and Indonesian.
The masthead and checker both read the installed APK's version from Android's package manager.
Checks run on a separate executor and never use the patch worker or Shizuku. Duplicate taps
are disabled until the check finishes; destroyed activities discard results and dismiss dialogs.

Local verification is recorded in the lab notebook under **2026-10-17 — Android patcher update
checker**. Phone installation, browser download and Android installer acceptance require a device
and have not been tested.

`android/gradlew.bat -p android :app:testDebugUnitTest :app:lintDebug :app:assembleDebug`
passes. The first offline attempt compiled the app but lacked the test-only JSON dependency;
retrying with network access completed verification. The public API's current APK name, upload
state and exact download URL were also checked without credentials.

**2026-12-11 — changelog before download.** The update dialog now shows the newer release's notes
above Download update. The parsing is covered by `AppUpdateCheckerTest`, but this machine had no JDK,
so Gradle tests, lint and the build were not run. Run the command above before release.

## [S1] Problem

Android users need to find newer patcher releases from inside the app without interrupting
the translation workflow. Patcher versions have four numeric components, so string comparison
would incorrectly rank revision 10 below revision 9.

## [S2] Design

| Area | Behavior |
|---|---|
| Trigger | Manual Check for updates button; no startup check or reminders |
| Source | Unauthenticated HTTPS GET to the repository's latest-release endpoint |
| Version | Compare four numeric components. Normalize older five-component tags first. |
| Stable releases | Refuse draft, prerelease, unrelated tags and malformed metadata |
| Download | Offer only a newer release with an uploaded, nonempty hok-ace-patch.apk |
| Changelog | Before Download update, show the release's `body` under What's new as plain text: Markdown headings, bullets, emphasis, links and HTML comments reduced to words, cut at 4,000 characters on a line break. A missing or null body says the release has no published changelog. Notes stay in the language they were published in. |
| Destination | Exact HTTPS GitHub asset URL for the returned repository/tag |
| Installation | Browser handles download; Android handles user-approved installation |
| Busy patcher | Ask the user to finish patching/recovery before opening the download |
| Failures | Explain offline, timeout, rate limit, missing release/APK or invalid response; allow retry |
| Limits | 10-second connect/read timeouts, 1 MiB response cap; disable HTTP redirects and caching |

The endpoint and public unauthenticated access follow the official
[GitHub latest-release documentation](https://docs.github.com/en/rest/releases/releases#get-the-latest-release).
The request sets the recommended Accept header, API version and a product User-Agent. No token
is embedded. INTERNET is a normal Android permission and needs no runtime prompt. Download links
use the specific returned tag, avoiding a moving latest/download target after a check.

The handoff left UI and download policy open. This implementation chooses the recommended small
manual checker and a browser download. No earlier publication authorization is carried forward.

## [S3] Out of Scope

Automatic checks, reminder scheduling, managed APK downloads, silent installation, release
publication and version bumps. This checks the patcher release, not the game's in-game updates.
