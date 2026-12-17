# 2026-12-17 — Rust ADB wireless-debugging pairing on two phones

Ticket: [10-rust-adb-pairing](../../.scratch/flutter-cutover/issues/10-rust-adb-pairing.md).

## Device and setup

| Item | Redmi Note 9 Pro | Mi 10T Pro |
|---|---|---|
| Model / device | `joyeuse` / `pixelage_miatoll`, serial `ebad528e` | `M2007J3SG` (`apollopro_id`), serial `f15a72e` |
| Android | Android 15, SDK 35 | Android 12, SDK 31 (MIUI `V140`) |
| Phone Wi-Fi/IP | `wlan0` `192.168.0.38` | `wlan0` `192.168.0.55` |
| Pairing screen | Settings → Developer options → Wireless debugging → Pair device with pairing code | Same (Settings → Additional settings → Developer options → Wireless debugging) |
| Toolchain | `rustc 1.99.1`, `cargo 1.99.1` | `rustc 1.99.1`, `cargo 1.99.1` |

Host: Windows, source address `192.168.0.251`.

## Result — PASS on first phone (Redmi Note 9 Pro)

Exact command from the ticket:

```powershell
cargo run --manifest-path rust\hokace\Cargo.toml -p hokace-adb --example adb_pair -- `
  192.168.0.38:38429 994249 D:\tmp\ticket10-adb-key-cargo
```

- Exit `0` in `11.8 s` (`10.8 s` of it was the debug build).
- Output: `Paired with 192.168.0.38:38429 using key in D:\tmp\ticket10-adb-key-cargo`.
- The phone's pairing dialog was open with the matching six-digit code, and the fresh 1,218-byte `adbkey.pk8` was generated in the key directory.
- The adbd pairing server logged `[server]: Starting adbwifi tls handshake` → `[server]: Handshake succeeded.` after the standard TLS 1.3 + SPAKE2 exchange.

### First-attempt note

An earlier attempt using the prebuilt debug example (`rust\hokace\target\debug\examples\adb_pair.exe`) against a different pairing dialog (`192.168.0.38:39645`, code `964305`) ended with:

```text
Pairing failed: I/O error: connection timed out
```

The same dialog/port/code then paired successfully with the platform `adb pair` command (`Successfully paired to 192.168.0.38:39645 [guid=adb-ebad528e-3DLiDu]`), confirming the network and code were live. A fresh pairing dialog with the Rust example then succeeded immediately (`Paired with 192.168.0.38:38641 using key in D:\tmp\ticket10-adb-key2`, exit `0`, `1.1 s`), and the exact `cargo run` command above succeeded against the next fresh dialog. The first timeout was therefore transient/connection-timing related rather than a pairing protocol rejection.

## Result — PASS on second phone (Mi 10T Pro)

Wireless debugging was enabled on the Mi 10T Pro over its USB ADB connection (`settings put`/UI toggle), which exposed `Pair device with pairing code` (`192.168.0.55:38401`, code `331369`). The exact same example command from the ticket:

```powershell
cargo run --manifest-path rust\hokace\Cargo.toml -p hokace-adb --example adb_pair -- `
  192.168.0.55:38401 331369 D:\tmp\ticket10-adb-key-mi10tpro
```

- Exit `0` in `0.9 s` (`Paired with 192.168.0.55:38401 using key in D:\tmp\ticket10-adb-key-mi10tpro`).
- Fresh 1,218-byte `adbkey.pk8` generated in the key directory.
- Phone logcat: `Pairing server started on port 38401` → `[server]: Starting adbwifi tls handshake` → `[server]: Handshake succeeded.`
- The Wireless debugging screen showed `hokace-patcher` under `PAIRED DEVICES`.

## Result - Android pairing swap and C++ removal

