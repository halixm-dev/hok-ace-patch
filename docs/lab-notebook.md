# Lab notebook

Find raw measurements, failed experiments, and device verdicts by date or topic. Add a run to its matching date file or create a `YYYY-MM-DD-topic.md` file under [evidence](evidence/) and index it here. Record the game version, edition, setup, result, and limits. Link the entry from its feature record.

Use the run summary for its counts. For current procedures, open the [runbooks](runbooks/) or [decisions](adr/). For reusable lessons and handoffs, open [agent memory](agents/memory/CONTEXT.md).

The early topic notes were distilled on 2026-10-03 from sessions through 2026-10-01. Unless stated there, they describe a Xiaomi M2007J3SG on Android 12 / MIUI 14 with game data 1.4.0.1.

## 2026-12-20 — S2 card-pack covers bin re-enabled and device-verified

Fresh release APK `2.1.4.7` (`versionCode 2010407`, SHA-256 `66fea5fb…4fc05b`) built from the working tree and installed on Redmi Note 9 Pro `ebad528e` (Android 15, game `2.0.1`, data `2.1.0.2`). Fresh Translate run `903dfdb8-51b0-49c8-bce6-013b7dd961bb` (`written_files: 4`, `written_bytes: 90603520`) logged `package 1: 2 extra assets translated` and no `sealed config bin not translated`, with live `1_0.db` matching staged output (`415fde7f…d5ab5`). Lobby > Lineup > Encyclopedia > Diamond Frenzy > Starting Lineup draws the full grid with English header **Defy Fate Card Pack** and English hero labels (Xuance, Shen Mengxi, Di Renjie, Kaizer, …) instead of the withdrawn 2026-10-16 empty grid. Residual: cover-art image text and `卡包`/`英雄` captions; full Diamond Frenzy match not re-watched.

- **Verdict:** **PASS** (mobile edition, 2026-12-20).
- **Records:** [Card-Pack Covers Device Cycle](features/card-pack-covers-cycle.md), [Extra-text cycles](features/extra-text-cycles.md), [2026-12-20 memory event](agents/memory/01-capture/events/2026-12-20-s2-encyclopedia-tabs-and-card-pack-covers.md).

## Find evidence

| Read | Evidence |
|---|---|
| [Early Android startup](evidence/early-android-startup.md) | Crash signatures, incomplete downloads, access APK (§1–3) |
| [Early mobile staging](evidence/early-mobile-staging.md) | Prime and override layers, allowlist, textures, relocation, append (§4–9) |
| [Early tooling and housekeeping](evidence/early-tools-and-housekeeping.md) | Research commands, test discipline, retention, superseded claims (§10–13) |
| [2026-09-29 to 10-10](evidence/2026-09-29-to-10-10.md) | Windows delivery, first device cycles, Shizuku, Career atlas |
| [2026-10-16 to 10-17](evidence/2026-10-16-to-17.md) | Terminology, releases, Android staging performance, ASTC, pristine delta |
| [2026-10-18 to 10-24](evidence/2026-10-18-to-24.md) | Language switch, device profiles, lineups, B-tree split, update repair, line breaks |
| [2026-10-29 to 11-06](evidence/2026-10-29-to-11-06.md) | Late October runs and the 1.9.0.1 census |
| [2026-11-11 to 11-17](evidence/2026-11-11-to-17.md) | Automatic continuation, 1.10.0.1, Windows freeze checks |
| [2026-11-18 to 11-19](evidence/2026-11-18-to-19.md) | Root cycles, Re-download, 1.11.0.1 |
| [2026-11-20 to 11-22](evidence/2026-11-20-to-22.md) | PC edition bring-up, Root timing, lobby and atlas checks |
| [2026-11-26 to 11-30](evidence/2026-11-26-to-30.md) | BC7, snapshot cost, Rust parity, PC live cycle |
| [2026-12-01 to 12-02](evidence/2026-12-01-to-02.md) | Android migration and Rust ASTC phone comparison |
| [2026-12-10](evidence/2026-12-10-s2-apk.md) | S2 download and installed Android APK comparison |
| [2026-12-14 to 12-15](evidence/2026-12-14-architecture-deepening.md) | Architecture deepening live PC install, Android instrumentation probes, and live Android cycle |
| [2026-12-17](evidence/2026-12-17-offline-parity.md) | Ticket 12 offline parity: Windows release packaging, APK engine assets, PC cycle, phone fake-ADB, and research checks |
| [2026-12-17](evidence/2026-12-17-rust-adb-pairing.md) | Ticket 10 Rust ADB wireless-debugging pairing on Redmi Note 9 Pro (Android 15) and Mi 10T Pro (Android 12), plus Android pairing swap and C++/BoringSSL removal |
| [2026-12-18](evidence/2026-12-18-flutter-live-acceptance.md) | Ticket 13 Flutter live acceptance - **PASS**: PC cycle (patcher 2.1.4.2, launcher 26121.0.2.30004, data 2.1.0.1) install/English/Remove/restored-Chinese without repair; Android Root/Shizuku/Wireless cycles; fresh wireless pairing; STAGED-boundary Kotlin upgrade replay; rollback evidence; shared Flutter UI refactor |
| [2026-12-18](evidence/2026-12-18-flutter-release-lift.md) | Ticket 14 Flutter release lift - **PASS**: `release.yml` primary Flutter Android/Windows pipeline with legacy fallbacks; single-file Windows exe (`hok-ace-patch-windows-x64.exe`) built and smoke-tested; `683`-entry zip verified; release notes dry run; reference/staging/UI/codegen checks |
| [2026-12-18](evidence/2026-12-18-pc-in-app-updates.md) | Windows PC in-app updates and masthead links - **PASS**: shared Windows release parser, verified SHA-256/size download, single-file bootstrap `--hokace-apply-update` helper self-replacement/relaunch smoke, localized overflow menu/update card, rebuilt Windows artifacts and test gates |
| [2026-12-18](evidence/2026-12-18-selective-android-snapshot.md) | Selective Android snapshot schema 2 device verification on Redmi Note 9 Pro (Android 15) - **PASS**: 2.08 GB stored subset vs 5.98 GB full layer, exact 1,120-file rollback, pre-write live-change rejection on an unstored package; forced-redownload path offline-tested only |
| [2026-12-19](evidence/2026-12-19-rust-adb-shell.md) | Rust wireless ADB shell consolidation — **PASS**: `hokace-adb`/`hokace-adb-jni` shell streams and STLS probes, Conscrypt/Kotlin ADB client removed, `check_android_native` Rust check in `build_flutter_android.ps1`, live wireless run and `Stop safely` verified on Redmi `ebad528e` (2.1.4.6); full 2026-12-23 ADR-029 exit-gate cycle (reconnect, Switch EN→ID, Remove, fresh Translate CN→EN, completed-card counts) passed on release `2.1.4.8` |
| [2026-12-20](#2026-12-20--s2-card-pack-covers-bin-re-enabled-and-device-verified) | S2 card-pack covers config bin `9E45602F1857539D` re-enabled on `SAFE_ASSETS` — **PASS**: fresh Flutter APK `2.1.4.7` (`2010407`) on Redmi `ebad528e` (data `2.1.0.2`), Diamond Frenzy > Starting Lineup grid rendered in English ([feature record](features/card-pack-covers-cycle.md)) |
