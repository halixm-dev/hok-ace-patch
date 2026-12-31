---
feature: standalone-patcher-app
status: delivered
updated: 2026-12-18
branch: master
commits: 7b9769b..9f151a8
---

# Standalone Patcher App

> **Release status (2026-12-18):** The Flutter app on the shared Rust core ([Flutter cutover](flutter-cutover.md)) is now the primary Windows and Android release. The legacy Python/PyInstaller Windows exe and Kotlin/Chaquopy Android APK documented here ship alongside the first Flutter release as fallback downloads.

## Report

### Selective Android snapshot (manifest schema 2) and forced-redownload fallback (2026-12-18, selective snapshot device-verified on the Redmi Note 9 Pro; forced-redownload offline-verified)

The shared Rust core (`hokace-core::mobile_snapshot`) and Android host (`android_host`,
`hokace-bridge`, Kotlin privileged service, and AIDL) now support selective snapshots on Android
so only metadata and required package shards are copied into `snapshot/`, while preserving full
live-layer identity checks and fail-closed recovery:

- **Manifest schema 2 and legacy schema 1 compatibility (`mobile_snapshot/manifest.rs`):**
  Schema 2 manifests keep the full `"files"` map (byte size and SHA-256 for every live `packages/`
  and `Watchdog/` file) and add a sorted, duplicate-free `"stored"` array naming the subset of
  `"files"` materialized on disk in `snapshot/`. Legacy `"schema": 1` manifests (no `"stored"` key)
  remain supported and treat every entry in `"files"` as materialized.
- **Privileged snapshot transport (three operations):**
  1. `hashGameSnapshot` (transaction `24`): streams the full live-layer inventory and SHA-256/byte
     sizes from the device without copying shard bytes (`capture::parse_hash_stream`).
  2. `snapshotGameMetadata` (transaction `25`): streams metadata files only
     (`packages/<id>/<id>.db`, `.info`, `packages/builtin/...`, `Watchdog/...`) within the
     `metadata_archive_budget` reported by `estimateGameSnapshot` (`capture::extract_metadata_stream`).
  3. `snapshotGameFiles` (transaction `26`): reserves exact shard space and streams only the
     selected package shards (`capture::extract_selected_files_stream`).
- **Selection inputs (`mobile_snapshot/selection.rs`):** `select_snapshot_files` determines which
  package shards must be materialized using the unpacked metadata manifest, engine/catalogs, target
  language, build APK, kept pristine delta, and session state.
- **Checkpoints, receipts, and transaction guards:** `validate_game_snapshot` still verifies the
  entire live game layer against full `manifest["files"]` before atomic snapshot publish and once
  during `PatchCoordinator::apply()` (inside `plan_changed_writes` / `changed_writes` after
  `force_stop_game()`, with the earlier duplicate pre-apply validation removed). Snapshot receipts,
  checkpoints, and `GameFileTransaction::verify_originals` hash only the `stored` subset and fail
  closed on missing or extra files relative to `stored`. Before writing, `plan_changed_writes`,
  `changed_writes`, and `write(..., rollback: false)` refuse any changed target package that is
  listed in `manifest["files"]` but not fully materialized in `stored`.
- **Exact rollback vs. forced-redownload recovery:** Materialized touched packages and `Watchdog/`
  restore byte-for-byte from `snapshot/` and verify against `snapshot/manifest.json`. When a
  changed target or touched package during recovery is unmaterialized, the coordinator switches to
  the durable forced-redownload fallback (`journal.json` `forced_redownload` marker,
  `RecoveryFilePolicy` pre/post audits, guarded idempotent deletion of affected unmaterialized
  packages, `Watchdog` clear, normal APK restore, stop at `SOURCE_DOWNLOADS`, and stale-snapshot
  retirement with a fresh schema 2 snapshot on the next run). See
  [Re-download damaged files after a stuck update](update-stuck-redownload.md) for the recovery
  sequence and [Android patch run speed](patch-speed.md) for the measured Redmi Note 9 Pro timings
  and storage savings. On-device verification on the Redmi Note 9 Pro
  ([2026-12-18 evidence](../evidence/2026-12-18-selective-android-snapshot.md)) confirmed schema 2
  selective capture (754/1,120 stored files, 2.08 GB vs 5.98 GB full layer), exact 1,120-file
  rollback, and pre-write full live-layer rejection when an unstored package (`packages/23/23_0.db`)
  changed; the forced-redownload recovery branch was not triggered on the real game and remains
  covered by Rust unit and coordinator tests only.

