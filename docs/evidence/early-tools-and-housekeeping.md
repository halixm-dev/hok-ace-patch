# Early tooling and housekeeping

Historical lab evidence. Dates and identifiers describe the recorded run. See the [lab index](../lab-notebook.md) for scope and other dates.

## 10. Offline tooling

All of this runs with no phone and, except where noted, no game dump.

- `tools/research/check_graphics.py` is the texture codec's own offline check: section `[8]` prints a
  per-entry table (absent/skipped by default, `--table` for all), `[9]` exercises `splice_label` on a
  synthetic revision. With `--game` it takes ~90 s. It still prints `absent: 75`, deliberately worded to say
  the dump is the override layer only.
- `tools/research/render_texture.py` renders a catalog payload or a device ASTC texture to PNG. Building
  contact sheets from it is how the 1994-vs-299 split in §6 was established — far cheaper than reasoning about
  previews.
- `tools/research/browse_assets.py` (2026-09-30) indexes every asset and renders textures into contact sheets
  captioned with the **full 16-character asset id**. `--manifest` writes a CSV inventory of the whole build;
  `--all --render` draws it. **Geometry is never stored in a package**, which is what the tool exists to make
  explicit.
- `tools/research/ribbon_id_hunt.py` is the record of the wide-ribbon id hunt (§6);
  `tools/research/prime_probe.py` is the two-layer census (§4).

The full-build render reconciles the mobile build's **83,131 assets** exactly: **56,707 are not textures** (a
few hundred bytes of config each; their size admits no geometry at any ASTC footprint), **25,053 render** onto
522 contact sheets in `dist/HOK ACE Patcher Data/graphics-diagnosis/browse/all/`, **1,369 will not
decompress** (Oodle raises "Could not decompress requested amount"), and **2 crash the ASTC decoder outright**
with an access violation (`0xC0000005`, process exit `-1073741819`) that no Python `try`/`except` can catch:
`B42899B3179ABE81` (pkg 19, 1024 B) and `EDA4FB6CC02B76BE`.

Both decode perfectly in isolation, so the fault needs the accumulated state of a longer run, and it hits at
the same point every time. `browse_assets.py --trace` logs each id to stderr immediately *before* decoding it,
so the last line names the offender; `--skip <id>` with `--resume` carries the run past it. **Do not try to
fix this by reordering the work or catching exceptions — it is a native fault in the codec.** The full
inventory with ids is `…/browse/all_assets.csv` (83,131 rows).

Two engineering facts, each of which cost a wasted run to find: **never rebuild a package's slot map per
asset** (`QtsPackage.build_slot_map()` on a package like `20` parses 29,670 entries; once per texture made the
render cost 2.2 s per asset — 23 sheets in 40 minutes — instead of 4.5 ms; cache it per package), and **never
collect rendered images and write the sheets at the end** (26,424 decoded textures is hundreds of GB of RGBA
buffers, so the first attempt thrashed and produced *nothing at all* after an hour — flush each page as it
fills, downscale on arrival, and write a sidecar of the ids on each sheet so an interrupted build can be
resumed rather than restarted).

## 11. Operating discipline

The procedures this section used to hold are now runbooks:
[`docs/runbooks/device-cycle.md`](../runbooks/device-cycle.md) (order of operations, reading and writing the
override layer, one change per cycle) and [`docs/runbooks/read-a-crash.md`](../runbooks/read-a-crash.md) (the
controls, bisecting, comparing builds). What was measured behind them:

- `pull_game_data` only asserts that `files/QtsVFSCache/packages/1/1.info` contains `"version"`: there is no
  completeness check for the in-game download, and patching an incomplete set is what poisoned the game
  (§2 Cause A, 2.12 GB against a complete 2.86 GB).
- `run-as com.tencent.tmgp.osgame` works only while the access APK is installed.
- A patcher session keeps both sides of the patch: `<work>/sessions/<ts>/game/WXQ_Data/Package/builtin/<id>/`
  is the pre-patch device dump (the rollback source), `staged/<id>/` the patched output.
- The two controls (unpatched + same APK, patched + clean APK) took ~2 minutes each and neither was run
  first, which cost two hours.
