# 04: Update the Android build tools

Status: ready-for-human

## Scope and files

`android/build.gradle.kts`: AGP 8.7.3, Kotlin 2.0.0, Chaquopy 17.0.0. `android/app/build.gradle.kts`: compileSdk and targetSdk 35, minSdk 30, JVM 17. Gradle 8.9 (`android/gradle/wrapper/gradle-wrapper.properties`). All 2024-era. The app ships through GitHub, not Google Play, so nothing forces an update. But newer Android versions change behaviour, and Shizuku may need newer APIs.

It needs a phone, so it's a human ticket: the update is only done once a device cycle passes.

## Steps

1. Pick versions that work together (AGP, Gradle, Kotlin, Chaquopy that still supports Python 3.12) and record why in the lab notebook.
2. Raise `targetSdk` separately from the build tools, so a behaviour change can be traced to one of them.
3. Read the behaviour changes for each target level that touch this app: package install/replace, `ParcelFileDescriptor`, foreground services, storage.

## Acceptance

- [ ] CI `build` passes (unit tests, `lintDebug`, full-codec `assembleDebug`) and the signed release still verifies with the same signing lineage (`tools/ci/sign_android.ps1`).
- [ ] A device cycle on Wireless debugging passes on a phone, and Shizuku if the user has it (`docs/runbooks/device-cycle.md`).
- [ ] Python stays 3.12 (`resources/runtime/`).

## Comments
