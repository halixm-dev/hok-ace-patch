# Device cycle: the Rust ASTC encoder on Android

Status: done

Passed on the Mi 10T Pro (`f15a72e`, Wireless debugging) on 2026-12-02 instead of the Redmi:
`ASTC encoder: native` in `build.log`, every applied file byte-identical to the wheel's run, build
162.9 s against 205.1 s, and the English lobby rendered (lab notebook, "Mi 10T Pro with the Rust ASTC
encoder").

The Android app now installs `hok_astc` (`crates/hok_astc`, the Arm astcenc port) and encodes ASTC
with it; the `astc-encoder-py` wheel stays installed as the fallback. The phone's texture bytes
change with it (the old wheel was built with `-ffp-contract=fast`; the port gives the Windows
bytes), so it needs one device cycle on the Redmi Note 9 Pro (SM7125, Android 15, Root provider)
before it ships. Follow `docs/runbooks/device-cycle.md`, "The Android patcher's cycle".

## Speed: what to expect

The hoped-for saving (1–2 min of the 9–10 min build) is not assured. The phone's encoder share was
never measured; the offline profile put ASTC compression at 14 s of the laptop build
(`docs/features/patch-speed.md`). On Windows the port runs at the wheel's speed (16.5 s against
16.1 s on the English tap, `rust/HANDOFF.md`). On ARM64 the port runs its plain-Rust lane kernels
(`rust/hokace/astcenc/src/lanes.rs`: NEON needs `unsafe`), while the phone wheel ships a NEON build
beside its scalar one (`android/native/build_wheels.py`), so the build step may get slower, not faster. The timing below decides it.

Baseline (Fresh EN patch, `docs/features/patch-speed.md`): build step 534–564 s (571.5 s and
602.6 s after a Re-download), whole run 18–19 min.

## Checklist

1. **Let the game finish its update** (runbook step 1): the login screen reached on its own,
   `needDownloadSize == 0`.
2. **Remove the current translation** in the patcher first, so the run is a fresh English patch
   from pristine (the same case as the baseline).
3. **Install the debug build** from PowerShell, with a version code above the phone's:
   `tools\ci\install_debug.ps1 -VersionCode <N> [-Serial <serial>]`. It runs the JVM tests,
   builds with the patcher key, checks the certificate and installs.
4. **Optional probe run** before patching: the instrumentation tests
   `EngineProbeTest` (now asserts `astc_encoder` is `native` in the full-codec build) and
   `PackageIoProbeTest#testNativeAstcThreadedMatchesSingleThread` (the port's bytes at one thread
   and at all cores agree on ARM64).
5. **Run a fresh English patch** and time it: note the start, the build step's start and end, and
   the finish. The build step's own time is `metrics.json`'s `elapsed_seconds` in the run's session
   folder (exported with the diagnostic logs).
6. **Confirm the native encoder ran.** Export the diagnostic logs: the session's `build.log`
   starts with `ASTC encoder: native`, and `metrics.json` reads `"astc_encoder": "native"`.
   `python` there means the wheel ran and the cycle tested nothing.
7. **Check the run's summary**: textures applied about as before (352 applied, 0 skipped on
   2026-12-02's English run), the final check passed, the game APK hash unchanged.
8. **Launch, log in (Scan to login under a re-signed APK; direct login under Root's original APK)
   and look at the re-encoded textures**:
   - the lobby's Super Weekend START GAME button, while the event runs (atlas label and its
     GameCenter label texture);
   - the Career atlas (Career tabs and its two labels);
   - the Secret Technique cards: the 32 titles on the hand-card atlas, in the Card screen and in a
     match's hand;
   - any other screen from runbook step 9. Look for magenta blocks, noise or seams around the
     labels; the translated art should read as before.
9. **Record the verdict** in `docs/lab-notebook.md` (dated): pass or fail, the screens seen, the
   build-step seconds and whole-run minutes against the baseline, and the encoder line. On a pass,
   update the "device cycle pending" lines in `AGENTS.md` (Native ASTC), `rust/MAP.md`,
   `rust/HANDOFF.md`, `docs/features/texture-translation.md`, `android/README.md` and
   `android/native/build_rust_wheels.py`. On a failure or a slower build, drop the `hok_astc`
   install line from `android/app/build.gradle.kts` (the wheel takes over unchanged) and record why.

Rollback without a rebuild: none in the app. Remove the translation, install the previous debug
build, and patch again.
