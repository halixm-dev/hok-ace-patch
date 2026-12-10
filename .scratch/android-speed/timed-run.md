# Timed phone run: Rust ASTC encoder against the Mi 10T Pro baseline

Status: done (2026-12-02): build 205.1 s → 162.9 s, output byte-identical; see the lab notebook,
"Mi 10T Pro with the Rust ASTC encoder". Open: the user's check of the game screens.

## Question

How much faster is a fresh English patch on the Mi 10T Pro (`f15a72e`, Snapdragon 865, Android 12,
Wireless debugging) when ASTC textures are encoded by the Rust `hok_astc` wheel instead of the
`astc_encoder` wheel?

## Baseline (done)

Patcher 141 with the Rust engine host and the Python ASTC wheel, session `0c73f9b8`, 2026-12-02
(lab notebook, "Mi 10T Pro baseline before the Rust ASTC switch"): Start to complete 18 min 8 s;
snapshot 231 s; `build_checkpoint` 205.1 s; writes 104 s; normal APK reinstall 255 s. Only the build
can get faster from this change.

## Next run

1. Build the debug APK from `refs/heads/claude/exciting-bohr-49ce82` (commit `8baa5fa`) with the Rust
   host on, so the ASTC encoder is the only difference from the baseline:
   `android\gradlew.bat -p android :app:assembleDebug -PnativeEngineHost=true`
2. Install it in place: `adb -s f15a72e install -r android\app\build\outputs\apk\debug\app-debug.apk`
3. Start from Remove or Indonesian, so the English build is not reused from a saved result. Let any
   in-game update finish first, and close the game.
4. Run a fresh English patch with the phone plugged in and the screen on.
5. Pull `files/trace.log`, `files/runs/<session>.json` and the session's `journal.json` and
   `resource-metrics.json` with `adb exec-out run-as dev.halixm.hokacepatcher cat <path>`. Check that
   `build.log` or `metrics.json` reports `ASTC encoder: native`.
6. Compare `build_checkpoint` with 205.1 s, and the whole run with 18 min 8 s. One run each, so
   record it as an observation; the snapshot unpack alone varied from 59 s to 125 s on this phone in
   one afternoon.
7. Open the game: English login screen, nothing left to download, translated textures look right
   (lobby START GAME, Career atlas, Secret Technique cards).