- Both the project memory and a subagent's report had been measured against the override layer only.
- Bisecting upward took four cycles that each grew the recovered set; bisecting down from the full build
  would have produced three "still broken" reports and been wrong about the first three assets.
- Reverting textures (three minutes) eliminated half the hypothesis space outright; more analysis of the
  suspect did not.
- `Start-Process -ArgumentList` with an array silently splits a path containing spaces, so a windowed
  PyInstaller exe falls through to its GUI branch and waits on a window forever; and `&` does not wait for a
  GUI-subsystem exe, so `$LASTEXITCODE` is empty. One pre-quoted argument string with `-Wait` works.

**Open and unconfirmed.** Whether the Card Info view follows the 26 newly-applied wide panels **is for the
device to show** — do not claim it. "Chessplayer" overlapping "Combat Power" in the header is a **text-length**
problem in the mobile layout, not a missing string. The Card-menu faction tab was listed as unresolved via
prefab rewrites (`stack corruption detected`) while the user reported it working — likely through the
prime-only table route the method guide suggested (that guide is since folded into `prime-rebuild.md`);
**confirm which mechanism before copying it**. Mail, quiz and notices were only ever tested together (§5), so
separating them costs one device cycle each.

## 12. Machine and housekeeping facts

- The exe calls `adb kill-server` on exit, which also tears down any other adb client's server on 5037 — expect
  "daemon not running; starting now" on the next command.
- `prune_old_sessions` keeps only the last two sessions, so a rollback dump older than two runs is deleted.
- The patcher's ~8 GB working data goes to the user-chosen folder (default `HOK ACE Patcher Data` beside the
  exe), never into this repo. On this machine: `dist\HOK ACE Patcher Data`.
- The staged driver used for the device cycles is `%TEMP%\hok_run.py`, one stage per command
  (`fixapk|normal|access|pull|patch|restore|launch|unpatch`) — one step per command is what stopped it
  hanging. `%TEMP%\hok-patcher-backup.exe` is the user's pre-change exe.
- `D:\hok-verify-prime-rebuild\pristine-213152` is the only pristine 1.4.0.1 dump and must be kept;
  `dist\HOK ACE Patcher Data\sessions\20260930-203818` is 6.5 GB and disposable.