- Added `rust/hokace/adb-jni` (`hokace-adb-jni`, cdylib `libhokace_adb_rs.so`) with the panic-safe JNI entry point `AdbPairingRust.nativePair(host, port, code, keyDir)`. It loads/creates the shared `adbkey.pk8` through `hokace-adb` and maps results to `ok`, `wrong_code`, `connect`, or `error: ...`.
- Both Android apps now pair through Kotlin `AdbPairingRust.pair` in `WirelessDebugging.pair`: the Flutter plugin and the legacy fallback app. The `AdbPairingClient`, `PairingCipher`, and `AdbSpake2` classes were removed from both `AdbPairing.kt` copies; `AdbKey` remains for post-pairing TLS 1.3 connections via Conscrypt.
- Deleted `android/app/src/main/cpp/` and `flutter/packages/hokace_android/android/src/main/cpp/`; removed the `prefab`/CMake/BoringSSL configuration from both Gradle builds; updated R8/consumer keep rules, `android/native/THIRD_PARTY.md`, and the wireless-debugging license notice and its provenance hash.
- `android/native/build_adb_jni.py` cross-builds and 16 KiB-alignment-checks the library for `tools/ci/build_android.ps1` and `tools/ci/install_debug.ps1` (staged under `android/wheels/adb-jni`). `tools/ci/build_flutter_android.ps1` builds it with `hokace-bridge`, stages it into the Flutter app's `jniLibs`, requires `lib/arm64-v8a/libhokace_adb_rs.so`, and rejects a legacy `lib/arm64-v8a/libhokace_adb.so`.

Verification on 2026-12-17:

- `cargo test --manifest-path rust/hokace/Cargo.toml -p hokace-adb -p hokace-adb-jni`: `hokace-adb` 18 passed and `hokace-adb-jni` 2 passed, 0 failed; `cargo clippy -p hokace-adb-jni -p hokace-adb --tests` finished with no warnings.
- Legacy `android/gradlew.bat -p android --no-daemon :app:testDebugUnitTest` and plugin `:hokace_android:testDebugUnitTest`: `BUILD SUCCESSFUL`.
- Legacy `:app:assembleDebug` and `:app:lintDebug`: `BUILD SUCCESSFUL`. Debug APK contains `lib/arm64-v8a/libhokace_adb_rs.so` and no `libhokace_adb.so`; `tools/research/check_android_native.py` inspected 89 native libraries with 0 lacking 16 KiB ELF alignment and `zipalign -c -P 16 4` passed.
- `tools/ci/build_flutter_android.ps1` (arm64-v8a release, R8): `Verified 662 APK entries: libhokace_bridge.so + libhokace_adb_rs.so + 581 engine manifest files present, 0 Python/Chaquopy entries`; 5 native libraries, all 16 KiB aligned; ZIP alignment passed; APK output SHA-256 `8b543aeb06b95a4a76c78f25852d31761df829a1fa3a723d6956d97f8cc7b696` (debug-signed because `ANDROID_RELEASE_KEYSTORE` is unset). R8 mapping and dex inspection confirm `AdbPairingRust` and its `nativePair` method keep their names and signature.
- Review follow-up: `build_adb_jni.py` and `build_flutter_android.ps1` now run `cargo --locked` from `rust/hokace` so the pinned toolchain and `.cargo/config.toml` 16 KiB linker flags apply; `flutter-android.yml` installs the pinned Rust toolchain (and drops the unused CMake SDK component); `build_android.ps1` asserts the legacy APK contains `libhokace_adb_rs.so` and not `libhokace_adb.so`; `AdbKey::load` serializes first-time key generation within the process and uses unique temp files. Both build scripts were re-run successfully after these fixes.
- `tools/research/check_references.py`: `all references resolve`.

## Limits and follow-up

- Two physical phones have now paired successfully against real `adbd` (Android 15 and Android 12/MIUI 14), satisfying the two-phone checklist item. Those device runs exercised the same `hokace-adb` pairing code through the standalone example; the swapped Android UI pairing path itself has only been build/test-verified here and still needs an on-device run during the Ticket 13 live gate.
- Test key directories are disposable under `D:\tmp\ticket10-adb-key*`; no game or patcher data on the phones was modified.
