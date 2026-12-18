# Lab notebook

Find raw measurements, failed experiments, and device verdicts by date or topic. Add a run to its matching date file or create a `YYYY-MM-DD-topic.md` file under [evidence](evidence/) and index it here. Record the game version, edition, setup, result, and limits. Link the entry from its feature record.

Use the run summary for its counts. For current procedures, open the [runbooks](runbooks/) or [decisions](adr/). For reusable lessons and handoffs, open [agent memory](agents/memory/CONTEXT.md).

The early topic notes were distilled on 2026-10-03 from sessions through 2026-10-01. Unless stated there, they describe a Xiaomi M2007J3SG on Android 12 / MIUI 14 with game data 1.4.0.1.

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
