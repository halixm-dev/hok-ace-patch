# Early Android startup

Historical lab evidence. Dates and identifiers describe the recorded run. See the [lab index](../lab-notebook.md) for scope and other dates.

## 1. Reading a crash

The triage steps are the runbook [`docs/runbooks/read-a-crash.md`](../runbooks/read-a-crash.md). What
was measured behind them:

- The game suppresses tombstones. logcat says only `WIN DEATH` + `has died: fg TOP`; the `crash` buffer is
  empty and dropbox has no `data_app_crash` for the package. `dumpsys activity exit-info` does answer:
  `reason=2 (SIGNALED)`, `status=11` or `7`, and `pss` 1.2–1.3 GB in the replay crash.
- `Cache/Logs/*.logcompr` is encrypted. `bqLog/ccs_log/normal1.log` is the bq/ccs **network** log: it
  ends mid-ping at each crash and holds no stack. The same tree carries `TGPA/` (anti-cheat) and one
  `Cache/Replay/…record.<pid>.lock` per watched match.
- With the network off, TPGA anti-cheat quits early (`cloud.tgpa.qq.com` fails to resolve), which looks
  like a crash but is not one.
- `pkgHash` is **not** content-derived: identical before and after reverting a 68 MB shard change. A
  patched package mounts as `MountPackage 1, override, … pkgHash:<new> basePkgHash:<old>`; untouched
  packages mount with `pkgHash == basePkgHash`.
- toybox on this build has no `md5sum`, so hashing over `run-as` does not work.

## 2. Startup SIGBUS/SIGSEGV: two sufficient causes

Force-close ~10 s into startup, before the login screen, `signal 7 (Bus error)` or `signal 11
(Segmentation fault)`. **Two unrelated causes carry the same signature**, so a startup crash is not by
itself evidence about the patch — check `pkgFlags` first.

### Cause A — an incomplete game-data download (2026-09-30)

The game data was caught mid-update, and Tencent's GCloud updater reacted with a same-version "cures" repair
(`server.json`: `from_version` 1.4.0.1 → `to_version` 1.4.0.1, `cfilesize` 9032772, `cmd5`
`cd4f042483e9215e376b268fd147b7b6`), faulting while applying it. A fresh download is **2.86 GB**; the broken
one was **2.12 GB** (~700 MB of packages missing). The game had updated 1.3.0.4 → 1.4.0.1 at ~08:32; the
08:39 patch run pulled a 229 MB tar mid-update and was killed, and the 09:26 run patched the incomplete set.

**Resolution, verified on device:** `pm clear com.tencent.tmgp.osgame` → let the game re-download to the
login screen → run the patcher. Result: 81 text tables + 322 textures staged, the restore installed the
non-debuggable APK, and the game ran stable past 3 minutes at an **English** login screen ("Scan to login",
"WeChat", "QQ"). The patch *is* compatible with 1.4.0.1 — but only on a complete, consistent set.

Proof the translation was not the cause: with packages `1`, `15`, `19`, `20` restored byte-for-byte to
pre-patch state the crash was unchanged. Only two things ever changed the outcome: clearing the data, and
(unreliably) launching with the network off.

### Cause B — a debuggable APK, on pristine data (2026-09-30, resolved 22:20)

On *complete* pristine 1.4.0.1 data a debuggable APK **alone** reproduces it: `signal 7 (Bus error)` ~14 s
in, with **no** `MountPackage … override` line — the patch was never reached before the fault. The same data
on the normal build runs. "In the 09:26 episode the non-debuggable APK did not help" does not contradict
this — the data was still incomplete then.

| package data | APK | result |
|---|---|---|
| pristine download | debuggable | **died**, `signal 7`, ~14 s in, **no** override mount |
| pristine download | normal | **ran** past 90 s, `MountPackage 1 / 1050016095, override => succeed!` |
| patched by this run | normal | **ran**, same pid past 90 s, `BulkExportFromPackageJob done, result=1, errorCode=0` |

`GCloud CheckLocalPatchDiffFiles blModified = [1]` and `GetAllSubpatchInfo ArraySize:[552]` appear on the
unpatched control too — updater noise, not a crash signature. **"Only prime mounts, no override mount" is the
debuggable-build signature.**

### Ruled out along the way

- The `Watchdog/*` wipe in `push_translation` is not the trigger: patched packages plus an intact,
  game-rebuilt Watchdog still crashed. Clearing `Cache/iips_download` + `Cache/Update` did not help either.
- QtsVFS is happy throughout: every package mounts, `ScanJob done … result=1, errorCode=0`,
  `Watchdog/BrokenList.db` stays empty.
- Not corruption in general: all four bug sessions (§5) logged `[after]brokenFiles count 0` and
  `ScanJob … result=1, errorCode=0` — the client reads every file and then behaves differently.

## 3. The debuggable APK that stays installed

**Fixed in `9be8adb`.** Before that, `prepare_normal_apk` adopted the *installed* APK whenever its signature
already matched (`apk_tools.signed_with`), so a run killed after `install(access.apk)` but before the restore
made every later run adopt that debuggable build and re-install it permanently. **It is not just untidy: it
kills the game** (§2 Cause B), so an interrupted run presents as "the patch broke the game" — which is how
2026-09-30's two hours were spent.

The fix keeps the cached APK while the phone runs the access APK it built (matched by size against
`access.apk`), and clears the flag out of a cache an older run already poisoned. Only the debug flag
separates that file from the game's own APK, so clearing it rebuilds the original: `is_debuggable(manifest)`
is exact, because `patch()` leaves a manifest byte-identical only when it already holds the value asked for.

Verified in place: `prepare_normal_apk` with the access APK installed logged "the phone is still running the
temporary access APK; using the cached game APK", installed 2,026,631,888 B, and `pkgFlags` had no
`DEBUGGABLE`. The rebuilt APK is 29 bytes larger because the now-unused `debuggable` string stays in the
string pool — harmless. The repair is now automatic rather than a manual 2 GB rebuild.

Two habits that would have prevented the detour: **never stub out `ui.log` when driving `Patcher`
headlessly** (a failed restore is reported only there — a failure announced only through a callback can be
swallowed by whatever drives the code, and the harness that stubs it is usually written by the same person
who then trusts the run), and check `pkgFlags` after any scripted run.