### S2 APK recovery over USB (2026-12-10)

The Windows source command `app/recover_s2_update.py --serial PHONE_SERIAL` pulls the
game's completed S2 download, checks its exact SHA-256, and re-signs it with the patcher key.
It requires an older normal APK with that key and performs a verified in-place install.
The player then finishes in-game downloads before starting the translation as usual.
The Python USB workflow includes the updater's known `packages/builtin` paths in its
verification and snapshots. The transaction checks those bytes and keeps them read-only
through apply and rollback.
See the [S2 evidence](../evidence/2026-12-10-s2-apk.md).

### S2 APK recovery on Android (2026-12-10)

On Start with Shizuku or Wireless debugging, an older normal APK with the patcher
signer is eligible for the verified S2 download. The shell service can copy only the
fixed user-0 update file. The app checks the pinned file hash, package, Tencent signer
and version, reuses normal APK signing, and installs in place. A durable install
intent records the expected output before entering Android's installer. A retry
checks the installed APK against that intent and waits at the existing
**Downloads finished** checkpoint before translation. See [Android usage](../../android/README.md).

### Windows signed preparation receipts (2026-11-12, unverified)

| Rule | Current source behavior |
|---|---|
| Phone versus local APK | Installed source signer determines whether first setup needs conversion. A signed local normal APK grants no conversion or data-loss permission. Normal is pinned before the exact one-use consent and uninstall intent. |
| Normal preparation | The existing official-source path already signed normal once. Complete normal preparation can now survive interruption before consent without another normal signing call. Already signed, correctly named sources retain their bytes without signing or installing again. |
| Reuse proof | A committed per-role receipt binds the complete observed source APK, requested manifest, signing key/certificate bytes, complete producer and exact output identity/content. Publication checks every unsigned entry: only the manifest may change. Access remains separate from normal. |
| Interrupted preparation | Only the explicitly retired pre-mutation generation can seed a new owned generation. Source is reconciled with the phone; copied source/normal are reverified. Old APKs and receipts are retained without replacement. Torn, missing, changed-producer or tampered proofs cannot authorize reuse. |
| Missing producer | Fresh verified preparation remains possible without a reuse receipt. Pinned normal recovery and installed-identity audits do not need producer discovery. Access may use the existing fresh-generation/equality check when reuse proof is unavailable. |
| Validation | Ticket 15 Pass 1 authored generated signed-APK call/byte/time, consent, no-op, cache, publication-cut and tamper probes. Only Python 3.12 syntax/import checks ran. Behavioral, actual-APK and device/frozen gates remain open; no new speed result is claimed. |

### Android authorization linkage (2026-11-12, unverified)

| Rule | Current source behavior |
|---|---|
| Ordinary Start | The Android app writes a durable exact-target intent before preparation. Schema-2 patch sessions link its UUID and authorization digest; legacy sessions are safety-only history. |
| APK safety | Source/normal/access full identities and the preparation receipt digest are independently checked. With the native host enabled, Rust prepares both APK roles using the existing Java signer. Root binds only its installed-source copy and installs no APK. A receipt grants no mutation permission. |
| Startup checks | `HOK_ENGINE_PREFLIGHT=native` checks five codecs and loads both catalogs in Rust before APK installation. The Android app can call Rust directly before starting Python with `-PnativeEngineHost=true`. The opt-in coordinator uses Rust preflight alone. The private startup probe passed on ARM64. The app defaults to the Python bridge. |
| Snapshot transport | With `-PnativeEngineHost=true`, Rust receives the provider's archive stream, extracts it within the storage budget, and publishes or checks the snapshot receipt. Rust creates the snapshot attempt and resets owned incomplete snapshot or staged attempts. Kotlin compares the stream digest and byte count with the sender's report, verifies the live layer and records the snapshot rename. |
| Build and finalization plan | The same switch calls Rust directly to build fresh Translate and Remove checkpoints, inspect a saved build, copy a verified completed result into the current run, compute the finalization plan and count the staged result. Kotlin supplies local time for delta metadata, verifies live state before reuse and owns the journal. Rust promotes or clears the legacy kept delta. |
| Re-download | The same switch uses Rust to compute review scope, read retained evidence and publish the kept marker after completion. The private ARM64 probe matched the reference review and marker. Kotlin owns approval, deletion and rollback. |
| Checkpoint inputs and storage | The same switch rehashes the retained snapshot and binds the checkpoint to independent producer, APK, live file and readiness evidence. It estimates Translate and Remove storage from the retained snapshot and kept delta. Kotlin supplies the live evidence and enforces the space budget before staging. |
| First setup | An ordinary translation intent does not grant signature conversion or data deletion. The one-use data-loss and Scan-to-login consent stays. Its request and the setup journal record the parent translate Start (`parent_run`), and the setup runs on that Start's provider. A Stop saved before the uninstall intent removes nothing. Recovery only installs the pinned normal APK and never uninstalls again. If the original app is still installed after an uncertain uninstall, setup is cancelled and needs fresh consent on the same preparation. After the *Downloads finished* answer, the same language and provider translation continues with no routine patch dialog (`FirstSetupJournal.readyFor`). |
| Validation | Pass-1 source and probes are authored; behavioral/device verification remains pending. Ticket 13 (pass 1) removed the routine patch dialog and the Remove checkbox and shared the continuation copy; its visual review is pending. |

