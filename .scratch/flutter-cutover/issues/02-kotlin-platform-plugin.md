# Build the Kotlin platform plugin

Status: ready-for-agent
Blocked by: 01

The local plugin `flutter/packages/hokace_android/` keeps only what needs the Android framework (ADR-016, [research §2](../../../rust/research/flutter-app.md#2-the-current-android-app-what-is-native-and-where-it-goes)).

- [ ] Carry over Shizuku binding, the worker starters (Shizuku, Root, wireless debugging), `ShellServiceStarter`, `WorkerBinderProvider`, `WorkerDeviceConnection` and `PrivilegedDeviceService` with its AIDL, unchanged in protocol. The worker must not load Flutter or bridge classes (T7).
- [ ] Keep foreground-service start, stop, notification updates and cancel in `PatchWorkerService`. On `onTimeout`, signal Rust to interrupt and call `stopSelf()` within Android's deadline even if Rust or the worker stalls (T11). Test the stalled-worker case.
- [ ] Keep the package-installer intent and its provider, mDNS discovery, the pairing notification with `RemoteInput`, the log-export document picker, launcher shortcuts and the open-game and update-URL intents.
- [ ] Give Rust the JVM and application context (`ndk-context`, T10) and expose the worker to Rust through JNI, not through Dart.
- [ ] Keep today's C++ pairing and its 16 KiB linker settings (ADR-025). Ticket 10 switches Flutter after its own live gate.
- [ ] Add R8 keep rules for the worker entry point, the user service, the AIDL stubs and the providers (T3). Cover service readiness, permission changes, disconnects and installer results. Exercise the native entry points from a release-mode bare Flutter host on an ARM64 phone.
