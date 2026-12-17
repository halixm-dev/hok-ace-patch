# Replace the C++ pairing with Rust

Status: done (2026-12-17; Rust pairing wired into both Android apps, C++/BoringSSL pairing removed and APK builds/tests verified)

Resolved: the Flutter APK now ships Rust pairing and the ADR-025 C++ exception is retired.

- [x] Port BoringSSL's SPAKE2 variant on `curve25519-dalek` with the rustls key export (ADR-025, trap T9). Match the test vectors from today's `libhokace_adb.so`.
- [x] Pair with a real `adbd` on at least two phones (`cargo run -p hokace-adb --example adb_pair -- <host:port> <code> [key-dir]`). Record the result in the lab notebook. **Done 2026-12-17:** Redmi Note 9 Pro (`ebad528e`, Android 15) and Mi 10T Pro (`f15a72e`, Android 12/MIUI `V140`) both paired successfully with the exact `cargo run` example (exit `0`); see [pairing evidence](../../../docs/evidence/2026-12-17-rust-adb-pairing.md).
- [x] Swap the plugin's pairing call to Rust and delete `android/app/src/main/cpp` in the same change. **Done 2026-12-17:** added `hokace-adb-jni` (`libhokace_adb_rs.so`) and `AdbPairingRust.kt` to both the Flutter plugin and legacy app; both `WirelessDebugging.pair` implementations now call Rust; deleted both `android/app/src/main/cpp` and `flutter/packages/hokace_android/android/src/main/cpp`, removing BoringSSL prefab/CMake (Conscrypt stays for post-pairing TLS 1.3). Verified with `cargo test -p hokace-adb -p hokace-adb-jni` (18 + 2 passed; clippy clean), legacy/plugin Gradle unit tests, legacy `:app:assembleDebug` + `:app:lintDebug` (debug APK has 89 native libs, 0 unaligned, no `libhokace_adb.so`), and `tools/ci/build_flutter_android.ps1` (662 APK entries, 5 native libs 16 KiB aligned, no Python or legacy `libhokace_adb.so`); see [pairing evidence](../../../docs/evidence/2026-12-17-rust-adb-pairing.md).