For the Android APK preparation parity check, `HOK_APK_PREPARATION=native` lets Rust
rewrite the manifest, prepare the two roles and assemble the v2 signature. The
existing Android signer keeps access to the stable key. The coordinator still owns
the preparation receipt and install approval. Python remains the default pending
phone verification.


**Versioning (2026-10-17):** the root `VERSION` file sets the Windows header version,
currently `1.8.1.2` (three game version numbers plus patch revision). PyInstaller bundles
the file so source and frozen builds read the same version. See
[patch versions](../runbooks/release.md#patch-versions) for increment rules.

**Branding update (2026-10-16):** the Windows window title, header and build output are now
`HOK ACE Language Patcher`. The settings path, working folder and taskbar identity stay
stable so existing preferences and working data remain available. The original delivery names
below are historical. The Android app uses the same product name.

**What was built** — `hok-ace-android-en` is now a standalone, buildable Windows patcher app with the
sibling project's layout and branding: `app/` (customtkinter GUI, USB device workflow, APK rewrite and
v2 signing, PyInstaller build, icon generator), `resources/` copied verbatim (808 files — adb, catalog,
re-signing key, Python 3.12 runtime bytecode), the three root `.bat` scripts, `requirements.txt`,
`README.md` and `AGENTS.md`. Branding is identical to the sibling: same window title and exe name
(`HOK ACE Mobile English Patcher`), same settings path, same `HOK ACE Patcher Data` working folder and
the same seven stepper keys.

The translation engine remains **this** repository's own pipeline. `tools/build_device_patch.py` gained
`build_patch()`, the single implementation now shared by the CLI and the GUI, and it calls
`qts_relocate.install_btree_slot_map()` before scanning so a re-run reads live chunks instead of
superseded copies. The reverse-engineering probes moved to `tools/research/`, off the runtime path.
Staging is text-tables-only — `full` mode with a `fit-only` fallback, no graphics mode — so
`count_translated` reports text tables and the GUI no longer mentions images. **Superseded:** the
`graphics` mode, the texture pass and the `(text tables, textures)` count were all added by
`docs/features/texture-translation.md`; see that document for what this one deferred.

**Verification** — run from the repo root; `.venv` is Python 3.12.13 with `requirements.txt` installed.

| Command | Result |
|---|---|
| `python -m py_compile` on all `app/`, `tools/` and relocated research modules | PASS (3.12) |
| 28-check verification script: import wiring, bundled-runtime load, `install_btree_slot_map()` attach, `count_translated`, APK entry rewrite, APK v2 sign + digest-chain recompute + RSA verify against the real key, AXML debuggable patch (insert and already-declared paths, plus idempotent re-patch) | PASS 28/28 |
| `python tools/build_device_patch.py --help` | PASS (exit 0) |
| All 7 relocated research scripts `--help` | PASS (0 failures) |
| `pip install -r requirements.txt` | PASS — every pin resolved and installed at the declared version |
| `python app/build_exe.py` | PASS — `dist/HOK ACE Mobile English Patcher.exe`, 48.2 MB |
| Frozen exe `--selftest <empty dir> <out>` | PASS (expected failure) — loaded the bundled runtime and reached `wxq_patch\adaptive.py` before `ValueError: WXQ_Data/Package/builtin was not found` |

