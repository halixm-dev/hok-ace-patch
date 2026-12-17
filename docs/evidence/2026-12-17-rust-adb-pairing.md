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

## Limits and follow-up

- Two physical phones have now paired successfully against real `adbd` (Android 15 and Android 12/MIUI 14), satisfying the two-phone checklist item.
- Only the Rust pairing client was exercised; the Android plugin still calls its existing C++/Conscrypt pairing path and `android/app/src/main/cpp` plus the Flutter plugin `flutter/packages/hokace_android/android/src/main/cpp/adb_pairing.cpp` are still present. The plugin swap/C++ removal remains open.
- Test key directories are disposable under `D:\tmp\ticket10-adb-key*`; no game or patcher data on the phones was modified.
