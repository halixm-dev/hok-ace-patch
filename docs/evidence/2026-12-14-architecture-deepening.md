# 2026-12-14 to 12-15 — Architecture deepening live verification

Branch: `feat/architecture-deepening` (`52d2633` at test time). Feature record: [`architecture-deepening.md`](../features/architecture-deepening.md).

## 2026-12-14 — PC edition live install and missing-run recovery

- **Setup:** `HOK ACE Language Patcher.exe` (`v2.1.3.2`) on Windows 11, game folder `D:\WXQ`, working folder `D:\HOK ACE Patcher Data`.
- **Missing-run recovery:** Reopening with a stale `unfinished-runs.json` entry pointing to a deleted folder triggered `error_run_missing`; the new confirmation-gated **Abort saved work** flow (`52d2633`) cleared the missing registry entry and unlocked target, working folder, and language selection.
- **PC install (`pc/jobs/install.json`, `install.json.log`):**
  - Result: `ok: true`, `state: installed`, `language: en`, `303.1 s`.
  - Catalog stage: `207` assets patched, `203` payloads written, `0` payloads linked, `400` copied; `12,885` replacement strings with expanded resource tokens.
  - Counts: `680` tables, `804,491` records, `580,548` translated, `56,977` already English, `0` unknown left Chinese, `0` skipped for capacity; `204` graphics (`17` changed, `211` already up to date), `skipped_atlases: []`.
- **Follow-up Check (`pc/jobs/status.json`):** `ok: true`, `state: installed`, `language: en`, `version: 2.1.3.2`, `recoverable: false`, `3.7 s`.

## 2026-12-15 — Android instrumentation probes and live patch

- **Device:** Redmi Note 9 Pro (`ebad528e`), Android 15 (API 35).
- **On-device instrumentation probes (`am instrument`):** `43 / 43` passed in `86.019 s` (`EngineProbeTest` 2, `NativeDependencyProbeTest` 3, `RunStoreProbeTest` 26, `RecoveryPolicyProbeTest` 2, `PristineDeltaProbeTest` 1, `InterfaceProbeTest` 9).
- **Live patch (`d1e26d40-5b33-4f35-91d1-bfa85886a08a`, Wireless debugging, `com.tencent.tmgp.osgame` `versionName=2.0.1`):**
  - Result: `status: complete`, `phase: COMPLETE`, `Language: English`, `600.5 s` (`unpack_snapshot_stream` `164.8 s` across `1,087` original files / `5.84 GB`, `checkpoint_identity` `57.1 s`, `build_checkpoint` `163.2 s`).
  - Counts: `536` text tables (`0` skipped), `231` textures applied (`1` skipped).
  - Package writes: `4` files written (`679.7 MB`: `1/1.db`, `1/1_0.db`, `1050016095/1050016095_0.db`, `15/15_0.db`), `2` identical skipped (`770 KB`).
  - Post-run state: normal APK restored and verified (`pkgFlags=[ HAS_CODE ALLOW_CLEAR_USER_DATA LARGE_HEAP ]`, not debuggable); `64.6 MB` pristine delta saved (`files/pristine/delta.bin`).
  - Resources (`resource-metrics.json`): peak RSS `1.83 GiB`, min free space `5.24 GB`, max battery temperature `39.2 °C`, `maximum_thermal_status: 0`, `0` unavailable readings.