At the original delivery, the real-dump self-test and end-to-end device flow were not run.
The 2026-10-04 real-dump self-test (journey log) supersedes that historical limitation. Later device
and graphics evidence is recorded in the corresponding feature records. The repository has no
general test suite.

**Journey log**

- This repo's `tools/` turned out to be an earlier fork of the sibling's pipeline, missing `build_patch()`, the `qts_relocate` re-run fix and the staging guards — adopted here; its coverage gaps were left by decision (lab notebook, 2026-09-29).
- Moving the research scripts broke `axml_add_provider.py`'s import of a `tools/` helper — a one-line parent-directory insert (lab notebook, 2026-09-29).
- A bytecode scan of `wxq_patch` trimmed the dependencies and the exe — right about the runtime, partly reverted when the texture pass needed four of them (lab notebook, 2026-09-29).
- Two initial verification failures — defects in the test fixtures, not the product (lab notebook, 2026-09-29).
- Review's four non-critical findings, all inherited from the sibling — left; re-check the first two if the app adopts the PC-side pipeline (lab notebook, 2026-09-29).
- Android signing adapter: `apk_tools.sign_v2` takes an optional RSA callable — byte-identical output, verified by `apksigner` (lab notebook, 2026-10-03).
- Summary accessors moved unchanged into `tools/patch_summary.py`, shared with Android — frozen exe `--selftest` on the pristine dump passed (lab notebook, 2026-10-04).

## [S1] Problem

`hok-ace-android-en` holds a single directory, `tools/`, and nothing else. Getting an English
translation onto a phone therefore means running `tools/apply_device_patch.sh` by hand, and that
script points at a machine layout that no longer exists: an APK Editor Studio install, a
`work/patcher-pyz` runtime, a `vendor/` directory, and pre-pulled `hok ace mobile *.apk` files.
None of those are in the repository, so the script cannot run as committed.

The sibling project `hok-ace-mobile-en` solves the same problem for the same game
(`com.tencent.tmgp.osgame`) with a packaged Windows GUI: it pulls the APK and game data over USB,
builds the English packages, pushes them back and reinstalls. This change gives `hok-ace-android-en`
that same application surface, while keeping **its own** `tools/` pipeline as the translation engine.

## [S2] Design

The repository gains the reference project's layout: `app/` for the application, `resources/` for
consumed data, root build scripts, and documentation. Branding is identical to the reference, so the
app is the same product surface; only the translation pipeline behind it differs.

### Application layer (`app/`)

| File | Role |
|---|---|
| `hok_patcher.py` | customtkinter GUI on the shared design (`DESIGN.md`): one column with ① Language, ② Start (device, working folder, progress and results in place), the error card and the log |
| `patcher_core.py` | device workflow: adb, APK re-sign, data pull, translation, push, reinstall |
| `apk_tools.py` | APK entry rewrite and APK Signature Scheme v2 signing (no Java / build-tools) |
| `adb_driver.py` | downloads and launches the Universal ADB Driver installer (see below) |
| `build_exe.py` | PyInstaller one-file build |
| `make_icon.py` | regenerates `resources/icon.*` from the Android launcher artwork |

Branding is taken verbatim from the reference: window title and exe name
`HOK ACE Mobile English Patcher`, saved settings at
`%APPDATA%\HOKAceEnglishPatcher\settings.json`, default working folder
`HOK ACE Patcher Data` beside the executable, and the same `STEPS` stepper keys
(`device`, `apk`, `access`, `pull`, `translate`, `install`, `restore`).

`patcher_core` sets module search paths the same way the reference does: `tools/` is inserted for
source runs (the frozen exe gets it via PyInstaller `--paths`), and `resources/runtime/` is
**appended** so the project's own stdlib wins over the runtime's bundled copy.

### Universal ADB Driver installer (2026-11-26, unverified on a phone)

