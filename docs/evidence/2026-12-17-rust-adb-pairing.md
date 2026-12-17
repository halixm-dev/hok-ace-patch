# 2026-12-17 — Rust ADB wireless-debugging pairing on Redmi Note 9 Pro

Ticket: [10-rust-adb-pairing](../../.scratch/flutter-cutover/issues/10-rust-adb-pairing.md).

## Device and setup

| Item | Value |
|---|---|
| Phone | Redmi Note 9 Pro (`joyeuse`, `pixelage_miatoll`), serial `ebad528e` |
| Android | Android 15, SDK 35 |
| Phone Wi-Fi/IP | `wlan0` `192.168.0.38` |
| Host | Windows, source address `192.168.0.251` |
| Pairing screen | Settings → Developer options → Wireless debugging → Pair device with pairing code |
| Toolchain | `rustc 1.99.1`, `cargo 1.99.1` |

## Result — PASS on first phone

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

## Limits and follow-up

- This is **one** physical phone; Ticket 10 still requires pairing against a real `adbd` on at least **two** phones before the checkbox and the plugin swap/C++ removal are complete.
- Only the Rust pairing client was exercised; the Android plugin still calls its existing C++/Conscrypt pairing path and `android/app/src/main/cpp` plus the Flutter plugin `flutter/packages/hokace_android/android/src/main/cpp/adb_pairing.cpp` are still present.
- Test key directories are disposable under `D:\tmp\ticket10-adb-key*`; no game or patcher data on the phone was modified.
