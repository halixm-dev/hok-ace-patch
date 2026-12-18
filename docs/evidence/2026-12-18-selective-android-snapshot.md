# 2026-12-18 — Selective Android snapshot (schema 2) device verification

Feature records: [Android patch run speed](../features/patch-speed.md), [Standalone Patcher App](../features/standalone-patcher-app.md), and [Re-download damaged files after a stuck update](../features/update-stuck-redownload.md). Indexed in the [lab notebook](../lab-notebook.md). All timestamps below are local time (`+07:00`) on 2026-12-18.

## Device and inputs

| Item | Value |
|---|---|
| Android phone | Xiaomi Redmi Note 9 Pro (`ebad528e`), Android 15 (API 35) |
| Shell provider | Shizuku (`uid 2000`) |
| Patcher app | `2.1.4.4` (`versionCode=2010404`), local working-tree build signed with the patcher key |
| Target game | `com.tencent.tmgp.osgame`, `versionName=2.0.1`, `versionCode=856397` |
| Normal game APK SHA-256 | `ca34e87561a4de19ea4028e9bd5c255458102004a3da89356f8dc0e71c3fac25` |
| Full game layer (`packages/` + `Watchdog/`) | 1,120 files, 5,980,881,909 bytes (5.98 GB); `QtsVFSCache` 6.8 GB total |

## Fresh English patch — PASS (selective schema 2 capture, build, apply)

Started after clearing patcher app data.

### Stage timings

| Stage | Window (`+07:00`) | Duration |
|---|---|---|
| Patch worker total | `20:20:42.241` – `20:26:54.231` | 371.99 s (`resource-metrics.json` `elapsed_seconds`: `362.992`) |
| Snapshot — measure | `20:21:07.594` | — |
| Snapshot — full live-layer hash (`hashGameSnapshot`) | `20:21:07.948` – `20:21:33.659` | 25.711 s |
| Snapshot — metadata copy (`snapshotGameMetadata`) | `20:21:33.659` – `20:21:37.695` | 4.036 s |
| Snapshot — selected-shard copy + full live validation + checkpoint | `20:21:37.695` – `20:22:51.553` | 73.858 s |
| Snapshot stage total | `20:21:07.594` – `20:22:51.553` | 103.959 s |
| Build | `20:22:51.553` – `20:25:03.377` | 131.824 s |
| Verify originals + pre-write live validation + apply 6 files | `20:25:03.377` – `20:26:28.351` | 84.974 s (first `"Applying package file"` at `20:25:40.772`, last at `20:25:54.348`) |
| Normal APK restore | `20:26:28.351` – `20:26:41.389` | 13.038 s |
| Worker done | `20:26:54.231` | — |

### Schema 2 snapshot storage and file/hash checks

- **Manifest inventory:** `"files"` held 1,120 entries; `"stored"` held 754 entries. All 1,120 manifest SHA-256 values matched the pre-patch baseline inventory.
- **Selected packages and shards:** 7 packages (`1`, `10`, `1050016095`, `15`, `19`, `20`, `21`) and 7 shards (`packages/1/1_0.db`, `packages/10/10_0.db`, `packages/1050016095/1050016095_0.db`, `packages/15/15_0.db`, `packages/19/19_0.db`, `packages/20/20_0.db`, `packages/21/21_0.db`), selection bytes 1,998,077,952.
- **Snapshot size reduction:** stored bytes 2,081,129,461; snapshot directory 2,083,925,064 bytes vs full layer 5,980,881,909 bytes (about 34.8% of the full layer, ~3.90 GB / 65% reduction).
- **Live-layer validation:** full live layer was validated at snapshot publish and once before the first write.
- **Patch output and metrics:** wrote 6 files (1,123,287,040 bytes): `packages/1/1.db`, `packages/1/1_0.db`, `packages/10/10_0.db`, `packages/1050016095/1050016095_0.db`, `packages/15/15_0.db`, `packages/19/19_0.db`. Counts: 553 text tables, 232 applied textures, 0 skipped. Post-patch live inventory differed from baseline in exactly those 6 files (0 added, 0 missing). `resource-metrics.json`: `original_files` 1120, `original_bytes` 5,980,881,909, `planned_files` 10, `skipped_files` 4, `written_files` 6, `original_hash_passes` 1, minimum free bytes 13,805,776,896, observed free-space decrease 3,592,617,984 bytes (~3.59 GB). Normal APK restored (`ca34e875...`).

## Exact rollback (Remove translation run 1) — PASS

- **Timing and storage:** worker ran `20:28:49.156` to `20:33:24.089` (274.933 s); `resource-metrics.json` `elapsed_seconds` `264.84`; removed 6 files; observed free-space decrease 2,672,394,240 bytes.
- **Verification:** post-remove live inventory matched the pre-patch baseline exactly — 1,120/1,120 files, 0 changed, 0 added, 0 missing. Normal APK restored (`ca34e875...`).

## Pre-write live-change rejection on an unstored package — PASS

- **Mutation:** a fresh patch run started at `20:34:36`. After snapshot publish and build start (`20:37:11.287`), 1 byte was appended via root to unmaterialized/unstored `packages/23/23_0.db` at `20:37:12`, changing its size from 311,296 to 311,297 bytes and its SHA-256 from `1c1c391ee5eb5fd0873989b9bfbe8afbfdaed7e0afc0bb2f9aa31b297945bba1` to `c945856fa80ea7d3cb54fb3abdc01593f1fa3dbd0fce5b447da7cb317880bb11`.
- **Fail-closed rejection and recovery:** build finished at `20:39:17.399`; the pre-write full live-layer validation rejected the changed layer, no `"Applying package file"` line occurred, and the patcher restored the normal game APK at `20:40:03.212` and verified it at `20:40:14.675` (`"Normal game APK verified; interrupted session recovered"`).
- **Continuation after restore:** `packages/23/23_0.db` was restored to its original bytes at `20:40` (SHA-256 matched baseline). Automatic continuation reused the verified build (`20:41:33.597`), applied the same 6 files, and completed at `20:43:24`.
- **Remove translation run 2:** ran `20:43:57.936` to `20:48:50.190` (`resource-metrics.json` `elapsed_seconds` `269.898`; removed 6 files). Final live inventory matched baseline 1,120/1,120 (0 changed, 0 added, 0 missing); normal APK hash `ca34e875...`.

## Limits and cleanup

- **Forced-redownload fallback not run on device:** the forced-redownload branch for touched unmaterialized packages was intentionally not triggered on the real phone to avoid deleting real game files and forcing a multi-GB re-download. It remains covered by offline Rust unit and coordinator tests only.
- **Post-test state:** after the device checks, patcher app data was cleared to remove retained snapshots; game data and the normal game APK (`ca34e875...`) were left restored to original.