In **Android USB** mode, **Setup** offers **Install Universal ADB Driver** while no phone is
connected, for a phone Windows does not detect. The exe ships no driver: `app/adb_driver.py` downloads ClockworkMod's
`UniversalAdbDriverSetup.msi` from its GitHub release at click time, refuses anything over
20 MiB or off the SHA-256 pinned from Microsoft's WinGet manifest (version 1.0.4), and runs
`msiexec /i <msi> /norestart` interactively from a temporary folder. A click does nothing while a
run or another driver install is busy. The installer's exit code picks the status line:

| Exit code | Meaning | String key |
|---|---|---|
| `0` | installed | `usb_driver_installed` |
| `1641`, `3010` | installed, restart needed | `usb_driver_restart` |
| `1223`, `1602` | canceled by the user | `usb_driver_cancelled` |
| any other, or a download, size or checksum failure (`-1`) | failed; the log keeps the code or traceback | `usb_driver_failed` |

### Repatch from the pristine delta (2026-10-17)

From [language-switch](language-switch.md) (tickets 03 and 05). The delta
is `tools/pristine_delta.py`, shared with the Android patcher; `patcher_core` drives it.

- `<working folder>/pristine/` holds `delta.bin` and `staged-hashes.json` (every hash an install of
  this patcher wrote); sessions are pruned, this folder never is.
- After a verified install or removal, the opt-in native Windows workflow prunes older resolved
  session groups under the same ownership locks as the patch. It retains the current group, the
  newest group for each device target, and groups with unresolved journals or overlapping
  references. It invalidates each eligible cache before removing its files.
- `restore_pristine` runs right after the pull: it rebuilds the files the delta names in
  `sessions/<stamp>/game` in place (a full pull's `device-backup.tar` keeps the phone's bytes) and logs `rebuilt N
  files from the pristine delta`. It refuses with the clear-data message when a named file is at
  neither its staged nor its pristine bytes while some file still holds this patcher's translation,
  or when a file is at a recorded staged hash with no delta entry behind it. When no file holds this
  patcher's translation the delta is stale (the data was cleared, possibly onto a newer version) and
  the run goes on as a first install.
- A first install (no delta) is allowed only when `check_first_delta` finds the build read the layer
  as pristine (`pristine_delta.text_not_pristine`); otherwise it refuses before the push, naming the
  Android patcher as the one to use if it patched last.
- `bootstrap_delta` (no delta kept) makes one from a kept session whose staged files equal the
  phone's and whose backup reads as pristine, so a phone patched before deltas needs no clear.
  Sessions are pruned after it, so it sees the two kept before the current one.
- `push_translation` writes the new delta as `delta.pending.bin` before the first push and moves it
  over `delta.bin` after the last, since Windows has no rollback; the next run accepts each file at
  either delta's staged bytes. A file the previous delta named and this build no longer stages is
  pushed back at its pristine bytes, so no file keeps the old language.
- The LANGUAGE card says no clear is needed while the working folder keeps a delta.
- **Remove translation** (ticket 06; since [shared-design](shared-design.md) ticket 16 a secondary button in ① Language, shown only while the working folder keeps a delta, behind a plain confirmation):
  `Patcher(remove=True)` runs the same steps up to `restore_pristine`, skips the build and pushes the
  rebuilt pristine files through `push_translation`, which then deletes the delta (and the pending
  one), so the next patch run is a first install under both pristine signals. It refuses, before any
  write, an official-signature game, a phone this patcher has no record of, and the clear-data cases
  above; a phone already untranslated writes nothing. The final message says to keep using Scan to
  login and to reinstall from the store for the official app.
- Checks: `tools/research/check_pristine_delta.py` (with `--game` for the real round trip and
  switches) and `tools/research/check_windows_repatch.py`. Not run against a phone (ticket 08).

### Partial pull (2026-10-18)