- Cleanup of 2026-10-01: `D:\` held ~40 GB of `hok-*` / `rv-*` scratch; 38.97 GB was deleted and the keepers
  (414 MB) moved to the repo's gitignored `artifacts\`. Two junctions under `hok-verify-textdrop*` had to be
  unlinked before any recursive delete — **`rmdir /s` must never meet a reparse point.** `hok-base-ab` (an
  older, `.git`-less repo copy) was verified fully recoverable from history (5 differing tools at `e21ed33`,
  `9947ed1`, `c0581cb`, `c3f23b3`) before deletion.

### Local artifact retention (2026-10-03)

Cleanup on 2026-10-03 removed **18.1 GiB** of obsolete outputs. `artifacts/` remains gitignored;
game dumps, APKs and generated patch packages are local inputs and evidence, not release source.

Retained:

| Material | Location | Purpose |
|---|---|---|
| Fresh 1.4.0.2 snapshot and its verified hashes | `dist/HOK ACE Patcher Data/pristine/20261003-173730/` | Known working Chinese control; future checksum research |
| Current normal/access APKs and updated patcher executable | `dist/` and `dist/HOK ACE Patcher Data/` | Supported installation and restore path |
| Full fixed patch, repair/rerun checks and native chunk-key donor | `dist/HOK ACE Patcher Data/grid-regression/` | Reproduce and verify the Talent Card fix |
| Screenshots, device push hashes, logs and small measurement reports | `artifacts/shots/`, `artifacts/device-cycle-t10/`, other cycle evidence directories | Preserve successful and failed device verdicts |
| Device push/capture tools and research probes | `artifacts/device-cycle-t9/`, `artifacts/device-cycle-t10/`, `artifacts/device-run/` | Reusable diagnostics; no imports from shipping code |
| Older source dumps and original APK | `artifacts/game-dump*`, `artifacts/tencent-pristine-1.1.1.apk` | Historical comparisons; never treat a patched dump as pristine |
| Small package-1 comparison specimens and key-probe inputs | `artifacts/cycles/base2/out/1`, `artifacts/cycles/3914DBBFECD1E54D/`, `artifacts/device-run/empty-rebuild/out/1`, `artifacts/device-cycle-t9/shipped-stage/` | Preserve the inputs needed by retained measurements |

Removed repeated prime extractions, replacement scans, superseded full rebuilds, obsolete 1.4.0.1
candidate patch outputs, duplicate selftest outputs, failed build logs, an unused PC installer, the
old full-cycle diagnostic backup archive, and scratch commit/diff text. Small reports and screenshots
were retained. The verified deletion inventory is `artifacts/cleanup-plan.json`.

Older spec commands remain historical verification records. Their removed outputs must be rebuilt
before reuse. In particular, an extra-text candidate needs a fresh build staged from the phone's own
game-data version; the old candidate packages are neither retained as complete patches nor ready to
push. This cleanup does not change candidate verdicts or the four-asset allowlist.

Before deleting more, retain a reproducible source, the current restore APK, and the evidence behind
device-gated decisions. Resolve every deletion target inside the intended artifact root and use native
PowerShell file operations. Never delete the generated runtime/catalog resources or signing key.

## 13. Superseded claims

Claims that were believed, acted on, and turned out wrong — kept because the middle column is the real lesson.

| superseded claim | why it was wrong | corrected to |
|---|---|---|
| 75 of the catalog's textures are absent from the mobile build | censused the **override layer only** | 73 more are inside the APK; only 3 exist in neither (§6) |
| the other factions' wide 568x304 panels are not in the build under any id; the gap is unfixable from this repo | same — override layer only | 26 of 27 are in the APK's prime layer under the catalog's own ids (§6) |
| Card Info renders the `592x816` portrait frame | inferred from layout; the views look alike | the wide `568x304` family, settled by ids and elimination (§6) |
| the Chessplayer screen shows Chinese because the drop loop drops its tables (`b5cd724`) | that screen draws from the **prime** layer, which the in-place path never writes | the prime-layer gap; the drop loop is a separate real loss (§4, §7) |
| the `extra_text` pass is blanket-unsafe | swept every asset at once | content-specific; four assets ship (§5) |
| the four `SAFE_ASSETS` are safe | each was cleared against the **replay crash only**; nobody opened the Announcement screen or watched a match end | all four withdrawn 2026-10-05: rule pages hide the news header, the other three end every match in the QTS-failure popup (2026-10-05 section) |
| `197CC5…`, `884E0B…`, `89C771…` cannot be applied by any code change | searched by the catalog's hash only | the cards exist under other hashes; their bands match at 0.01-0.02 (2026-10-05 section) |
| these four assets are exonerated | "not changed in the staged package" was read as "disabled" — an enabled asset that rewrites nothing looks identical to a disabled one | only a single-variable pair, both sides staged, supports a causal claim (§5) |
| the `nodisplay` build had every `extra_text` asset disabled | it kept BOT and still enabled `A1987F488164E53A` | measured with `hok_classify.py`, not inferred (§5) |
| reverting the packages exonerates the rebuild | sound reasoning, **wrong variable** — reverting `.db` files cannot help while the installed APK is a debug build | the debuggable APK was the cause (§2) |
| incomplete data explains the startup crash | one **sufficient** cause, not the only one | a debuggable APK alone reproduces it on pristine data (§2) |
| `pkgHash` can serve as a content-integrity check | not content-derived — identical before and after a 68 MB shard revert | it cannot (§1) |
| launching with the network off isolates the patch | it also makes TPGA anti-cheat quit early, which looks like a crash | a poor diagnostic (§1) |
| `GCloud blModified = [1]` / `GetAllSubpatchInfo ArraySize:[552]` are crash signatures | both appear on the unpatched control too | updater noise; the debug-build signature is *only prime mounts, no override mount* (§2) |
| the DLL rebuild is content-identical: 3470 identical, 0 differ | the sweep covered under half of Tencent's 4866 entries | 3470 override-exact **and** 1392 prime-exact; the real difference is the index entry shape (§8) |
