# Android build and install lessons

## Use `build_flutter_android.ps1` with `-VersionName` / `-VersionCode` for the primary Flutter APK

The primary release app is the Flutter Android APK (`artifacts/hok-ace-patch.apk`), built with `tools/ci/build_flutter_android.ps1 -VersionName <X.Y.Z.W> [-VersionCode <N>]` (not `-BuildName` / `-BuildNumber`, which are `flutter build apk` flags). The Kotlin app and its build scripts are retired; they stay at the git tag `legacy-final`. When `C:` is low on space, redirect `GRADLE_USER_HOME` and `TEMP`/`TMP` to `D:\tmp\...` and ensure `ANDROID_HOME` is set.

See [build_flutter_android.ps1](../../../../tools/ci/build_flutter_android.ps1), the [release runbook](../../../runbooks/release.md#patch-versions), and the [2026-12-20 S2 covers event](../01-capture/events/2026-12-20-s2-encyclopedia-tabs-and-card-pack-covers.md).

## Keep `versionCode` strictly above the installed build when updating in place

Android rejects in-place `adb install -r` upgrades unless `versionCode` is strictly greater than the version installed on the device (`2010407` > `2010406` on `ebad528e`). Unless overridden with `-VersionCode`, `build_flutter_android.ps1` derives `versionCode` from the four-part version string (`major * 1,000,000 + minor * 10,000 + data * 100 + revision`).

See [android_version_code.ps1](../../../../tools/ci/android_version_code.ps1) and the [release runbook](../../../runbooks/release.md#patch-versions).