`pull_game_data` writes `sessions/<stamp>/pull.json` once the session's layer equals the phone's
(`mode` `full` or `changed`). With such an earlier session, `pull_changed` has the phone `sha256sum` its
layer, copies every file the earlier session's `staged/` or layer holds at that SHA-256, pulls only the
rest in `tar` batches, and checks each pulled file against the phone's hash. The Windows worker
extracts and hashes each file as its bytes arrive over USB. A partial pull writes directly to the
new session. A full pull also copies the stream, including Watchdog and tar padding, into a
temporary backup and publishes it after the transfer succeeds. Hash output it cannot
parse, a failed transfer, or a pulled file at the wrong hash falls back to the full tar of `packages`
and `Watchdog`. Only that full tar becomes `device-backup.tar`, so a partial session never qualifies
for `bootstrap_delta`. A re-run on the same data pulls nothing. A data update pulls the files it
changed. Measured offline and on a phone in the lab notebook (2026-10-18, "Partial pull on the Windows
patcher"); checked by
`tools/research/check_windows_repatch.py`.

`push_translation` skips every file `pull.json` records the phone holding at the same SHA-256, and
clears `Watchdog/` only when it writes something. A re-run of the same language and catalog writes
nothing.

### Repatch after an in-game update (2026-10-18)

The delta carries an asset record (`pristine_delta.make(..., fingerprint=True)`, through
`tools/asset_fingerprints.py`): per staged package, each asset the install changed, with the SHA-256 of
its uncompressed bytes on both sides. When the rebuild leaves files unmatched, `restore_pristine` asks
`pristine_delta.accept_replaced`, package by package. A package the update changed is taken as the new
pristine, read as the update left it, only when none of its files is still at its staged bytes, its
index and shards are all present (or the whole package is gone), and none of the recorded assets is
still at its staged bytes. Any other package refuses the run with the clear-data message, as before.
A run that accepted a replaced file must then pass the text signal (`check_first_delta`), and its new
delta's pristine side is the update's bytes. A delta from before the asset record accepts no replaced
file. Checked offline on the real 1.6.0.1 packages by `tools/research/check_update_repatch.py` (lab
notebook, 2026-10-18, "Repatch after an in-game update, offline").

### Pipeline adaptation (`tools/`)

`tools/build_device_patch.py` currently exposes only an argparse `main()`. It gains a programmatic
entry point, becoming the single implementation that both `main()` and the app call:

```python
def build_patch(game: Path, catalog: Path, work: Path, output: Path,
                *, fit_only_mode: bool = False, log=print) -> dict:
```

- `main()` keeps its existing flags (`--runtime`, `--game`, `--catalog`, `--work`, `--output`,
  `--fit-only`) and now inserts the runtime path and then delegates to `build_patch`.
- `build_patch` imports `wxq_patch` from whatever runtime directory the caller placed on
  `sys.path`; it does not add paths itself. This keeps the function usable from the frozen exe,
  where the runtime ships inside the bundle.
- `log` is called with progress lines, allowing the GUI to stream them into its log pane.
- The return value is exactly the payload written to `output/device_patch_summary.json`:
  `{"counts": dict, "skipped_count": int, "fit_only": bool, "packages": [...]}` where each package
  carries `package_id`, `mode`, `source_package`, `fit_summary` and `stage_report`, and
  `stage_report` carries `status` and `replacement_count`.

Two robustness guards are folded into `build_patch` while writing it fresh, matching the sibling
project's current implementation:

1. Each staging loop runs `while any(directory.glob("*.assets"))` instead of `while True`, so a
   package whose every asset was dropped stops rather than calling `stage` again with nothing left
   to stage.
2. A `None` report — reached when nothing is left that fits in place, as on a re-run over an
   already-patched package — is logged and the package is skipped, so `packages` never carries a
   `None` `stage_report`. This is also what stops `report['status']` from being read on a `None`.

Consequence worth knowing: a full-mode package whose every asset is dropped is skipped outright
rather than retried in `fit-only` mode, so that narrow retry no longer happens.

`tools/qts_relocate.py` joins the shipping pipeline. Its `install_btree_slot_map()` monkey-patches
the runtime's `QtsPackage.build_slot_map` so it follows the shard's B-tree. Without it the stock
scanner can return a superseded copy of a relocated chunk, which makes a **second** run over an
already-patched install read the old Chinese data. `build_patch` calls it before scanning.
A shard whose B-tree will not read keeps the stock map, which is right on a pristine shard; since
2026-11-17 the run logs each such shard (`qts_relocate.BTREE_FALLBACKS`) instead of saying nothing.

The rest of the reference's newer pipeline — `device_extensions`, `pb_text`, `mobile_graphics`,
`extra_text`, `unity_text` — is deliberately **not** adopted. Coverage is exactly what android-en's
tools produce: text tables that fit, with the `full` → `fit-only` fallback. **Partly superseded:**
`device_extensions`' graphics half (`port_graphics`) and `mobile_graphics` were adopted later by the
`texture-translation` feature; `pb_text`, `extra_text` and `unity_text` still are not.

### Reverse-engineering tools (`tools/research/`)

`axml_add_provider.py`, `emulate_arm64_hash.py`, `extract_patcher.py`, `extract_pyz.py`,
`find_arm64_xrefs.py`, `hash_probe.py`, `probe_descriptor_hashes.py`, `replace_apk_entries.py`,
`apply_device_patch.sh` and `smali-probe/` are research artifacts on no runtime path. They move to
`tools/research/`. `check_graphics.py` joined them later, added by the `texture-translation` feature as
the offline check for the texture codec.

`axml_add_provider.py` imports helpers from `axml_set_debuggable`, which stays in `tools/` because
the app needs it. Running it as a script would put `tools/research/` — not `tools/` — on
`sys.path`, breaking that import, so the module gains one line inserting its parent directory:

```python
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
```

### Resources (`resources/`)

Copied verbatim from `hok-ace-mobile-en`: `adb/`, `catalog/`, `key/`, `runtime/`. These are
consumed, never regenerated here. `icon.ico` and `icon.png` are the Android patcher's launcher
artwork (`android/app/src/main/res/drawable-nodpi/ic_launcher_artwork.png`) on a transparent
square, written by `app/make_icon.py`; re-run it when that artwork changes. `catalog/` and `runtime/` must stay in
lockstep; the catalog is compatible because `build_mobile_patch.py` and `axml_set_debuggable.py` are
byte-identical between the two repositories.

`runtime/` is Python 3.12 bytecode and loads on no other version, so the project requires 3.12.

### Coverage difference from the reference

Still not adopted: `extra_text`, `unity_text` and `pb_text`, so extra text tables outside the staged
packages are not translated.

Textures and the image count were adopted afterwards. The `texture-translation` feature added
`tools/device_extensions.py` and `tools/mobile_graphics.py`, gave the pipeline a `graphics` package
mode, and returned `patcher_core.count_translated` to `(text tables, textures)` so the GUI and its
completion message report both. See `docs/features/texture-translation.md`. The five statements
above that this invalidates are marked in place.

Resource tokens were adopted afterwards by the `resource-token-expansion` feature:
`tools/resource_tokens.py` expands `{Energy}`/`{LordExp}`/`{LordHp}` in the staged replacements after
translation, so card text no longer renders hybrid. Three statements above therefore no longer
describe the repository: `tools/` also holds `resource_tokens.py` (so the original listing of `tools/` —
`axml_set_debuggable.py`, `build_device_patch.py`, `build_mobile_patch.py`, `qts_relocate.py` plus
`research/` — is short by one file), the `[S3]` entry below is superseded, and the reference's `RESOURCE_TOKEN_FIX.md`
is now attached rather than deferred.

The app's own name is now written from the manifest as well: `tools/axml_label.py` names the app
(`<application android:label>` and every component sharing that reference), so that original
listing of `tools/` is short by two files. `README.md` describes what that edit does and `AGENTS.md` what it
is allowed to cost a run; the device cycle that would confirm the name on a launcher has not been run
yet, so nothing here claims it.

### Verification boundary

There is no test suite, and no Android device or dumped game directory is available in this
environment, so the end-to-end device flow cannot be exercised. Verification is limited to what is
mechanically checkable: every Python file compiles under 3.12; the bundled runtime imports under
3.12 and `install_btree_slot_map()` attaches to it; `build_patch` is importable and resolves its
helpers; and the `apk_tools` signing round-trip is exercised on a synthetic APK. The `--selftest`
path needs a dumped game directory and is therefore reported as unverified rather than claimed.

## [S3] Out of Scope

- Adopting the reference's `device_extensions`, `pb_text`, `mobile_graphics`, `extra_text` or
  `unity_text` modules, or matching the reference's translation coverage. (`resource_tokens` is the one
  exception: adopted later by the `resource-token-expansion` feature. `device_extensions`' graphics
  half and `mobile_graphics` are a second: **superseded** for those two by the `texture-translation`
  feature; `pb_text`, `extra_text` and `unity_text` remain out of scope.)
