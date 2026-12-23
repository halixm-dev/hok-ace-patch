# Third-Party Notices (Flutter & Rust)

This document lists the third-party components, codecs, libraries, fonts, and runtime tools bundled with the Flutter + Rust builds of HOK ACE Language Patcher (Windows PC/USB and Android).

Release artifacts bundle the corresponding license and notice files directly:

- **Windows** (`artifacts/hok-ace-patch-windows-x64.zip` and `artifacts/hok-ace-patch-windows-x64.exe`): staged under `notices/` alongside the application binaries.
- **Android** (`artifacts/hok-ace-patch.apk`): staged under `assets/notices/` inside the APK.

## Native & Rust Codecs

| Component | Origin / Version | License | Notice & License Files |
|---|---|---|---|
| `hokace-oodle` | Adapted from [oozextract 0.5.7](https://crates.io/crates/oozextract/0.5.7) (MIT) porting [ooz](https://github.com/powzix/ooz) (Copyright © 2016 Powzix) | GPL-3.0-or-later | [`resources/notices/GPL-3.0.txt`](GPL-3.0.txt), [`rust/hokace/oodle/NOTICE.md`](../../rust/hokace/oodle/NOTICE.md) |
| `hokace-astcenc` | Rust translation of Arm [astc-encoder](https://github.com/ARM-software/astc-encoder) (`631fb04e1c4b`, Copyright 2011–2024 Arm Limited) | Apache-2.0 | [`resources/notices/Apache-2.0.txt`](Apache-2.0.txt), [`rust/hokace/astcenc/NOTICE`](../../rust/hokace/astcenc/NOTICE) |
| `rustbcx` / `bc7enc_rdo` | `rustbcx` (2026, Noolith project) porting [bc7enc_rdo](https://github.com/richgel999/bc7enc_rdo) (Copyright © 2020–2021 Richard Geldreich, Jr.) | Apache-2.0 (port) + MIT / Unlicense (upstream) | [`rust/hokace/codecs/src/bc7/rustbcx/LICENSE`](../../rust/hokace/codecs/src/bc7/rustbcx/LICENSE), [`rust/hokace/codecs/src/bc7/rustbcx/NOTICE`](../../rust/hokace/codecs/src/bc7/rustbcx/NOTICE), [`rust/hokace/codecs/src/bc7/rustbcx/LICENSE-bc7enc_rdo.txt`](../../rust/hokace/codecs/src/bc7/rustbcx/LICENSE-bc7enc_rdo.txt) |
| `hokace-codecs` ASTC decoder (`codecs/src/astc`) | Derived from [texture2ddecoder-rs 0.1.2](https://github.com/K0lb3/texture2ddecoder-rs), [mikunyan](https://github.com/Ishotihadus/mikunyan), and [FP16](https://github.com/Maratyszcza/FP16) | MIT | [`rust/hokace/codecs/src/astc/LICENSE-MIT`](../../rust/hokace/codecs/src/astc/LICENSE-MIT) |

`resources/notices/GPL-3.0.txt` is the unmodified GNU General Public License v3.0 text (35,149 bytes, SHA-256 `3972dc9744f6499f0f9b2dbf76696f2ae7ad8af9b23dde66d6af86c9dfb36986`). Corresponding source for `hokace-oodle` and the workspace lives in this repository under `rust/hokace/`.

## Android Shell & Wireless Debugging Components

| Component | Version | License | Notice & License Files |
|---|---|---|---|
| [Shizuku API & Provider](https://github.com/RikkaApps/Shizuku-API) (`dev.rikka.shizuku:api`, `dev.rikka.shizuku:provider`) | 13.1.5 | MIT | [`resources/notices/Shizuku-API-MIT.txt`](Shizuku-API-MIT.txt) |
| Ported `AdbMdns.kt` (from [Shizuku](https://github.com/RikkaApps/Shizuku) manager ADB client) | `master` (read 2026-10-24) | Apache-2.0 | [`resources/notices/Apache-2.0.txt`](Apache-2.0.txt), [`resources/notices/Wireless-debugging-NOTICES.txt`](Wireless-debugging-NOTICES.txt) |
| `hokace-adb` / `hokace-adb-jni` (`libhokace_adb_rs.so`) | Workspace (`rust/hokace/adb`, `rust/hokace/adb-jni`) | Repository license | Pure-Rust wireless debugging pairing and shell transport (TLS 1.3 + SPAKE2 + AES-128-GCM), built with NDK `28.2.13676358` for `arm64-v8a` |

## Interface Fonts

All bundled interface fonts live in `resources/fonts/` and are licensed under the **SIL Open Font License 1.1** (shipped beside the fonts in `flutter/assets/fonts/`).

| Family | Files | Source / Notes | License File |
|---|---|---|---|
| Barlow & Barlow Condensed | `Barlow-Regular.ttf`, `Barlow-Medium.ttf`, `Barlow-SemiBold.ttf`, `Barlow-Bold.ttf`, `BarlowCondensed-Bold.ttf`, `BarlowCondensed-ExtraBold.ttf` | [google/fonts](https://github.com/google/fonts) (`ofl/barlow`, `ofl/barlowcondensed`), v1.408, unmodified | [`resources/fonts/OFL.txt`](../fonts/OFL.txt) |
| Ace Heading (Hubot Sans) | `AceHeading-Bold.ttf` | Static instance of Hubot Sans (width 100, weight 700, renamed Ace Heading) | [`resources/fonts/hubotsans-OFL.txt`](../fonts/hubotsans-OFL.txt) |
| Commissioner | `Commissioner-Regular.ttf`, `Commissioner-SemiBold.ttf` | Static instances of Commissioner (weights 400 and 600) | [`resources/fonts/commissioner-OFL.txt`](../fonts/commissioner-OFL.txt) |
| Fragment Mono | `FragmentMono-Regular.ttf` | [google/fonts](https://github.com/google/fonts/tree/main/ofl), unmodified | [`resources/fonts/fragmentmono-OFL.txt`](../fonts/fragmentmono-OFL.txt) |

## Windows Runtime & Platform Tools

| Component | Files | Scope & Notes |
|---|---|---|
| Microsoft Visual C++ Redistributable Runtime DLLs | `msvcp140.dll`, `vcruntime140.dll`, `vcruntime140_1.dll` | Staged into the Windows Flutter release bundle by `tools/ci/build_flutter_windows.ps1` from the installed Visual Studio MSVC CRT redistributable directory (or Windows `System32`). |
| Android SDK Platform-Tools (`adb`) | `resources/adb/adb.exe`, `resources/adb/AdbWinApi.dll`, `resources/adb/AdbWinUsbApi.dll` | Bundled with Windows releases for Android USB patching. Licensed under Apache-2.0 ([`resources/notices/Apache-2.0.txt`](Apache-2.0.txt)) / Android SDK Platform-Tools terms. |
