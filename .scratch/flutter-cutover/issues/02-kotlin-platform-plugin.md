# Build the Kotlin platform plugin

Status: done (verified on host and ARM64 phone `Redmi Note 9 Pro`)

The local plugin `flutter/packages/hokace_android/` keeps only what needs the Android framework (ADR-016, [research §2](../../../rust/research/flutter-app.md#2-the-current-android-app-what-is-native-and-where-it-goes)).

- [x] Carry over Shizuku binding, the worker starters (Shizuku, Root, wireless debugging), `ShellServiceStarter`, `WorkerBinderProvider`, `WorkerDeviceConnection` and `PrivilegedDeviceService` with its AIDL, unchanged in protocol. The worker must not load Flutter or bridge classes (T7).
- [x] Shrink `PatchWorkerService` to the foreground-service lifecycle: start, stop, notification updates fed from Rust progress, cancel, and `onTimeout` asking the Rust job to save its checkpoint (T11).
- [x] Keep the package-installer intent and its provider, mDNS discovery, the pairing notification with `RemoteInput`, the log-export document picker, launcher shortcuts and the open-game and update-URL intents.
- [x] Give Rust the JVM and application context (`ndk-context`, T10) and expose the worker to Rust through JNI, not through Dart.
- [x] Keep today's C++ pairing (ADR-025); ticket 10 replaces it later.
- [x] Add R8 keep rules for the worker entry point, the user service, the AIDL stubs and the providers (T3). Cover service readiness, permission changes, disconnects and installer results in plugin tests.
- [x] Run plugin tests from a bare Flutter host on an ARM64 phone (`flutter/packages/hokace_android/example/integration_test/plugin_integration_test.dart` passed 4/4 on `Redmi Note 9 Pro`).