- Attaching the reference's `RESOURCE_TOKEN_FIX.md` work, which documents that unadopted change.
  **Superseded** — attached by the later `resource-token-expansion` feature.
- Regenerating `resources/catalog/` or `resources/runtime/`; both are consumed as-is.
- Solving the missing `py -3.12` interpreter on this machine, or producing a `.venv` / built exe as
  part of this change.
- Deleting the reverse-engineering tools; they are relocated, not removed.
- Changing the game package (`com.tencent.tmgp.osgame`) or adding split-APK support.


## Windows APK identity and first-setup recovery (implementation; verification pending)

The Windows patcher now keeps source, normal and access APKs in a run-owned
`sessions/<UUID>/` directory. A strict `apk-journal.json` binds them to the durable
run, phone serial and owner profile. Preparation copies and hashes actual installed
bytes; size, timestamp and a loose cached APK grant no reuse or recovery authority.
Normal APK preparation still changes only the manifest and signature; launcher-name
failure remains non-fatal. A debuggable source is refused until its saved normal APK
is restored. No signing key changes.

| Boundary | Required proof |
|---|---|
| Install | Persist role and exact expected APK identity before dispatch. Pull the installed single APK, check stable remote path/SHA-256 across the pull, and read package/version/signer/debug state from those bytes. An installer reply alone cannot complete the operation. |
| Lost reply | Audit the installed bytes before another dispatch; a matching result acknowledges the existing attempt without resetting its budget. |
| Final normal restoration | A mismatch, unreadable identity or install failure raises a keyed blocking error and retains the recovery APK. The patch operation cannot return success with the access APK left installed. |
| First setup | Pin and verify an independently installable normal APK before approval. Record exact source/normal content, consequence digest, approval UUID/time and consumed uninstall scope. Persist uninstall intent before dispatch. Never repeat that uninstall during recovery. |
| Setup recovery | Before fresh-run 8 GiB or installed-game checks, claim the saved run and reconcile its journal. Missing game plus uninstall/install intent installs only the saved normal APK. A matching normal APK is acknowledged; the original needs fresh consent; unrelated bytes refuse. Recovery budgets one observed APK copy plus 64 MiB on the host, while installer errors remain blocking. |
| Download readiness | Normal installation leaves setup waiting for all in-game downloads and game closure. No translation is written by setup recovery. The explicit readiness boundary verifies the normal APK again and force-stops the game before translation preparation continues. |

Unresolved records pin all their material. General automatic patch routing, verified
file transactions, terminal receipts and Stop/Close orchestration are separate work
in tickets 05–07; these APK changes do not claim those guarantees. Offline signed-APK
fixtures and strict fake-device probes are authored, with execution deferred to the
second verification pass. No live first-setup cycle has been performed for this change.


## Windows control lifecycle (Pass 1; verification pending)

The existing light Windows screen now offers Stop safely during work and projects
saved-work, waiting, operation detail and honest indeterminate progress in its Start
card. Stop persistence and Close are separate controls: Stop revokes continuation;
Close preserves it and waits responsively for feasible safety cleanup. Pending dialogs
are cancelled rather than treated as consent or Downloads finished. Workers are
non-daemon, children are bounded, and closing never stops the shared ADB server.

Startup only dispatches a discovered saved authorization; target/language/action/work
choices stay locked while unfinished work exists. Core verified completion is the only
added/removed-result authority. `check_windows_controls.py` authors private headless
and synthetic coordinator probes; they are unrun under the two-pass instruction.
Ticket 13 (pass 1, unverified) shares the state copy with Android: the running heading names
the state (*Stopping safely*, *Restoring your game*, *Waiting for you*, *Continuing saved work*,
*Working*), and saved work puts the card under *Recovery needs attention* with Start turned
into its recovery action (`recovery_action`: *Check saved work*, *Finish stopping safely*,
*Restore the game app*, *Continue saved work*, or *Try installation again* after the phone blocked an install). That button calls `recover`, which starts
`Patcher(recovery_only=True)`: core resumes only the saved record, re-read under its owner and
device locks, and returns `NOTHING_TO_RECOVER` before any preparation, ADB or game write when none
remains, so a recovery click never starts a fresh patch; a cancelled run no longer
shows Open game; the language choices show `choices_locked`. Its EN/ID/scaling review and
Windows source/frozen/device interruption verification remain required.
