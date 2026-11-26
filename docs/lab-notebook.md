# Lab notebook — HOK ACE Language Patcher

This notebook is the single source for this repo's raw measurements and device verdicts: what went on a
phone, what the phone did, and which claim was withdrawn and why, including the attempts that failed.
Other docs cite its entries by date (for example "lab notebook, 2026-10-05") instead of copying the
numbers. A feature record carries the reasoning and this file carries the evidence; `AGENTS.md` carries
the rules that always apply, and this file is the record behind them, so **where the two disagree,
`AGENTS.md` wins**. Topic sections come first, dated entries after.

Distilled 2026-10-03 from this project's MiMoCode memory (`projects/be3989bb-…`, 719 lines, last written
2026-10-01), reordered by subject. Dates in parentheses are when the measurement was made. Device of record
throughout: **`f15a72e` / Xiaomi M2007J3SG, Android 12 / MIUI 14**; game data **1.4.0.1** unless stated.

| § | | § | |
|---|---|---|---|
| 1 | Reading a crash | 8 | Why package 21 is not rebuilt |
| 2 | Startup SIGBUS/SIGSEGV: two sufficient causes | 9 | The prime rebuild and the append path |
| 3 | The debuggable APK that stays installed | 10 | Offline tooling |
| 4 | The two data layers | 11 | Operating discipline |
| 5 | The `extra_text` allowlist | 12 | Machine and housekeeping facts |
| 6 | Texture coverage | 13 | Superseded claims |
| 7 | Text staging: the drop loop and relocation | | |

## 1. Reading a crash

The triage steps are the runbook [`docs/runbooks/read-a-crash.md`](runbooks/read-a-crash.md). What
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

## 4. The two data layers

The game reads override first and falls back to prime:

| layer | where | contents |
|---|---|---|
| prime (baked into the APK) | `assets/bin/Data/Package/builtin/<id>/` | every asset as the APK was built |
| override (downloaded) | `files/QtsVFSCache/packages/<id>/` | only the assets that changed since that build |

`pull_game_data` (`app/patcher_core.py`) pulls `files/QtsVFSCache/packages` + `Watchdog` and nothing else,
and the stager writes only into that layer. **A prime-only asset can never be translated by the in-place
path alone** — that is the real reason the Chessplayer screen showed Chinese names, not the drop loop (§7).

Measured on this machine on 1.4.0.1 (`tools/research/prime_probe.py`; dump
`dist/HOK ACE Patcher Data/sessions/20260930-102304/game`, APK `dist/HOK ACE Patcher Data/installed.apk` —
182 prime package dirs, 364 entries):

| package | prime | override | shared | prime-only |
|---|---|---|---|---|
| `1` | 2873 assets / 141.6 MB | 401 / 98.7 MB (403 later) | 379 (381) | 2494 (2492) |
| `1050016095` | 608 | 2 | 2 | 606 |

Override-only on package `1`: 22 assets. The prime shard carries the chessplayer names in bulk (瑶妹 ×62,
白歌 ×41, 姜导 ×61, 常小娥 ×14 …), which is why every name had English records in the *staged override*
tables and the screen still showed Chinese. Of package `1`'s 2492 prime-only assets, **408 are catalog tables
and 298 translate (51095 records)** — 0 refused, 110 already English. Of `1050016095`'s 606, **71 are catalog
textures** (plus 1 shared).

**Before calling any asset unreachable, count the APK's `assets/bin/Data/Package/builtin/` too.** An earlier
count of 75 missing textures was measured against the downloaded dump alone; `tools/research/prime_probe.py`
is the census that covers both layers.

## 5. The `extra_text` allowlist

Four UI failures reported on device after login (2026-09-30): (1) no game button after pressing start,
(2) encyclopedia blank, (3) chessplayer skill-description button gone, (4) forced close while spectating.

They were **not** the updater (`total_need_download_size = 0 KB`), **not** the textures (every texture package
reverted to pristine left all four), **not** the catalog tables (disabling every `extra_text` asset fixed 1–3
while 388 tables stayed English), and **not** corruption (§2). A translated string is being used as data. The
culprit pass is **`extra_text`/`pb_text`**, which rewrites CJK strings inside the 14 non-table config bins.

### Symptoms 1–3: the display assets

Bisected with per-symptom reports, which is what made it tractable. Groups 1+2 and 3+4 are independent, so
one build can halve both.

| verdict | assets |
|---|---|
| **causes 3** (skill button) | the four `# chessplayer skills`: `10271B050169A7B7`, `0FDA07B7C51E4AC5`, `DEE91C1DE999F3AF`, `D9A68213BB843F61` |
| **causes 1+2** (game button, encyclopedia) | mail `5B7E509D10BD722F`, quiz `A3B34BE9879BE25B`, notices `721918D44EDAB146` |
| **safe to keep** | display-text table `A1987F488164E53A` (holds `棋手技能`/`免控`/`无敌`/`能量`), compliments `1C8F7FFF7BDEF14D`, rule pages `B5D856BFDF22400D`, bot names `2D1113B0AD51A562`, the two package-4 assets |

Why the pass is risky at all — a record of a chessplayer-skill asset: `{.2 id, .4 skill id, .6 name ('空' for
a slot with no skill), .7 '空技能', .16 '$/LordSkill_Empty.gl', .21 '领主技能世界观短句' (identical in every
record), .23 '空技能', .29 'ArtHub/Icon/Lord/JiNeng/…'}`. **`pb_text.rewrite` has no field awareness** — it
rewrites every CJK string field it finds — so a shared grouping value like `.21`, or a name the client
matches on, gets replaced along with the labels.

### Symptom 4: the replay crash

Force-close while spectating a **tournament replay**, reproducible every time. Native `SIGSEGV`: `reason=2
(SIGNALED)`, `status=11`, `pss` 1.2–1.3 GB, 2–3½ minutes after launch; each crash lands ~30 s after a
`Cache/Replay/…lock` appears.

Per-cycle reports recovered from the transcript, with the `extra_text` set each build actually rewrote
(measured with `hok_classify.py`, not inferred):

| build | package 1 `extra_text` assets actually rewritten | report |
|---|---|---|
| `nodisplay` (22:51) | `2D1113B0AD51A562` (BOT only) | none recovered |
| `grp5` (23:25) | 4 × skill assets + `A1987F488164E53A` + BOT | **1,2 fixed; 3,4 present** |
| `mix1` (23:38) | 4 × skills + mail + quiz + notices + BOT | **all four present** |
| `safe1` (23:54) | `A1987F488164E53A`, `1C8F7FFF7BDEF14D`, `5214339F97C419ED`, `B5D856BFDF22400D`, BOT | **1,2,3 fixed; 4 present** |

Settled by a **single-variable pair** on device — package 1 pushed from two builds differing only in that
pass, textures and package 4 identical:

| package 1 content | replay |
|---|---|
| 388 tables (90 override + 298 prime-only), no `extra_text` | **works** |
| identical plus the four then-thought-safe `extra_text` assets | **SIGSEGV** |

So the prime rebuild (298 prime-only tables, chessplayer names included, plus the rebuilt container) is *not*
the cause, and neither are the textures. The user's own history agrees: the older patched install had no
`extra_text` pass at all and replays worked there.

Then one asset per cycle, each starting from the last known good (`hok_run.py probe <staged-root>` pushes
package 1 from an arbitrary build with textures and package 4 fixed, so package 1 is the only variable):

| added to the working build | replay |
|---|---|
| `1C8F7FFF7BDEF14D` post-match compliments (13 strings) | works |
| + `A1987F488164E53A` display-text table (474 replacements) | works |
| + `5214339F97C419ED` **task names** | **SIGSEGV** |
| + `B5D856BFDF22400D` rule pages and `2D1113B0AD51A562` pinyin nicknames | works |

**The pass is content-specific, not blanket-unsafe.** Shipping `SAFE_ASSETS` is `{BOT_NAME_ASSETS =
2D1113B0AD51A562} | {A1987F488164E53A, 1C8F7FFF7BDEF14D, B5D856BFDF22400D}` — nicknames, display-text table,
compliments, rule pages. Excluded, each with the screen that condemns it: task names (the replay), the four
chessplayer-skill assets (the skill button), mail/quiz/notices (start button, encyclopedia), both package-4
assets.

### The separate real defect: `write_assets` does not verify its own write

`device_extensions.write_assets` does no read-back check, and package 4's two rewritten assets do **not** read
back in the built output — the index is updated to the new raw size (4,398 / 77,794) while the shard still
yields the original payload (3,748 / 66,175). The same code against a copy of the pristine package works and
persists, so it needs the copy the compiled stager made first. It was not the cause of the four symptoms
(package 4 pristine still showed all four), but it leaves an index and shard that disagree — which is why
package 4 ships pristine and the defect is latent rather than live.

### Method

- For a rebuilt package the pass runs **inline** from `package_rebuild.make_transform`, so an empty
  `build/safe-replacements/` does **not** mean it did nothing. Diff the staged package against the pristine
  one and classify each changed asset as catalog table / catalog texture / `SAFE_ASSETS` / other.
- **"The staged package did not change this asset" does not mean "the asset was disabled."** An enabled asset
  that rewrites nothing looks identical to a disabled one — exactly what `A1987F488164E53A` did in the
  `nodisplay` build, and how four assets got exonerated while being present in every crash. **Only a
  single-variable pair, both sides staged and compared, supports a causal claim.**
- Compare **asset by asset, not file by file**: the rebuilt container is re-laid out on every build, so
  `1.db`/`1_0.db` hashes differ between builds carrying identical content. Across 703 entries: 0 metadata
  differences, 701 byte-identical. The two that differed are the **builder's own bookkeeping** —
  `(qts-exportsetting-node-index).data` / `(qts-remaindir-node-index).data`, holding the **absolute output
  path** (`…\shipped` vs `…\probe-final`). Tencent's builder embeds the build directory in the package:
  inert (every build handed to the user contains it, including the working ones) but it means two rebuilds
  are never byte-identical unless they share an output path.
- Two structural checks came back clean and are not worth repeating: every entry of every built package reads
  back in a **fresh** process (`entries == slots`, no unreadable, no empty) for pristine, noextras, nobot and
  safe1 alike — so the crash is not an index/shard disagreement — and the four rewritten assets carry the
  same entry shape as the translated tables.
- Two loose ends, not to be re-opened: the four assets `classify` reports as "added other"
  (`5B905F540C9F7046`, `92D3EE5696C9D644`, `AF1FB540A2B8CB52`, `1D13F7315D89BAC3`) are override-index
  entries with no override data — `rebuild_package` reads their bytes from prime and carries them verbatim,
  and `classify` calls any index entry missing from the *slot map* "added" rather than "changed". And
  `2D1113B0AD51A562` being "always kept" by the bisect builder is why BOT stayed in the intersection.
- **A comment saying "verified on device" is only as good as the screens it was verified on.** This pass was
  labelled verified while its own comments already recorded breaking the Card menu and the login screen the
  same way; the note checked as far as "loading reaches Click to Enter Game, the Card menu renders", and the
  four screens the user cared about were never in the sample.
- **Ask for symptoms one at a time.** "All four still broken" cost several extra cycles; the report that split
  #1/#2 from #3/#4 is what ended the search. Symptom names mislead too: four chessplayer-sounding symptoms
  were two unrelated asset groups.

Mail, quiz and notices were only ever tested together, so separating them costs one device cycle each.

## 6. Texture coverage

The catalog holds **398 texture edits**. **323 are present in the override layer and 75 absent**; the APK's
prime layer adds **73** more (72 in prime `1050016095`, 1 in prime `21`), and `C9E29F61B9E73713` is in both.
Union = **395**, so only **three** exist in neither layer — `197CC5393D16E3CB`, `884E0B4581F47CF7`,
`89C771ECFCDC7FBE`, all 404x564 BC7 `.blocks`. The one present-but-not-applied-historically is
`7B4CC5DF48336D2D` (Central Plains' fourth wide panel) in prime package `21`; it reaches the phone by append
(§9). **State the texture count as *applied*, never as *covered*.**

Only 5 packages carry catalog hashes: `1` (text), `15` (299 card textures), `19` (22 UI), `20` (1),
`1050016095` (1).

Census of every package index in a full 2.86 GB dump (277 readable of 278 dirs):

| family | geometry | catalog | on device (override layer) | role |
|---|---|---|---|---|
| grid card art | 404x564 `.blocks` | 302 | 299 | the card, faction ribbon baked in — why the **grid** is English |
| card-info portrait | 592x816 `.assets` | 15 | **1** | the tall card with the "Hero" band |
| card-info landscape | 568x304 `.assets` | 27 | **1** | the wide panel |
| ribbon strip | 568x70 `.assets` | 6 | **0** | the ribbon band on its own, one per faction |
| tab banner | 420x44 `.assets` | 7 | **0** | the ribbon band, tab-sized |
| panels | 384x532 / 568x792 / 582x804 | 20 | **0** | small / tall / wide card panels |

The two downloaded-layer survivors are exactly `BCCC8C957621FA27` (Sunset 568x304, pkg `20`) and
`C9E29F61B9E73713` (Three Kingdoms 592x816 catalog, **592x824** on device, pkg `1050016095`) — precisely why
the user saw English on the **Sunset** card only.

### The Card Info ribbon is the wide 568x304 family, proven by elimination (2026-09-30)

Layout reasoning misleads here: the two views look alike and only the asset ids settle it. An earlier claim
that Card Info renders the `592x816` portrait frame was inferred from layout and is **wrong**.

1. `F72420296646DC5B` is **Fang's card** — a `404x564` hero card, in the catalog (label Central Plains, 11
   `patch_ranges` covering exactly its `label_box`), present in the dump. `render_texture.py`'s before/after
   of that texture is pixel-identical to the user's screenshot in the BEFORE state, artwork and `河洛` ribbon
   both.
2. `english_raw` on it produces **`Central Plains`** in the ribbon, and the *staged* package 15 the patcher
   pushed carries that patched chunk (sha `4574250141e21b67` vs the dump's `c300156c78d09412`) — the pipeline
   is not at fault.
3. The user's screenshot of the **same card's Card Info view still shows `河洛`**.

So Card Info does not draw the card's own texture. Combined with Sunset's Card Info ribbon being **English**
while the device carries no Sunset `592x816`, `384x532`, `568x70` or `420x44` at all, the only
present-and-patched asset left holding a `Sunset` ribbon is `BCCC8C957621FA27` (pkg `20`) — the wide `568x304`
family. The 39 Sunset `404x564` cards are ruled out by Fang's card being patched yet still Chinese in that
view.

`C9E29F61B9E73713` belongs to some **other** surface: translating it is still correct, but it does not fix the
Card Info view and must not be described as doing so.

### The wide-panel id hunt: method, and why a best-match test alone is not enough

Reproducible offline with `tools/research/ribbon_id_hunt.py --game <dump>`.

- The family is 27 catalog entries at 568x304, all `label_box [168, 244, 400, 296]`, all a 172672-byte BC7
  `.assets` payload, and **25 distinct payloads** — four art variants per faction, three for Mecha. Not a set
  of duplicates, so "absent" is a real absence.
- Census over all 174 non-empty package directories (278 dirs; 103 hold only a stub `.db`/`.info`) finds
  **55** assets whose uncompressed size admits a 568x304 texture at any of the six ASTC footprints, or at any
  height inside the 16 px `align_rows` can absorb. Nothing sits at `172672` B or `111264` B, so the 4x4 and
  5x5 exact geometries are absent outright.
- **The metric is calibrated against the one pair known to be genuine.** Re-encoding a catalog payload as
  device ASTC at each footprint and scoring it against its own entry gives the floor a real sibling must
  reach: **0.05 at 4x4, 0.76 at 5x5, 1.02 at 6x6, 1.59 at 8x8, 2.04 at 10x10, 2.45 at 12x12**. A *different*
  family entry scores **~14.3** against the same art, so the family discriminates by an order of magnitude.
  Any threshold test that does not know this floor is guessing.
- Of the 55 candidates exactly one behaves like a member: `BCCC8C957621FA27` (pkg `20`, 43168 B, 568x304@8x8)
  scores **1.09**, inside the floor; the next-closest entry scores 4.30 and is its own catalog payload. Every
  *other* family entry's best device-side match is 10.97 or worse, with the alignment pinned at the ±16 px
  search boundary — a boundary-pinned offset is what a failed match looks like. All 54 decodable candidates
  were rendered and looked at: exactly one is a Card Info panel; the rest are noise, gradients, `COMEBACK` /
  `三星连珠` / `双雄对决` event banners and buttons.
- Two entries, `607814F25B9BBDE0` (Riverlands) and `63918D8465BB8B16` (Central Plains), are returned as "best
  match" for dozens of unrelated textures because they carry the family's least distinctive art. **The margin
  *and* the measured floor are both required.**
- The sweep covers the whole usable search space: `splice_label` aligns the two decodes at the **catalog's
  width**, so a sibling at a different width could not be applied even if one existed, and a difference
  beyond the ±16 px `ALIGNMENT_SEARCH` is not findable by `align_rows` either.

**The negative was superseded the same day.** The hunt censused the *downloaded dump only*: **26 of the 27**
wide panels are in the APK's prime layer under the catalog's own ids (25 in prime `1050016095`,
`7B4CC5DF48336D2D` in prime `21`), and the Sunset panel the hunt found is the only one in the override
layer. The method, the metric and the `0.05..2.45` floor are all still valid — what was wrong is the search
space, not the search.

### What the catalog covers of the card-shaped textures (2026-09-30)

pkg `15` holds **3990** assets, **1994** at exactly `227856` B (`404x564` @ 4x4, one chunk each). The catalog
covers **299** of those; the other **1695** are **Talent / skill / effect cards** — contact sheets of both
sets in `dist/HOK ACE Patcher Data/graphics-diagnosis/sheet_*.png`. The catalogued 299 are hero cards whose
bottom band carries a **faction**; the uncatalogued ones carry a type word (`技能`) or a card name
(`钻石狂潮`). So "the catalog covers the card art" is false in general: it covers hero-card faction ribbons
only, and spot-checking a hero card is the only safe way to claim a view is covered.

### `label_box` is in display order, not payload order

The catalog's `label_box` is top-down like `previews/*.png`, while `mobile_graphics.decode_pc` returns the
payload buffer bottom-up. To index the buffer the rows must be mirrored: `height - box[3] .. height - box[1]`.
Cropping at the raw `label_box` rows returns a blank band; mirroring first returns the text. Getting this
wrong moves the label to the wrong end of the image.

### A device revision can re-cut the art by a block row

`C9E29F61B9E73713` is 592x816 in the catalog but **592x824** on the device — one extra 8px ASTC block row, so
`astc_layout` (which needs an exact width and height) refused it and the card stayed Chinese through several
patch runs. `mobile_graphics.splice_label` now handles this: align the two decodes with the label band
excluded, copy only the `label_box` pixels, re-encode only the touched blocks. Measured for that card:
alignment offset +2, 210 blocks changed in block rows 2..8, everything else identical. It refuses unless the
images genuinely align (`ALIGNMENT_MAX_MEAN` + a dip below the median offset), and returns its input
untouched once the label matches — **without that guard a re-run is not idempotent**, because re-encoding the
same region from a lossy decode perturbs the label's edge blocks.

A size-derived geometry is only pinned to a *block band*, so the exact device height is unknowable (7622
blocks at 8x8 is 74x103 blocks = 585..592 x 817..824 px). It does not matter: every height in the band shares
one block grid, hence one decode and one encode.

### The faction tab labels exist twice, and the two disagree

The faction names are in the catalog as **text** (`Project8CampCareerName111/115/116/117/_NoneCamp` in table
`DD5B5EDFBB69FEED`, e.g. `逐鹿 -> Zhulu Plateau`, `无阵营 -> Factionless`) and **is** translated and staged
into package 1 — and separately as **baked art** (the 420x44 tab banners and 568x70 strips). **All 13 banner
textures are absent from the device.**

The Card Info screenshot resolves which is which: `[Central Plains]` renders **English** inside a card's rules
text, so the text path does work for faction names, and the Chinese `河洛` sits in the ribbon of the same
card. The text records serve rules-text references; the ribbon and the tabs are the absent art, and driving
the tabs from the catalog would need the mobile build's banner ids, which the catalog does not carry. Of the 8
catalog tables carrying faction labels, only `DD5B5EDFBB69FEED` exists on the device; the other 7
(`6B020594DCDC6806`, `B87B3E23D0591FD1`, `6649BBDD0B5C956F`, `6F2B902FC9DD911D`, `9F4541C6A6177C14`,
`34EF6DE1C7140D93`, `86DCBFEE914DBB7C`) are absent from all 277 prime packages.

The Factionless faction has **no English name**, so its card bar reads the fallback `FACTION OF HERO 16` while
the tab reads `Factionless`. No alias table was added for any of this: it is a reviewed record, and there was
nothing verified to record.

## 7. Text staging: the drop loop and relocation

An **override-layer** loss, independent of the prime-layer gap in §4. The staging loop in `build_patch`
deletes any translated table the QtsVFS container will not take and restages, then reported the package as
`verified`. On a fresh 1.4.0.1 pull, package `1` staged **81 of 92** translated tables and dropped **11**
(the "81 text tables" the 10:23 run recorded *is* that 81 of 92); on the older 1.3.0.4 data it was 15 of 92.
**Every dropped table is chessplayer domain** (`Chessplayer`, `Skill`, `Talent`, `Amulet`, `Scepter`,
`Secret`); the 81 that survive are general UI, event and item text. Reproduced exactly, with the errors the
code never logged: `Additional QtsVFS chunks require one contiguous physical window` for the two 600 KB tables
(`28D9F8B02CAA94E2`, `A336359CD92A858E`), and `QtsVFS position index has no safe insertion point for slot N
key X` for nine ~277 KB ones. **Not a text-length problem:** mean expansion is 1.121 for the dropped set and
1.123 for the staged set, and the staged set holds the largest table of all. A rebuilt package removes the
constraint entirely, because the official builder re-lays out the package instead of fitting into it.

**Fixed as reporting only:** `build_patch` writes `text_skipped` (one entry per package that lost a table:
`package_id`, `mode`, `considered_count`, `dropped_count`, `dropped`), logs a line per package, and
`count_untranslated_text` feeds both GUI sites. `dropped` is the plan minus what the staged directory holds,
and it agrees set-for-set with `fit_summary.dropped_while_staging` — use that field as the cross-check.
Feature doc `docs/features/text-drop-report.md`.

**`b5cd724`'s commit message and that feature's `[S1]` attribute the Chessplayer screen to this drop loop. That
attribution is wrong** (the real cause is the prime layer, §4) — amend it.

The **relocation pass** (`device_extensions.exclude_extra_chunks` / `write_assets` / `relocate_text`) appends a
table the stager cannot fit to the end of the shard instead of dropping it. **It recovers the 11 chessplayer
tables**, verified through the frozen exe's `--selftest` on the no-APK path: `relocated-text 11` for package
`1` and an empty `text_skipped`.

Verification note: `build_patch` leaves the dump byte-identical, so a pulled session `game/` directory can be
pointed at directly — expose it to a scratch session dir through a Windows directory junction rather than
copying 2.8 GB.

## 8. Why package 21 is not rebuilt

The Central Plains Card Info ribbon was made English by rebuilding package `21` to carry the wide panel
`7B4CC5DF48336D2D`. **That rebuild blanks the Factionless card (Yixing):** in the grid its cell renders the
engine's grey placeholder, showing the internal name `朵莉亚` and the font `TimiText`, and its Card Info panel
comes out grey. With Tencent's own package `21` in place the card is correct (art, name, "Yixing", rules
text). Reproduced the same day, so it is not a one-off.

**The rebuild is content-faithful, so this is structural.** Re-measured exhaustively (an earlier "3470
identical, 0 differ" figure had swept under half of Tencent's 4866 entries): of the 4862 shared hashes, 3470
match Tencent's override bytes exactly and 1392 carry prime's bytes exactly — the assets whose bytes only the
APK holds, which the rebuild materialises. All four dropped entries have no bytes in either layer of package
`21` (two of them, `CDE7C688F1E0185A` and `E5FBCD1C777EB18E`, have bytes in package `20`), and nothing
requests them. The English panel keeps the original geometry exactly (43168 B = 568x304 at ASTC 8x8, as
prime's does).

**The only identified difference is the index entry shape, and Tencent's PC builder cannot reproduce it.**

| | record sizes | head sizes | codecs |
|---|---|---|---|
| Tencent's `21` | `{92: 3578, 104: 1288, 156: 1}` | `{56: 3581, 68: 1285}` | `{4: 3192, 9: 1285, 1: 389}` |
| the DLL's rebuild | `{92: 4865, 156: 1}` | all 56 | `{4: 3191, 1: 1674}` |

Index record layout: a 28-byte header, then a head of 56 or 68 bytes, then the 8-byte file hash repeated. So
`head_size = record_size - 36`, and the packed compression flag (`level << 16 | type`) sits at
`28 + head_size - 8` — `+76` for a 56-byte head, **`+88`** for a 68-byte one. `qts_builder.entry_flag` reads a
fixed `+76`, so for a 68-byte head it reads a neighbouring field and the builder is told "level 5, codec 1"
instead of "level 9, codec 9". Verified directly: told codec 9 explicitly, the DLL honours the **codec** but
still writes a **56-byte head and a 92-byte record**. For 68-byte heads `w11` (`+44`) is a *reservation*
larger than the payload and `w17` (`+68`) is 2; the rebuild normalises both to the 56-byte shape's values. The
package still mounts cleanly (`MountPackage 21, override, … state:4 prebuild:0`, `brokenFiles count 0`) and
every entry decodes, so **the game rejects something subtler than a read failure**.

**`7B4CC5DF48336D2D` has exactly one home: prime package `21`** — confirmed across all 182 prime indexes and
all 278 downloaded packages. An override package that is *not* `21` cannot supply it: rebuilt `1050016095`
with the panel added as its only change (verified as the pipeline's own output plus one asset) left Su Lie's
ribbon Chinese, `❖ 河洛 ❖`. **Resolution is per-package**, and a foreign override package cannot claim another
package's hash.

**Cost is not the reason** — a rebuild lays out the *downloaded* copy, 4866 assets and about 40 MB, not the
APK's 511 MB over 85,211 assets, so a future attempt should be judged on what it costs the screens rather
than on recompression.

**Ruled out, so they are not re-opened:** stale VFS cache (moving `files/QtsVFSCache/Watchdog/` and
`PackageStats/` aside, which the game then rebuilds by itself, changed nothing — the card was still the
placeholder with a fresh cache); a codec-9 asset explaining it (package `21` holds no card- or panel-shaped
codec-9 entry at all); texture geometry changes; and the dropped entries. The two layers can legitimately
differ in geometry: `C9E29F61B9E73713` is 592x816 in prime but 592x824 (121952 B) in the override, and the
pipeline carries the override's revision through unchanged.

### A latent bug found on the way

`1D13F7315D89BAC3` and `AF1FB540A2B8CB52` are the builder's own export-setting and remain-dir **node
payloads**, listed as ordinary entries in a staged package. Handing those two to `QtsVFS.dll` as assets makes
it write **no nodes at all** — no `QTSF_PACKAGE`, no `INGQ` — and `finalize` then raises `builder wrote no
package node`. The pipeline only avoids this by accident: `transform` returns None for them, so the prime loop
skips them and they never reach the builder's asset list. A rebuild driven from a *device* package that lists
them (which the phone's own patched packages do) would fail. **Fixing it means excluding those two hashes in
`package_rebuild`.**

### Device facts

- The VFS logs a failed lookup as `Res no found in db <decimal hash> <n>`. The only one ever seen is
  `7558170000148913571` = `0x68E40391FAE3DDA3`, which is in **no** package in either layer — Tencent's own
  gap.
- `QtsVFSCache` holds no explicit global-index file. The derived state is
  `Watchdog/{BrokenList,History,PatchList,StorageStatus}.db` and `PackageStats/PackageSize.db`, all rebuilt by
  the game when removed.
- Prime packages extract from the APK in seconds (`assets/bin/Data/Package/builtin/<id>/` is stored, not
  deflated): package `21` is 9,928,704 + 501,448,704 B, `1050016095` is 180,224 + 5,046,272 B.

## 9. The prime rebuild and the append path

Branch `feat/prime-rebuild`, base `e21ed33` (the tip of the also-unlanded `feat/text-drop-report`), head
`c0581cb` — `1341055` the port, `263631b` and `5bf1ab3` the post-review fixes, `c0581cb` the finalized
document. **Deliberately left unlanded**: the user chose to keep the branch and test on a phone first, so
nothing was merged into `master` (then still at `290f5d8`, four features behind). Feature doc
`docs/features/prime-rebuild.md`; the method guide `docs/agent-guide-untranslated-strings.md` was
rewritten in English in place. **Not verified on a phone at the time** — do not read the branch's existence as
a device-tested result.

What it does: rebuilds override packages `1` and `1050016095` whole with Tencent's builder
(`resources/qtsvfs/QtsVFS.dll` + `QtskDB.dll`, driven by ctypes from `tools/qts_builder.py`), so the
downloaded copy can carry the prime-only content, translated. `REBUILD_PACKAGES` was `("1",
"1050016095")`; every other package kept the in-place path because a rebuild recompresses all of it. The
in-place loop and the extension pass both skip a rebuilt id (`skip=rebuilt`). A run staged package `1` = 400
replacements (102 downloaded + 298 from the APK, 701 assets) and package `1050016095` = 72 textures (73
assets), which took **394 of the catalog's 398 texture edits from 323**.

### The first device test (~20:38, from an already-patched install)

**The patch itself did exactly what it was supposed to.** It skipped the APK copy (cached size matched the
phone exactly), rebuilt, and pushed six packages. `package 1: rebuilt with 701 assets (23 downloaded assets
translated, 298 translated from the APK)` — 23 rather than 102 because most of package 1 was already English
from the previous patch, while the 298 from the APK are the headline and come from the APK regardless of the
phone's patch state. `1050016095: rebuilt with 73 assets (1 + 71)`, `15: 14 textures`, `19: 7`, `20: 1`,
`package 4: 2 extra assets` — small counts are the re-run effect on already-English packages. The GUI
reported `323 text tables and 94 images translated`, exactly what `count_translated` should return on that
summary (321 + 2 text, 72 + 14 + 7 + 1 images).

**Then the game would not boot** — `signal 11` about 7 s after Unity starts rendering, right after
`CheckLocalPatchDiffFiles … blModified = [1]` then `GetAllSubpatchInfo ArraySize:[552]`, with only `builtin`
mounts and no `override` mount. **Resolved: the crash was the debuggable build, not the patch** (§2 Cause B).
Both that crash and the "reverting the packages still crashes" test ran while a debuggable build was
installed, because the restore that should have replaced it had failed silently.

The patched run reproduced the offline numbers exactly: `701 assets (102 downloaded + 298 from the APK)`,
`1050016095: 73 (1 + 71)`, `402 text tables, 394 images`. Below the UI, the staged package `1` holds **388
catalog tables with `translated: 0`** against 90 in the pristine download — the delta of 298 is the APK-only
tables — and `00BF2528D217FFFA` (`战队` / `最强王者达成次数` in the APK) now reads English. The tables this
feature exists for do reach the layer the game mounts; what it *looks* like in game still needs the user's
eyes after login.

**Baseline:** the dump pulled at 21:31 is the only pristine 1.4.0.1 copy this repo holds, preserved at
`D:\hok-verify-prime-rebuild\pristine-213152` because the patcher's session pruner would have deleted it.
Restoring its six packages is a faithful baseline — the next pull measured 2.667 GB and the unpatched control
boots on it (patched data pulls 2.737 GB). A file-level revert is still not the same as `pm clear`, so confirm
a baseline with an unpatched launch before trusting it.

### Builder pitfalls, all load-bearing

`MaxStorageSize` must be set (1 GiB) or the builder reads uninitialised memory. The packed compression flag is
`level << 16 | type` (level 5). The builder reports exactly 3 records to drop per package. The read-back must
cover every asset and the `QTSF_PACKAGE` node must be preserved, or the package is not pushed. `lz4.block`
reaches the frozen exe through `resources/runtime/`, not through a PyInstaller flag — but `pypinyin` needs
`--collect-all` (the extra-text pass added `pypinyin==0.55.0`).

### The append path, which replaced the rebuild

Rebuilding package `21` costs the Factionless card (§8), so the panel it holds reaches the phone by **append**
instead. `qts_insert.add_assets` is the general technique — *grow a package without re-laying-it-out*:
Tencent's builder makes a throw-away package holding only the new assets (so every derived key is genuine),
and those records and slots are appended to the target's index and shard and linked into its B-trees. **The
target's shape is never rewritten.** It supersedes an earlier cross-package-injection lead, which failed
because panel resolution is per-package.

- `Shard.insert_key` does **no page splits** and raises `TreeFull` when the leaf the search reaches already
  holds 510 keys. `add_prime_only` catches that per package and reports it in `append_skipped` rather than
  failing the run, because one full leaf should not cost the whole patch. Measured headroom on Tencent's own
  package `21`: its override index has 12 leaves at 333–491 keys and its shard 15 leaves at 344–464, none full.
- `add_assets` writes `<id>_0.db` by name, so a device copy split over several shards is skipped rather than
  guessed at, and it reads every appended asset back through `QtsPackage` before returning — **that read-back
  is the only check this path has.**
- Idempotent against its own output: an asset the staged copy already holds is not appended again, because a
  second record would index the same B-tree key twice. The staged copy is left in place rather than deleted,
  so an output directory reused across runs can hold a package the later run does not report; the app never
  reuses one (each run stages into its own session), which keeps `packages` and the directories in step.

Since `REBUILD_PACKAGES` was emptied, packages `1` and `1050016095` reach the phone the same way — **297 of
package `1`'s 298 prime-only tables and all 71 of `1050016095`'s prime-only textures** — and no package is
laid out again. Nothing in a normal run calls the builder at all.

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
[`docs/runbooks/device-cycle.md`](runbooks/device-cycle.md) (order of operations, reading and writing the
override layer, one change per cycle) and [`docs/runbooks/read-a-crash.md`](runbooks/read-a-crash.md) (the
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


## 2026-09-29 — Standalone Windows app: delivery findings

From the standalone-patcher-app record's journey log (commits `7b9769b..9f151a8`).

- This repo's `tools/` is an *earlier fork* of the sibling's pipeline: `axml_set_debuggable.py` and
  `build_mobile_patch.py` are byte-identical, but `build_device_patch.py` had no `build_patch()`, no
  `qts_relocate` re-run fix, and no staging guards. Coverage gaps (resource tokens, extra text,
  textures) were left unadopted by explicit decision, not oversight; resource tokens were adopted
  later — see the standalone-patcher-app record's *Coverage difference from the reference*.
- `tools/research/axml_add_provider.py` imports `axml_set_debuggable` from `tools/`; running it as a
  script puts only `tools/research/` on `sys.path`, so the move needed a one-line parent-directory
  insert. Any future move of a script that shares helpers must check this.
- Scanning `wxq_patch`'s bytecode showed it references only `lz4` (vendored) and `httpx` (an unused
  `gemini` module) — none of UnityPy, `pypinyin`, `astc_encoder`, `ooz`, `texture2ddecoder` or
  `archspec`. `requirements.txt` and `build_exe.py` were trimmed accordingly; the exe is 48.2 MB
  against the sibling's 66.3 MB. **Partly reverted:** the texture pass does need `astc_encoder`, `ooz`,
  `texture2ddecoder` and `archspec` after all, so those four came back in
  `docs/features/texture-translation.md`. The scan was right about `wxq_patch` — the need is in the
  new pass, not the runtime.
- Two initial verification failures (embedded-certificate mismatch, debuggable attribute "missing")
  were defects in the *test fixtures*, not the product: an APK v2 certificates field needs a second
  length-prefix unwrap, and AXML requires resource-map entry *i* to name string-pool entry *i*. A
  failing check is worth re-reading before it is believed.
- Review left four non-critical findings, all pre-existing or inherited from the sibling rather than
  introduced here: (a) `patcher_core.push_translation` pushes every numeric directory under `staged`,
  so a package skipped via `report is None` could still have leftover files pushed to the phone;
  (b) `install_btree_slot_map()`'s wrapper signature is `(self)` while the stock method is
  `(self, wanted=None)`, safe only because `wxq_patch.pipeline` — its only 1-arg callers — is
  unreachable from this app; (c) `--selftest` opens its log file before redirecting stdout, so a
  missing output parent exits a windowed exe silently; (d) the relocated `apply_device_patch.sh`
  computes `ROOT` one level too shallow. Re-check (a) and (b) if the app ever adopts the PC-side
  pipeline.


## 2026-09-29 — resource-token expansion: three independent reviews

Read-only adversarial reviews (T7, T11, T13) of each round of `tools/resource_tokens.py`; their notes lived
under the retired `tasks` folder and were folded here on 2026-10-16. Corpus throughout: the 87 pre-fix
replacement assets of session `20260929-212059` (3067 `{Energy}` + 451 `{LordExp}` + 608 `{LordHp}`), since
pruned. Every round's verdict was **no critical finding**; the results the feature record does not carry:

- **First rule (`7cada8e..149e25e`).** A framing-only rewrite (parse and re-encode every length prefix, no
  substitution) is byte-identical on all 87 assets, so the corpus has no non-canonical varints. Error paths:
  field 0, wire types 3 and 6, a truncated varint, an overrunning length and truncated fixed64/fixed32 all
  raise `NotMessage`; 15 levels of nesting still expand, 20 do not (the depth-16 cap). Exactly one nested
  sub-message fails to walk and is left as is (`EBB4B2DDCD3E736F`, field path `[1,2]`, 1793 bytes, no
  tokens), so an asset can be partly expanded. `read_bytes`/`write_bytes` sat outside the hook's `try`, so
  an `OSError` still propagates: only a parse failure is contained.
- **Spacing amendment (`cc60205..b670d90`).** Of 4126 token sites, 2595 follow a letter, digit or `}` and 440
  precede a letter or `+`; all are spaced, and a second pass changes none of the 3384 strings. The cited
  `Energy-` evidence did not exist (`Energy +2` and `Energy-2` both 0×). Latent gaps, all 0× in the corpus: a
  following digit (`Energy5`), a non-ASCII letter, `%`, and brace-nested `{{Energy}}`, which is not a fixpoint.
  The rebuilt exe's `run3` was byte-identical to the source `run2` on all 87 assets.
- **Sign rule (`b670d90` + working tree).** All 165 token-side sign sites are followed by `{` or a digit, and
  none of the 464 catalog ` +{` / ` -{` sites follows a token, so the citation is independent. 67 sites keep a
  closing tag between term and sign (`{LordHp}</color>-10.`), which the one-character lookahead cannot reach;
  the catalog's own token-free text glues signs after a tag 56× (`</color></a>+10.`), so this was recorded as
  a convention collision, not a defect.

From the feature record's journey log (folded here 2026-10-16):

- **The oracle.** Session `dist\HOK ACE Patcher Data\sessions\20260929-212059` held both the game dump and a
  pre-fix `build\scan\replacements` tree: a bit-exact oracle (the 3067 + 451 + 608 tokens, reproducing the
  3384-field result). `Patcher.prune_old_sessions` (keeps the last two) deleted it during the install runs;
  the built outputs under `D:\hok-verify-tokenfix` are what survive.
- **An already-patched install cannot be re-patched by the normal flow.** `adaptive.scan` over the phone's
  patched data reported `already_english` 125408 against 2304 on the clean dump, staged nothing, and
  `build_patch` returned no packages, so the expansion had nothing to act on. The install pushed the shard
  built from the clean dump instead.
- **Grepping staged `*.db` shards says nothing about coverage:** the blobs are neither raw nor zlib/gzip, and
  they keep superseded container data (207 raw token bytes, all inside blocks byte-identical to the pre-fix
  build). Coverage is judged from `build\scan\replacements`.
- **The copied spacing rule** (space only before a digit/placeholder and before `+`) left 319 strings with
  the term glued to a word (`IfEnergyis negative`); it had been verified only as "the tokens are gone".
- **The `Energy-` citation.** It read `Energy-` 69×: 66 are `Energy-Saving`, 1 `Energy-saving`, 1 `Energy-G…`,
  and 1 a real glued sign. The catalog writes ` +{` 441× and ` -{` 23×, signs with a leading space, so the
  first rule spaced all 66 sign sites the wrong way until review re-counted the literal.
- **Build hazards.** `build_exe.py` runs PyInstaller with `--noconfirm` against `dist\`, where the app's
  ~7.5 GB working folder lives, and cannot replace the exe while the app runs (`PermissionError: WinError 5`
  in the final assembly). The folder was once moved under a live app; caught at once and reverted, nothing
  written.

## 2026-09-30 — texture port: the checker, the installer and the runtime

From the texture-translation record's journey log (folded here 2026-10-16). Dump: the already-patched
`dist/HOK ACE Patcher Data/sessions/20260929-224052/game`.

- **The installer pushes directories, not the summary.** When the drop loop runs out, `report` stays `None`
  but the last failed attempt has written `output/<id>/`. For package `1` that was a structurally valid
  package the size of its source with 1 of its 15 replacements applied; only `packages == []`
  short-circuiting the install kept it off the phone, and adding graphics entries would have shipped it.
- **Two of the new checker's three "failures" were its own.** It read only the first chunk of each asset,
  so the three multi-chunk 1024x1024 textures (1 048 576 B at 4x4 across four chunks) looked unresolvable,
  and it asserted the untouched-block invariant on `.assets` full replacements, which rewrite every byte.
- **The runtime cannot read the textures it patches.** `qtsvfs.QtsPackage.extract` raises `Unsupported
  compression 4` for Oodle (the scan's 612 `unreadable_assets`), so `native_verify._verify_structural` is
  unusable; reading the staged package back through its own B-tree verified all 299 textures of package
  `15` in 0.1 s.
- **`wxq_patch.adaptive`'s own graphics path is dead here.** An instrumented scan of the dump recorded 0
  calls to `apply_graphic_payload`, and `counts["graphics"]` stayed 0.
- **A frozen-exe timing anomaly, pre-existing.** `--selftest` against the reused session directory took
  over 560 s at about 2% CPU against 27–50 s elsewhere; a byte-identical fresh copy of the tree finished in
  40 s, and the base commit's exe reproduces it. Traps: a `--windowed` exe launched with `&` returns at
  once and its orphan competes with the timed run; an empty log proves nothing, because `selftest`
  redirects stdout to a block-buffered handle.

## 2026-09-30 — text drop report: the loss is at staging

From the text-drop-report record's journey log (folded here 2026-10-16); the drop counts are in §7.

- The chessplayer names were never a catalog gap: the catalog maps 瑶妹→Yaria, 白歌→Bai Ge, 姜导→Director
  Jiang, and the runtime translates every occurrence of each.
- Not chased: which record the Chessplayer screen actually renders, which needs the game's own code or a phone
  experiment. (The prime layer later answered it, §4.)
- `git worktree add` was blocked by that session's sandbox, so the branch was cut in place after committing
  the in-flight texture work.

## 2026-09-30 — prime rebuild: what the build measured

From the prime-rebuild record's journey log (folded here 2026-10-16); the device round is §2, §5 and §9.

- **The handoff's figures did not survive measurement:** override package `1` 26.8 MB per the handoff,
  29.3 MB on disk; 2494 prime-only per the handoff, 2492 counted.
- **`QtsPackage.entries` over-reports a rebuilt package:** 703 against 701 real entries, because the dropped
  builder records stay as dead space in the index. Count assets through the B-tree.
- **`56077AC5D3F0B677` declares fewer bytes than its stream holds.** The rebuild carries the stream whole
  and records what it carried.
- **A rebuild that staged nothing came from an already-patched dump:** `unreadable_assets: 701`,
  `translated: 4`, `already_english: 260426` against a pristine dump's `2303`.

## 2026-10-01 — package 21 rebuilt, read and withdrawn

From the prime-rebuild record's journey log (folded here 2026-10-16); the device result and the later
re-measure are §8.

- **It was left out on the wrong number.** The APK copy is 511 MB, but a rebuild lays out the downloaded
  copy: 4866 assets, 40.7 MB in, 48.1 MB out, 101 s. The reader was what refused it: `read_raw` dispatched on
  the compression id, which is 9 for 1285 of the 4866 entries. Across packages `19`, `20` and `21`, id 9 is
  LZ4 block data behind a 12-byte-longer descriptor: 62 of 62 sampled chunks decoded to their declared
  size, while id 4 (Oodle) refused LZ4.
- **Framing is per chunk.** Twelve assets of package `21` hold Zstandard frames; `7CCE483D88B236CF` is an
  LZ4 chunk followed by a zstd one, and three of the twelve declare id 1 or 4 while holding zstd.
- **Entries without bytes.** `B85AF970632CE322`, `C9ABDBDE9643A78C`, `CDE7C688F1E0185A` and
  `E5FBCD1C777EB18E` have no chunks in either layer; one used to abort the package. Left out, `21` rebuilds to
  4863 assets with 1 translated from the APK, and the pipeline went from 128 s to 219 s.
- **On the phone:** 4863 assets, 48.7 MB, mounted, the panel read back English and the English ribbon was
  seen; Yixing drew as the placeholder (§8). At the time the trigger was unidentified: the 3470 comparable
  entries were byte-identical and no asset named the card in text, which left the four dropped entries, the
  two u32 flag words `finalize` restores, and the descriptor layout. §8's re-measure supersedes that.

## 2026-10-01 — prime-only append: the first runs

From the prime-only-append record's journey log (folded here 2026-10-16).

- **A re-run duplicated the panel's index and shard B-tree key.** `QtsPackage.entries` is keyed by file
  hash, so the duplicate showed only as two offsets under one key in the tree.
- **The row-checksum guard's first reading was taken on our own output.** "The four validated assets are
  unguarded" came from `hok-device-cycle/phone/`, a snapshot of our patched build (since deleted), and our
  rewrite invalidates a bin's stored MD5. On a freshly pulled layer all of them answer true.
- **The pristine download layer the earlier cleanup deleted was recovered from the phone** in one `tar`
  stream over `run-as`.
- **The blast radius was one package** on that build, because the other two holding prime-only catalog
  content were rebuilt whole.
- **A vacuous assertion.** `t7_rerun.py` asserted `"21" not in packages or packages`, which is always true;
  review caught it. The real property is that the second run reports `21` not at all.

## 2026-10-01 — extra-text cycles made one variable

From the extra-text-cycles record's journey log (folded here 2026-10-16).

- **The knob first reached `plan_package` only.** The extra-text pass skipped the packages a rebuild
  replaced, package `1` among them, so a candidate enabled there alone was invisible. With `make_transform`
  wired too, package `1`'s `replacement_count` moves 392 → 393 per cycle.
- **A failed log capture is not a failed run.** PowerShell refused the log path (its parent did not
  exist) but the process still staged; the next run into that directory found the appended asset already
  there and correctly reported no `21`.
- **The note's hashes are prefixes.** 14 of the 15 eight-digit forms are prefixes of package `1` assets,
  and `3F4DD9B1` is in package `4`.
- **`rewrites` and `official` differ:** a label repeated across rows counts once for coverage and several
  times for rewriting.
- **`3F4DD9B1D383FD83` is reachable:** `plan_package` selects it, so package `4` has no multi-shard problem.
  It stays out of the queue because package `4` writes through `write_assets`, which does not read its
  write back (§5).

## 2026-10-02 — a cycle staged from an older game-data version

A cycle staged from the 1.4.0.1 `artifacts/game-dump` went onto a phone running 1.4.0.2. A staged package
is a revision of one layer, so the push reverted every asset the game had changed in between, among them a
34 KB Chinese config bin and a 13.5 KB English one. The load stopped at 0% and the game repaired itself
with a download, removing the translation; the cycle gave no verdict on the asset it was testing. The
same day a patch staged from the phone's own version launched and read English. Since then the dump's
`1.info` is compared with the phone's before a push (`docs/runbooks/device-cycle.md`).

The detail, from the extra-text-cycles record's journey log (folded here 2026-10-16): the candidate was
`3914DBBFECD1E54D`, pushed from `artifacts/cycles/3914DBBFECD1E54D/out`. Against a backup taken before the
push, the reverted assets were `9F3227B6D2226784` (34 832 B, 512 CJK either way), `0A3F6BAF53C9CA9D` (13 505 B,
English either way) and the builder's bookkeeping nodes. A 44-byte label table is no startup dependency, so
the stall says nothing about the candidate. Re-staged from the pristine 1.4.0.2 package `1`, the same cycle
differs from the phone's baseline in exactly three assets: the candidate and the two bookkeeping nodes.

## 2026-10-03 — Talent Card regression isolated and fixed

The former impossibility verdict was wrong. A fresh redownload (data 1.4.0.2; snapshot
`dist/HOK ACE Patcher Data/pristine/20261003-173730`, 653 files SHA-256 verified) draws the
grid's Chinese names. Reverting one dictionary while retaining other patched assets was
not a pristine control. Do not reuse that verdict.

Ruled out before the fresh baseline. Config `0AA59370241BFC22` was rewritten for 1811 of its
4064 refs, then for all 4064, re-pointed at `23C9A9DEBB3BF40C`; both kept 409,893 bytes and
chunk size 307200, and both emptied the grid. Changing the config also invalidated its stored
checksum, so the cycles cannot say whether the client rejects the namespace or the checksum.
Do not repeat either rewrite. The table-only revert reverted `C059EA43719099F1` (all 4064 refs)
but left the appended `A646ADD1CA0C1563` (3069 refs, APK prime) and the rest of the stage
installed, which is why it could not show that the client reads neither table. Arena Tiger
`#BE08801F0222C56A#`: `C059EA43719099F1` holds `擂台猛虎` in the pristine downloaded and APK
copies and `Arena Tiger` in the stage; `A646ADD1CA0C1563` still defines it as `Tiger in the
ring`, unchanged in the stage; config row `6363121`, field 4, references the key identically in
all three copies (`artifacts/device-cycle-t10/arena-tiger-check.json`; 403 pristine, 700 staged,
2873 prime entries, zero decode failures).

`C059EA43719099F1` already defines all 4064 BE08 keys. Arena Tiger's
`#BE08801F0222C56A#` is `擂台猛虎` in fresh data and `Arena Tiger` in our English table.
Changing only that value works. Translating only the full dictionary fails when its
277698-byte payload becomes 313710 bytes and its single chunk becomes 315392 bytes.
The same full English bytes work as two chunks at the original 307200-byte size.
With explicit user authorization, the bundled builder generated an offline one-asset
donor: native keys are `15A33357ECBFA5CC` (chunk 0, matches fresh) and
`29157589AC92F155` (chunk 1). Existing container preserved, every other asset unchanged,
device hash read-back verified, normal APK restored. Screenshot evidence is under
`artifacts/device-cycle-t10/grid-cycles/{translated-map,one-name,two-chunk-map}`.

The shipping relocation path uses those measured identity keys with codec/framing guards
and read-back verification; it needs no builder DLL at runtime. The explicit repair pass
also fixes an older already-English package that the translation scanner would skip.
Full fresh build and old-package repair preserve all 700 English asset payloads; corrected
dictionary has 4064 rows, two chunks, 307200-byte chunk size. A rerun on the fixed package
stages nothing. Do not rewrite the checksum-protected grid config or expand any allowlist.

**Full device acceptance completed:** all six fixed packages pushed and SHA-256 verified.
Talent grid names and details are English; searching Arena Tiger finds its tier-2 tile,
whose detail title is exactly `Arena Tiger` (grid caption uses normal `Aren...` clipping).
Hero/Effect/Equipment tabs remain populated and translated. Normal APK restored and
`dumpsys package` shows no DEBUGGABLE flag. Evidence: `grid-cycles/full-fixed/`.
Updated frozen exe selftests pass on fresh data and on the old patched package (one repair).
Coverage counts unchanged: 391 staged text tables, 395 applied textures, one known table
append refusal. Talent Card fix complete; no commit.

**Review and cleanup:** removed 18.1 GiB of obsolete generated artifact outputs, retaining
fresh controls, original APK/source dumps, final fixed packages, screenshots, reports and
reusable probes. See §12's local artifact retention; old full candidate builds must be restaged
from the phone's version. Normal build code now initializes Tencent DLLs only when a rebuild
package is named. With `REBUILD_PACKAGES=()`, an APK plus an absent builder directory passes
the old-package repair check. Graphics offline checks pass.

**The cycles in detail**, from the prime-only-append record (folded here 2026-10-16); scripts and evidence
under `artifacts/device-cycle-t10/`:

- **Arena Tiger's config row.** Field 4 of row `6363121` in `0AA59370241BFC22` sits beside
  `$/BP/BP_636312.gl` and `ArtHub/Icon/Talent/Icon_Talent_ltmh`; checked with `check_arena_tiger.py` (two
  entries without local bytes in each downloaded or staged copy). No device package was changed for it.
- **Fresh baseline.** `pull_pristine.py`, after the user redownloaded and the game reached its Chinese login
  screen: package `1` at version `1.4.0.2`, revision `0`; 653 package files across 252 directories SHA-256
  verified against hashes taken on the phone; archive 2.53 GiB. The installed APK matched the cached normal
  APK by SHA-256 before the access install. `compare_fresh_package.py`: all 401 readable assets
  byte-identical to the previous package-1 dump (two entries without local bytes in both); against the
  previous stage 307 identical, 94 differ, 297 only in the stage.
- **UI control:** all 24 visible Talent labels Chinese (`节能商店`, `日落海新援`, `复印机` among them) and the
  detail pane Chinese (`detail-captures/pristine-talent-grid.png`).
- **`translated-map`** (only `C059EA43719099F1` replaced; 403 entries, 4064 keys in order, no duplicates):
  **fails**, all 24 labels raw `#BE08...`, tabs and detail pane Chinese. No append and no extra-text in it.
- **`one-name`** (only Arena Tiger's value, 277,697 B, one byte under the original): **works**; the tile
  reads `Aren...`, the detail `擂台猛虎`.
- **`append-legacy-map`** (appends only `A646ADD1CA0C1563`): built, never pushed.
- **Full baseline offline** (`grid-regression/full-baseline/`, APK, no builder): 79 tables in place, 11
  relocated, 4 allowlisted extras, 297 appended to package `1`; 395 textures; the one refusal
  `3A70308AAF6F18F8`. Not pushed.
- **`two-chunk-map`:** **works**; all 24 labels English (`Copier`, `Piggy`, `Duality`, `Prophet`, `Milestone`,
  longer names clipped), the other 401 readable assets unchanged.
- **Fix verification** (`grid-cycles/fix-verification.json`): 700 package-1 payloads byte-identical to the
  baseline English build; a rerun on the fixed package stages nothing. Frozen-exe `--selftest` on fresh data:
  79 in place, 11 relocated, 4 extras, 323 downloaded textures (no APK given).

**Android exposed an invalid synthetic fixture**, from the texture-translation record (folded here
2026-10-16). `check_graphics.py` filled its synthetic ASTC buffers with ramp bytes that are not valid ASTC
blocks; the ARM64 decoder crashed in `decode_intseq` / `decode_endpoints` at check 5, in a fresh process too.
With `device_bytes` encoding a known opaque background, the full `--game` check passed on Windows (130.4 s)
and on the Xiaomi Android 12 ARM64 spike (120.9 s; instrumentation 121.807 s): 321 ported, 1 replaced, 1
spliced, 0 skipped. It fixes the fixture only, and says nothing of decoder safety on malformed input.


## 2026-10-03 — Android Shizuku port: feasibility spike (records through 2026-10-05)

Moved from the android-shizuku-patcher record, where it was the Report's evidence. The table and the
paragraphs after it accumulated from 2026-10-03 to the 2026-10-05 live patch; rows keep their own dates.

An Android feasibility application has been built and installed alongside the Windows patcher.
On the Xiaomi M2007J3SG / Android 12 phone, the Shizuku UserService runs as UID 2000 in
`u:r:shell:s0`, discovers the unsplit game APK, and round-trips 4096 random bytes through a
disposable debuggable fixture. An ordinary patcher process receives EACCES when trying to
execute `run-as`. Shizuku authorization was granted by the user. The separately authorized
live-game diagnostic installed the access APK and read version 1.4.0.2, round-tripping 4096
temporary bytes as the game UID. No translation packages or Watchdog contents were changed.

The user separately authorized copying the pristine dump and matching normal APK into the
feasibility app's private scratch storage. The full DLL-free engine completed a build there,
with Python 3.12.12 and all five codec imports loading. The corrected full graphics oracle
also passed; its original malformed synthetic ASTC fixture caused a native decoder crash.
The staged asset comparison passed its numerical checks. The first normal-APK restore timed
out under the diagnostic's 30-second deadline; USB fallback restored the exact normal APK,
verified by streaming/hash and a cleared debug flag. The retry with 180-second installer
write/commit deadlines passed in 132.245 s, including normal APK hash/signature/debug checks.
The restored game reached its main lobby with the pre-existing English UI. Full coordinator
orchestration now passes private-scratch success and rollback tests with simulated installation
and game transport. The 2026-10-05 cycle (lab notebook, 2026-10-05) confirms normal-path live coordinator completion. Deliberate interrupted live-package recovery and release acceptance remain open.
The development UI offers an explicitly confirmed patch request for converted installs, now exercised against live game data. First-setup consent, foreground dispatch,
installation recovery and a fresh-update checkpoint are connected; actual first-official
conversion and release acceptance remain unfinished. Android-generated translation was applied in the successful 2026-10-05 cycle (lab notebook, 2026-10-05); its remaining visual/device gates stay open.

### Implemented spike and observed results (2026-10-03)

| Check | Observed result / evidence |
|---|---|
| Quantified low-storage guidance | Six host JVM checks pass (`artifacts/android-storage-message-build.log`, `android/app/build/test-results/testDebugUnitTest/TEST-dev.halixm.hokacepatcher.StorageMessageTest.xml`). Existing exact byte failures now render required/current/additional decimal GB, rounding required up and free down to 0.1 GB. Additional clearing advice is the difference of displayed values and never understates the measured deficit. Main screen refreshes current usable space and switches to retry advice once sufficient. Legacy saved byte messages, latest recovery shortage, tiny deficit, locale, invalid/unknown amounts and Long.MAX_VALUE/overflow refusal are checked; one test forces the real unchanged budget guard to refuse without allocating files. Unknown installer thresholds stay explicitly unknown. Byte thresholds, recovery reserve and files are unchanged; no live low-space patch/uninstall test. |
| Launcher branding and package identity | PASS: full-codec app/test compilation (`artifacts/android-launcher-branding-build.log`); renamed app installed as `dev.halixm.hokacepatcher`, launcher label **HOK ACE Patcher**. SDK badging and compiled XML/resources verify adaptive icon, foreground inset and exact `#ff9ebef7` background (`artifacts/android-launcher-branding-*.txt`). Attached foreground copy is byte-identical; packaged alpha and visible RGB pixels match the original. Installed APK SHA matches `artifacts/dev.halixm.hokacepatcher.apk`; receipt `artifacts/android-launcher-branding-receipt.json`. Old app remains installed with its recovery data; no migration, old-app uninstall or game operation. Home Test version badge removed. MIUI canceled the optional renamed test-APK install with INSTALL_FAILED_USER_RESTRICTED, so the focused device-resource instrumentation did not run; compiled-resource and installed-byte checks were used instead. |
| Automatic UI routing | PASS: final full-codec build (`artifacts/android-automatic-ui-final-build.log`), eleven actual checks in 24.903 s (`artifacts/android-automatic-ui-final-probes.log`). Seven routing/token checks cover emergency priority, interrupted patch/setup selection, ambiguity refusal, clean-state preparation and stale/live/unknown result refusal; actual home checks confirm voice/checklist/tutorial controls are absent, technical logs remain collapsed and large buttons survive recreation. Original patch-update and two first-setup consent gates still start unchecked; Cancel creates no requests. Read-only foreground verification survives activity recreation, independently verifies the retained/installed normal APK and echoes the exact request UUID; actual service retirement is confirmed before continuation. App-only view render `artifacts/android-automatic-ui-home.png` (window overlays excluded), identities/result receipt `artifacts/android-automatic-ui-final-receipt.json`. Initial read-only retry stopped because Shizuku was not running, with its flow token retained (`artifacts/android-automatic-ui-probes.log`); user restarted Shizuku before the passing final run. Only development/test APKs installed. No automatic live patch, uninstall or game data writes exercised; complete automatic live cycle and actual permission-dialog/revocation behavior remain separate acceptance gates. |
| Guided UI and consent (earlier UI, superseded by automatic flow) | PASS: full-codec debug build (`artifacts/android-guided-ui-build.log`) and three actual Xiaomi UI probes (`artifacts/android-guided-ui-probes-final.log`). Home hides technical logs, offers a large next action, visual phone/copy/English illustration, optional English speech, expandable checklist and recovery; step help navigates Back/Next. The real patch-update checkbox and separate first-setup data-loss/login checkboxes remain initially unchecked and gate positive buttons; cancelling creates no requests. Activity recreation preserves this behavior. Actual home/help screenshots were inspected (`artifacts/android-guided-ui-home.png`, `artifacts/android-guided-ui-help.png`); initial oversized help illustration was corrected with a fixed 80 dp height, and help scrolls for larger text. Only development/test APKs installed; no game mutation or live-patch acceptance. English voice output, TalkBack, large-font/OEM matrix and usability with low-literacy participants remain unmeasured. |
| New-platform harness and current-device control | PASS for harness/current 4 KiB device, not Android 15/16 KiB acceptance. `tools/research/check_android_platform.py` records specific model/API/ABI/page-size properties, validates fixed development APK package names, runs static native inspection, and matches actual installed development APK size/SHA to the inspected build before two codec/import/frame/font tests. Current control `artifacts/android-platform-harness-identity-xiaomi-control/report.json` passes on M2007J3SG / API 31 / arm64 / 4096-byte pages; no installation, game access or Shizuku change. Both codec checks pass and all packaged native alignments are inspected. The first control without installed identity binding is retained separately; final harness adds that required provenance check. User reports the Android 15 PixelOS phone is unavailable now; its actual properties, physical 16 KiB loading and newer worker acceptance remain open. |
| Authorization restored / independent normal verification | PASS, one read-only foreground/Activity recreation test in 14.741 s (`artifacts/android-worker-permission-restored-probes.log`). After the user re-enabled HOK ACE authorization, a fresh worker verifies full installed normal APK SHA `b0b08f...fc0a`, expected signer/version and cleared debug flag, without installation or game-data writes. Normal verification status remains visible after Activity recreation. This closes the denied-permission probe's temporary authorization change; no test emergency intent remains. |
| Actual denied Shizuku permission / foreground refusal | PASS, one test in 1.717 s (`artifacts/android-worker-permission-denial-probes.log`), prepared build `artifacts/android-worker-permission-denial-build.log`. User disabled only HOK ACE authorization while Shizuku stayed running. Probe directly checks denied API permission and dispatches only read-only normal-APK verification. Foreground result is error with `Authorize HOK ACE in Shizuku before starting`; no verified/completed result and raw base/backup emergency records remain byte-identical. Receipt `artifacts/android-worker-permission-denial-receipts.json`. No game writes or installer call. User has been asked to re-enable authorization; successful post-enable retry is not yet recorded. This is denial before binding, not revocation during patch/apply. |
| Connected foreground verification / own UserService loss | PASS, one actual test in 17.905 s (`artifacts/android-worker-service-loss-guidance-probes.log`), final build `artifacts/android-worker-service-loss-guidance-build.log`. Waits for the worker's connected verification progress, validates a unique UID-2000 process named `io.github.hokace.patcher:worker`, then stops only that process (PID 18576). The resulting `DeadObjectException` produces error status with a nonblank recovery instruction and preserves the seeded emergency request as verification-pending. A fresh worker connection independently verifies retained and installed normal SHA `b0b08f...fc0a`, actual signer/version/non-debug state, then resolves the same request. Case `6437a9bc-f8b4-40b9-a390-918ad182925f`; receipt `artifacts/android-worker-service-loss-guidance-receipt.json`; no test intent remains. No APK installation, game-data writes, Shizuku-server stop or permission changes. Earlier connected-stage test passed in 19.056 s but exposed a blank error; the worker now preserves exception type and a plain fallback explanation. |
| Foreground probe availability and initial interrupted setup | Initial test FAIL, 21.656 s (`artifacts/android-worker-service-loss-probes.log`): Shizuku was already stopped, no service process was killed, and the seeded read-only verification request remained pending. Probe now checks binder availability/authorization before seeding intent. After user restart, strictly owned read-only recovery PASS in 15.585 s (`artifacts/android-worker-service-loss-owned-recovery-probes.log`), independently verifying the unchanged normal APK before removing its resolved test intent. A subsequent pre-connection own-service kill passed in 38.904 s (`artifacts/android-worker-service-loss-ready-probes.log`) but produced a connection timeout, so it is not proof of connected service loss. These receipts are retained separately in `artifacts/android-worker-service-loss-receipts.json`. Connected-stage evidence is recorded above. |
| Fresh Shizuku fixture recovery after security-setting confirmation | PASS, one actual test in 11.235 s (`artifacts/android-fixture-installer-security-enabled-probes.log`). User confirmed MIUI USB debugging security option and Install via USB enabled. Fixed fixture uninstall, actual UserService death/reconnection, refusal of a truncated APK stream, fresh session installation and fixture binary round-trip all pass. Session `1977819978`; case `09c12d73-55e6-428b-832c-677aea1aa073`. Host independently streams the installed APK: exact original 12,365 bytes and SHA `1f77892b2142758937113d0522180e6434c27108d4f4f13bc262ecb36d12970d` (`artifacts/android-fixture-installer-security-enabled-receipts.json`). Fixture remains installed. Earlier rejected cycles remain failures; this passing run does not establish which setting or prompt timing caused them. No live game or translation packages targeted. Shizuku-server death, full worker recovery and first-official conversion remain separate gates. |
| Attended fixture retry and USB rescue | PARTIAL. Initial USB restoration succeeds in 4.222 s; installed 12,365-byte APK independently matches SHA `1f77892b2142758937113d0522180e6434c27108d4f4f13bc262ecb36d12970d` (`artifacts/android-fixture-installer-attended-restored.json`). Fresh Shizuku/service-loss retry still fails in 31.923 s, including finally restoration (`artifacts/android-fixture-installer-attended-probes.log`); the user explicitly reports accepting the prompt. A USB rescue request did not execute because automatic approval review timed out; its once-authorized retry succeeds in 3.977 s (`artifacts/android-fixture-installer-attended-fallback-retry.log`). Installed fixture is restored and independently matches the same SHA (`artifacts/android-fixture-installer-attended-fallback-restored.json`). No further uninstall cycle until MIUI's additional Shizuku permission setting is checked. The [official Shizuku manual](https://shizuku.rikka.app/guide/setup/#start-via-wireless-debugging-start-by-connecting-to-a-computer-the-permission-of-adb-is-limited) recommends the separate USB debugging security option on MIUI; this recommendation does not yet prove it resolves the measured installer rejection. Game was never targeted. |
| Diagnostic export with damaged recovery records | PASS; final build `artifacts/android-diagnostic-export-final-build.log`, eighteen combined private checks in 1.852 s (`artifacts/android-diagnostic-export-final-private-probes.log`). Export no longer loads journals or invokes AtomicFile recovery: base and backup are separate unvalidated records with exact Base64 bytes and exported SHA-256. Corrupt binary records remain byte-identical after export and still block journal loading. Links, oversized records and missing published journals are explicitly reported; valid unpublished initialization remains excluded. Tests exercise the 1 MiB record cap, 8 MiB total raw-byte cap, 256-entry cap, 256 KiB log tail and propagation of destination failure. UI uses this writer for the user-selected document. Actual SAF completion was not exercised by these private checks; no game/fixture mutation or recovery acceptance is claimed. |
| Emergency APK selection with damaged transaction records | PASS; build `artifacts/android-emergency-choice-build.log`, nine private checks in 0.150 s (`artifacts/android-emergency-choice-private-probes.log`). If patch/setup discovery throws, UI requires an explicit retained-APK selection. Normal metadata filters candidates; selection is not content verification. The selected file still passes `RecoveryStore.verify` before installer confirmation and the existing provider gate. Damaged published journals are untouched; no completion/launch permission is granted. Pending emergency intent takes precedence; damaged emergency intent cannot be replaced by fallback. Private probes reject dummy APK bytes, access/linked candidates and empty fallback. No installer opened or game/fixture mutated; actual external-installer acceptance remains open. |
| Fixture update retains data | PASS, one actual Shizuku replacement test in 3.124 s (`artifacts/android-fixture-replacement-ready-probes.log`). No uninstall; the fixed fixture target retains its marker, which is then cleaned. Installed APK read-back exactly matches the original 12,365-byte SHA `1f77892b2142758937113d0522180e6434c27108d4f4f13bc262ecb36d12970d`; receipt `artifacts/android-fixture-replacement-receipts.json`, session `381535829`. This verifies replacement of an existing fixture, not fresh installation or live-game recovery. |
| Fresh fixture installer prompt follow-up | PARTIAL. Subsequent fresh-install/service-loss cycles still report `INSTALL_FAILED_USER_RESTRICTED`, including their finally restoration (`artifacts/android-fixture-installer-unlocked-probes.log`, 31.922 s; `artifacts/android-fixture-installer-prompt-accepted-probes.log`, 31.792 s). The user confirmed missing/rejecting an earlier prompt; immediate USB restoration then succeeded in 4.203 s and installed bytes independently matched the original (`artifacts/android-fixture-installer-prompt-usb-restored.json`). The later filename containing `prompt-accepted` does not prove prompt acceptance. Later USB restoration attempts, including `artifacts/android-fixture-installer-missed-prompt-restore.log`, were rejected again. At this observation the fixture remains absent and restoration is awaiting an attended prompt. No further uninstall cycle is permitted before exact restoration; the live game was not targeted. |
| Desktop control | Git `982130dce99db7f77c0c087830b2b20f23d2033e`; Python 3.12.13; fresh data 1.4.0.2, snapshot `dist/HOK ACE Patcher Data/pristine/20261003-173730`; all 653 source files rehashed against the snapshot |
| Matching normal APK | SHA-256 `b0b08f4a77244d990ea22e4fbde73542028b4b5785d88243b62ac907fbe3fc0a`; stable game certificate verified, debug flag false; recovery file retained |
| DLL-free desktop build, no cycle assets | PASS; 391 staged text tables, 395 applied textures, one skipped prime table, no skipped textures; six numeric package directories match the unique reported IDs |
| Talent control | PASS; 313710 raw bytes, chunk size 307200, two chunks keyed `15A33357ECBFA5CC` and `29157589AC92F155`; raw SHA-256 `7ffab50754b00a1a4f78fcc8b7b97a473781db8e67dbffc88989b98883454b2c` |
| Windows graphics oracle | PASS, catalog-only 86.9 s; same pristine `--game` run 104.4 s, 321 ported + 1 replaced + 1 spliced, zero skipped; the 75 absent entries here refer only to downloaded data |
| Android build | PASS; Gradle 8.9 / AGP 8.7.3 / Kotlin 2.0.0 / Chaquopy 17.0.0 / Shizuku API 13.1.5, ARM64, minSdk 30, compile/targetSdk 35 |
| Installed Shizuku | 13.6.0.r1086.2650830c; started as shell; binder authorization and AIDL binding measured |
| Device boundary instrumentation | PASS for shell UID/context, game APK path/size, fixture binary round-trip and ordinary app denial; descriptor-streamed installed APK matches the control SHA-256; fixed force-stop leaves no game PID. Live-game access/restore sessions passed after the measured timeout fix |
| Fixture installer session | PASS; 7333-byte fixture replayed through create/write/commit, installed hash `e6cd8618fc78842a737d762725e1c34ef8ab993c18ef0ac58b5b77fa13002221`. Explicit session abandonment rejects subsequent commit, preserves installed APK hash/path and binary round-trip. Combined codec/install/abandon/binder probes pass in 8.761 s |
| UserService death | PASS; death callback clears the connected service and the retained binder rejects a new diagnostic call. Isolated 2.467 s and combined probes pass; this stops only the app's own service, not the Shizuku server |
| Android engine imports/core operations | PASS; Python 3.12.12 / `aarch64`, bytecode magic `cb0d0d0a`, 499 catalog tables / 398 texture edits; Android LZ4 wins resolution; real LZ4 and Zstd round-trips pass; Oodle, ASTC and texture decoder imports load |
| Published Maven source/notice follow-up | PASS for artifact inventory, not release clearance. After user continuation on 2026-10-05, all seven matching POM/source-JAR sets download from Google Maven or Maven Central (`artifacts/android-maven-sources/manifest.json`). Auditor rechecks selected binary hashes, published source size/SHA/CRC, equality with six cached POMs, and the seventh JetBrains annotations 13.0 POM declaring Apache-2.0 (`artifacts/android-maven-published-source-inventory.json`). No metadata gaps remain in these seven candidates; modified source is refused (`artifacts/android-maven-source-refusal.json`). Original source-header notices are retained; source identity is distinct from reproducible binary/source equivalence. Expanded companion includes six native sources, seven Maven source JARs and POMs, recipes/notices/provenance, CRC and exact read-back (`artifacts/android-codec-maven-source-companion.zip`). Final debug build and engine extraction/full-codec import PASS, one test in 2.150 s (`artifacts/android-maven-notices-engine-probes.log`). APK audit finds twelve Python distributions, thirty notice/provenance files and eighty-four unchanged native payloads (`artifacts/android-maven-notices-apk-inventory.json`). Broader embedded-runtime/native source inventory, manual notice completeness, application/runtime/catalog distribution and combined redistribution review remain open |
| Resolved Maven runtime inventory | PARTIAL; Gradle task PASS (`artifacts/android-maven-runtime-inventory.log`), seven release-runtime candidates recorded with size/SHA. Offline audit revalidates all seven actual cached binaries (`artifacts/android-maven-runtime-notice-inventory.json`): four Shizuku 13.1.5 POMs declare MIT; AndroidX annotation 1.3.0 and Kotlin stdlib 2.0.0 declare Apache-2.0. JetBrains annotations 13.0 has no cached POM and remains unresolved. None of the seven artifacts or AAR classes JARs embeds a license/notice. Exact source provenance and notice completeness remain open; annotation classes may not be packaged, and Chaquopy plugin-injected/runtime native components are separate. Attempted matching source-JAR/POM downloads were not executed because automatic approval review failed on an out-of-credits workspace; the failure is not a safety rejection, and no alternate route was used |
| Packaged notice/source inventory | PARTIAL; final debug build PASS; actual APK audit inventories twelve Python distributions, twenty-nine notice/provenance files and eighty-four native payloads (`artifacts/android-dependency-notices-final-inventory.json`). Native payload hashes are unchanged; final SDK ZIP alignment check passes (`artifacts/android-dependency-notices-zipalign.log`), without implying physical 16 KiB acceptance. Verified engine assets now retain unmodified Python 3.12.12, Chaquopy 17.0.0, Shizuku MIT, Apache/GPL and NDK toolchain notices plus original leading copyright/license comments from the three hash-pinned codec archives. Provenance and explicit scope are recorded in `android/native/licenses/sources.json`; Shizuku text matches the published POM repository URL at an immutable commit, not yet a version-specific source proof. Full-codec extraction/import check PASS, one test in 1.764 s (`artifacts/android-dependency-notices-engine-probes.log`). Six-source companion regenerated with notices, collector/auditor recipes, original archive hashes, provenance hashes, CRC and read-back verified (`artifacts/android-six-component-notice-sources.zip`). Maven/runtime native dependency inventory, manual notice completeness and application/runtime/catalog distribution review remain open; no release clearance is claimed |
| Android native builds | PASS for original pinned Ooz, ASTC scalar/NEON and texture decoder sources, NDK 28.2.13676358, Android API 24, CPython 3.12.12 headers; experimental wheels and SHA-256 report under ignored `android/wheels/` |
| Private scratch copy | PASS; 656 files verified individually for byte length and SHA-256, 174.855 s; session `files/scratch/control-1402-verified/`; game/APK copied only after explicit user authorization |
| Full Android scratch engine | PASS for `EngineScratchTest#testBuildBothLayers`, 121.209 s; each pristine input and APK rechecked against the desktop control, `builder_dir=None`, empty `cycle_assets`, numeric directories reconciled, append read-back preserved; scan counts and four counters exactly match desktop (391 tables / 395 applied textures / 1 skipped table / 0 skipped textures) |
| Staged file comparison | PASS numerical checks; all 12 outputs fetched and SHA-256 verified. Seven files byte-identical, including both package `1` files and all indices. All entries compared in the five differing shards: 59374 readable assets byte-identical, 192 differing catalog ASTC textures, zero unexpected raw differences; 1396 unreadable in both controls remain unverified. Maximum per-image decoded RGBA mean difference 0.0094021/255, maximum individual channel difference 46; no image exceeds the recorded 2.0 tolerance. This does not replace watched rendering |
| Android graphics oracle | PASS after correcting invalid synthetic ASTC input; isolated instrumentation 121.807 s, checker 120.9 s, 321 ported + 1 replaced + 1 spliced, zero skipped downloaded textures. Original and isolated uncorrected runs SIGSEGV in texture2ddecoder's endpoint reader; valid fixture also passes Windows in 130.4 s |
| Windows binaries excluded | PASS; generated runtime omits two Windows LZ4 `.pyd` files; APK inspection finds zero Windows runtime or research payloads. Updated codec/boundary instrumentation passes (4.181 s); source runtime unchanged |
| Prepared live-game diagnostic | COMPILED; user separately approved this cycle. Opt-in `probeGameCycle` verifies APK hashes, package, signer/debug flags, matching versions, installed normal APK hash and storage. Fixed `--pkg` sessions, game-UID temporary probe, unconditional normal reinstall in `finally`, restored hash/signer/debug checks. This diagnostic exposes no translation write/uninstall operation. Binder/process-loss recovery depends on the verified PC normal APK |
| First live-game diagnostic | PARTIAL; 96.549 s. Game-UID probe passed with matching `1.info` and 4096 bytes, then normal restore hit the 30-second command deadline. Authorized USB `adb install -r installed.apk` succeeded; independent stream/hash probe passed (8.287 s), installed debug flag cleared. Installer writes/commits now have bounded 180-second deadlines with progress logs |
| Live-game diagnostic retry | PASS; 132.245 s. Access APK installed, matching `1.info` read, 4096 bytes round-tripped/removed, normal APK restored and streamed/read-back SHA-256 `b0b08f…fc0a` verified; stable signer and cleared debug flag verified independently. Normal session `1479424385` committed. Game PID 3163 remains alive beyond 90 s and main lobby renders; screenshot `artifacts/android-game-cycle-startup.png`. The existing translation was retained; Android staged output was not applied |
| Stable-key Java RSA/v2 signer | PASS; tiny fixture output is byte-identical to the pre-change Windows control (1.997 s), independently verified by SDK apksigner. Re-signing the 2026631918-byte normal APK on Android takes 42.919 s and reproduces SHA-256 `b0b08f…fc0a` exactly. Android archive parser verifies the stable certificate. This exact APK was already installed and launched in the authorized access/restore control. Full private preparation is accepted below; installation of the newly generated access APK remains open |
| Full APK preparation and reload | PASS, one private test in 146.058 s: actual preparer streams the full approved source, preserves existing normal SHA-256 `b0b08f…fc0a`, generates the stable-key access APK, adopts/verifies protected recovery and reloads its durable receipt. All 1625 decoded ZIP entries match a fresh Windows access control; only `AndroidManifest.xml` differs from the normal APK. Android access SHA-256 `593ec269b36bee255bbbd99870e2b070ffd7a5599651be90faca502fec83547b` is independently SDK v2-verified for Android 11+. The archive bytes differ from Windows; decoded payloads match exactly. No Shizuku binding or installation; this tests an already-converted source, not first-official-install conversion |
| Durable recovery primitives | PASS; Android AtomicFile interruption test preserves unresolved mutation/dirty state and rejects completion. Fixed path tests reject traversal, mismatched package IDs and metadata writes. Private snapshot extraction rejects links/unknown paths and detects changed retained originals. Combined instrumentation: three tests, 1.753 s. No game operations in these tests |
| Recovery cache identity | PASS; full normal APK retained under its SHA-256, metadata/content/manifest/signer revalidated, repeat adoption remains identical, access APK adoption refused. On-device private-storage test 99.774 s; no game installation or data operations |
| Installed recovery pipe verification | PASS; 18.743 s combined shell/fixture check. Coordinator independently hashes the installed APK through a bounded descriptor pipe, then checks installed version, certificate and debug flag. Matches exact normal recovery SHA-256 without another 2 GB disk allocation; no reinstall/game data writes |
| Worker binding lifetime and ownership | PASS; debug build and four real binding/foreground checks in 19.973 s (`artifacts/android-worker-binding-probes.log`). Each foreground connection uses a fresh UUID service tag rather than sharing `hokace-worker`; pinned Shizuku API 13.1.5 bytecode confirms the tag participates in both add/remove requests (`artifacts/android-shizuku-service-args-bytecode.log`). Two simultaneously bound worker owners are tested: closing the first twice cannot kill the second; intentional close never emits recovery loss and later await refuses immediately. Actual own-UserService destruction emits one loss notification, later await refuses immediately, and late callbacks cannot resurrect a closed/failed connection. Binder death is monitored independently of whole-server death; loss wakes connection waiters. Read-only installed-normal/Activity recreation and missing-consent foreground refusal still pass. No game install/data operation. This removes a service-ownership reuse risk; it does not prove the earlier intermittent timeout had this cause or establish full server/process/reboot recovery |
| Foreground activity recreation | PASS for read-only verification: WorkerProbeTest completes exact installed-normal verification while MainActivity is recreated; result persists as `verified`. This does not prove process-death, timeout or interrupted live-write recovery. Combined run has one URI consumer failure and one worker pass, 143.062 s |
| Preparation/recovery UI and saved progress | PARTIAL; preparation now runs in the foreground worker; UI polls AtomicFile progress/results after recreation and offers unfinished-session recovery by date. Cancellation checkpoints and unfinished-recovery refusal run before device reads. Two UI/result checks pass in 20.679 s, including exact installed-normal read-only verification and visible recreated-screen result. Two preparation guard tests pass in 0.025 s. Full foreground preparation, cancellation during signing, recovery chooser execution and process/timeout acceptance remain unproved |
| Update checkpoint and patch request | Final combined run PASS, three tests in 30.821 s; missing confirmation, replay, expiry and changed receipts refused. Earlier dialog/source-guard retry also passes, two tests in 14.427 s: Start is disabled synchronously until the update-finished/game-closed checkbox is checked; Cancel creates no request. Wrong-version or official sources are refused before access. Worker patch input is a one-use request UUID bound to verified preparation identities, not arbitrary APK paths. Live patch invocation remains unaccepted |
| First-setup journal and controller | Final private simulation PASS, three tests in 0.209 s (`artifacts/android-first-setup-controller-final-probes.log`), including stricter stored identity/phase validation; earlier controller run 0.206 s and journal-only one-test run 0.078 s also pass. Separate AtomicFile states retain irreversible data-loss consent, uninstall/install intent, verified normal installation and fresh-update wait. Pending setup blocks preparation and translation. Controller uses the translation coordinator lock, verifies cached recovery/source before removal, and independently verifies normal installation before reporting update wait. Lost uninstall/install replies recover without repeating removal; a different installed app is refused. No translation/counts are reported. Tests use dummy identities and a fake installer: no Shizuku binding, uninstall, install or game-data mutation. Fixed production transport now compiles and is verified separately below; consent request/UI is now connected and checked below; first-official conversion acceptance remains unfinished |
| Fixed first-setup transport and guards | Final build PASS; six combined tests PASS in 26.764 s (`artifacts/android-first-setup-no-replace-probes.log`), earlier expanded run 30.426 s. Actual Shizuku checks discover retained game records, parse user profiles and hash the installed full APK; stale source hash, invalid removal identity and first-install over an existing game are refused. Shared independent installed verifier still matches normal SHA-256 `b0b08f...fc0a`, signer/version and cleared debug flag. Removal accepts only a source SHA for the fixed game, rejects another profile carrying the game, and intentionally omits data retention; this valid removal path has not been invoked. First installation uses explicit `-R` and fixed `--pkg`, with cache content verified by the device adapter. Disposable fixture verifies `-R` refusal and unchanged installed hash `1f77892b...12970d`. AIDL protocol bumped to 7; old UserService instances are replaced on binding. No live game mutation; first-official conversion and consent/worker wiring remain unaccepted |
| First-setup consent/UI/foreground wiring | Final combined PASS, nine tests in 36.427 s (`artifacts/android-first-setup-consent-final-probes.log`); earlier nine-test run 30.913 s and six-test UI/request run 17.153 s also pass. Both data-loss and Scan-to-login controls start unchecked; either alone leaves setup disabled, Cancel creates no request. Fresh-update confirmation also starts unchecked and does not start translation. One-use requests bind source/normal/access SHA and the receipt, expire after 15 minutes, reject changed receipts/replay, and cannot begin two mutation attempts. Consumed consent UUID is saved in the setup journal. Request test revalidates the actual private normal/access APKs but uses synthetic unconverted source metadata: no first-official PKI proof. Real foreground dispatch of a nonexistent consent UUID rejects before creating a setup journal; read-only foreground normal verification still passes after activity recreation. Private simulations cover cancellation before removal and refusal with the unchanged original app; terminal lifecycle callbacks do not rewrite completed journals. Setup/recovery/update actions, pending-setup recovery APK selection and journal export are connected. No valid live setup request or translation was started; actual conversion and full lifecycle/installer recovery acceptance remain open |
| Automatic first-setup restore priority | Final combined PASS, twelve tests in 35.995 s (`artifacts/android-first-setup-auto-restore-final-probes.log`); isolated private recovery/journal PASS, eight tests in 0.738 s. Lost uninstall reply triggers normal installation; lost commit reply verifies the already-installed normal APK without another install. A first installer rejection gets one recovery attempt; repeated rejection stops after two attempts total, retains INSTALL_INTENT/normal-unverified state, and later explicit recovery succeeds. Uninstall count remains one. Changed installed app and newly invalid recovery cache refuse further mutations. Cancellation after removal and failed progress callbacks still reach independently verified normal installation. An unchanged original after refused removal terminates safely without claiming local data recovery. Automatic success reports setup_waiting, no translation/counts, and a plain recovery message. Foreground missing-consent refusal, consent/replay checks, UI cancellation and actual read-only installed-normal/Activity recreation checks still pass; exact normal SHA `b0b08f...fc0a`, signer and cleared debug flag verified. Recovery simulations use a fake installer/dummy source identities; no valid live setup request or translation was started. Initial malformed selector executed no tests and is retained in `android-first-setup-auto-restore-probes.log` |
| First-setup journal publication | PASS; debug build and thirteen combined private recovery/status/foreground checks in 17.354 s (`artifacts/android-first-setup-publication-probes.log`). Initialization writes and syncs a reserved `.creating-<UUID>` directory before publishing and syncing the final UUID directory. Unpublished interrupted initialization is excluded from pending/history and cannot be loaded to authorize mutation; missing published journals still refuse recovery. The returned journal reloads the published path before any uninstall intent. Export uses the same history filter. Tests simulate initialization states in private storage; physical process-death acceptance remains open. Actual read-only normal-game verification after Activity recreation still passes; no live setup or translation started |
| Real fixture installer / service-loss recovery | PARTIAL, one real fixture test fails in 31.815 s (`artifacts/android-fixture-installer-probes.log`). Debug-only service fixes both APK/data targets to `io.github.hokace.fixture`; release APK excludes both fixture service classes (`artifacts/android-fixture-installer-release-boundary.json`). Exact original fixture APK is cached before removal, SHA `1f77892b2142758937113d0522180e6434c27108d4f4f13bc262ecb36d12970d`. Fixture uninstall and actual UserService death/reconnection occur; truncated install is refused. Normal and finally restoration fail, and USB fallback independently reports `INSTALL_FAILED_USER_RESTRICTED: Install canceled by user`. Exact original exported under `artifacts/android-fixture-installer-recovery/e640bb06-4266-4f12-894d-f694a19ca69c/`; After the user enabled installation, USB restoration succeeded (`artifacts/android-fixture-installer-ready-restore.log`); installed fixture SHA-256 independently matches the original exactly. Retry after user readiness still fails with the same Shizuku `INSTALL_FAILED_USER_RESTRICTED` in 32.132 s (`artifacts/android-fixture-installer-ready-probes.log`); USB fallback again succeeds (`artifacts/android-fixture-installer-ready-retry-restore.log`) and independent installed read-back matches SHA `1f77892b...12970d`. Both failed cycles remain partial evidence. Live game is never targeted. Installer failure reporting now retains bounded stdout as well as stderr; failed fixture restoration cannot skip service cleanup. Final debug/release builds PASS; read-only fixture target, fixed-package whitelist, private recovery/journal and actual normal-game foreground verification PASS, twelve tests in 16.505 s (`artifacts/android-fixture-installer-fixed-target-probes.log`). Exact game normal SHA `b0b08f...fc0a`, signer and non-debug state remain verified. This is not full installer-recovery or first-official conversion acceptance |
| Installer failure guidance | PASS, twelve combined status/private-recovery/foreground checks in 17.024 s (`artifacts/android-installer-failure-guidance-probes.log`). Saved worker results explain user-restricted installation, insufficient space, signer conflict and unexpected existing package with the correct setup or patch recovery action; raw errors remain unchanged for export. The last installer code selects instructions when automatic recovery failed differently from the original action. Unknown failures retain their original explanation. Actual read-only normal-game verification after Activity recreation still passes; no fixture install retry, live setup or translation was run. The later user-enabled USB fixture restoration succeeded with an independently matching original APK hash |
| Interrupted file transaction | PASS private fake-device fixture, 0.191 s: fail after index commit/before acknowledgment, retain dirty intent across journal reload, fail again during complete-set rollback, then retry restores original index/shard and Watchdog. Unverified normal APK still blocks completion. Byte rollback has no Python/native codec dependency. Real file adapter acceptance is recorded below |
| Actual fixture file adapter and orphan lock | PASS, 7.329 s: production snapshot/validation/atomic writer runs against the fixed disposable fixture through a debug-only subclass. Full tar/hash validation, wrong-hash refusal, dangling temporary symlink refusal, hidden Watchdog cleanup and complete restoration pass. A second writer remains blocked after the lock-owning shell is killed while its child lives, then proceeds after that child is killed. This tests kernel/command lifetime, not complete live coordinator or Shizuku-server-death recovery |
| Directory durability | PASS; Android journal/cache/preparation paths sync directory entries alongside file contents, snapshot extraction syncs directories after the manifest rename, signer syncs its fresh output and parent. Four private Android recovery tests pass in 2.146 s; fresh signing fixture remains byte-identical to desktop in 0.717 s. No game operations |
| Resource observations | PASS measured fresh offline build: 149.109 s including verification/setup, engine 127.906 s; 149 samples at one-second intervals. Observed filesystem free-space decrease 1616109568 bytes; maximum sampled RSS and process-lifetime high-water RSS 1837764 KiB (about 1.75 GiB); maximum thermal status 0, battery temperature 33.5 C, zero unavailable readings. All twelve staged hashes match the first Android control. This is one workload/device observation, not a full-workflow peak guarantee or sustained thermal acceptance |
| Offline build storage estimate | Debug build and metadata-only Android control PASS, three checks in 19.074 s (`artifacts/android-build-storage-probes.log`). Before work/output creation, coordinator estimates all APK prime extraction, every downloaded package twice (output and staging attempt), and four replacement trees using source descriptor lengths plus catalog payload as growth allowance. It separately retains normal-install reserve and existing 5 percent / 256 MiB margin. Current control estimates 7,497,769,750 additional bytes; with normal APK and margin, 10,000,621,751 bytes required at build start. Desktop metadata control agrees (`artifacts/android-build-storage-desktop-control.json`); duplicate prime files, traversal and wrong package names refuse (`artifacts/android-build-storage-refusals.json`). This is a conservative estimate, not a measured hard upper bound on translation/native temporary growth. Production bridge rehashes a temporary private 2.7 GB snapshot copy and returns the same estimate; its storage and forced-refusal checks pass in a 47.648 s combined run (`artifacts/android-build-storage-copy-probes.log`), whose separate foreground verification fails on a Shizuku connection timeout. The isolated read-only foreground retry passes in 15.329 s (`artifacts/android-build-storage-worker-retry.log`) and verifies unchanged normal SHA/signer/debug state. Temporary copied snapshot is removed by guarded cleanup. An earlier attempt to avoid copying through hard links is refused by Android (`artifacts/android-build-storage-bridge-probes.log`); it is not a passing check. Actual interrupted low-space coordinator, intermittent binding reliability and peak acceptance remain open. The 8 GiB snapshot cap and pre-access reserves are unchanged |
| Recovery space and completion state | Private storage/transaction/journal probes pass: overflow/negative budgets refused, installer recovery reserve included, interrupted empty-stage Watchdog cleanup restores originals, and a verified payload retains its forward-completion marker across final-install interruption. Normal APK verification remains required. Coordinator avoids a redundant installer allocation when the installed normal APK already hashes correctly. Full low-space and installer-failure coordinator acceptance remains open |
| Recovery result counters | PASS three private journal/transaction tests, 0.278 s: four counters persist before apply and survive journal reload/final-install interruption. Completed recovery returns retained counters without importing Python/native codecs; cancelled rollback reports recovered status and omits planned counts. Unresolved recovery cannot produce terminal results. Worker compilation passes; full recovered worker acceptance remains separate |
| Coordinator recovery fault injection | PASS five private coordinator/journal tests, 90.484 s: post-commit write loss, repeated rollback interruption, final normal-install acknowledgment loss and corrupted-original refusal. Uses the real recovery coordinator and actual retained APK bytes with simulated installation, installed identity and game files. No Shizuku binding or live game operations. Failed rollback restores the verified normal APK separately while preserving unresolved data intent; worker reports recovery required and launch disallowed |
| Restart applied-layer audit | PASS across the six passing checks of a seven-test run (133.308 s) and corrected changed-layer retry (one test, 27.393 s). Retained applied manifest is reconstructed from verified inputs/output and durably saved. Forward recovery reopens access, checks current hashes and restores normal. Changed simulated live data is refused, preserved without rollback writes, and cannot produce completion or launch permission |
| Static native page alignment | Source-built dependency variant PASS: all 84 libraries have 16 KiB ELF load alignment; SDK 35 zipalign `-c -P 16 4` also passes. Original repository-wheel variant has six failures (LZ4 three, Zstandard two, FreeType one). Reports `android-aligned-native-inventory.json` and historical `android-native-alignment.json`. Physical 16 KiB loader acceptance remains unproved |
| Source-built dependency pipeline | PASS, two tests in 141.805 s with source-built LZ4 4.3.2, both Zstandard 0.22.0 bindings and FreeType 2.9.1. Core codec operations and full both-layer offline build retain 391 tables/395 applied textures/one skipped table/no skipped textures. Earlier compression-only variant passes two tests in 142.092 s and all twelve staged hashes match the retained Android control. No live game writes |
| Full coordinator orchestration | PASS, two private tests in 700.46 s: real `run()` streams a complete snapshot of 653 pristine files and four synthetic Watchdog files, builds both layers, applies all twelve staged files and restores simulated normal identity. A post-first-write acknowledgment loss exercises complete-set rollback, including empty Watchdog directories. Default 8 GiB snapshot cap and production storage reserves remain unchanged. All twelve stage hashes match the first Android control; all 653 source files remain unchanged. Installation, game transport and installed verifier are simulated; no Shizuku binding or live game operations |
| Coordinator/foreground foundation | Private full-run and recovery acceptance pass; existing converted-install path includes immutable recovery identity, complete streamed snapshot/hash validation, normal restore before build, fresh DLL-free staging, live input revalidation, per-file intent/read-back, Watchdog cleanup, complete-set rollback and final installed identity verification. Game file commands use a kernel flock so orphaned writers serialize with recovery. Non-exported dataSync foreground worker owns its Shizuku binding independently of Activity and records timeout/disconnection recovery state. Preparation, recovery and converted-install confirmation are connected to UI; their full live execution is not accepted. The coordinator has not executed a live patch or rollback; lifecycle acceptance, actual first-install execution and emergency recovery remain unfinished |
| Release gate | NOT PASSED; production UI/foreground lifecycle, actual-transport coordinator recovery and live Android-generated translation acceptance remain unfinished |

Local evidence is ignored: `artifacts/android-control/control.json` includes catalog/runtime and
staged hashes, source identities, the summary, runtime import inventory and Talent keys.
`artifacts/android-control-build.log`, `android-control-graphics.log`,
`android-control-graphics-catalog.log`, `android-full-build.log`, `android-native-build.log`,
`android-scratch-transfer.log`, `android-all-probes.log` and `android-scratch-probes.log` retain
commands' results, including the superseded failures. On-phone results remain in the private
verified scratch session: `build.log`, `graphics.log`, `metrics.json`, `staged-hashes.json` and
`out/device_patch_summary.json`. Do not delete this session before retrieving those results.
Collected comparison inputs are `artifacts/android-staged-hashes.json` and
`artifacts/android-device-patch-summary.json`; native evidence is `artifacts/android-native-crash.log`
and `artifacts/android-exit-info.log`. The USB-debugging authorization was restored by the user,
so result collection subsequently succeeded.
Corrected oracle evidence is `artifacts/android-oracle-valid-fixture.log`,
`artifacts/android-graphics-valid-fixture.log` and
`artifacts/android-control-graphics-valid-fixture.log`; its private session
`oracle-valid-fixture` links only to the already verified scratch game's copy.
Full comparison is `artifacts/android-comparison.json` / `android-comparison.log`;
fetched outputs remain in `artifacts/android-staged/`. Stream/fixture evidence is
`android-stream-fixture-probes.log` / `android-stream-fixture-device.log`.
The opt-in diagnostic build and ordinary codec/fixture checks are
`android-game-cycle-build.log` / `android-final-feasibility-probes.log`.
APK preflight identities are in `artifacts/android-game-cycle-inputs.json`;
normal/access ZIP record inventories differ only at `AndroidManifest.xml`.
First live-cycle evidence: `android-game-access-transfer.log` (69.942 s),
`android-game-cycle-probes.log`, `android-game-cycle-device.log`,
`android-game-cycle-usb-restore.log`, `android-game-cycle-restored-probes.log`.
The timeout fix compiles in `android-game-cycle-timeout-build.log`; retry evidence is
`android-game-cycle-retry-probes.log`. Private `game-access-1402` retains the verified access
APK and links to the original verified normal/game inputs.
Retry installer progress is `android-game-cycle-retry-device.log`; launch evidence is
`android-game-cycle-launch.log` / `android-game-cycle-startup.png`.
Signing evidence: `android-signing-desktop-verify.log`, `android-signing-probes.log`,
`android-large-signing-probes.log`. Recovery foundations: `android-journal-probes.log`,
`android-recovery-primitives-probes.log`, `android-recovery-store-probes.log`;
coordinator compilation: `android-recovery-store-build.log`.
Read-only pipe proof: `android-recovery-pipe-probes.log`; foreground compilation:
`android-worker-build.log`. Worker/service interruption behavior remains unaccepted.
Emergency URI provider, installer confirmation/log-export UI and shared four-counter/result
state code compile. URI consumer instrumentation encountered MIUI background/KeyguardLocked
activity denials, then a test-only anonymous ResultReceiver class-loader crash. The callback is
now parcelled into the framework ResultReceiver type. The unlocked-screen retry passes in
54.021 s: the fixture reads all 2026631918 bytes through the granted URI with the expected
normal-APK SHA-256; writable descriptors are refused and the read grant is revoked afterwards.
Evidence is `artifacts/android-recovery-uri-unlocked-probes.log`. Emergency installer completion
remains unverified. The earlier combined run's independent read-only WorkerProbeTest passes
Activity recreation; its URI failure is superseded by this isolated consumer pass.

Emergency restoration now persists an AtomicFile intent, syncs its file and parent directory
before launching the public installer, and retains the normal APK SHA plus a unique attempt ID.
Retrying the same pending APK reuses its request; switching APKs while pending is refused.
The installed-normal foreground action binds verification to that request. Only a successful
full installed APK/hash/manifest/signer check resolves it, with a second request-ID check before
committing success. Failure, cancellation or process interruption leaves verification pending.
The UI displays the saved warning after recreation and log export includes the record. This
separate APK record never resolves dirty package intents, advances setup, or reports translation.
Opening the installer takes the shared coordinator lock while publishing its intent, refusing an
active patch/recovery. A pending request blocks new patch and first-setup mutation before device
use; existing recovery remains available. Final build PASS (`artifacts/android-emergency-restore-lock-build.log`).
Twelve private intent/guard/first-setup recovery tests PASS in 0.681 s
(`artifacts/android-emergency-restore-guard-private-probes.log`), including refusal before any
device call and installer-intent refusal while the coordinator lock is held. Earlier three
private checks PASS in 0.108 s (`artifacts/android-emergency-restore-private-final-probes.log`).
Initial combined run is partial: three private passes and two foreground failures in 122.941 s
(`artifacts/android-emergency-restore-probes.log`): Shizuku stopped and Activity cannot resume.
After user readiness, the new emergency foreground request test PASS, including actual installed
normal APK verification and Activity recreation; the separate baseline Activity test then fails
to reach RESUMED. The ready combined run is one pass/one failure in 64.057 s
(`artifacts/android-emergency-restore-ready-worker-probes.log`). This verifies a seeded private
request against the already-installed normal APK, not an actual public installer return.
Actual public installer-return and physical process-death acceptance remain open. No game
installation or data write was run.

The separate fixed-fixture physical app-death cycle now PASS in 15.016 s
(`artifacts/android-process-death-fixture-final-retry-cycle/report.json`); its fresh recovery
instrumentation passes one test in 5.584 s. The harness observes app PID 25025 alive after a
durably saved write intent and a real fixture index rename, force-stops only the feasibility
app, observes its process absent, then starts a new instrumentation process. Before rollback,
the real Shizuku adapter verifies the mixed layer: changed index, original shard and other
files. The new process reloads the journal with dirty packages and unresolved write intent,
then production `GameFileTransaction.rollback` restores and verifies all five original files
and the empty `Watchdog/src` directory. Final journal remains RESTORING/normal-unverified:
completion without independently verified normal APK is refused. No APK installation is
performed. Fixture APK stays exactly SHA `1f77892b2142758937113d0522180e6434c27108d4f4f13bc262ecb36d12970d`;
owned fixture files and marker are removed, with host-side cleanup verification. The test uses
a synthetic journal phase sequence, small disposable files and the real fixed-fixture file
adapter; it does not prove the full foreground coordinator, live-game or APK restore cycle.
The host refuses active patch/recovery services, unfinished published patch/setup journals
and pending emergency APK verification before starting instrumentation.

Earlier fresh fixture cycle PASS in 14.141 s
(`artifacts/android-process-death-fixture-fixed-cycle/report.json`). The first killed-app case
failed its recovery ownership assertion because test setup redirected the marker before
creating `files`; the five retained mixed files were independently matched against their
manifest before repairing that one marker. Recovery of the same case then PASS in 8.750 s,
one instrumentation test in 6.167 s (`artifacts/android-process-death-fixture-recovery/`).
The original failure remains under `artifacts/android-process-death-fixture-cycle/`.
Adding idle preflight initially refused before mutation due an exec-out quoting error
(`artifacts/android-process-death-fixture-final-cycle/report.json`); corrected argument
quoting is used by the final passing run. Build logs are
`android-process-death-fixture-fixed-build.log` and `android-process-death-fixture-final-build.log`.
Later discovery-only build PASS (`android-process-death-fixture-discovery-build.log`);
default instrumentation skips the two-phase test without explicit host arguments. The host
also refuses inconsistent terminal patch journals and a pending AtomicFile backup of the
emergency restore record. These guards do not broaden the physical fixture result.
Shizuku server death/revocation, screen-off, reboot, low space, installer restoration and
full-coordinator physical interruption remain separate acceptance gates.

Patch-session initial publication is now atomic too: `SessionJournal.create` writes and syncs
a reserved `.creating-<UUID>` directory, renames it to the final UUID, syncs the parent and
reloads the published journal before returning it to the coordinator. Unpublished empty,
partial or fully written drafts never authorize mutation and are excluded from pending/history.
Preparation, both consent stores, patch/first-setup coordinators, recovery selection, recovery
APK selection and diagnostic export share the same discovery helpers. A missing/damaged
published journal is refused rather than hidden. Loading also bounds file size before reading,
refuses linked published paths (including dangling directory links), validates required recovery,
engine and mutation state, and refuses terminal journals with unresolved recovery.

Final private publication/journal/transaction/setup/emergency checks PASS, 22 tests in 2.058 s
(`artifacts/android-session-publication-final-private-probes.log`); earlier 21 tests pass in
0.743 s before the dangling-link check. Tests verify draft refusal, corrupt published-session
refusal before device calls at every mutation entry point, malformed/missing stored fields,
false completion, oversized journals, and linked directories. Final build PASS
(`artifacts/android-session-publication-final-build.log`).
The physical fixture app-death/rollback cycle with this production journal version PASS in
15.282 s, recovery instrumentation one test in 6.007 s
(`artifacts/android-session-publication-process-death-cycle/report.json`).
It confirms new-process load of the published unresolved intent and exact five-file/Watchdog
restoration; APK and game remain untouched. Initial-write interruption states are simulated
in private directories; physical interruption during the rename/publication itself and full
foreground coordinator interruption remain unaccepted.
After the first performance cleanup, phone `/data` had 5237244 KiB available and conservative
coordinator preflight refused another large snapshot. Subsequent verified scratch compaction
freed enough space for the full private coordinator acceptance below. Neither observation is
a measured production peak-space requirement.
Whole-set fault injection is `android-transaction-probes.log`; foreground/URI combined results
are `android-worker-uri-probes.log` and MIUI/callback errors are retained in
`android-worker-uri-device.log`. Latest framework callback correction compiles in
`android-recovery-callback-build.log`; its corrected consumer passes in the isolated unlocked run above.
Streamed manifest-only APK preparation and SHA/manifest/certificate cache receipts initially
compiled in `android-apk-preparation-build.log`. Full private generation/reload now passes;
the newly generated access APK has not been installed. Shared counters now come from
`tools/patch_summary.py`, re-exported by Windows;
the retained summary still reports 391 / 395 / 1 / 0. Codec configuration and storage refusal
run before access installation. Fixed first-official source/profile preflight, hash-guarded
removal and absent-only normal-install endpoints now compile with a dedicated device adapter.
They are now connected to a one-use consent request and explicit first-setup UI. No valid
game uninstall has been run. Installation recovery never repeats removal; an unchanged original
app can terminate a refused/interrupted removal after independent verification, without claiming
deleted data was recovered. Both local-data-loss and Scan-to-login acknowledgments start unchecked.
The foreground action consumes the bound request, and its UUID is retained in the setup journal.
After new game downloads finish, the separate setup checkpoint verifies the normal APK and
unblocks preparation; a fresh preparation then enters the usual converted-install patch flow.
Setup errors now make one automatic recovery attempt before returning from the worker.
The controller reloads durable intent and revalidates cached recovery, checks any installed app
before retrying installation, and never repeats removal. Persistent failure retains the journal
for explicit later recovery. Progress-display failure cannot prevent a normal-app restore.
This passes private simulations; actual first-official conversion and interruption/recovery
through the real installer remain unaccepted.
First installation explicitly supplies `-R`: omitting `-r` still defaults to replacement in
[Android 12's package-manager implementation](https://raw.githubusercontent.com/aosp-mirror/platform_frameworks_base/android12-release/services/core/java/com/android/server/pm/PackageManagerShellCommand.java).
The phone's own help confirms the option (`artifacts/android-package-manager-help.log`).
A disposable-fixture install with `-R` is rejected as `INSTALL_FAILED_ALREADY_EXISTS`, with
its installed APK hash unchanged (`artifacts/android-first-setup-no-replace-fixture.json`).
Custom-codec source companion `artifacts/android-custom-codec-sources.zip` contains three
SHA-pinned original archives, build recipe, existing notice inventory and canonical GPL text;
archive contents are read back. Other dependency/application notices and sources remain open.
Real file-adapter proof is `artifacts/android-file-fixture-probes.log`; the corresponding build
is `artifacts/android-file-fixture-build.log`. Production keeps its fixed game target; only
`src/debug/FixtureFileService.kt` substitutes the disposable fixture for file operations.
Initial actual-command measurement found `flock: Bad file descriptor`; explicitly passing FD 9
fixed acquisition, but a grouped shell body still released the lock when its parent died.
`GameFileLock` now execs the protected shell with FD 9 explicitly inherited. The orphan-child
test verifies both the blocked interval and subsequent writer completion. The writer also
rejects dangling temporary symlinks before opening them. Watchdog cleanup recreates the fixed
directory, clearing hidden files too, and syncs directory entries; restoration syncs created
directories and ancestors. Updated Shizuku binding/private transaction regression passes two
tests in 1.850 s (`artifacts/android-file-adapter-regression-probes.log`). No live game files
or APKs were changed by these fixture and read-only tests.
Resource observation is `artifacts/android-performance-probes.log` (instrumentation 149.176 s)
and `artifacts/android-performance-retained/`: metrics, control, summary, stage hashes, build log
and cleanup receipt. `RunMetrics` also observes future coordinator runs. RSS high-water values
cover the whole process lifetime; sampled disk deltas can include other applications and miss
subsecond peaks. No absolute production storage/RAM bound is claimed. The research cleanup
tool validates the performance UUID and canonical app-private targets, exports/read-backs all
evidence, requires stage hashes identical to the retained control, then removes only generated
work/out; approved source links, input data and protected recovery remain retained.
`StorageBudget` adds checked arithmetic, 5-percent-or-256-MiB margin, and simultaneous normal
installer/file-write reserves to preparation, snapshot/extraction, apply and rollback checks.
The snapshot cap remains conservative at 8 GiB; full build-work estimation is still unfinished.
Recovery pre-verifies an already-installed normal APK to avoid allocating another installer copy
after an offline build exhausts space. Journaled `patch_payload_verified` distinguishes full
forward recovery from rollback/cancellation after the final normal install is interrupted.
Empty stage manifests can still require Watchdog rollback. Private acceptance is
`artifacts/android-storage-probes.log` and `artifacts/android-recovery-completion-probes.log`;
the final combined storage/transaction/journal run passes four tests in 0.282 s. These proofs
do not substitute for fault injection through the full coordinator.
Recovery counter evidence is `artifacts/android-recovery-results-build.log` and
`artifacts/android-recovery-results-probes.log`. `PatchWorkerService` persists the journal's
terminal recovery result instead of overwriting every successful recovery with `verified`.
`verified` remains the read-only normal-APK check's outcome.

Coordinator recovery evidence is `artifacts/android-coordinator-recovery-build.log` and
`artifacts/android-coordinator-recovery-probes.log`. `CoordinatorRecoveryProbeTest` isolates
the coordinator's files directory, reads the approved normal/access APKs without duplicating
them, and streams installer inputs through a fake device. Its in-process installed verifier
is injected only by tests; application calls retain independent installed-APK pipe and manifest
verification. Recovery does not start Python. A separate durable `recovery_normal_intent`
allows emergency normal restoration without clearing a failed package-write intent. Damaged
originals are rejected before changing that intent, and a verified normal APK alone cannot
resolve inconsistent data or grant launch permission. This is recovery-path acceptance with
simulated transport. Full private `run()` orchestration is now accepted below; actual
transport and process/server loss remain unproved.

Full orchestration evidence is `artifacts/android-full-coordinator-build.log`,
`android-full-coordinator-probes.log` and `android-full-coordinator-retained/`.
`FullCoordinatorProbeTest` uses the actual coordinator, full approved APK descriptor streams,
complete snapshot extraction and both-layer engine. Its isolated context borrows pristine
inputs read-only; fake file writes allocate and verify full output bytes in private scratch.
The success journal is `0188ec38-1d92-4e6d-a268-6ae0fd6611f7`; the fault/rollback journal is
`ef14718f-58b7-460e-bc0a-1acd1dfab43a`. Success retains 391 / 395 / 1 / 0; cancelled rollback
omits planned counts. Terminal receipts are retained after removing only verified test outputs.
Observed run metrics are 302.866 s success and 302.193 s fault, with free-space decreases
7477182464 and 7477055488 bytes respectively. Maximum sampled RSS is 1664940 KiB;
process-lifetime high-water RSS is 1821524 KiB, thermal status 0 and battery temperature
37.7 C. These deltas include fake override copies and exclude actual installer allocation;
they cannot establish the production peak budget.

Full preparation evidence is `artifacts/android-apk-preparation-final-probes.log`,
`android-apk-preparation-final-export.log`, `android-apk-preparation-access-signature.log`
and `android-apk-preparation-retained/`. Passing fixture
`e35858b5-ffdf-4fe6-b308-2db85cde3658` retains preparation receipt
`5b6215d9-b501-49f8-b587-33a25c8afedf`. Its access hash is identical to the separately
exported SDK-verified artifact from fixture `1909e078-43a5-4b87-98f6-1982e9c0d30c`.
Both device and independent Windows decompression/hash inventories agree for all 1625 entries.
SDK verification uses `--min-sdk-version 30`: default verification also requires v1 signing
for the game's older declared minimum and fails with missing `META-INF/MANIFEST.MF`;
Android 11+ is the patcher's supported range and the generated APK uses v2 signing.
The passing run observes 133.626 s within metrics, an 8164605952-byte free-space decrease,
202944 KiB maximum sampled RSS, 226596 KiB process-lifetime high-water RSS, thermal status 0
and battery temperature 33.7 C. This includes four simultaneous APK-size allocations and
engine extraction; it remains one device/workload observation.

The initial preparation test failed in 220.478 s because the bridge unnecessarily rewrote an
already-normal stable-key APK, changing its identity to `6b82774e…15b5e32`. The bridge now
copies that APK unchanged only when the manifest already matches and its signer is the stable
key; other sources still follow manifest rewrite/signing. The access APK is derived from the
prepared normal file. A 351.776 s retry passed payload/receipt checks but failed a test cleanup
guard that compared Android's `/data/user/0` and `/data/data` aliases literally. Canonical
parent containment and explicit symlink refusal fix that guard; the final complete test passes.
Failed copies were individually rehashed and removed only after retaining receipts. The
accepted test removes its duplicate source after verification, retaining the access file and
protected recovery. No APK was installed into the live game, and no live game data changed.

Preparation/recovery UI evidence is `artifacts/android-preparation-recovery-ui-state-build.log`,
`android-preparation-recovery-ui-probes.log`, `android-preparation-guards-probes.log` and the
final recovery-label compilation `android-preparation-recovery-ui-label-build.log`.
Preparation uses the worker's independent binding and cancellation checkpoints before/after
large operations. An unfinished journal prevents preparation before reading the device.
Cancellation may wait for the current copy/signing operation to reach a checkpoint; interrupted
private preparation files remain retained. Atomic worker-state writes are serialized, and late
progress/success cannot replace timeout state after the worker retires. `WorkerStatus` labels a
retained running record as last saved progress rather than evidence of a live process; unresolved
recovery hides planned counts and asks the user to keep the game closed. Activity polling stops
while paused and resumes after recreation. A date-based chooser starts the existing recovery
worker for a selected unfinished session. That chooser and full foreground preparation are
compiled but not device-accepted. The converted-install patch checkpoint is now connected;
initial conversion is still unavailable.

Update-checkpoint evidence is `artifacts/android-patch-request-probe-build.log`,
`android-update-checkpoint-probes.log`, `android-update-checkpoint-source-build.log`
`android-update-checkpoint-final-probes.log` and `android-update-checkpoint-combined-probes.log`
(all three tests pass in 30.821 s). The initial UI check found a brief enabled
Start button before Android delivered the dialog's OnShow callback. Button disabling and
listeners now run synchronously after `show()`, before returning to the event loop; cancellation
is asserted after Android's queued dismissal. The final complete UI/source guard run passes.
`PatchRequestStore` retains an AtomicFile confirmation bound to preparation UUID, receipt SHA,
normal/access SHA and a checked update-finished/game-closed acknowledgment. It expires after
15 minutes and is durably consumed before coordinator entry. Repeat claims, changed receipts,
unfinished recovery and first-official conversion are refused. Claim reload rehashes actual
normal/access APKs and requires the current engine identity. The foreground worker accepts only
this request UUID for patch start; it no longer accepts caller-supplied normal IDs/access paths.

Converted-source preflight independently verifies the installed original APK before access,
while retaining the prepared normal APK for restoration. This preserves the optional manifest
rename when a converted source still has an older label. Source and recovery must share version
and the stable signer, and neither may be debuggable. Version/signer refusal is device-tested
with an unavailable Binder and missing access file; the label-changing positive path remains
unaccepted. Existing direct coordinator tests retain the default normal-source overload.
These tests only read protected/private APK copies or cancel UI confirmation. No live worker
patch was invoked, no game APK was replaced and no game data changed.

`tools/research/prepare_android_workflow_space.py` exported/read-back the first twelve Android
outputs and metadata to `artifacts/android-workflow-retained/`, rehashed all pristine/rerun
inputs, and removed only verified disposable work/output and duplicate scratch APKs.
The original scratch normal APK now links to the independently verified protected recovery
cache. Pristine game inputs, access APK and PC recovery material remain intact.
`tools/research/restore_android_control_stage.py` subsequently restored all twelve archived
outputs through the token-authenticated loopback receiver and independently rehashed every
file before publishing `control-1402-verified/out`. Evidence is
`artifacts/android-control-stage-restore-harness.log`. Earlier restore attempts found no
`exec-in` receiver acknowledgment, a raw shell-stdin copy truncated at its first 0x1a byte,
and a base64 transfer timeout; those failed attempts do not prove an OEM tar defect.

Review identified that an earlier durable payload-verification marker cannot prove the current
layer after restart or an external update. The applied manifest now uses AtomicFile plus file
and directory sync. Forward recovery reconstructs its expected hashes from verified originals
and staged files, reopens matching access, validates the current full layer, then restores normal.
A mismatch retains recovery-required state and does not overwrite externally changed files.
Evidence is `artifacts/android-forward-recovery-build.log`,
`artifacts/android-forward-recovery-probes.log`,
`artifacts/android-forward-recovery-retry-build.log` and
`artifacts/android-forward-recovery-retry-probes.log`. The seven-test run has six passes and
one test-adapter failure: its expected live-layer refusal was wrapped in RuntimeException
instead of preserving IllegalStateException. The adapter now preserves runtime exceptions;
the isolated changed-layer retry passes in 27.393 s, including unchanged-data/no-new-write,
normal-restored and launch-disallowed assertions. The other six passing checks establish final
acknowledgment-loss audit, corrupted-original refusal, repeated rollback and journal/transaction
regressions. No full coordinator build/apply or actual restart was exercised by these fixtures.

On 2026-10-04 pinned upstream source builds replaced the five misaligned LZ4/Zstandard
bindings and FreeType in the complete-codec configuration. Versions remain 4.3.2/0.22.0/2.9.1;
upstream source is unchanged. `build_compression_wheels.py` preserves both Zstandard bindings
and explicitly configures the upstream CFFI generator's Android preprocessor; its first attempt
failed on missing Unix compiler settings in the Windows host. `build_freetype_wheel.py` uses
SDK CMake 3.22.1/NDK 28.2.13676358, API 24, position-independent source archive plus explicit
16 KiB shared linking. Original and rebuilt FreeType have the same `libfreetype.so` SONAME
and libc/libdl/libm/libz dependencies. Its feature selection follows the Chaquopy recipe.

The default `-PfullCodecs` now requires these three local dependency wheels alongside the
three graphics wheels; an early comparison run selected them with `-PalignedCompression`.
The minimal diagnostic build remains a repository-wheel baseline. Full source-built evidence
is `artifacts/android-compression-build-retry.log`, `android-freetype-build.log`,
`android-aligned-native-build.log`, `android-aligned-native-inventory.json` and
`android-aligned-native-probes.log`. Both-layer build engine time is 118.852 s; the surrounding
two-test run is 141.805 s. Measured free-space decrease is 1627836416 bytes, sampled RSS max
1679904 KiB, process-lifetime high-water RSS 1869372 KiB, thermal status max 0 and battery
temperature max 34.5 C. These samples are one observation on the existing Android 12 device,
not an upper bound or a physical 16 KiB loader proof.

`artifacts/android-aligned-native-retained/` exports source/control/result hashes, metrics and
build logs. All twelve staged files match the first Android control byte-for-byte. Only the
successful session's generated work/out were pruned after verified export; inputs and normal
recovery remain. Final default-build evidence is `android-native-dependency-final-build.log`,
`android-native-dependency-final-inventory.json` and `android-native-dependency-final-probes.log`:
84/84 aligned libraries and two passing codec/font checks in 1.982 s. The additional probe
round-trips LZ4 frames, confirms the CPython Zstandard C backend, and renders a nonempty glyph
mask with Pillow/FreeType 2.9.1. Optional CFFI runtime and physical 16 KiB acceptance remain
separate; the pipeline uses the verified C backend. The six-component source companion
`artifacts/android-six-codec-sources.zip` passes original-archive hashes, CRC and full read-back.
Its scope is these components; complete application/runtime redistribution inventory remains open.

The user reports a second Xiaomi device running Android 15 with the AOSP-based PixelOS custom
ROM. It is available for later platform testing; its model, ABI and actual page size have not
been inspected. This adds a distinct ROM/platform path, not another hardware OEM. Android 15
does not establish 16 KiB loading. The source-built dependency APK now fixes all six static
alignment failures, but this device's actual loader/page-size acceptance remains open.
On 2026-10-05 the user reports that phone is unavailable now. The prepared platform/codec
harness is validated only on the existing 4 KiB Xiaomi; do not close newer-device or 16 KiB gates.
Durability verification is `android-durable-directories-probes.log` and
`android-signing-durable-probes.log`; fresh signer output is `signing-rsa-1/java-signed-durable.apk`.

On 2026-10-04 `RerunProbeTest.testAlreadyEnglishHasNoDuplicateAppendOrFileDrift`
passes on the phone in 142.47 s (`artifacts/android-rerun-copy-probes.log`). A fresh private
scratch input combines the pristine layer with the first Android build's twelve staged files.
Every rerun output matches its already-English input hash; all pristine and retained first-build
files are rehashed unchanged. Android denied hard links in the initial probe; ordinary copies
and an APK symbolic link succeed. This is offline idempotence evidence, not a live-game rerun.
The Windows frozen application was rebuilt with Python 3.12 and passed `--selftest` against
the pristine downloaded dump, with `selftest.json` reporting `ok: true`. Evidence is
`artifacts/android-port-windows-build.log`, `artifacts/android-port-windows-selftest.log` and
`artifacts/android-port-windows-selftest/selftest.json`. This self-test does not supply the APK;
the earlier both-layer control remains the coverage comparison.

### Measured implementation corrections

- AAPT transparently decompresses a `.gz` asset and strips its suffix. Generated copies now use
  a `.payload` suffix, with unchanged bytes and original names restored only after verified extraction.
- AAPT's default directory filter omits Python `_backends` directories. The spike disables this
  filter so its verified resource manifest matches the actual packaged files.
- Archspec's filesystem-relative CPU JSON needs `extractPackages("archspec")`; without it the
  ASTC import fails before loading the NEON extension.
- Applying `-fms-extensions` globally collides with Ooz's `_rotl` helper under NDK Clang. That flag
  now follows the texture decoder's own build configuration only; upstream sources stay unchanged.
- The ordinary-app denial can occur before the `run-as` process starts. EACCES is an expected
  result, rather than a failed fixture test. The UserService round-trip itself passed.
- Both PAX and USTAR stdin transfers through this phone's Toybox tar truncated the scratch data.
  A passing transport exit was not evidence of a complete copy. A localhost-only instrumentation
  receiver now bounds the session/file counts and lengths, verifies SHA-256 per file, and acknowledges
  each successful write. It is absent from the main application; Internet permission is debug-only.
- The next device read was temporarily rejected because automatic approval review lacked credits.
  A retry after the user's “Continue” passed review but the phone reported `ADB unauthorized`.
  USB debugging must be authorized again to retrieve results; this is separate from Shizuku permission.
- The graphics oracle's synthetic ramp bytes were not valid ASTC blocks. A fresh process and
  line-buffered log isolated the native crash to check 5. Encoding a known background instead
  preserves the independent byte-range checks and passes both Windows and ARM64. Native decoder
  behavior on malformed input remains outside this proof.

### Immediate continuation

The deliberate permission-denial foreground probe and the post-enable independent normal-APK
verification now both pass. HOK ACE authorization is restored. Permission revocation during a
live patch remains a separate acceptance gate.

The application now includes the MIUI USB-debugging security option in user-restricted installer
guidance. Final debug/test build PASS (`artifacts/android-miui-security-guidance-build.log`);
two private worker-status checks PASS in 0.021 s (`artifacts/android-miui-security-guidance-probes.log`).
The installer code and raw recorded errors are unchanged by this guidance update.

1. The fresh Shizuku fixture/service-loss cycle now passes after user confirmation of both MIUI
   installation/security-debugging options. Exact installed fixture bytes are independently verified.
   Preserve the failed earlier cycles and continue the separate worker/server-loss acceptance;
   the tiny fixture does not prove large-game installation or first-official conversion.
2. Retain the verified normal game APK and USB fallback. Build-work estimation, private coordinator
   success/rollback, journal publication, foreground read-only verification, emergency selection
   and bounded diagnostic export are implemented and measured. Their narrow proofs do not accept
   a complete live patch or its interrupted installer recovery.
3. Complete the open acceptance gates below. Prepare a concrete live test and obtain its separate
   authorization before applying Android-generated translations or removing an official game.

### Same day: the Windows signer's RSA callback (standalone app)

- **Android signing adapter (2026-10-03).** `apk_tools.sign_v2` accepts an optional RSA callable
  and DER public key; its default still loads the existing PKCS#8 key through cryptography.
  Crypto imports now occur only in that default branch. ZIP rewriting and the v2 digest/block
  construction stay shared. The old implementation, new default and injected desktop RSA output
  are byte-identical on the disposable fixture control (SHA-256 `eeb33a4e…26d3854b`), and
  SDK `apksigner verify --verbose --print-certs` independently verifies v2 and the stable certificate.
  The Android port delegates the one RSA operation to Java; its separate device proof is recorded
  in `android-shizuku-patcher.md`.


## 2026-10-04 — Summary accessors shared with Android

On 2026-10-04 the three summary accessors moved unchanged into `tools/patch_summary.py` so
Android and Windows classify the four results identically. `patcher_core` re-exports the existing
names, preserving the GUI API. Python 3.12 import/control check returns 391 text tables, 395 applied
textures, one skipped table and zero skipped textures; accessor identity matches the shared module.
The frozen application was rebuilt with `.venv/Scripts/python.exe app/build_exe.py` and passed
`--selftest` against `dist/HOK ACE Patcher Data/pristine/20261003-173730/game`;
`artifacts/android-port-windows-selftest/selftest.json` reports `ok: true`. Build and self-test
logs are `artifacts/android-port-windows-build.log` and `artifacts/android-port-windows-selftest.log`.
The self-test covers the downloaded dump without an APK input.


## 2026-10-05 — Indonesian device report: four bugs, three causes

Reported on the Indonesian build (1.4.0.2, Xiaomi `f15a72e`). Each verdict below is a pushed build,
14/14 files read back on the phone, normal APK `29b3ee7e…` restored, screens watched.

- **Effect Card filter showed `通用`** (chip, filter button, section title). Not a table: the Lua script
  `9BD30F0DF58B1FBF` (package `10`, prime-only) hard-codes `name = "通用"` for a card with no faction
  (`CardClassifyCriterionEffectCardType:vClassIdToDescriptor`, id -1). The faction labels around it come from
  `6649BBDD0B5C956F`, which was already translated. Fixed by `extra_text.SCRIPT_LABELS`, appended to package
  `10`'s override copy (`MountPackage 10, override … succeed`); the chip reads **General** on the phone.
- **Armed Power kept `-大河流域-` on its band.** The catalog's three "neither layer" edits are effect-card band
  edits whose payloads are shared by 7-8 cards each. A census of package `15`'s 1994 card-shaped textures
  (404x564 ASTC 4x4) against the bands of the 299 catalogued cards found exactly three uncatalogued cards at
  mean difference 0.01-0.02, one per missing edit and each matching that edit's payload group; the next
  closest is 0.38 (44 blank-band cards). `962747E1E5B73A93` is Armed Power → `884E0B4581F47CF7`;
  `C71FEF8D6BE03BBF` → `89C771ECFCDC7FBE` (Sunset); `29B6B1724CC28DE0` → `197CC5393D16E3CB` (Three Kingdoms).
  `mobile_graphics.DEVICE_REVISIONS`; package `15` now applies 302 textures; the band reads **Riverlands**.
- **Announcement screen lost its back arrow and title** (the system back key then offers to quit the game).
  `UINewsMainClass:InitUI` evaluates `PBDataManager.ResHelpSystemCfgDataBin.Get(NEWS_CENTER)` before it
  builds the header, and `B5D856BFDF22400D` — the allowlisted "rule pages" — *is* `ResHelpSystemCfgDataBin`
  (fields ID, Title, TabCount, TabData…). Build A = the fixes above with only that asset left out: header back
  ("< pengumuman"). Strictly A also added the script and three textures, neither on this screen.
- **`/未翻译UI/QTSFailureTips` popup after every match.** `GameplayClass:vOnPostLeaveGameBattle` shows
  `Localize.GetString("QTSFailureTips")` when the C# `Doctor.QtsFailure` flag is set ("QTS exception, ask the
  user to restart"); the key has no string anywhere, hence the raw path. Not a broken file: QtsVFS logs no
  read error during the match and `Watchdog/BrokenList.db` stays empty. Build A (three config bins still
  rewritten): popup in 2 of 2 matches. Build B (all `SAFE_ASSETS` left out): no popup. Not bisected further
  at the user's choice, so `SAFE_ASSETS` is empty.
- The game's own logging is off in release (`dc.Log.ShowLog(False)`); `[QTS_LOG]` still reaches logcat under
  `Unity`, and the main buffer is only 256 KB, so a match has to be streamed live
  (`adb logcat -v time Unity:V GCloud:V '*:E'`), with a reconnect loop — USB dropped twice in one evening.
- The stored 32-hex MD5 at the head of these bins is **not** `md5(rest of the bin)`, so resealing is still
  unknown. `ResData.ResActivityHelpSystemCfgDataBin` and `ResNBGuideTipCfg` "Does NOT exist" lines are the
  game's own (absent from the pristine dump and the APK too).
- Machine: `/data/local/tmp` held 6 GB of 09-28 research APKs (`exp2c2.apk`, `osgame_exp2_crcpatch.apk`,
  `osgame_gadget.apk`, `frida-server`); with 4.2 GB free the normal-APK restore failed with
  `INSUFFICIENT_STORAGE`, leaving the debuggable APK installed. Deleted with the user's approval (10 GB free).
  A cycle script must keep the restore inside `finally` for the access install itself too.



## 2026-10-05 — Android app: first full live patch, and the fixes before it

### The live patch (Xiaomi M2007J3SG, data 1.4.0.2)

The user reports a successful full patch from the Android app. Read-only retrieval of its worker result, session journal, build summary and resource metrics confirms a completed live snapshot → build → apply → normal-APK restore cycle on the Xiaomi M2007J3SG / MIUI Android 12, using game data **1.4.0.2**. Evidence: `artifacts/android-live-patch-success-20261005.json`; session `8a804248-73fd-4b29-89f7-95fdca95f79c`. No new patch, installation or game-data write was performed while collecting this documentation evidence.

| Result | Recorded value |
|---|---|
| Worker / journal | `complete` / `COMPLETE` |
| Applied translation | 391 text tables; 395 textures across six packages |
| Known skipped content | One prime-only text table refused by the append encoder; zero skipped textures |
| Committed package files | 12 index/shard files in packages `1`, `15`, `19`, `20`, `21`, `1050016095` |
| Final safety state | `normal_verified=true`, `patch_payload_verified=true`, `packages_dirty=false`; no pending mutation or normal-restore intent |
| Retained normal APK SHA-256 | `29b3ee7e5a0d21de7d1282d704416402d341b651da95af2eeb5b274c818defdc` |
| Snapshot | 1,990,685,775 payload bytes; 501 files and 289 directories |
| Coordinator duration | 382.265 seconds (about 6 minutes 22 seconds) |
| Sampled free space | 11.39 GB initially; 5.25 GB minimum; 6.14 GB observed decrease |
| Sampled memory / temperature | Maximum sampled RSS 2,215,200 KiB; process high-water RSS 2,332,424 KiB; maximum battery temperature 38.0°C; thermal status 0 |
| Additional candidate assets | None (`cycle_assets=[]`); existing catalog/allowlist only |

This closes the first successful normal-path live coordinator cycle on the measured Xiaomi, including cached APK reuse, measured storage budgeting, updater-directory extraction and the foreground automatic flow. It does not establish a complete translation, watched-screen visual acceptance, first-official conversion acceptance, a repeat patch on the newly translated layer, deliberate live failure injection, another OEM, Android 15/16 KiB pages, or a cable-disconnected release cycle. Resource observations are one run, not minimum device requirements or guaranteed storage needs. The existing 391/395 coverage and one-table gap are unchanged.

### Corrections that preceded it (recorded with the 2026-10-05 commit)

Snapshot updater-directory correction: actual Xiaomi run fails at extraction with `ValueError: Unsupported package path`; worker then reinstalls and independently verifies normal APK recovery before reporting error. The saved archive inventory has 790 entries, including 84 previously unrecognized empty directories under `packages/builtin/Merge` and `packages/builtin/CleanCopy`. No file entry is outside the old allowlist. The Python reader now permits only these two directory roots and one unsigned 32-bit package-ID child; files under them, arbitrary nested names, traversal and links remain refused. The native writable-file policy is unchanged. Errors now include the rejected package path. Five offline regression cases pass, and all 790 actual archive member names/types validate (`artifacts/android-snapshot-path-regression.json`). APK-cache provenance no longer requires the current translation engine hash: independently verified APK hashes/versions/signers/debug flags remain the cache gate, so this Python-only update reuses the saved APKs instead of creating a new preparation. Engine preflight still runs for a patch. Full-codec debug build and six existing host storage checks pass (`artifacts/android-snapshot-path-final-build.log`); the updated APK was installed after confirming the failed worker retired. A standalone cache-only worker returns `prepared` using the same existing preparation and normal identity after the engine update, explicitly reporting no new APK copies (`artifacts/android-snapshot-fix-cache-receipt.json`). No patch/apply was launched during this fix.

Actual cache-only Xiaomi verification: app update installed with data retained. A fixed `prepare` operation launched under the app UID (UI automatic flow unarmed) reuses preparation `63afb12f-087f-48d1-9f30-e4bc1553a57a`, independently streams/verifies the installed normal APK, reports no signature conversion, and creates no new preparation folder. Initial hard-link attempts are denied by phone policy; private symbolic references succeed. Final pass rehashes each candidate and shared target before durable atomic replacement and reports 8.1 GB reclaimed. Free space becomes 13,403,295,744 bytes (`artifacts/android-cache-reuse-device-receipt.json`). Recovery normal/source/access paths remain; immutable content is retained, not regenerated or discarded. Standalone cache verification does not arm continuation, install the access game APK, or write game data. A second standalone preparation also returns `prepared`, loads the shared APKs through full manifest/hash checks, selects the installed normal identity (no first-setup conversion), and leaves exactly the same three preparation directories with no new APK copies (`artifacts/android-cache-reuse-repeat-receipt.json`). This verifies reuse after consolidation; the separate confirmation instrumentation probe remains unrun. Final APK is `artifacts/dev.halixm.hokacepatcher.apk`.

Cache/storage retry correction: the user reported repeated APK preparation and a 13.3 GB free-space refusal after downloading the game. The app-private inventory showed three preparation folders totaling 12.17 GB, plus a 2.03 GB normal recovery APK. The recorded refusal was 13,275,216,396 additional bytes with only 5,326,036,992 available, before any patch session/game access installation. Preparation previously always created a fresh UUID directory, and snapshot preflight reserved a fixed 8 GiB. Preparation now verifies/reuses matching cache content before storage allocation, retains historical source identity separately from the current installed source, and binds patch confirmation to the selected source. Byte-identical immutable APKs are durably linked (hard link or private symbolic reference to an immutable retained target) without dropping recovery paths, including per-session access files (space-checked copy fallback). The coordinator reserves installer recovery space first, then measures game files/directories under the existing lock after access installation and reserves archive plus extraction plus normal-APK install space. Any refusal uses existing restoration handling. The 8 GiB maximum and offline build/write reserves remain intact. Full-codec build, six existing host checks and Android-test compilation pass (`artifacts/android-cache-storage-build.log`, `artifacts/android-cache-storage-final-build.log`). Actual Android measurement command against tiny app-private synthetic files yields a 4,608-byte tar safely below the 16,792,809-byte budget (`artifacts/android-snapshot-estimate-shell-check.json`). Dedicated cache test APK installation was cancelled by MIUI; no instrumentation pass is claimed. At this checkpoint live patch/restore with the revised budget was unverified; the successful 2026-10-05 cycle (same entry) exercises its normal path.

The main screen now shows a scrollable live activity log, refreshed by the existing one-second status poll. Worker state retains the latest 40 timestamped progress/error messages (each capped at 2,000 characters), including terminal results, so reopening the activity preserves recent progress. Each admitted worker operation clears its history; scrolling up pauses automatic following until the user returns to the bottom. No synthetic percentage or device operation was added. Full-codec debug build and existing six host storage checks pass (`artifacts/android-live-progress-build.log`). After the user reconnected the Xiaomi, ADB confirmed no patcher service was running and installed the updated APK successfully with existing data retained. On-device log display during a live patch remains unverified; no patch or game operation was started.

### Remaining acceptance audit (2026-10-05)

| Requirement | Current evidence | Proof still required |
|---|---|---|
| Reliable OEM installation and restoration | Existing-fixture replacement and latest fresh Shizuku/service-loss cycle pass with exact installed read-back after both MIUI options were confirmed; earlier user-restricted failures retained | Reliability through the full large-APK worker/install/restore flow, including actual installer interruption; no broad OEM claim from the tiny fixture |
| Permission denial / stopped Shizuku | Deliberately denied foreground verification refuses before binding; post-enable actual normal verification passes. Connected foreground own-UserService loss, preserved intent and fresh retry pass; actual stopped-server failure and owned intent recovery recorded | Permission revocation and stopped-server recovery through the full supported patch workflow, without false completion |
| Complete mobile workflow | Full both-layer private coordinator success and rollback pass with simulated installation/transport | Actual Android-prepared access APK installation, full live snapshot/build/apply/normal restore, exact installed and pushed hashes; separate live-cycle authorization |
| Emergency public installer | URI consumption, durable intent and foreground independent verification pass separately; damaged-record selection/export private checks pass | Actual user-assisted public installer completion followed by saved-request verification; pending package rollback must remain pending |
| Lifecycle / interruption matrix | Actual app-process death at a fixed fixture file boundary and byte rollback pass; connected foreground read-only verification handles own-UserService death and fresh retry | Full patch worker process/server loss, revocation, screen-off, reboot, low-space and installer interruption across the real supported flow |
| First official conversion and updates | Consent, journal, restore-priority and transport simulations pass; current game is already converted | Separate data-loss authorization, actual differently signed official source, independently verified installation, full update and subsequent patch |
| Translation screens / repeat patch | Offline 391 tables / 395 applied textures and rerun parity; existing game UI predates Android output | Authorized watched `prime-rebuild.md` screens after Android output, prime-only checks, live rerun and repair acceptance |
| Native/device/resource acceptance | All 84 static native alignments pass; current 4 KiB Xiaomi offline codec/resource observations pass | Physical 16 KiB loading, Android 15 foreground behavior, actual device ABI/page size, another hardware OEM, complete-workflow peak/resource evidence |
| Distribution | Pinned component sources/notices and seven Maven source identities inventoried | Complete embedded-runtime/native inventory, manual notice/source completeness and application/runtime/catalog redistribution clearance |
| PC-free release gate | Development prototype and retained USB rescue; no live Android translation applied | A user completes installation, Shizuku startup, supported patch and verified non-debuggable game launch without PC/cable; usable interrupted-run recovery |

None of these remaining rows is closed by private tests or static alignment alone. Coverage counts
have not changed, so the translation coverage ledger remains unchanged.

## 2026-10-05 — Indonesian language: offline build findings and the device cycle

### Build findings

- The user supplied only `catalog.json.gz` and `mulai_game.png`. The catalog turned out to be a drop-in for
  the English one rather than a new format: `adaptive.load_catalog(folder)` reads `folder/catalog.json.gz`,
  and the `.blocks`/`.assets` files are catalog edits, not text.
- Two textures draw START GAME in package `19`. Which one the lobby uses cannot be read from the data, so
  both are re-drawn; they are the same pixels, so one render serves both.
- No BC7 encoder is installed (only `texture2ddecoder`'s decoder), so the converter carries a small mode-6
  encoder and re-encodes only the blocks the sprite touches. The device never sees BC7 — the texture pass
  decodes it and re-encodes ASTC — so its job is only to carry the render into the catalog's format.
- The user asked whether the token terms could be fixed in the catalog. They cannot: `translate_table`
  requires matching placeholders, so a pre-expanded target trips `placeholders_changed` and the record is
  dropped (`resource-token-expansion.md`). The terms became a per-language table instead.
- **Measured gap: game-shipped English stays English.** The Indonesian catalog translates Chinese
  sources (`unique`) and re-targets only the 29 750 `english_updates` rows the English catalog already had.
  Records the game itself ships in English have no row, so `translate_table` leaves them as they are:
  20 228 of 324 905 records in the staged tables (6%) are English text the English catalog maps from a
  Chinese source the Indonesian one also translates — mostly package `1`'s prime-only tables
  (`C40FFFB4C9180D66` alone holds 4522, e.g. "AI impersonates avatar 1181"). The fix belongs in the
  catalog (more `english_updates` rows), not in a pass here.

### Device cycle

**Device cycle (2026-10-05, Xiaomi M2007J3SG `f15a72e`, Android 12, game data 1.4.0.2)** — the phone
already carried the English patch from the Android app's live run, so the cycle followed `prime-rebuild.md`'s
device test loop with the Indonesian build rather than a normal app run (which would have changed no text;
see the Indonesian record's language-switch row). Evidence: `artifacts/indonesian-device-cycle-20261005.log`, `artifacts/indonesian-lobby-20261005.png`,
`artifacts/indonesian-popup-20261005.png`.

| Step | Result |
|---|---|
| Installed game APK | `29b3ee7e…` — not the cached `installed.apk` (`b0b08f…`): the two differ only in `AndroidManifest.xml`, all 1625 other entries (every prime package included) identical, signed with the project key, not debuggable. The phone's own APK was used as the restore target and the access APK built from it |
| First attempt, staged from the 10-03 pristine dump | **aborted before any write**: the phone held 731 package files against the dump's 653 — the game had downloaded more under the same `1.4.0.2` label, so a push from the dump would have reverted it. Normal APK restored and verified |
| Build base | the phone's own layer, with the six English-patched packages (`1`, `15`, `19`, `20`, `21`, `1050016095`) put back to the dump's copies: in all six every asset outside the translation is byte-identical to the dump and the only extra entries are our own appends, so the game had not touched them |
| Indonesian build on that base, `--apk phone.apk` | 391 tables, 395 textures, the same six packages; `append_skipped` the one known table. The newly downloaded packages hold no catalog content |
| Push | fresh backup matched the base except exactly the six packages; 6 packages written, Watchdog cleared, on-phone read-back **12/12** SHA-256 match; normal APK restored (`29b3ee7e…`, no `DEBUGGABLE` flag). Rollback material kept in `dist/HOK ACE Patcher Data/id-device/` (`device-backup-2.tar`, `access-phone.apk`, `phone.apk`) |
| Launch | game alive past 80 s (PID 11908); logcat has no QtsVFS error, fatal signal or `IsPrebuild` line; the session was still logged in |
| Lobby | **MULAI GAME** on the start button; Indonesian labels (Toko, Harapan, Top-up Pertama, Peringkat, Kartu, Kesejahteraan, "Undang ke tim", "2 hari 3 jam", "Jangan tampilkan hari ini"). Labels still in English — Menu, Event, Trading Post, Growth Path, Battle Pass, Precious Prayer, Lineup, Chessplayer — are the Indonesian catalog's own values for those sources |

### Device report and fixes

**Device report and fixes (2026-10-05, evening)** — walking the screens after login turned up four
bugs. Three were never Indonesian-specific: the English patch has them too.

| reported | cause | fix | device verdict |
|---|---|---|---|
| Effect Card type filter shows `通用` | hard-coded in the Lua script `9BD30F0DF58B1FBF` (package `10`, prime-only) | `extra_text.SCRIPT_LABELS`, appended | chip reads **General** |
| one effect card (Armed Power) keeps `-大河流域-` on its band | its catalog edit `884E0B4581F47CF7` is carried under `962747E1E5B73A93`; two more cards likewise | `mobile_graphics.DEVICE_REVISIONS` | band reads **Riverlands** |
| `/未翻译UI/QTSFailureTips` popup after a match | the client's QTS-failure notice, raised while three rewritten config bins are in place | `SAFE_ASSETS` emptied | 2 of 2 matches with them, 0 of 1 without |
| Announcement screen has no back arrow or title | rule pages `B5D856BFDF22400D` is `ResHelpSystemCfgDataBin`, read before the header is built | withdrawn from `SAFE_ASSETS` | "< pengumuman" with its back arrow |

Two builds were pushed, both staged from the phone's own layer with the six patched packages restored to
the pristine dump: A (both fixes, rule pages withheld) and B (A with every `SAFE_ASSETS` entry withheld).
B is byte-identical to what the committed code stages. Final counts: **388 text tables, 398 textures**,
one known table refusal. Evidence: the entry above, *Indonesian device report: four bugs, three causes*.


## 2026-10-06 — Android app: worker timeout on a MediaTek ROM, diagnostic trace, storage reclaim

### Worker connection timeout

Worker connection timeout on a second phone (2026-10-06): a user's friend got `Shizuku worker connection timed out` on four `prepare` attempts while the Shizuku app showed the server running (exported `hok-ace-recovery-log.txt`: the worker's last message comes 20 s after `Preparing verified recovery material`, and the activity never logged `Shizuku UserService connected`). Shizuku's `ServiceStarter` hands the new user-service binder back through the **Shizuku app's** content provider (`moe.shizuku.privileged.api.shizuku`, call `sendUserService`), not the server. If the provider is null it logs `provider is null` and exits with no retry. So a phone that will not start the Shizuku app in the background loses the handoff silently, while `pingBinder()` still succeeds. That fits the report and the earlier intermittent Xiaomi timeout, but no device log has confirmed it yet. The wait is now 45 s for a slow cold start. The timeout message carries the Shizuku version and uid, the phone's make, model and Android version, and the wait, so the next exported log identifies the phone. The home screen now tells the user to allow Shizuku to run in the background and keep it in Recents. Verified only by compiling: debug and release Kotlin builds and the unit tests pass. Not verified on the affected phone.

Measured on the affected phone (2026-10-06): the background-start guess above is **not** the cause there. The phone is an Infinix X6853 (XOS, MediaTek, Android 16 API 36), running Shizuku 13.6.0 as uid 2000. The new trace shows the bind issued at 12:15:15.475, no binder by 45 083 ms, and the server still answering pings. No user-service process appeared. Running Shizuku's own starter by hand (`CLASSPATH=<Shizuku apk> app_process64 /system/bin ... moe.shizuku.starter.ServiceStarter --package=dev.halixm.hokacepatcher --class=...PrivilegedDeviceService`) exits 1 after 0.4 s: `unable to start service`, caused by an NPE at `LoadedApk.makeApplicationInner(LoadedApk.java:1536)`. The phone's own `framework.jar` shows that line is MediaTek code: `Application.getProcessName().equals(mPackageName)` guarding `ResOptExt.preloadRes`. It runs for any non-system package, and the process name is null in a Shizuku user-service process. Shizuku's `UserService.create` calls `makeApplication(true, null)` before it loads the service class, so no code in this app runs and any Shizuku user service fails on this ROM. Upstream reports: RikkaApps/Shizuku#2048 (Transsion), #2561 (Android 16), #1198 (MediaTek); no upstream fix. This phone hides app and Shizuku log lines from logcat, so the app's own trace file was the only usable record.

### Own-starter fallback

Own-starter fallback (2026-10-06, device-verified on the Infinix):
- **Connection order.** `WorkerDeviceConnection` still asks Shizuku for the user service first. After 10 s with no binder it also launches `ShellServiceStarter` through Shizuku's shell-process API (`Shizuku.newProcess`, private in API 13.1.5 and reached by reflection): `CLASSPATH=<this APK> exec app_process /system/bin --nice-name=<pkg>:worker dev.halixm.hokacepatcher.ShellServiceStarter <token> <authority>`, passed as `sh -c` positional arguments rather than spliced into a string.
- **Skipped step.** The starter constructs `PrivilegedDeviceService` directly. It needs no Context, so it skips the `makeApplication` step that crashes.
- **Handoff.** The starter hands the binder to `WorkerBinderProvider` through `getContentProviderExternal` and `IContentProvider.call`, the same handoff Shizuku's own starter uses with its manager. Three gates protect it:
  - the provider is guarded by `INTERACT_ACROSS_USERS_FULL`, which only the shell holds;
  - `call` refuses any caller but uid 2000;
  - each connection's random token is single use and registered only while that connection waits.
- **First binder wins.** A late binder from the other path is refused. The starter exits when the app's client binder dies, and `close()` destroys it.
- **Remembered per phone.** The working path is saved under the ROM fingerprint plus the Shizuku server and app versions, so the next run on this phone starts the fallback at once. A new ROM build or Shizuku release tries Shizuku's starter again.

Measured:
- By hand from adb (uid 2000) with a dummy token, the starter loads, builds the service and reaches the provider, which answers `SecurityException: Unknown or used worker token` (exit 1 in 0.87 s; Shizuku's starter died there with the NPE).
- In the app, Start → prepare: no Shizuku binder after 10 016 ms, fallback launched at 10 028 ms, binder at 10 323 ms (`worker attached as uid 2000`). Preparation then completed (`prepared`, `requires_signature_conversion: true`; `prepare_game_apks` took 144.6 s). On close the starter exited with code 143 and left no worker process.

The first-setup consent that follows was left for the phone's owner, so no install or game-data step has run through this path yet. The Xiaomi path, where Shizuku's starter works, is unchanged in code but was not re-run.

### Diagnostic trace

Diagnostic trace (2026-10-06): the earlier export could not tell this phone apart. It held only untimed UI messages and the last 40 worker messages, and stack traces existed only in logcat. `DiagnosticTrace` now writes `trace.log`, rotated to `trace.log.1` past 1 MB. Each line has a timestamp, pid and tid, and errors carry full stack traces. It records:
- UI taps, home-screen changes and Activity lifecycle;
- Shizuku binder and permission events;
- worker start, progress, results, timeout and destruction;
- each step of the worker's Shizuku binding, with elapsed milliseconds;
- timing for every engine call;
- uncaught crashes.

It is evidence only: nothing reads it back, and a failed write is ignored. "Export diagnostic logs" adds:
- an environment section: app and build type, device, Android and ROM properties from a fixed allowlist, memory, battery-optimization and background state for this app and the Shizuku app, the Shizuku server's version, uid, SELinux context and permission, and the game's version and debuggable flag;
- the app's last 20 process exits from `getHistoricalProcessExitReasons`;
- per-folder storage use;
- the `build.log` and `metrics.json` of the three most recent runs;
- this app's own logcat, the last 5000 lines.

The trace and the build logs come after the recovery records, so the 8 MB export limit never drops a journal for them. Verified by compiling the app and the Android tests; not yet exported on a phone.

### Storage reclaim and build estimate

Storage reclaim and build estimate (2026-10-06): users reported running out of space after the first check had passed. Three causes, all in this app's own files. (1) Nothing removed a resolved session's bulk: every completed or cancelled run kept its game-data copy (about 2 GB on the 1.4.0.2 layer), `work/` and `out/` forever, so each repeat run started roughly 4 GB shorter. A session that reaches `COMPLETE` or `CANCELLED` now keeps only `journal.json`, the hash lists, logs, `snapshot/manifest.json` and `out/device_patch_summary.json`; the coordinator clears its bulk at the end of the run or recovery, and clears every earlier resolved session before a run's first budget. Rollback and forward recovery read only an unresolved session's files, and a damaged journal is left alone. (2) The saved official APK (`preparations/<id>/original.apk`, about 2 GB) was kept although nothing reads it after the normal and access APKs are derived; reuse, first setup and recovery go by the receipt's identity. `ApkPreparation.releaseUnneeded` deletes it once the installed game is verified as the stable-key normal build: after first setup installs the normal app, and at the start of every patch run. The same pass deletes every preparation folder whose receipt names another game version (its access APK, about 2 GB each): access is installed only over a normal build of the same version, and a new version prepares its own. The run's own preparation, a folder whose receipt will not read and anything a retained APK path links to (an unresolved session's access APK, a deduplicated copy) are kept, and it skips while a preparation runs. Recovery APKs in `recovery/` are not touched. (3) The offline-build estimate reserved every downloaded package twice and the whole APK prime, 7.50 GB on the 2.72 GB control whose actual build left 1.62 GB (`out/` 0.99 GB, `work/` 0.63 GB, `artifacts/android-control`). `build_storage.estimate` (schema 2) now reserves, twice, only the packages that hold a catalog table, texture, device revision, allowlisted or script asset, and extracts only the APK packages whose catalog content the downloaded copy lacks, as `add_prime_only` does: 2,668,538,356 bytes on the same control (prime index 37.7 MB, prime extraction 588.7 MB, staged 916.6 MB twice, replacement work 208.9 MB). On the 2026-10-05 live run, the build check reserved 6.04 GB plus installer space while the lowest sampled free space showed about 4.14 GB used from build start through the apply installs. `work/` is deleted once the build stages, before both apply installs. The snapshot check also reserves the latest completed run's schema-2 build estimate, so a copy that fits is not followed by a build that cannot. The build step still checks its own measured estimate. Verified offline: Kotlin and Android-test compilation, the six `StorageMessageTest` checks, and the estimate against the desktop control. Not yet verified: a device run, the updated `BuildStorageProbeTest` numbers on the phone, and the interrupted low-space path.

## 2026-10-06 — Android visual theme and its interface-language follow-up

Verification on 2026-10-06:

| Check | Result |
|---|---|
| `android\\gradlew.bat -p android :app:assembleDebug :app:assembleDebugAndroidTest -PfullCodecs --offline` | PASS; final incremental build completed in 44 seconds |
| Whitespace check on changed tracked UI files | PASS |
| Deliverable | `artifacts/dev.halixm.hokacepatcher.apk` copied from the successful full-codec build |
| Visual and existing `GuidedHomeProbeTest` runtime check | Not run: Medium_Phone_API_36 emulator repeatedly refused installation with `device is still booting`; connected physical phone was offline |

No phone or game operation was performed. Visual acceptance, including large-font layout,
remains unverified. The temporary headless emulator was stopped after the failed installation attempts.

Follow-up (interface language, Shizuku installation and logs):

| Follow-up verification, 2026-10-06 | Result |
|---|---|
| Full-codec app and test APK build | PASS, 54 seconds; Kotlin and test sources compiled |
| Changed tracked UI files whitespace check | PASS |
| Connected Xiaomi activity-service check | No patcher service running before installation |
| `adb -s f15a72e install -r` app update | Success, existing app data retained |
| Separate test APK installation | Refused by phone: `INSTALL_FAILED_USER_RESTRICTED: Install canceled by user`; not retried |
| Runtime interface and route probes | Not run because test APK installation was refused; behavior remains runtime-unverified |

The updated full-codec deliverable is `artifacts/dev.halixm.hokacepatcher.apk`.
No game patch, game installation, Shizuku uninstall, or game-data write was started.


## 2026-10-08 — Diamond Frenzy Effect Cards print raw `#23F7...` refs: the other ten card dictionaries

Reported on the Indonesian build installed by the Android patcher (Infinix X6853, session `c1a2e7d8`,
388 tables / 398 textures); the user says the English build shows the same. Encyclopedia → Diamond Frenzy →
Kartu Efek: every grid caption and the detail pane's name and description are raw refs
(`#23F7C87B1B68DA1C#`, `#23F7CDBFA1846C57#`), while the tabs and the "Terkait" line are translated.

- **Cause: the 2026-10-03 Talent Card failure, on the other card dictionaries.** Both refs are defined in `28D9F8B02CAA94E2`
  (600 767 B, 2 chunks x 307200; `41B38BE39A60C211` is a 1.2 MB asset that references them). Each game mode
  carries its own copy of the card dictionary under its own ref prefix, and the relocation pass enlarged the
  chunk size of the ten that are not the Talent one. Offline Indonesian build on the 1.4.0.1 dump
  (`cache/base-1401`): `28D9F8B02CAA94E2` and `A336359CD92A858E` 600 767 → 658 309 B at chunk size 331 776
  (2 chunks); `666DC40230B31A30`, `F628F40CE23D983E`, `42E8DB43608C2FF1`, `9BE81CD52C660467`,
  `27BBF8CDFFFA177F`, `C4E32B49AE8B7FFB`, `5EB61A0269CD8550`, `04F21C6735D0D555` ~277 KB → ~319 KB at
  319 488 / 323 584 (1 chunk). Prefixes `#23F7` `#8E55` `#A40D` `#0977` `#9344` `#BF5A` `#75CA` `#1632`
  `#31CF` `#BCDE`; `C059EA43719099F1` (`#BE08`) was the only one already fixed.
- **Keys minted offline, user-authorized.** One throwaway one-asset `Builder.build` per dictionary with the
  staged bytes at chunk size 307200, flag `0x50001`. Every chunk index the device already has reproduced its
  device hash1 (11/11), the Talent dictionary reproduced exactly `15A33357ECBFA5CC` / `29157589AC92F155`, and
  every build read back byte-identical. The new keys are `device_extensions.NATIVE_CHUNK_KEYS`.
- **Offline verification.** Indonesian and English fresh builds: all eleven at chunk size 307200 with native
  keys (3 chunks for the two 600 KB dictionaries, 2 for the rest), no non-standard chunk size left in package
  `1`. Repair path: a build over the old broken output repairs ten dictionaries and its package `1` is
  byte-identical, asset for asset, to the fresh build.
- **Owed: the device verdict** for the ten new dictionaries (Diamond Frenzy Effect Cards first), and the
  Android APK rebuild that carries the fix (no Android SDK on the machine that made it).

### Same day: 1.5.0.1 on the phone, catalog fixes, an Android 15 preparation failure

- **Device verdict for the card dictionaries.** The phone moved to data 1.5.0.1; a USB run through
  `patcher_core` (same `build_patch` as the Android engine) staged all eleven at 307200 with their native keys
  (keys of 1.5.0.1's chunks matched the minted ones). Diamond Frenzy's Effect Card grid and detail pane now read
  as text (screenshot of Build Snowman's tile and name). One more enlarged chunk remains, on the **append** path:
  `218D140500F68F37` (prime-only hero skill text, `#CE46` refs, 259 450 → 311 786 B at chunk 315 392). Not fixed.
- **1.5.0.1 rewrote card texts the catalog keyed by their old wording** (`+3`→`+4`, `3/5/7/9`→`3/6/9/12`,
  `+10`→`+{0|10}`…), so those rows stay Chinese. A rough scan of package `1`'s catalog tables found ~1300 distinct
  Chinese values left, ~100 of them near-identical to a catalog source. Only the ones the user reported are fixed.
- **Indonesian catalog fixes**, re-applied over each upstream catalog by `tools/research/apply_catalog_fixes.py`:
  `棋手` Chessplayer (upstream wrote Pemain), `传承` Inheritance, `阵营祝福` Faction Blessing, Yao's Combine keyword
  link, and the 1.5.0.1 wording of Shared Fortune, Inheritance and Build Snowman.
- **Android 15 (Infinix X6851) fails APK preparation** with `Prepared APK version/signer/debug identity differs`
  on game 1.1.1 (774472), three retries, 18 GB of unfinished preparations left behind. The normal APK passed
  `requireRecovery`, so the access APK failed; the game manifest has **no** `android:debuggable`, so access gets the
  attribute inserted, which Android 16 on the X6853 honours. Cause not yet measured: the Android build now names
  each differing field and Android's vs the manifest's debuggable view, and removes unfinished preparations.
- **Android build.** JDK 17 + SDK 35 live outside the repo (`..\toolchain`). A clean Gradle build reproduced the
  installed APK's three dex files byte for byte, so the sideload APK is the installed build with `classes3.dex`
  and the engine assets replaced, signed with a new key in `artifacts/android-sideload-key/` (not the original
  debug key: installing it over the original build needs an uninstall).

### Same day: the Indonesian catalog review

- **Catalog review and remediation (2026-10-08).** A review of the Indonesian catalog found its ~1 069
  reviewed strings sound and much of the rest unvetted machine translation: Quranic verses and Tafsir
  commentary injected into skill and rule descriptions, context-blind false friends, `≥`/`≤` corrupted
  to `£`, and drifting terms (`Kerusakan` beside `Damage`, the typo `Chesplains`). `c64281e` purged 52
  hallucinated entries with curated ones, replaced the false friends, restored the symbols, normalized the
  terms and shortened two lobby labels that wrapped or clipped (`Pemain`, `Hadiah`), validating all 39 011
  entries; `90c952b` purged the remaining hallucinations and kept the Talent and combat-stat terms in
  English; `9a265ff` added `tools/research/apply_catalog_fixes.py` so the fixes survive an upstream
  re-import. The standalone review doc that drove this was folded into the Indonesian record's [S2].


## 2026-10-09 — Transsion phones: a Dual App profile, then a missing game

Unlistable profile on two Transsion phones (2026-10-09), the same failure in two users' exported `hok-ace-recovery-log.txt`: an Infinix X678B (XOS, Android 14 API 34 build `250217V838`) and a TECNO KL7 (HiOS, Android 14 API 34 build `260701V1096`), both with Shizuku 13.6.0 as uid 2000, game 1.1.1 / 774472 and language `id`. On each, `prepare` succeeds with `requires_signature_conversion: true`, then `first_setup` stops twice (about 32 s in on the Infinix, about 65 s on the TECNO) with `Device command failed (255)` and `java.lang.SecurityException: Shell does not have permission to access user 999` from `pm list packages --user 999`; only the framework line numbers differ between the two builds. On the TECNO, `pm list users` names it as `UserInfo{999:Ruang Ganda:1010} running` (the Dual App profile; flags `PROFILE | INITIALIZED`), and the refusal is AOSP `UserController.handleIncomingUser`'s shell check, which fires only for a target user carrying `DISALLOW_DEBUGGING_FEATURES` (the ` ...handleIncomingUser:14469 ...` caller line after the message, `:14398` on the Infinix, is that check's `Debug.getCallers(3)`). So shell cannot name user 999 in any `--user` command, while `dumpsys package` and `pm uninstall` with no `--user` (all users, -1) never reach that check. `requireNoOtherGameUsers` failed before any removal; the game stayed installed and unchanged. The TECNO user's own report confirms the cause on that device: switching Dual App off left user 999 `running`, and patching succeeded only after `pm remove-user 999`. The UI turned that into the Shizuku-permission advice because the raw error contains "permission", although Shizuku was working. On both phones a later `verify` against the prepared normal APK reported `Installed APK stream is incomplete`: the installed app was still the original, which is shorter than the normal one, so it was a different app rather than a truncated read. Fix, unit-tested offline (`app/src/test/.../FirstSetupProfileTest.java`) but **not yet device-verified**: when `pm list packages --user N` fails with exactly that SecurityException for N, the guard reads every profile's state from `dumpsys package <game>` (written by system_server, grep-filtered to the `Package [..]` and `User N: .. installed=` lines so the 16 KiB diagnostic cap cannot cut it off). An installed copy is still refused (`The game is installed in another Android profile`); a profile the dump does not list is refused as `Cannot check another Android profile for the game`; a dump with no record of the package counts as absent only when `pm list packages -u` agrees. `friendlyFailure` now has its own messages for those two refusals, for an installed app that is not the expected one (`InstalledGameVerifier.DIFFERENT_APP`, replacing the stream, length, hash and identity messages) and for any other `Device command failed`, ahead of the Shizuku branch. Two follow-ups from the TECNO user's report, also compiled and unit-tested only: `prepare` now runs the same read-only profile check (`IPrivilegedDeviceService.checkGameProfiles`, transaction 19, `PROTOCOL_VERSION` 9) before it copies anything, whenever the installed game's signer is not the stable key (or Android will not say), so a phone that will be refused at first setup learns it before the 3–4 minute preparation rather than after; first setup keeps its own check. And the screen no longer buries the cause: the live log stores `ErrorSummary.cause` of each message (stack frames, `... N more` and Android's appended caller list dropped, at most 8 lines), because a 30-line trace in the 180 dp log scrolled the `SecurityException` line out of view, and a failed run shows an Error details box under the notice with that summary and a Copy error details button that copies the worker's full raw `error` (`ErrorSummaryTest`).

Game missing for the main user (2026-10-09, same Infinix X678B, on the build above): the next exported log shows `prepare` stopping 0.2 s after the worker attached with only `Device command failed (1):` from `gameApkInfo`, which the new fallback above turned into "The phone refused a step". The environment block reads `game: not installed`, and the patcher's own data was fresh (no `preparations/` or `recovery/`), so the patcher had been reinstalled or cleared since the morning's runs; the earlier `first_setup` refusals stopped before any removal, so the patcher did not remove the game. `pm path --user 0 <game>` exits 1 and prints nothing when the package is not installed for user 0, including when it exists only in a Dual App profile. `gameApk` now raises `PrivilegedDeviceService.GAME_MISSING` for exactly that result, and `friendlyFailure` tells the user to install the game in the phone's main space, open it once and finish downloads, then try again. Compiled and unit-tested only. The user then reported the game **is** installed in the main space. Both lookups that said otherwise (the app's `getPackageInfo(game, 0)` and `pm path --user 0`) skip a package that is installed but hidden (XOS/HiOS Hide apps) or disabled until used, exactly as they skip an absent one, and XOS shows Dual App icons on the same home screen, so the log alone cannot tell the three apart. The missing-game error now carries each profile's `installed / hidden / suspended / enabled` state from the filtered `dumpsys package` (`FirstSetupPackagePolicy.userStates`), `friendlyFailure` names the case it finds (`missingReason`: hidden, only in another profile, or absent), and the export's `game:` line asks again with `MATCH_UNINSTALLED_PACKAGES` and says whether the record is installed for this user but unavailable, or held only elsewhere. The next log from this phone settles which it is.

It settled it as absent (2026-10-09, same Infinix X678B, exported 18:58): the first `prepare` stopped with `not installed for the phone's main user (com.tencent.tmgp.osgame; no package record)`, so no profile held the game at all. The user then installed it (`installed 2026-10-09 18:24:05`). The next two `prepare` runs got through `Checking other Android profiles for the game` in 0.4 s, copied the installed APK, and then stopped at `engine_preflight` with `Android requires all codecs and an empty package rebuild configuration`. That was the build, not the phone: the APK handed out from this branch had been built without `-PfullCodecs`, so its `requirements-arm64-v8a.imy` was empty and it carried no `astc_encoder`, `texture2ddecoder`, `ooz` or Pillow, which `REQUIRED_CODECS` gates on. The same phone had passed the preflight that morning on a full-codec build. The full-codec build is now Gradle's default and `-PfullCodecs=false` selects the minimal baseline, so a plain `assembleDebug` can no longer produce an APK that refuses every patch. The log does not say whether user 999 was still present when the profile check passed, so the fallback's device verification is still open.


## 2026-10-10 — an in-game update left 1 092 strings Chinese

- **Pull.** Xiaomi M2007J3SG, Android 12, game APK 1.1.1 (774472, our signature, already renamed); `1.info`
  still reports data **1.5.0.1** although the content changed, so the version string is not evidence that
  nothing moved. Pulled through `patcher_core`'s own steps (access APK in, `tar` out, normal APK restored;
  old-session pruning disabled for the pull) into `sessions/20261010-112510`. The phone was patched in
  **English** before the update. The phone's APK is 67 613 B smaller than the 2026-10-01 cache, which is kept as
  `installed-20261001.apk`; the phone's file is now `installed.apk`.
- **What changed.** Scanning every catalog table in the layer for `Catalog.lookup` misses with Chinese in the
  source: **1 673 records, 1 092 distinct strings, 60 tables, all package `1`, nothing in prime**. The bulk:
  `55EC8FF338904581` (625, new weekly leaderboard titles `上周{战力巅峰,钻石狂潮,成就大师}排行榜排名第N`, N 1-100)
  and `EE5CF72D67A94C1F` (550, achievements now tiered as `name(一)`…`name(十)`, half-width parentheses).
  The rest is new content (Line Puppy Sky Screen Prayer `XianTiaoDraw_*`, King-rank Diamond rewards, Ace Duel
  support dividends with 1st-3rd place caps, King of Kings sub-account rules, a surrender confirmation) and
  rewordings: the eleven per-mode card dictionaries took 3/6/9/12 Energy, Fate Gift on Round 6/11 and
  `吸血`→`护盾效果`; the Water Moon illusion deals magic instead of true damage.
- **Fix.** `tools/research/catalog_additions.json` (en + id per source) applied by `apply_catalog_fixes.py`,
  which now writes both catalogs. 300 + 540 + 21 entries generated by rule from the catalog's own names, 231
  translated by hand; all pass `validate_translation`. After it: English `unknown` 0, Indonesian 40 (English
  rows the earlier English patch left on this phone).
- **Latent crash found and fixed.** `_drop_uncatalogued_tables` subtracted from `counts["unknown"]`, and the
  scanner's census omits a zero count: the first catalog to translate every string the scan met made
  `build_patch` raise `KeyError: 'unknown'`. It now treats a missing key as zero.
- **Device verdict.** Pushed through `patcher_core` (session `20261010-115042`, English); the user reports the
  updated screens read English. Offline and on that run: package `1` stages in full (49 in place + 11 relocated card
  dictionaries), `text_skipped`/`graphics_skipped` empty, `append_skipped` the known `3A70308AAF6F18F8`.
- **Still Chinese after it, by design:** the Encyclopedia card detail's *Special Notes* for Inheritance
  (`…获得的<b>传承</b>不会超过2张。`) and Legacy (`遗志`, 1). Inline text in the eleven card config bins
  (`41B38BE39A60C211`, `AA06930C85212ABE`, `83AD9A9B054F80E9`, `75C9DA8F5072E6BD`, `081C8B45D95412F7`,
  `719A494DF65AD4FF`, `31A2AF4D5A21BEFF`, `1A4B63021F13E830`, `EF9FF947AAE75675`, `BDD9AF8384B15BF1`,
  `20490C29132CD09B`), the only two real CJK strings in them, with no ref; already there in the 10-03 1.4.0.2
  layer. Not rewritten: these are the checksum-protected bins whose rewrite empties the encyclopedia grid.
  The card art's bottom-band `效果` on the same screen is the uncatalogued package-`15` band text.

## 2026-10-10 — the Career atlas: the offset port put 9 English labels on other sprites

- **Report.** User screenshot (`tools/research/career_atlas/evidence/career_screen_2026-10-10.png`): `我的棋手` beside the
  chessplayer count on the Career screen. Only the count is `TimiText`; the label is the sprite
  `Image_1904551913` of `CareerAtlas` = texture **`13C19E4E4486B31C`** (package `19`, override layer only,
  1024x1024 ASTC 4x4, 1 048 576 B). Its Sprite objects and Texture2D header are **`4AA2B26FF28CB65D`**;
  the lobby atlases' are `22BD565B3703EDA9` (`C9F49510F2F67402`) and `9F240FDA0FA58988` (`E86DF43167CA2143`).
  Package `0` `55989B6B5917A7D9` (10 MB) looks like the path→hash manifest (its row for `4AA2B26FF28CB65D`
  lists pathID `B0975C8A83A08957`) but was not decoded; no hash of the `.resS` path matched.
- **Cause.** The catalog's 13-region `.blocks` edit is drawn on the PC layout; the port wrote it at the PC
  offsets. Device rects (today): 11 of 13 regions moved (stubborn_bronze and order_silver by 1 px; glory_gold
  and total_achievement_points in place). Overwritten non-region sprites today: `Image_981211366` (dashed
  rules, 75 %), `Image_1134586325` (dark circle, 46 %), `Image_410780920` (`我的皮肤`, 100 %),
  `Image_1343071809` (QQ icon, 50 %), `Image_1487341597`, `Image_1281642236`, `Image_1862878375`,
  `Image_1434219398`, `Image_494086371`, `Image_2043579572`, `Image_1136439694`. The 10-03 pristine atlas
  (216 sprites) was laid out differently from both, so the bug predates the update. The run had reported
  the edit as applied with 0 skipped. Among the misplaced labels: `MY CHESSPLAYERS` over `SUPREME STAR`,
  `VIENTIANE KING` over the `我的皮肤` label, `ACHIEVEMENT POINTS` over the QQ icon and a dashed rule.
- **How the pixel asset was found** (from the texture-translation record, folded here 2026-10-16). No
  path→QTS hash scheme matched the `.resS` name (xxh64, FNV, MD5, SHA-1, CRC64 over the usual forms), so
  every 1 MB asset of both layers was decoded at 1024x1024 4x4 and a sprite rect cropped. Tencent's
  SerializedFile header defeats UnityPy, but a Sprite record is plain: a length-prefixed `Image_<id>`,
  4-byte aligned, then `m_Rect` as four floats with y from the bottom.
- **No clean post-update atlas exists.** Both 10-10 pulls (11:25, 11:50) are byte-identical and carry the
  10-08 patch. The 10-03 sprites are the same art: of 215 shared sprites every one has the same size, and
  all but the damaged ones agree within a premultiplied mean of 5.3 (126 under 1); only 34 are pixel-exact,
  because the atlas was re-packed at other block phases.
- **The port itself is not deterministic across platforms.** Re-porting today's layer (patched on 10-08)
  differs from it in 6 blocks, and from that day's 11:50 staged copy in 1: a re-run over an atlas another
  encoder wrote re-encodes some blocks. Same-process runs are byte-identical.
- **Fix (offline, 2026-10-10).** Sprite-aware port (`mobile_graphics.port_atlas`, rects read each run by
  `sprite_table.sprite_rects`), restoration crops of 19 sprites from the 10-03 dump, and two repo-drawn
  labels: MY SKINS (`我的皮肤`, no catalog entry) and TOTAL PROFIT (`总盈利`). Labels are assembled from the
  catalog's ACHIEVEMENT POINTS glyphs; the best of ~40 Windows serif fonts fitted to those glyphs still
  had a mean alpha error of 48, so no font is used. The two lines of ACHIEVEMENT POINTS sit 19.5 rows apart;
  a half-pixel resample to align them blurred every stem and was dropped for a whole-row offset.
  Numbers in `docs/features/texture-translation.md`, *Regioned atlases*.
- **Labels hand-polished (2026-10-10, later).** The glyph-assembled renders first shipped with a grey fringe
  (composited over transparent black: 205 and 412 edge pixels below RGB 245), caught by
  `tools/research/career_atlas/validate_assets.py` and fixed. The user then polished both in `tools/research/career_atlas/edit/` (new K, bolder
  SKINS, native L/R/F, 5 alpha pixels touched in MY's M); those PNGs ship and are no longer regenerated. An
  earlier image-agent delivery in `tools/research/career_atlas/delivered/` (a hand-drawn K, per its NOTES.md) was overwritten
  by a copy without looking first and is lost.
- **Device verdict (2026-10-10): the Career screen looks right.** `patcher_core` run headless (English,
  session pruning off): fresh pull of game data 1.5.0.1 into session `20261010-151438` (backup
  `device-backup.tar` there), the build staged exactly one texture — the atlas, package `19` — since
  the phone already held everything else, pushed it and restored the normal APK. The pushed atlas is
  byte-identical to `port_atlas`'s output with the hand-polished labels; the sprite layout matched the
  morning's. Other screens that draw the moved sprites were not walked.
- **Handoff detail (T14, folded here 2026-10-16 when `tasks` was retired).** The label is drawn by
  `UICarrerLordAndSkinDetaiSwitchItem` (prefab `E82B9527804B3DD5`, package `19`;
  `SetSimilarSpriteByIndex(0)`, index 1 is `我的皮肤`), found from the Career Lua in package `10`
  (`3A1EA40DF80897BF` AutoBind, `361A7A1C745B580E` class, `22DD0A0DE668B0BF` panel). The atlas's
  SpriteAtlas is `BAE55973AA41FF81`; `4AA2B26FF28CB65D` holds 218 Sprites and points at
  `assets/d8/d8e44faed20ba201548914e4792e1045.resS`. The device rects of both layouts are
  `tools/research/career_atlas/evidence/13C19E4E4486B31C_rects.json` (10-10) and
  `13C19E4E4486B31C_rects_pre-update-2026-10-03.json` beside it, each rendered with the catalog's PC boxes
  (its `regions`) in yellow; `atlas_sprites.py table` reprints the comparison. The round badges sit around 760,150–830,220 (`胜利`, `Image_1611657762`) and
  235,210–300,270 (`失败`, `Image_1795213190`). Two items stayed open: walking the other screens that draw the
  moved sprites, and the `国服` badge of the "National server Chess Player" avatar frame (`国服骑手头像框`),
  which has no catalog edit and whose texture was not located (method: frame prefab → sprite table → crop
  scan). The badge translation is `.scratch/career-atlas-badges/issues/01-win-loss-badges.md`.
## 2026-10-16 — 1.6.0.1: 2073 untranslated rows, supplied in code

- **Phone on data 1.6.0.1** (APK still 1.1.1 / 774472). Pristine dump: `pristine/20261016-101124` (full
  redownload). The offline build works on it unchanged (11 tables relocated, 293 + 71 appended, same
  append refusal `3A70308AAF6F18F8` in English, `0196F0E230EC1C70` in Indonesian).
- **Leftover census** (each catalog table in the staged output, rows whose value still holds CJK):
  1.4.0.2 pristine 146 rows; 1.6.0.1 **2073 rows / 1184 distinct**, all in package `1`. Biggest:
  `55EC8FF338904581` 627 and `F1034D3BC743ED49` 400 (leaderboard ranks 第一..第一百), `EE5CF72D67A94C1F`
  553 (achievement titles `X(一)`..`X(十)`; 146 of the 167 bases are in the catalog, the rest are
  `<Chessplayer>上大分`, which the catalog has only as `<Chessplayer>这波上大分`), `DD5B5EDFBB69FEED` 100
  (UI). The 1.5.0.1 card rewordings recur in every per-mode card dictionary (6-13 rows each).
- **Fix: `tools/catalog_supplement.py`**, merged by `terminology.install`'s loader, never overriding the
  catalog. 2314 EN / 2313 ID strings, 0 `validate_translation` failures. Builds of the pristine 1.6.0.1
  dump leave 0 CJK rows in catalog tables, `text_skipped` empty; package `1` keeps every chunk at
  307200/16384 except the pre-existing `218D140500F68F37` in Indonesian (same as a no-supplement build).
- **Fixed in passing:** `_drop_uncatalogued_tables` raised `KeyError: 'unknown'` on an already-English
  layer (the 1.5.0.1 session dump), because the census omits keys it never counted.
- **Owed: the device verdict.** Not pushed: the on-phone patcher app was mid-run when this was measured.
  Screens to watch: achievement titles, the four weekly leaderboard rewards, King of Kings, a card
  dictionary screen (Effect/Talent grid must still draw).

## 2026-10-16 — Terminology table: the first direction, and an already-patched layer

- **Direction.** The first version of the change pointed `夺取` and `整备` at Plunder and Readiness, the
  unofficial community translation's names. The user corrected it the same day to Steal and Prepare, the
  names the catalog already uses most; the record's verification table measures the corrected version.
- **Already-patched session layer** (first version), from the record's verification table:

| Check | Result |
|---|---|
| `adaptive.scan` over an already-patched session layer (first version) | the scanner loads the terminology-corrected catalog through the wrapper: `already_english` moved, everything else equal |
| Full `build_device_patch.py` run on that session layer | stops in `_drop_uncatalogued_tables` on `counts["unknown"]` **with or without** this change: an already-English layer gives the scanner no unknown strings, so the key is absent. Not this feature's bug; a pristine run was not possible (that day's `pristine/` tar is truncated) |


## 2026-10-16 — Starting Lineup covers: a prime-only config bin, queued for a cycle

- **Screen:** Encyclopedia → Diamond Frenzy → Starting Lineup. The header `逆天改命卡包` and every hero label
  under a cover are Chinese; the side panel ("Defy Fate (Xuance)", catalog table `492C173C523F74EE`) is
  English. Phone on 1.6.0.1, but still carrying an older patch.
- **Source: `9E45602F1857539D`**, package `1`, **APK only** (absent from the pristine 1.6.0.1 download),
  29,529 B, one Oodle chunk at 307,200, not a catalog table. A substring sweep of both layers finds the
  bare header nowhere else. Other hits were longer strings: `23套逆天改命卡包` in `B941DD41DB3C7A73` and the
  newbie-reward candidate `41974B124E0053E0`, and an achievement sentence in `EE5CF72D67A94C1F`.
- **Coverage:** 60 distinct strings; `catalog.unique` has 27 (hero names). The other 33 are short forms
  of catalog strings: 5 `X卡包` headers from `<color=#97DFFFFF>X卡包</color>`, 13 contracts from `契约·X(Y)`,
  3 heroes (`后裔`/`哪吒`/`杨戬`) from `逆天改命(H)`, and 12 `faction-hero` labels joined from the parts.
  `catalog_supplement.derived` generates 34 new pairs per language (one extra: `神巫·云中神君`), with 0
  validation failures. With them, 60/60, 252 fields, 30,414 B.
- **Built:** control and `--cycle-asset 9E45602F` builds in `D:\scratch\hok-cycle`. They differ only by one
  appended record in package `1` (720 → 721 entries, no other asset changed).
- **Device verdict: WITHDRAWN.** Control (all 7 packages): startup clean, and the DF Encyclopedia Basic
  Rules / Effect / Talent / Starting Lineup tabs all draw. Cycle (package `1` only): startup, lobby, Card
  menu and ACE Encyclopedia normal, but **DF Starting Lineup draws empty**. The control's package `1`
  pushed back restores the grid. Content-correct offline, so this is the stale-checksum class again. The
  phone now runs the control build; device backup is in `D:\scratch\hok-cycle\backup\device-backup.tar`.
- **Cycle detail** (from the card-pack-covers record, folded here 2026-10-16). Infinix X6853, Android 16,
  English. Phone and dump `1.info` both `{"version":"1.6.0.1","revision":"0"}`; the backup (`packages` +
  `Watchdog`) is 2.4 GB. Control push: `ScanJob done ... errorCode=0`. Cycle push: scan `errorCode=0`, and
  Starting Lineup still empty after a further 6 s. Offline, `append_skipped` held the same single refusal
  with its denominator 294 → 295, and the log read 293 → 294 "translated assets added from the APK". The
  appended asset is byte-equal to a fresh `pb_text.rewrite` of the APK's copy and re-parses; the two CJK
  code points a raw decode finds (`榑`, `贐`) are binary bytes the APK's copy holds too. Each record of the
  bin pairs a cover icon (`ArtHub/Icon/CardCover/lcon_CardCover_NiTianGaiMing_BaiLiXuanCe`) with its group
  label and its hero label; English and Indonesian measure the same 60 strings and 252 fields.
- **Control match, 2026-10-16: passes.** The user played a match to its end on the control build, with no
  `QTSFailureTips` popup; the phone's logcat holds no QTS-failure line either. Achievement titles read in
  English (user, same day). Still owed: the weekly leaderboards, King of Kings.
- **Disk:** C: had 240 MB free and an offline build died there (`WinError 112`). Builds now go on D:.

## 2026-10-17 — Public repository and Android release automation

The GitHub repository was renamed to `halixm-dev/hok-ace-patch` and made public at the user's
request. GitHub secret scanning, push protection, private vulnerability reporting, dependency
alerts and automated dependency security fixes are enabled. Game re-signing material remains
unchanged and intentionally public. A separately approved private patcher release signer is
stored in Actions secrets; the ignored local backup is in `artifacts/release-signing/`.

| Check | Evidence and verdict |
|---|---|
| Before public visibility | Gitleaks 8.30.1 scanned 107 commits across all fetched refs. Two findings were the same prose, `stable-key access APK, adopts/verifies `, rather than credentials. The exact-match exception passes the rescan. |
| Committed source snapshot | Gitleaks directory scan of a `git archive` export passes with no detected credentials. Compiled/native binaries are not established safe by this scan. |
| Gradle wrapper | Wrapper JAR and Gradle 8.9 distribution hashes match the upstream checksums; distribution checksum enforcement is now configured. |
| Local Android build | `:app:testDebugUnitTest :app:lintDebug :app:assembleRelease` passes. All 18 unit tests pass; all 84 packaged native libraries pass the static ELF alignment check. No device cycle was performed. |
| First clean-runner attempt | Failed because the Python target URL used the obsolete Chaquopy Maven location. Maven Central serves the pinned archive; its SHA-256 matches the existing verified local target. |
| First signed candidate, `android-v0.1.0-rc.1` | Clean Windows build, tests, lint, ELF/ZIP alignment and APK v2 signature verification pass. Certificate fingerprint matches `SECURITY.md`. Source-companion packaging then refuses CRLF-converted upstream notice files; no draft release is created. |
| Windows checkout correction | `.gitattributes` preserves notice bytes. A `core.autocrlf=true` checkout simulation matches every pinned notice hash; local packaging verifies all six original native source archives. |
| Corrected clean development CI | [Run 38980046025](https://github.com/halixm-dev/hok-ace-patch/actions/runs/38980046025) passes, including full native builds, unit tests, lint, ELF/ZIP alignment, signer verification and source-companion packaging. APK and report artifacts uploaded. |
| Corrected signed candidate, `android-v0.1.0-rc.2` | [Run 38980049065](https://github.com/halixm-dev/hok-ace-patch/actions/runs/38980049065) passes both build and release jobs. The draft contains `hok-ace-patch.apk`, `SHA256SUMS`, `hok-ace-patch-codec-sources.zip`, `android-native-alignment.json` and `release-runtime-dependencies.json`. Publication remains withheld for the documented release review. |

Actions use pinned commits and read-only build tokens. Only the separate draft-release job
has repository write permission. Tag builds use the private signer; unsigned local releases
never fall back to the development key. Existing debug installations cannot update directly
to the private signer. Device acceptance, complete redistribution/source review and the
compiled-runtime/dependency security audit remain separate work.


## 2026-10-17 — Android patcher update checker

Manual home-screen release lookup is implemented in `AppUpdateChecker` and `MainActivity`.
It uses public GitHub access and opens the exact newer release APK in a browser. English and
Indonesian UI messages are included; the patch worker and translation pipeline are unchanged.

| Check | Evidence and verdict |
|---|---|
| Public API, no credentials | Latest tag is `android-v1.6.0.1.1`, draft/prerelease false; `hok-ace-patch.apk` is uploaded and its exact GitHub URL matches the checker policy. |
| First offline build | App sources compiled; unit-test dependency resolution refused because `org.json:json:20180813` was not cached. Retried with network access. |
| Unit tests | `:app:testDebugUnitTest` passes all 26 tests, including 8 new checker tests: numeric version comparison, malformed metadata, current/older/newer releases, missing/unready/foreign APK, transport headers and cleanup, API failures, response cap, offline/timeouts and Indonesian result text. |
| Debug APK | `:app:assembleDebug` passes with full codec assets. |
| Android lint | `:app:lintDebug` passes. Combined tests/lint/debug build finished successfully. |
| Device acceptance | No phone installation, browser download or installer acceptance was performed. |

## 2026-10-17 — Restore previous patcher signer for compatible updates

The user requested the previous patcher key for CI releases. All four release signing secrets
now reference `android/signing/debug.keystore`, alias `androiddebugkey`. The key was already
public; keeping it in Actions secrets does not make it private. No game signing material or
installation/consent flow was changed. Earlier private-signer APKs remain a different identity.

| Check | Evidence and verdict |
|---|---|
| Compatible APK | The checksum-verified published `android-v1.6.0.1.1` APK was re-signed locally as `artifacts/hok-ace-patch-compatible.apk`; no unfinished source changes were built into it. |
| Signer | SDK apksigner verifies v2 and certificate SHA-256 `aa67f1993e3a335ff798d085a3e818b12988739dd3d5e69f8bdd1be97f01c249`, matching the previous patcher key. |
| Contents and alignment | Every decoded ZIP entry matches the published original; SDK `zipalign -c -P 16 4` passes. |
| Compatible APK SHA-256 | `17caa4fc20a1a5dd7380a346733e47810e8b8f428f23ed313c3d2e9059b03f61` |
| Device acceptance | No phone install was performed. Matching signer/package/version permits updating legacy installs; this does not remove Android installation prompts or the patcher's explicit consent. |


## 2026-10-17 — Chano description and Yao Combine label

The user reported Chano's untranslated card and requested that Yao's keyword read Combine.
ADB screenshots from Xiaomi M2007J3SG show Chano's English name with a Chinese 30-damage description,
and Yao's description saying `upgraded` while its footer says `Combine`.

| Evidence | Result |
|---|---|
| Screenshots | `0e65e16:.scratch/untranslated-card/screen.png` (Chano), `0e65e16:.scratch/untranslated-card/yao-before.png` (Yao) |
| Both-layer scan | `probe.py` reads the saved pristine 1.6.0.1 override layer and cached prime package 1. Updated 30/60 sources occur in catalog tables including `A07B2B9F994FB0ED` and `A336359CD92A858E`; the prime copies retain 25/50. |
| Chano cause | Both catalogs lack the exact updated numeric placeholders. The real `adaptive.translate_table` leaves 30/60 Chinese before the fix. `catalog_supplement.TEXTS` now supplies both measured variants for both languages using the catalog's older wording with the new placeholders. |
| Yao cause | English catalog maps `合成`, `href=13`, to `upgraded` once. Indonesian already uses Combine. A source-keyed terminology rule changes the measured label to Combine; other prose Upgrade wording is preserved. |
| Targeted verification | `.venv/Scripts/python.exe -X utf8 0e65e16:.scratch/untranslated-card/verify_fixes.py` (restore the folder with `git restore -s 0e65e16 -- :/.scratch/untranslated-card`) passes for both languages: 23 table copies across both layers, all 55 updated Chano occurrences translated, Yao checked in 22 table copies. Baseline assertions reproduce the missing Chano entries and English upgraded label. Placeholder/tag checks, validation of both new pairs, and terminology idempotence pass. |
| Documentation references | `check_references.py` passes. |
| Phone state | Normal APK is not debuggable; current private package bytes could not be read. Screenshots/search only; no APK replacement, data push or device cycle. These saved-layer checks do not establish the phone's current data revision. |
| Full English staging | `build_device_patch.py` succeeds on the pristine 1.6.0.1 dump with the cached APK; output `artifacts/chano-yao-fix/out`. No skipped text tables; the existing single append encoder refusal remains. |
| Staged read-back | `verify_staged.py` reads package 1 through `QtsPackage` / `read_raw`: all 55 updated Chano occurrences translated, Yao's corrected description present in all 11 override tables carrying it. Summary: 94 tables, 186735 records, 183250 translated, 214 unknown. This is an offline run, not phone acceptance. |
| Android artifact | `android/gradlew.bat -p android --offline :app:assembleDebug` succeeds. ZIP verification confirms both modified Python modules match source byte-for-byte. Debug APK: `artifacts/chano-yao-fix/hok-ace-patch-chano-yao-debug.apk`, SHA-256 `c07ac0763d8ec0da5fbcd29f50d318e4e9f70bcf2a6dff49bce263d6d5d59a29`. No installation performed. |

The correction adds no tables or textures and changes no allowlist or package layout policy.

## 2026-10-17 — Rerun support for Yao's installed English description

The user requested updating the existing translation by rerunning, without resetting game data.
`tools/catalog_updates.py`, called after terminology at catalog load, adds 22 exact English update
rows in memory: the two measured Yao keys in each of 11 package-1 catalog tables. Each update checks
asset hash, row key and the full old English sentence; its target is the current catalog translation.
Existing upstream update identities win. Indonesian already says Combine and gains no update rows.

| Check | Evidence and verdict |
|---|---|
| Red reproduction | `check_rerun.py` translates actual pristine tables with the original catalog, then reruns with the corrected catalog. Before the update rows it fails: `23C9A9DEBB3BF40C: rerun kept upgraded`. |
| Real-table regression | The same command passes all 11 old-English tables / 22 Yao rows; second translation is byte-identical. Different asset, key and previous sentence remain unchanged. |
| Update safeguards | All new targets pass runtime validation. Reapplying the merge adds zero rows; an existing upstream identity is preserved; Indonesian data is unchanged. |
| Actual rerun staging | Copied the already-patched package 1 from the 2026-10-16 control into `artifacts/rerun-translation/game`; it contains all 22 old upgraded sentences. Normal `build_device_patch.py` succeeds against it, with no APK and no pristine restore. The no-APK run intentionally leaves other prime-only content alone. |
| Staged read-back | All 22 Yao descriptions now equal the current Combine translation, read through `QtsPackage` / `read_raw`. `text_skipped` empty. The staged rerun also picks up other current text corrections (274 records total, including Chano); no new catalog table or texture coverage. |
| Android build | Offline `:app:assembleDebug` succeeds. ZIP contents of `catalog_updates.py`, `catalog_supplement.py` and `terminology.py` exactly match source. APK: `artifacts/rerun-translation/hok-ace-patch-rerun-debug.apk`, SHA-256 `e8ebd9b0d7b059f670307a8de981212638515aabc2992cbe36191a94d93765bb`. |
| Repository checks | `check_references.py` and `git diff --check` pass. |
| Device status | No installation or phone data write. On-phone acceptance of this rerun remains pending. |

This supports the measured Yao correction, not arbitrary old wording or language switching. Further
installed-text corrections need their own measured exact update identities.

## 2026-10-17 — Offline staging performance baseline

The staging-performance scripts and receipts left the tree once PR #11 merged. Paths below written
`1aa2573:.scratch/staging-performance/<file>` are read with `git show 1aa2573:.scratch/staging-performance/<file>`;
restore the folder with `git restore -s 1aa2573 -- :/.scratch/staging-performance` before running a
command that names one.

The user requested stage measurements before considering Rust for text/package processing.
`1aa2573:.scratch/staging-performance/measure.py` wraps the real `build_patch` functions without
changing shipping code. Python 3.12.13, Windows 11 build 26200, English catalog, saved pristine
1.6.0.1 override layer (`dist/HOK ACE Patcher Data/pristine/20261016-101124/game`), cached
`dist/HOK ACE Patcher Data/installed.apk`. Each invocation uses a fresh directory under
`D:/scratch/hok-staging-performance/`; no phone access, source-dump write, or whole-package rebuild.

Stage wall times below exclude nested measured stages, so catalog loading and extra text are
not counted twice. Total excludes interpreter/import startup, USB transfers and installation.
These are two sequential runs with normal Windows caching, not controlled cold-cache trials.
They use lightweight timing wrappers, without cProfile. Raw results are
`1aa2573:.scratch/staging-performance/run1.json` and `run2.json`; generated packages and full logs
remain outside the repository. Timing variation is substantial; do not treat one run as a guarantee.

| Stage (seconds elapsed) | Run 1 | Run 2 |
|---|---:|---:|
| Catalog loading and terminology, three loads | 1.280 | 1.329 |
| Scan and translate text, excluding catalog load | 15.490 | 10.135 |
| Catalog-only filtering | 0.006 | 0.003 |
| Resource token expansion | 4.471 | 3.961 |
| Text chunk eligibility | 0.290 | 0.225 |
| Write text packages | 5.914 | 5.350 |
| Relocate overflow text | 1.538 | 1.056 |
| Extra text pass | 26.646 | 14.812 |
| Texture pass and discovery, excluding catalog/extra text | 70.915 | 59.500 |
| Repair card dictionaries | 12.786 | 8.817 |
| Append APK-only assets, including their text and textures | 90.931 | 78.242 |
| APK transform preparation | <0.001 | <0.001 |
| Remaining orchestration/logging | 0.666 | 0.250 |
| **Total elapsed** | **230.933** | **183.681** |
| Process CPU time (not another elapsed stage) | 115.266 | 83.766 |

Nested measurements below are already included above and must not be added to stage totals.
Run 1 groups nested detail under the outer stage; run 2 groups it under the immediate measured
stage to separate extra text from textures. Exclusive stage accounting is the same in both.

| Measured work | Run 1 | Run 2 |
|---|---:|---:|
| Actual `adaptive.translate_table`, 503 calls across both layers | 5.978 s | 4.448 s |
| `QtsPackage.build_slot_map`, 274 calls | 74.891 s | 61.341 s |
| ASTC encoding, override textures | 7.498 s | 4.099 s |
| ASTC encoding, APK-only textures | 50.727 s | 33.122 s |
| APK extraction inside append | 11.262 s | 7.454 s |
| Append and read-back verification | 7.166 s | 12.066 s |

The extra-text pass makes 238 slot-map calls; run 2 spends 14.204 of its 14.812 s there.
Card repair spends 8.165 of 8.817 s building five maps. Source inspection shows `plan_scripts`
and `plan_package` build maps before establishing whether the package has any eligible asset;
card repair similarly builds maps before checking whether a dictionary needs repair. These
are candidates for filtering earlier, preserving all current gates and read-back verification.
This measurement does not establish an optimization's safe behavior or achievable speedup.

**Verdict:** actual table translation is only about 2.4–2.6% of total staging time on these
inputs. Even eliminating that work entirely would save under 3%. Repeated package scanning,
file handling and existing native texture encoding deserve investigation before a language
rewrite. This Windows baseline does not measure Android/Shizuku performance.

A third run with cProfile succeeds (191.746 s elapsed, 100.391 s process CPU). Its
function timings are diagnostic only: profiling substantially inflates frequently called
Python functions, and caching/scheduling also change between runs. `calls.prof` remains in
`D:/scratch/hok-staging-performance/profile/`; the text export and stage timings are saved as
`1aa2573:.scratch/staging-performance/calls.txt` and `profile.json`.

| Profile evidence | Observation |
|---|---|
| Package maps | 274 calls; underlying chunk iterator yields 886,749 times; repeated parsing performs millions of integer reads. |
| Extra-text planning | 120 `plan_scripts` calls and 118 `plan_package` calls, matching the 238 slot-map calls. |
| File operations | Buffered writes 33.573 s, buffered reads 22.552 s, Windows file copy 13.499 s and file opens 12.343 s of internal time in this profiled run. These are not CPU-only timings. |
| Native encoding | 3,654 calls to the existing ASTC compressor; 27.530 s internal time in this profiled run. |
| Output equivalence | All three runs produce identical SHA-256 hashes for all 14 staged `.db` files, identical text counts, and identical text/append skip reports; `1aa2573:.scratch/staging-performance/verification.json`. |
| Staging result | Each run stages 94 override text tables (183,250 translated records); no text tables skipped. Existing APK append encoder refusal `3A70308AAF6F18F8` remains. The scan's `graphics: 0` is not the texture-applied count. |
| Scope | Measurement only. No optimization, Rust port, phone install or device cycle. |

Reproduce from the repository root with Python 3.12, choosing a new external run directory:

```powershell
.venv/Scripts/python.exe -X utf8 1aa2573:.scratch/staging-performance/measure.py --game 'dist/HOK ACE Patcher Data/pristine/20261016-101124/game' --apk 'dist/HOK ACE Patcher Data/installed.apk' --run D:/scratch/hok-staging-performance/new-run
```

Add `--profile` only for call attribution; compare normal stage times without it.

## 2026-10-17 — Skip unnecessary extra-text and card-repair chunk scans

The user authorized optimizing the unnecessary scans identified above. `extra_text.plan_scripts`
and `plan_package` now check the index for eligible, non-skipped assets with supported compression
before building a slot map. Config eligibility remains `SAFE_ASSETS | candidates`. The config
planner retains slot iteration order for jobs it does translate. `repair_card_dictionaries` checks
the selected package index for non-native dictionary chunk sizes first, still preferring a staged
package over the source. No slot-map cache is shared across package writes; required scans, layout
checks, allowlist gates and read-back verification retain their existing paths.

Two fresh offline English runs use the same dump, APK and timing script as the baseline above.
Raw timings are `1aa2573:.scratch/staging-performance/optimized1.json` and `optimized2.json`. Working
packages/logs remain under `D:/scratch/hok-staging-performance/optimized1` and `optimized2`.

| Measurement | Baseline runs | Optimized runs |
|---|---:|---:|
| Slot-map calls, full staging | 274 / 274 | 31 / 31 |
| Extra-text slot-map calls | 238 / 238 | 0 / 0 |
| Card-repair slot-map calls | 5 / 5 | 0 / 0 |
| Extra-text checks | 26.646 / 14.812 s | 0.996 / 0.744 s |
| Card-repair checks | 12.786 / 8.817 s | 0.645 / 0.746 s |
| Total offline staging elapsed | 230.933 / 183.681 s | 164.056 / 188.715 s |
| Total process CPU | 115.266 / 83.766 s | 82.547 / 111.609 s |

**Verdict:** removes 243 of 274 chunk scans (88.7%) on this input. The two targeted stages drop
from 23.6–39.4 s combined to 1.5–1.6 s. Overall timing remains variable: the second optimized run
spends 56.134 s in APK texture encoding, versus 25.222 s in the first optimized run. These are
ordinary sequential Windows runs, not controlled paired trials, so claim the scan reduction and
measured stage savings rather than a guaranteed overall percentage.

| Verification | Result |
|---|---|
| Full staged-package equivalence | Both optimized runs match all 14 baseline `.db` SHA-256 hashes; full summary matches after normalizing only the per-run APK source paths. Evidence: `1aa2573:.scratch/staging-performance/optimized-verification.json`. |
| Eligible-path and skip regressions | `.venv/Scripts/python.exe -X utf8 1aa2573:.scratch/staging-performance/check_scan_guards.py` passes nine checks: missing/skipped/unsupported scripts, eligible Lua read/rewrite, missing script chunks, config allowlist/candidate gates, eligible config translation, native card skip, staged-index precedence, required card repair, and unreadable-card reporting. |
| Contract and references | `check_staging_contract.py` and `check_references.py` pass. |
| Scope | Source change verified offline on Windows. No APK/executable rebuilt and no phone/device cycle performed. Coverage and skip verdicts are unchanged. |

## 2026-10-17 — Optimized Android APK and PC pristine snapshot restored to Xiaomi

The user requested building the optimized APK and restoring the PC's saved pristine data so their
next patching run starts from that layer. Target: Xiaomi M2007J3SG, serial `f15a72e`. The phone's
current data was patched; it was backed up, not used as the pristine source.

| Check | Evidence and verdict |
|---|---|
| Build | Offline `:app:assembleDebug -PpatchVersionCode=30` passes; version `1.6.1.3`, code 30 matches the installed patcher for an in-place update. |
| Packaged source | `extra_text.py`, `device_extensions.py` and `build_device_patch.py` inside the APK match source byte-for-byte. Content-addressed engine extraction selects the updated resource manifest. |
| APK | `artifacts/staging-performance/hok-ace-patch-optimized-debug.apk`; SHA-256 `9ea6af25da9299b753810ec43c2d8109ac3d6635c86e156810865afa50852a61`. ADB update succeeds; installed APK has the same hash. |
| Signer and native alignment | APK v2 signature verifies; certificate SHA-256 `aa67f1993e3a335ff798d085a3e818b12988739dd3d5e69f8bdd1be97f01c249`. All 84 native libraries pass ELF alignment; `zipalign -c -P 16 4` passes. |
| Pristine source | PC snapshot `dist/HOK ACE Patcher Data/pristine/20261016-101124/device-backup.tar`. Its package hashes match the saved snapshot record; phone and source marker both `1.6.0.1`, revision `0`. |
| Recovery backup | Current phone `packages` and `Watchdog`: 745 files archived and hash-verified before overwrite. Retained at `D:/scratch/hok-staging-performance/phone-pristine-20261017-retry/before-pristine.tar`, SHA-256 `c60d380b1c1aa2b19815bfb79bd1360a29a8e83acf96f724c84e7d008e638799`. |
| Restore | Transferred archive hash verified, old directories moved aside, pristine archive extracted, all 553 restored file hashes and the full file set match the PC archive. Temporary phone files removed after verification; PC recovery backup retained. |
| Normal game | Reinstalled normal APK; installed SHA-256 `29b3ee7e5a0d21de7d1282d704416402d341b651da95af2eeb5b274c818defdc` matches the saved recovery APK. `DEBUGGABLE` absent. Access APK is no longer installed. Phone reports 15 GB free. |
| Next-run state | Existing patch session is `COMPLETE`, `normal_verified: true`, `packages_dirty: false`. Fresh patching takes a live snapshot of the restored pristine layer. No patch run or game launch was started by the agent. Phone timing and screen acceptance remain for the user's rerun. |

The initial stdout-stream recovery backup hit its 300 s timeout before any game-data write; the
normal APK was restored. Retry created the recovery archive on the phone and used ADB file transfer,
which succeeded. Full restore receipt remains in the external retry directory; concise receipt is
`1aa2573:.scratch/staging-performance/phone-restore.json`. The partial archive from the timed-out attempt
is not a verified recovery backup.

## 2026-10-17 — User's phone patch completed; optimized patcher restored afterward

After reconnecting the Xiaomi, the patcher's visible log reports verified patch/normal-APK recovery
after an interrupted final installation. Retained session `174600da-38c5-4b2e-abf2-0e791f8f2f04`
is `COMPLETE`, `normal_verified: true`, `packages_dirty: false`. The game data was not rewritten
again during this verification. The normal game APK's installed hash remains the verified
`29b3ee7e5a0d21de7d1282d704416402d341b651da95af2eeb5b274c818defdc`; `DEBUGGABLE` is absent.

| Evidence | Result |
|---|---|
| Retained run metrics | Status `complete`, elapsed 768.868 s (12 min 49 s), sampled RSS peak 1,655,092 KiB, process-lifetime high-water RSS 1,801,792 KiB, observed free-space decrease 5,887,877,120 bytes, maximum battery temperature 42.2 C, maximum thermal status 0. Lifetime high-water is not necessarily this run's peak; sampling can miss peaks. |
| Visible phase log | Build begins 10:06:32, next access install begins 10:11:13: approximately 4 min 41 s for build. This is a log-derived interval, not an internal stage profile. Final recovery verified at 10:16:24. |
| Staging summary | Same override census as the offline control: 94 tables, 183,250 translated records; no skipped text or textures; existing single APK-append encoder refusal remains. |
| Build actually used | On reconnection the installed patcher hash is `956ec3a29e259e6f4495793f74032ade6d77a8a34f45af601e6161dfbb38724e`. Its packaged `extra_text.py`, `device_extensions.py` and contract lack the scan optimization, even after newline normalization. The cause of this intervening APK replacement is not established. These timings are therefore an older-code baseline, not an optimized phone benchmark. |
| Optimized patcher reinstated | ADB in-place update succeeds; installed APK hash is again `9ea6af25da9299b753810ec43c2d8109ac3d6635c86e156810865afa50852a61`. Completed game data and retained session are preserved. No second patch run was started. |
| Startup observation | Game process exists after launch; sampled AndroidRuntime/Unity error log has no lines. The screenshot shows the launcher, so this does not establish login/lobby or translated-screen acceptance. User screen checks remain pending. |

Evidence is retained under `artifacts/staging-performance/phone-completed-session/` (journal,
resource metrics and staging summary), with completion UI XML and the inspected installed APK
beside it. The earlier cancelled session remains a separate record; its cancellation is not
the completed session's final verdict.

**User verdict, 2026-10-17: works.** After the completed patch was verified and the user was asked
to open the game and check the translated screens, the user replied "Works". This establishes
user-reported success for this phone/run; individual screens were not enumerated. The completed
patch ran the older engine code, so this is not an optimized phone timing result. The optimized
patcher remains installed for future runs.

## 2026-10-17 — Read B-tree pages without loading shard payloads

Continued the offline staging optimization from the saved profile. The live-slot wrapper called
`btree_offsets(Shard(path))` on every single-shard slot-map build. `Shard` reads the whole file and
copies it into a mutable bytearray, although this check needs only the page table and tree pages.
`qts_relocate._read_btree_offsets` now reads those pages with seeks. The writable `Shard`, runtime
chunk scanner, stale-slot replacement and append read-back verification retain their existing paths.
Every check opens the current file afresh; there is no cache across package writes.

| Targeted evidence | Result |
|---|---|
| Red reproduction | `.venv/Scripts/python.exe -X utf8 1aa2573:.scratch/staging-performance/check_btree_reads.py` initially fails only the bounded-read assertion: 1,048,576 bytes read for a tiny synthetic tree, against a 32,768-byte ceiling. |
| Focused checks after change | Eight checks pass: active versus superseded physical pages, duplicate keys, bounded reads, fresh values after a write, absent leaves, truncated tree, wrong logical self-id, unreadable-tree fallback, and relocated-slot selection (some checks cover multiple properties). |
| Real-shard differential | `measure_btree_reads.py` compares all 120 pristine shards plus seven verified staged shards from `optimized1/out`: all 127 live-offset maps equal the legacy implementation. |
| Bytes returned by reads | Legacy 3,246,702,592 bytes; page reads 2,126,888 bytes (99.93% fewer). These are Python read bytes, not measured physical disk traffic. |
| Paired elapsed time | Legacy 10.170 s; page reads 2.275 s. Alternating implementation order per shard; ordinary Windows cache and scheduling, one pass. This is the tree check alone, not total staging. |

Raw per-shard paths, bytes and timings: `1aa2573:.scratch/staging-performance/tree-read-comparison.json`.
Reproduce with Python 3.12 using `measure_btree_reads.py` with the pristine game directory and
`D:/scratch/hok-staging-performance/optimized1/out` as positional directories, plus `--output <json>`.

The first full English staging run uses the same pristine dump, cached APK and `measure.py` command
as the baseline, with fresh external directory `D:/scratch/hok-staging-performance/tree-pages1`.
Raw timings are `1aa2573:.scratch/staging-performance/tree-pages1.json`; verification is
`1aa2573:.scratch/staging-performance/tree-pages-verification.json`. The real-shard comparison and small
regression checks ran concurrently during part of this first run; it is not an isolated timing trial.

| Full-run evidence | Result |
|---|---|
| Output equivalence | All 14 `.db` SHA-256 hashes equal the original `run1` baseline. Complete summary equals the previously baseline-verified `optimized1` control, normalizing only each run's prime-source path prefix. Counts and all skip lists are included. |
| Gates retained | 31 slot-map calls; 94 staged override text tables; 183,250 translated records; no skipped text or textures; existing single append encoder refusal unchanged. |
| First total elapsed / CPU | 270.807 s / 163.688 s. Earlier scan-optimized totals were 164.056 / 188.715 s. |
| Native ASTC encoding | 118.960 s, versus 30.551 / 63.865 s in the earlier scan-optimized runs. These nested times are already included in total elapsed. |
| Whole slot-map builds | 36.079 s, versus 43.157 / 32.854 s previously; this includes the unchanged chunk scanner and stale-slot recovery, not just the optimized tree check. |
| Repository verification | Eight focused tree checks, nine existing scan-guard checks, reference check, staging-contract check and diff whitespace check pass. |

A second full run, `D:/scratch/hok-staging-performance/tree-pages2`, ran without the concurrent
real-shard benchmark. Raw timings are `1aa2573:.scratch/staging-performance/tree-pages2.json` and full
verification is `1aa2573:.scratch/staging-performance/tree-pages2-verification.json`.

| Measurement | Second run |
|---|---:|
| Total elapsed / process CPU | 200.174 / 129.578 s |
| Whole slot-map builds, still 31 calls | 13.938 s |
| Native ASTC encoding, both layers combined | 88.703 s |
| Output equivalence | All 14 original package hashes and the complete normalized summary match again. |

**Verdict:** removes whole-shard reads and mutable copies from the live-offset check, with measured
paired read/time reduction and byte-identical staged output in both runs. Both full runs are slower
overall than the earlier scan-optimized runs; native encoding and other work vary substantially.
The repeat reduces whole slot-map time, but this establishes no end-to-end speedup or Android
timing claim. Source-only optimization: no executable/APK build, phone install or device cycle.

## 2026-10-17 — Small ASTC reuse

The user requested investigating duplicate texture encoding next. `audit_astc.py` wraps the real
encoder during full English staging against the same pristine dump and cached APK, preserving
every native call. It saves exact RGBA inputs, geometry, encoded outputs and call order under
`D:/scratch/hok-staging-performance/astc-audit1/`. That audit output matches all 14 original
baseline package hashes and the full normalized summary (`astc-audit-verification.json`). Audit
recording adds overhead, so its full elapsed time is diagnostic, not a fair uncached speed control.

| Audit evidence | Result |
|---|---:|
| Native requests / exact unique inputs | 3,654 / 1,481 |
| Repeated requests | 2,173 |
| Total native encode time / repeated native time | 26.634 / 1.324 s |
| Unique captured RGBA bytes / encoded bytes | 81,493,984 / 6,048,016 |
| Model: 512 entries, inputs no larger than 4096 bytes | 2,035 hits; 1,679,360 bytes peak retained input + output payload |

The repeats are mostly cheap strips. Most large images are unique on this input; the follow-up
below identifies two repeated full-image inputs. Caching all large images would retain much more
memory with little additional benefit. `mobile_graphics.encode_astc`
now uses an LRU of at most 512 small results. Exact pixel bytes, width, height and both footprint
dimensions are the key. Large images use the unchanged native function, encoder settings stay
unchanged, and failures are not cached. Pixel input retention is bounded to 2 MiB, plus encoded
outputs and Python overhead. The cache lives only in this process and stores no mutable package state.

`check_astc_reuse.py` first fails its duplicate-request assertion (two native calls instead of one).
After the change all eight focused checks pass: identical requests, changed pixels, changed geometry,
changed footprint, large-image bypass, the 4096-byte boundary, failure retry and LRU eviction/capacity.

The first isolated replay failed on sample 240 even with reuse disabled. Its native output differs
when the audit's initial large 8x8-footprint image is omitted. A fresh process encoding that large
image first reproduces the recorded bytes; beginning with a small 4x4-footprint strip does not.
The cause inside the native library is not established; this first-request dependency was not changed.
The corrected replay preserves the first
native request (sample 0) before timing, empties the result cache each round, and alternates native
versus reuse order. All 3,362 small requests match their recorded encoded bytes in all six passes.

| Replay round | Uncached small encoding | Reused small encoding | Native calls before → after |
|---|---:|---:|---:|
| 1 | 1.764 s | 0.968 s | 3,362 → 1,327 |
| 2 | 1.783 s | 0.950 s | 3,362 → 1,327 |
| 3 | 1.738 s | 0.923 s | 3,362 → 1,327 |

These are the small-input sequence only, excluding initial native setup and the expensive large
images. The measured saving is about 0.8 s, not the majority of texture encoding or full staging.
Evidence and reproduction scripts live in `1aa2573:.scratch/staging-performance/`: `astc-audit-summary.json`,
`astc-replay.json`, `analyze_astc_audit.py` and `replay_astc.py`. The replay takes the external audit
run directory and `--output <json>`; the audit accepts the existing `measure.py` arguments.

The optimized full run uses a fresh `D:/scratch/hok-staging-performance/astc-reuse1` directory with
the normal `measure.py` command, without audit recording or cProfile. The harness now includes the
small-result cache counters in its timing JSON, outside the shipping staging summary.

| Full-run verification | Result |
|---|---|
| Package bytes | All 14 `.db` SHA-256 hashes equal the original baseline. |
| Complete summary | Equals the already baseline-verified control, normalizing only per-run prime-source paths; all counts, skips and package reports unchanged. |
| Encoder work | 3,654 requests, 2,035 cache hits, 1,327 small misses and 292 larger native requests: 1,619 actual encodes instead of 3,654. Cache ends at its 512-entry limit. |
| Full elapsed / CPU | 108.716 / 51.172 s. The audit run took 130.670 / 54.281 s, but recording and ordinary cache/scheduling differences prevent attributing that total difference to reuse. |
| Regression and repo checks | Eight cache-boundary checks, eight tree-read checks and nine scan-guard checks pass; reference, staging-contract and diff whitespace checks pass. |
| Evidence | `1aa2573:.scratch/staging-performance/astc-reuse1.json` and `astc-reuse-verification.json`. |

**Verdict:** keep the bounded small-result reuse. It removes 2,035 native calls on this input,
preserves all staged bytes and saves about 0.8 s in the paired small-input replay. It does not remove
the expensive unique full-image work or establish an overall staging speedup. Coverage is unchanged.
Source-only change: no executable/APK build, phone install or device cycle.

## 2026-10-17 — Remaining duplicate encoding after bounded reuse

The user requested continuing the offline duplicate-encoding investigation. Replayed the saved
audit's call order through the existing 512-entry, 4096-byte LRU policy, without encoding again
or staging another package. `remaining_astc_duplicates.py` reproduces the already verified 2,035
hits and explains every repeated request that still reaches the native encoder.

| Remaining reason | Duplicate calls | Recorded native work |
|---|---:|---:|
| Small input was evicted | 111 | 0.061 s |
| Input exceeds the size limit | 27 | 0.261 s |
| **Total** | **138** | **0.322 s** |

Two of the 27 oversized repeats are full 568x304 images, 690,688 RGBA bytes each: sample 1438,
seen again for texture `8479F18546A1B9B7`, costs 0.143 s; sample 1441, seen again for
`BD31CADEBB589D0C`, costs 0.118 s. The other 25 oversized repeats cost just 0.000293 s combined.
This corrects the earlier blanket statement that large images were all unique; most are unique,
and these two repeated full images offer only 0.260 s of recorded work to avoid.

**Verdict:** keep the current cache limit. Even eliminating every remaining duplicate would avoid
only 0.322 s of encoder work in this audit, before reuse overhead; this is a recorded-work estimate,
not a measured additional speedup. No further shipping-code change is justified by duplicate encoding.
Package reads/writes and unique-image encoding remain better candidates for the next investigation.
Evidence: `1aa2573:.scratch/staging-performance/astc-remaining-duplicates.json`; reproduction:
`remaining_astc_duplicates.py <external-audit-run>/astc-audit.json --output <json>` with Python 3.12.
No package writes, APK/executable build or phone access in this follow-up.

## 2026-10-17 — Remove full-file temporary copies from writable shard I/O

The user requested implementing the package-read/write optimization next. The saved profile
identified substantial file handling costs; source inspection found `Shard.__init__` loaded an
immutable full-file buffer and copied it into a bytearray, while `save` copied a full bytearray
slice and then copied it again into bytes before writing. These temporary copies are unnecessary
for the package writer's mutable buffer.

`Shard` now determines the size through its open file handle, allocates one bytearray, and fills it
with `readinto`. Short reads continue filling the remaining view; premature EOF or an extra byte
after the expected end refuses a file that changed size during loading. Saving retains the original
header updates, growth rounding, padding and bounded file length, but passes a memoryview to the
existing write path. The view is released before returning so later appends can resize the data.
No package state is shared across writers, no on-disk write is skipped, and append read-back stays.

| Focused verification | Result |
|---|---|
| Red reproduction | `check_shard_io.py` fails two memory assertions before the change: loading a 4 MiB fixture peaks at 8,389,002 Python bytes; saving allocates 8,388,726 additional bytes. Byte/lifecycle checks already pass. |
| After change | Seven I/O checks pass: load/save memory bounds, legacy bytes with growth and excess tail, repeated save/reload, failure-path outer-view release, short reads and changed-size refusal, zero padding and header growth. |
| Real file benchmark | `measure_shard_io.py` generates one valid 64 MiB synthetic shard plus two disposable copies under `D:/scratch/hok-staging-performance/shard-io-pairs1`; three alternating legacy/direct trials, same last-byte edit. Every saved SHA-256 matches; source unchanged. Setup, copies and hashes are outside timings. |

| 64 MiB shard measurement | Legacy | Direct buffer |
|---|---:|---:|
| Python allocation peak while loading | 128.001 MiB | 64.010 MiB |
| Additional Python allocation peak while saving, no growth needed | 128.000 MiB | 9.32 KiB |
| Load elapsed range, three trials | 0.132–0.424 s | 0.130–0.317 s |
| Save elapsed range, three trials | 0.779–0.912 s | 0.764–0.812 s |
| Load CPU range | 0.047–0.078 s | 0.031 s |
| Save CPU range | 0.094–0.141 s | 0.047–0.078 s |

Memory measurements use `tracemalloc`, not total process RSS; save peaks exclude the already
allocated mutable shard and the benchmark needs no growth padding. The original buffer and other
pipeline objects remain live. Wall times include normal Windows caching/scheduling and no fsync;
the benchmark supports eliminating memory copies, not a guaranteed overall speedup.
Raw paired evidence: `1aa2573:.scratch/staging-performance/shard-io-pairs.json`. Reproduce with Python 3.12:
`measure_shard_io.py --work <new-external-directory> --output <json>`. The full staging harness now
records nested `Load writable shards` and `Save writable shards` timings, already included in
the exclusive stages and never added to them.

Full English staging uses the same pristine dump and cached APK in a fresh
`D:/scratch/hok-staging-performance/shard-io1` directory. Raw timings are
`1aa2573:.scratch/staging-performance/shard-io1.json`; package hashes and full-summary verdict are
`1aa2573:.scratch/staging-performance/shard-io-verification.json`.

| Full-run verification | Result |
|---|---|
| Package bytes and summary | All 14 original baseline `.db` SHA-256 hashes match. Complete summary equals the previously baseline-verified control after normalizing only per-run prime-source paths. Counts, package reports and every skip list unchanged. |
| Writable shard I/O | 13 loads, 1.683 s combined; 13 saves, 21.661 s combined. These nested values are already included in stage totals. |
| Full elapsed / process CPU | 110.152 / 48.734 s, versus the preceding ASTC-reuse run's 108.716 / 51.172 s. Ordinary sequential runs, not controlled wall-time trials. |
| Regression checks | All 32 pass: seven I/O, eight tree-read, nine scan-guard and eight ASTC-reuse checks. Reference, staging-contract and diff whitespace checks also pass. |

**Verdict:** keep direct-buffer package I/O for the proven removal of full-size temporary copies
and byte-identical results. No overall elapsed-time improvement established. No claim about total
pipeline RSS or Android memory/performance; the allocation benchmark is a focused Windows check.
Coverage unchanged; no executable/APK build, phone install or device cycle.

## 2026-10-17 — Save only changed 64 KiB shard regions

The user authorized continuing offline to investigate reduced disk writes. A deterministic 4 MiB
fixture shows that the preceding `Shard.save` submits 4 MiB even when unchanged, and the same amount
for a one-byte edit. `check_changed_writes.py` initially fails three write-volume/idempotence assertions;
its byte-preservation checks already pass.

`Shard.save` now opens the staged file for read/write, compares bounded 64 KiB regions with the full
intended output buffer and writes only differing regions. It recreates a missing file, preserves
the former writer's padding/header behavior and final length, and truncates an excess disk tail.
An unchanged repeat save submits no writes. It compares current disk bytes afresh, so arbitrary
in-memory edits and external disk differences need no dirty-range cache or write bookkeeping.
Short writes raise; parent and per-write views release even when an exception traceback is retained.
This changes staged-file I/O only; package layout, gates and read-back verification are unchanged.

Nine changed-write checks pass: unchanged save, one-byte write bound and second-save idempotence,
growth/header/distant edits against legacy bytes, missing-file recreation, extra-tail truncation,
external same-size disk mutation, 600 appended records causing a root split, relocation live-slot
repointing, and write-error/short-write buffer release. Together with the earlier checks, 41 pass.
The old save-memory guard is updated from 128 to 256 KiB to allow bounded comparison buffers;
full-file temporary copies remain prohibited by the assertion.

`measure_shard_io.py --control whole` compares against the immediate preceding whole-buffer writer,
without reintroducing the older whole-file memory copies. Three trials alternate implementation
order, with setup/copies/hashes excluded. Every saved SHA-256 matches and source bytes stay unchanged.

| 64 MiB fixture save, three trials | Whole-buffer writer | Changed-region writer |
|---|---:|---:|
| One-byte edit elapsed | 0.131–0.138 s | 0.027–0.031 s |
| One-byte edit plus 8 MiB appended | 0.154–0.205 s | 0.036–0.077 s |
| Extra Python allocation peak, one-byte edit | ~9.3 KiB | ~137.3 KiB |

These ordinary Windows-cache measurements show the focused save improvement and its bounded-memory
tradeoff; they exclude fsync and do not establish an Android or overall staging speedup. Evidence:
`1aa2573:.scratch/staging-performance/changed-write-pairs.json` and `changed-write-growth.json`. Reproduce
with `measure_shard_io.py --control whole [--append-mib 8] --work <new-external-dir> --output <json>`.

Scratch housekeeping before this experiment: removed only the agent-generated, baseline-equivalent
`D:/scratch/hok-staging-performance/shard-io1` and `astc-reuse1` directories after validating their
saved receipts and checking resolved paths/reparse points. Their timing JSON and hash receipts remain
in `1aa2573:.scratch/staging-performance/`. Original baseline controls, the pristine dump, all recovery
backups and `astc-audit1` input recordings are retained. This freed space for a fresh full experiment;
the removed package outputs were duplicates that can be regenerated, not recovery sources.

Full English staging with the same pristine dump and cached APK runs in a fresh
`D:/scratch/hok-staging-performance/changed-writes1` directory. `audit_shard_writes.py` wraps file
handles only during `Shard.save`, counting reads and submitted writes without changing their bytes.
For each save it records the final file size, which is exactly what the preceding whole-file writer
would have submitted. This counterfactual does not require another legacy staging run. It excludes
package copies, the compiled text stager's I/O, other index writes and APK extraction; these are
shard-save counters, not total pipeline or physical disk traffic.

| Full-run evidence | Result |
|---|---|
| Byte equivalence | All 14 original baseline `.db` SHA-256 hashes equal; the full normalized summary matches the verified control, including all counts, package reports and skip lists. |
| Saves / whole-file equivalent | 13 / 1,033,682,944 write bytes |
| Actual submitted writes | 86,491,136 bytes in 1,323 calls; **91.633% fewer write bytes** |
| Comparison reads | 950,321,152 bytes returned by file reads |
| Combined shard-save elapsed | 2.266 s, versus 21.661 s in the preceding whole-buffer staging run. Nested in stage totals; ordinary sequential Windows runs, not controlled paired staging trials. |
| Full staging elapsed / CPU | 134.643 / 84.141 s, versus 110.152 / 48.734 s previously. |
| APK ASTC encoding | 49.177 s, versus 20.930 s previously. Native encoding variation outweighs the save-time reduction; no overall speedup established. |
| Regression and repo checks | All 41 pass (nine changed-write, seven I/O, eight tree-read, nine scan-guard, eight ASTC-reuse); references, staging contract and diff whitespace pass. |

Raw evidence: `1aa2573:.scratch/staging-performance/changed-write-audit.json`, `changed-writes1.json` and
`changed-writes-verification.json`. Reproduce the full audit using `audit_shard_writes.py` with the
existing `measure.py` arguments and a new external run directory.

**Verdict:** keep changed-region saves. The paired file benchmarks improve, actual staged bytes are
identical, and submitted shard-save writes fall 91.6% on this input. It costs bounded comparison
memory and extra reads; no Android or end-to-end performance claim. Coverage unchanged. No
executable/APK build, phone install or device cycle.

## 2026-10-17 — Optimized Android APK installed; isolated engine checks pass

The user asked the agent to perform the next useful step after the offline optimizations. Built
and verified the Android artifact, checked live update compatibility and clean retained sessions,
updated only the development patcher, then ran app-private engine probes on the connected Xiaomi.
The normal game APK was never replaced and no game-data command or patch coordinator was run.

| Artifact / compatibility check | Result |
|---|---|
| Main build | Offline `:app:assembleDebug -PpatchVersionCode=30` passes; version 1.6.1.3/code 30 matches the installed development patcher for an in-place update. |
| APK | `artifacts/staging-performance/hok-ace-patch-all-optimizations-debug.apk`; SHA-256 `28f8be573e882d96953cbfddb54611114d023de8c7eab3ca7f81530b8855e68e`. Installed hash matches. |
| Packaged engine | All 855 manifest payloads match both manifest hashes and repository bytes. `qts_relocate.py`, `mobile_graphics.py` and `build_device_patch.py` extracted on the phone match source hashes; content-addressed engine id `ff5d8aa28fad5fc986033a2845e50bc8825e3ebd37239a448be41249437240db`. Research files are excluded. |
| Signer / alignment | APK v2 signature verifies. Certificate SHA-256 `aa67f1993e3a335ff798d085a3e818b12988739dd3d5e69f8bdd1be97f01c249` matches the copied installed patcher. All 84 native libraries pass static 16 KiB ELF alignment; `zipalign -c -P 16 4` passes. This is not acceptance on a physical 16 KiB-page device. |
| Test artifact | Offline `:app:assembleDebugAndroidTest -PpatchVersionCode=30` passes. `artifacts/staging-performance/package-io-androidTest.apk`, SHA-256 `b41afa784bedce2cc117779e4bc2152ae26a0de2f3a8157ac07561f1235a0322`; same signer. |

Added `PackageIoProbeTest` under `androidTest`, using only a temporary directory in the target app's
cache. The runner invokes this plus the existing `EngineProbeTest` and `NativeDependencyProbeTest`:

| Android check | Result |
|---|---|
| Embedded runtime / core codecs | Pass: Python 3.12, full codec gate, catalog count, LZ4 and Zstandard round trips. |
| Other native dependencies | Pass: frame codec, native Zstandard backend and FreeType rendering. |
| Writable shard I/O | Pass: a one-byte edit submits 65,536 bytes; unchanged repeat submits zero. A 600-record root split saves byte-identically to the former full writer; both live-offset readers agree and buffer resizing works after save. |
| Small ASTC reuse | Pass: repeated small input produces a cache hit and identical bytes to a fresh native encode on this phone. |
| Runner | `OK (4 tests)`, 5.399 s reported test time. This is fixture runtime, not full patch/staging time. |

MIUI initially rejected the separate test APK with `INSTALL_FAILED_USER_RESTRICTED` after the main
patcher update succeeded. The user explicitly chose retry and approved installation on the phone;
the retry succeeded. Both retained session journals are byte-identical to the initial pre-update
state: the completed session remains `COMPLETE`, the cancelled session remains `CANCELLED`, both
have `normal_verified: true`, `packages_dirty: false` and no mutation intent. The normal APK hash
remains `29b3ee7e5a0d21de7d1282d704416402d341b651da95af2eeb5b274c818defdc`.

Evidence: `1aa2573:.scratch/staging-performance/android-optimized-artifact.json`, `android-optimized-native.json`,
`android-installed-engine.json`, `android-optimization-verification.json`, and raw before/after
receipts plus `instrumentation.log` under `artifacts/staging-performance/android-optimization-checks-retry/`.
The initial pre-update receipt and copied prior patcher APK are retained beside them. Build and
isolated-check commands are documented in `android/README.md`; no test-only code is bundled into
the normal app APK. Reference, staging-contract and diff whitespace checks pass.

**Verdict:** optimized development patcher is installed and the targeted Android runtime checks
pass. This is not a full patch run, pristine restore, device cycle, game-screen verdict or Android
end-to-end performance measurement. Existing translated game data was left alone.

## 2026-10-17 — Optimized phone benchmark preparation

The user explicitly requested a phone benchmark, authorizing a verified backup of the working
translation, restoration of the matching pristine layer and a real patch run. The fresh recovery
archive is kept outside the repository. To reserve PC space, removed only the regenerable
`D:/scratch/hok-staging-performance/tree-pages1` and `tree-pages2` output directories after checking
their saved hash receipts, resolved allowlisted paths and absence of reparse points. Timing JSON
and verification receipts remain in `1aa2573:.scratch/staging-performance/`; pristine and recovery data remain.

The first restore preflight stopped before package writes because it searched private `files/` for
the update receipt. It restored and hash-verified the normal APK. The actual receipt is
`/sdcard/Android/data/com.tencent.tmgp.osgame/files/Cache/Update/NewVersionInfo.json`; its
`needDownloadSize` is zero. `phone_benchmark_restore.py` now checks that exact external receipt.
Both APK signers, installed optimized patcher identity, clean retained session journals and the
pristine archive were verified before the retry. Live package 1 is version `1.6.0.1`, revision `0`,
matching the pristine snapshot. No benchmark timing is established by these preparation steps.

## 2026-10-17 — Optimized phone benchmark completes with identical staged bytes

Restored all 553 pristine archive files and verified the normal APK before starting the real
production patch flow on Xiaomi M2007J3SG (`f15a72e`, Android 12). Shizuku was stopped; started it
with the command displayed by its own app, then the user explicitly granted HOK ACE access.
Preparation reused verified cached APKs. The new session is
`bbf81617-5ac4-4ad8-aaa2-3a295e27db8c`, engine
`ff5d8aa28fad5fc986033a2845e50bc8825e3ebd37239a448be41249437240db`.

The fresh pre-restore recovery archive contains 745 hash-verified files and remains at
`D:/scratch/hok-staging-performance/phone-benchmark-20261017-run2/before-benchmark.tar`, SHA-256
`f4551082144e41acc3bedbabfcfa53eb4168dfab1868e3d73f97ada0bd10e584`. Its receipt is
`1aa2573:.scratch/staging-performance/phone-benchmark-restore.json`. The earlier recovery archive is retained too.

| Measurement | Earlier phone run | Optimized phone run |
|---|---:|---:|
| Internal build timer (`metrics.json`) | 202.430 s | 174.746 s (13.7% less time) |
| `build_snapshot` bridge, including input verification | 261.326 s | 233.408 s |
| Patch resource timer | 768.868 s | 554.604 s (9 min 15 s) |
| Maximum sampled RSS | 1,655,092 KiB (1,616.3 MiB) | 771,200 KiB (753.1 MiB; 53.4% lower) |
| Process-lifetime high-water RSS | 1,801,792 KiB | 953,016 KiB |
| Observed free-space decrease | 5,887,877,120 bytes | 5,762,338,816 bytes |
| Maximum battery temperature / thermal status | 42.2 C / 0 | 42.0 C / 0 |
| Resource samples / unavailable readings | 768 / 0 | 554 / 0 |

These are single sequential runs, not controlled paired phone trials. The earlier total includes
interrupted final-install recovery; do not attribute the total-time difference entirely to the engine
optimizations. The resource timer starts after engine/APK preflight and session creation; it excludes
the PC backup/pristine restore and initial APK preparation. This run's worker start to destruction is
about 590 s (9 min 50 s). The internal build timer excludes snapshot/APK verification that precedes
`build_scratch`. RSS is sampled once per second and can miss peaks; process high-water is lifetime-wide.
Free-space observations can include other apps. USB charging was active; before patching, battery
temperature was 38.7 C and charge 45%.

| Correctness / recovery check | Result |
|---|---|
| Staged bytes | All 14 staged `.db` SHA-256 hashes exactly match the earlier phone run. |
| Staging report | Entire summary matches after replacing only session UUIDs in paths. Override census remains 94 tables / 183,250 translated records. |
| App counters | 388 text tables, 398 applied textures; one skipped table, zero skipped textures. The known APK-append encoder refusal remains; coverage is unchanged. |
| Final journal | `COMPLETE`, `normal_verified: true`, `packages_dirty: false`; no mutation/recovery-normal intent. |
| Installed game | SHA-256 `29b3ee7e5a0d21de7d1282d704416402d341b651da95af2eeb5b274c818defdc`; `DEBUGGABLE` absent. |
| Installed optimized patcher | SHA-256 `28f8be573e882d96953cbfddb54611114d023de8c7eab3ca7f81530b8855e68e`. |
| Startup observation | Normal game launches and process is still present afterward. Recent sampled AndroidRuntime/Unity error output is empty. User subsequently confirmed the translation looks right. |

Raw small receipts, original/optimized sessions, logs and internal timers are retained under
`artifacts/staging-performance/phone-benchmark-optimized/`. Reproduce read-only collection with
`1aa2573:.scratch/staging-performance/capture_phone_benchmark.py`; the result checks are in
`verify_phone_benchmark.py` and `1aa2573:.scratch/staging-performance/phone-benchmark-verification.json`.
The receipt collector was corrected to treat legacy ADB `exec-out` missing-file messages as absent
optional metrics, because that protocol can merge stderr and return zero. This affected local
collection only; it did not interrupt the patch worker.

**Verdict:** real optimized phone patch completed with identical output bytes and verified normal
APK restoration. This run measured a shorter internal build and substantially lower sampled peak
memory. After being asked to check login, lobby and cards, the user replied
"Works — translation looks right" on 2026-10-17. This is user-reported screen acceptance for this
optimized run; individual screens were not separately enumerated. The benchmark and device check
are complete.

## 2026-10-17 — Reuse texture chunk offsets only for an immediately created package copy

After the user accepted the optimized phone run and requested further offline work, inspected the
saved profile. Texture staging scanned each source package and then its newly copied output before
relocation. That second scan discovers the same offsets in byte-identical files. `port_graphics` now
retargets the pending source slots' paths to the copy if this call created it. If output already
exists, the original fresh scan remains mandatory: earlier passes may have relocated chunks.
There is no persistent slot-map cache, and package writers, codecs, texture gates and summary fields
are unchanged. The `build_patch` contract and texture feature record were updated together.

| Verification / measurement | Result |
|---|---|
| Targeted checks before the change | Four pass; the fresh-copy check fails on the unwanted second scan. |
| Targeted checks after the change | All five pass: every chunk gets the output path and source offset for a new copy; an existing output uses its distinct current offsets; unchanged, refused and wrong-length textures do not copy/write. |
| Full staging | Fresh external `D:/scratch/hok-staging-performance/graphics-copy-slots1`, English, the same pristine dump and cached normal APK. |
| Output correctness | All 14 `.db` hashes match the original verified baseline. Full normalized summary, counts, package reports and skip lists match the retained control. Coverage is unchanged. |
| Texture-stage slot scans | **8 → 4**; total measured slot-map calls **31 → 27**. |
| Texture-stage slot-scan time | 11.256 s in preceding changed-write run; 4.589 s now. Ordinary sequential Windows runs, not controlled paired timing. |
| Texture stage, exclusive of other measured stages | 38.915 s before; 37.016 s now. Nested slot-scan savings cannot simply be added to other stage measurements. |
| Full elapsed / CPU | 102.033 / 47.703 s, versus 134.643 / 84.141 s before. APK ASTC time also changed from 49.177 to 20.951 s; do not attribute the overall difference to slot reuse. |
| Regression checks | All 46 pass: previous 41 plus five fresh-copy checks. |

Receipts: `1aa2573:.scratch/staging-performance/graphics-copy-slots1.json` and
`graphics-copy-slots-verification.json`. Reproduce the focused checks with
`.venv/Scripts/python.exe 1aa2573:.scratch/staging-performance/check_graphics_copy_slots.py`; reproduce
full staging with the existing `measure.py` arguments and a new external run directory.

For disk space, removed only the agent-generated `D:/scratch/hok-staging-performance/run2` after
re-hashing all 14 outputs against its retained receipt and checking the resolved exact path and
absence of reparse points. Its timing/hash receipts remain in `1aa2573:.scratch/staging-performance/`, and
its log was saved to `artifacts/staging-performance/run2-staging-before-cleanup.log`. Original
`run1`, normalized control `optimized1`, latest changed-write output, pristine data and every phone
recovery backup remain. No phone commands, Android builds or installations were performed here.

**Verdict:** keep this narrow fresh-copy optimization. It removes four proven duplicate scans
without changing staged bytes. Existing output still gets a fresh scan. Android timing and screen
acceptance for this additional change are unmeasured; the accepted phone installation retains the
previous optimized engine.

## 2026-10-17 — Reuse the read-only prime slot map during append

Continued offline at the user's request. `add_prime_only` already builds a prime package's slot map
to read and translate its wanted assets, then `qts_insert.add_assets` scanned the same unchanged
source again. It now passes that local map through the optional keyword-only `source_slots`.
Direct callers that omit the keyword still scan their source normally. Output is still reopened
through `QtsPackage`, scanned afresh and decoded for the mandatory appended-asset read-back. No
cross-call cache, package layout, encoding setting, allowlist or append gating changed. Updated
the staging contract and prime-only append feature record in the same edit.

| Verification / measurement | Result |
|---|---|
| Targeted checks | Four pass: supplied source map avoids rescan and still uses fresh output slots for read-back; direct-call fallback scans; read-back mismatch raises; encoder refusal still skips the asset. Before implementation, the direct-call case passed and the three supplied-map cases failed on the unsupported keyword. |
| Full offline staging | New external `D:/scratch/hok-staging-performance/append-source-slots1`, same English catalog, pristine dump and cached normal APK. |
| Output | All 14 `.db` hashes match the original baseline. Full normalized summary, all counts and skip lists equal the verified control. |
| Append slot scans | **12 → 8**; total measured slot-map calls **27 → 23**. Four mandatory fresh output scans remain. |
| Append slot-scan time | 4.554 s before; 3.836 s now. Sequential Windows observations, not a controlled timing comparison. |
| Full elapsed / CPU | 169.410 / 120.969 s, versus 102.033 / 47.703 s before. |
| APK ASTC encode time | 76.586 s now, versus 20.951 s before; encoding inputs/settings and final output hashes are unchanged. Encoding variation dominates the total difference. No overall speedup established. |
| Regression checks | All 50 pass: previous 46 plus four source-map checks. |

Evidence: `1aa2573:.scratch/staging-performance/append-source-slots1.json` and
`append-source-slots-verification.json`. Focused command:
`.venv/Scripts/python.exe 1aa2573:.scratch/staging-performance/check_append_source_slots.py`.
Full run uses the existing `measure.py` command with a fresh external run directory.

Freed space only by removing the regenerable `D:/scratch/hok-staging-performance/optimized2`
directory after re-hashing its 14 outputs against the retained verification receipt, checking the
resolved exact path and refusing reparse points. Its timing/hash receipts remain, and its log was
copied to `artifacts/staging-performance/optimized2-staging-before-cleanup.log`. Original baseline
`run1`, normalized control `optimized1`, current experiment outputs, pristine inputs and all phone
recovery archives remain. No phone commands, APK build or install were run.

**Verdict:** keep removal of four duplicate source scans, with unchanged output and read-back
verification. No end-to-end speedup claim. Android timing and screen acceptance of this additional
offline change remain unmeasured. The large observed ASTC timing variation remains a useful next
offline investigation target.

## 2026-10-17 — CPU core placement reproduces the ASTC timing swing

The user requested investigation of image-encoding time variation. Used the diagnosing-bugs
workflow against the retained real RGBA/ASTC audit recordings, without rebuilding packages or
touching the phone. The replay invokes the unchanged native `_encode_astc`, preserving the audit's
first 8x8 encode before the chosen inputs. All 72 final audit calls are the APK image sequence:
70 unique inputs, none at or below the small-result cache's 4096-byte limit. Every replayed image
is compared byte-for-byte with its recorded native output.

The initial isolated large image (sample 1475) took 0.819–0.961 s over nine calls in three fresh
processes. Three unrestricted full 72-image batches took 21.028, 22.066 and 21.925 s, so this quiet
replay did not initially reproduce the saved staging profile's 20.951–76.586 s swing. Ranked
suspects before controlled testing: CPU placement, power/contention, then initialization order.
Changing only benchmark-process affinity reproduced the large difference, including in reversed
order; this was then confirmed with the full image sequence.

| Controlled replay | Result |
|---|---|
| Host | Intel Core i5-1235U; Windows `GetSystemCpuSetInformation` reports logical CPUs 0–3 in efficiency class 1, CPUs 4–11 in class 0. CPU 0 is the higher-performance class; CPU 11 is the efficiency class. |
| One image, three encodes per fresh process; CPU order 0, 11, 11, 0 | Batch wall times 2.404, 8.535, 8.524, 2.581 s. Same output bytes in every case. |
| Full 72-image replay, CPU 0 | **20.490 s wall / 19.203 s CPU**. |
| Full 72-image replay, CPU 11 | **76.255 s wall / 73.172 s CPU**; **3.72×** the CPU-0 wall time. |
| Encoder identity / settings | Both use astc-encoder-py 0.1.12, the identical `_encoder_avx2.pyd` SHA-256 `d4cd289885af9f0b05d2043d5ab7dbbaa590cccf4615f8f32cebe8531549d769`, one encoder thread, existing quality 85 and identical recorded configuration fields. |
| Output | All 72 hashes equal between the two CPU placements and match the retained audit; no quality or content change. |
| Repeat with fixed CPU 0, three identical encodes per process | 2.316 and 2.333 s totals; individual-call max/min ratio 1.025. Timing-variation detector passes at the 1.5 threshold. |

`probe_astc_variation.py` deliberately exits nonzero when the comparable timing ratio exceeds 1.5,
after saving all evidence. The mixed-core probes therefore fail that diagnostic assertion as
intended; the fixed-core control passes. This is the reproducible performance signal, not a patcher
test failure. Affinity is set only on disposable replay children and expires when they exit. No
system power setting or production process affinity was changed. The Windows topology is captured
read-only by `capture_cpu_topology.py`; the installed encoder's `encoder.py` and `encoder.pyi`
provide local evidence for AVX2 dispatch and the default one-thread context.

Evidence in `1aa2573:.scratch/staging-performance/`: `astc-variation-baseline.json`,
`astc-variation-prime.json`, `astc-variation-affinity.json`, `astc-variation-prime-affinity.json`,
`astc-variation-fixed-core.json`, `astc-cpu-topology.json`, and `astc-variation-verification.json`.
Reproduce the intentionally red full comparison with:
`.venv/Scripts/python.exe 1aa2573:.scratch/staging-performance/probe_astc_variation.py D:/scratch/hok-staging-performance/astc-audit1 --prime-sequence --cpus 0,11 --output <receipt.json>`.
For a short stable control, use `--cpus 0,0 --repeats 3` without `--prime-sequence`.
The CPU ids are measured for this PC only; other machines require their own topology/allowed mask.

**Verdict:** CPU placement alone reproduces the magnitude of the Windows encoder-time swing
with identical inputs, binary, settings and output. This supports CPU scheduling as an explanation
of the earlier timing variation; those historical runs did not record their cores, so their exact
placement cannot be proven retrospectively. Compare future PC performance on the same CPU class
and record process affinity. No codec-quality change or shipping fix is justified by this evidence.
This is not an Android timing result, and no phone, APK or translation payload was changed.

## 2026-10-17 — Final combined optimization build for PR preparation

At the user's request to open one PR for the work, built the final combined source (including the
two later slot-map reuse changes) offline with
`android/gradlew.bat -p android --offline :app:assembleDebug :app:assembleDebugAndroidTest -PpatchVersionCode=30`.
Both tasks pass. The resulting development APK SHA-256 is
`6dcf4c62b1f9234f745897ae6a01a30d9b90811b50e5372b99c2e258089edd47`; engine manifest id is
`d689b1bd5f47891650a64195652433e19bdeba6564c2c2fff95b806582b0fadd`.
All 855 packaged payloads match their manifest and repository bytes, and research is excluded.
Receipt: `1aa2573:.scratch/staging-performance/android-pr-artifact.json`. Reference, staging-contract and
diff checks pass. This final build was not installed; the accepted phone benchmark remains evidence
for the earlier engine, and the two later scan-reuse changes retain offline byte-equivalence evidence.

## 2026-10-17 — Multi-threaded ASTC encoding

Continuing the PR #11 optimization work. After the earlier changes, the 72 large APK-only images
dominate staging (single-threaded native encoding). `astc_encoder.ASTCContext` takes a `threads`
argument; `mobile_graphics` now passes `ASTC_THREADS = os.cpu_count()`. Settings (LDR, footprint,
quality 85, swizzle) are unchanged.

`probe_astc_threads.py` replays all 3,654 audited calls in order in a fresh process per thread count
(the context keeps state between calls) and compares each output with the recorded native bytes.

| Threads (i5-1235U, 12 logical CPUs) | Encode wall, two orders | Mismatches |
|---|---|---:|
| 1 | 27.64 / 26.95 s | 0 |
| 2 | 16.64 / 15.91 s | 0 |
| 4 | 15.17 / 15.30 s | 0 |
| 8 | 13.09 / 12.74 s | 0 |
| 12 | 11.42 s | 0 |

Full offline staging (`D:/scratch/hok-staging-performance/astc-threads1`, same English catalog,
pristine dump and cached APK): all 14 staged `.db` hashes and the complete normalized summary match
the verified control. Total wall 118.5 s (previous receipt `append-source-slots1`: 169.4 s); APK-only
encoding 9.0 s versus 76.6 s. That earlier 76.6 s matches the efficiency-core placement found above,
so the fair comparison is roughly 20 s on performance cores to 9 s. Process CPU rose 121 → 136 s from
thread overhead. `check_graphics.py` passes. A new Android probe,
`PackageIoProbeTest.testThreadedAstcMatchesSingleThread`, requires identical bytes between a
1-thread and an `ASTC_THREADS` context over three random images; it passes on Windows and compiles
in `:app:assembleDebugAndroidTest`, but has **not** run on a phone (none attached).

Evidence in `1aa2573:.scratch/staging-performance/`: `astc-threads1.json`, `astc-threads2.json`,
`astc-threads3.json`, `astc-threads-run1.json`, `astc-threads-verification.json`. Reproduce:
`.venv/Scripts/python.exe 1aa2573:.scratch/staging-performance/probe_astc_threads.py D:/scratch/hok-staging-performance/astc-audit1 --threads 1,2,4,8 --output <receipt.json>`.

**Verdict:** threaded encoding is byte-identical on Windows and cuts encode time about 2.3× at 12
threads. ARM64 determinism and phone timing are not yet measured; run the probe test and a phone
patch before claiming an Android speedup.

## 2026-10-17 — Threaded ASTC phone benchmark

The user requested a phone test of the threaded ASTC build: restore this PC's pristine layer and
repatch. Xiaomi M2007J3SG (`f15a72e`, Android 12). To make room for the recovery archive, removed the
regenerable offline outputs `changed-writes1`, `graphics-copy-slots1` and `append-source-slots1` at
the user's instruction; their receipts remain in `1aa2573:.scratch/staging-performance/`.

| Step | Result |
|---|---|
| Patcher | `artifacts/staging-performance/hok-ace-patch-threaded-astc-debug.apk`, SHA-256 `b737a2d6d58534f189232229eaaa0efc04928425a67fe066890e783c4400396e`, installed in place; engine `550cf67a7ddb16b50c9e61bf801af200789ccd03f221adc90584654f5671372a`. |
| Android probes | `OK (5 tests)`. `testThreadedAstcMatchesSingleThread` used `ASTC_THREADS = 8`; 1-thread and 8-thread bytes match, and their SHA-256 `0d944ed8…` equals the Windows result for the same fixture. |
| Recovery backup | Current translated layer, 745 files, hash-verified: `D:/scratch/hok-staging-performance/phone-benchmark-threaded/before-benchmark.tar`, SHA-256 `e40a03e79d92c133b607fbf4d4a539c8203965e11f9b5f16acb569e0b9601713`. |
| Pristine restore | All 553 files of snapshot `20261016-101124` verified on the phone; data version `1.6.0.1` revision `0`; update receipt `needDownloadSize` 0; normal APK reinstalled. |
| Patch | Production flow, English, session `3b54213f-01aa-4a83-baf9-f29ccdb78e26`. The final normal-APK install was interrupted; the patcher re-entered access, reinstalled and verified the normal APK, and reported recovery. |

| Measurement | Previous optimized run (`bbf81617`) | Threaded ASTC run |
|---|---:|---:|
| Internal build timer (`metrics.json`) | 174.746 s | **63.252 s** (63.8% less) |
| Visible build interval | 12:56:39 → 13:00:55 (4 min 16 s) | 15:41:05 → 15:42:54 (1 min 49 s) |
| Patch resource timer | 554.604 s | 474.790 s, including about 2.6 min of final-install recovery |
| Maximum sampled RSS | 771,200 KiB | 738,352 KiB |
| Process-lifetime high-water RSS | 953,016 KiB | 1,026,392 KiB |
| Maximum battery temperature / thermal status | 42.0 C / 0 | 37.0 C / 0 |

| Correctness | Result |
|---|---|
| Staged bytes | All 14 staged `.db` SHA-256 hashes equal the previous phone run. |
| Staging summary | Equal after replacing only session ids. |
| App counters | 388 text tables, 398 applied textures; 1 skipped table, 0 skipped textures (unchanged). |
| Final state | Journal `COMPLETE`, `normal_verified: true`, `packages_dirty: false`, no intents. Normal APK `29b3ee7e…`, `DEBUGGABLE` absent. |

Single sequential runs, not paired trials; the resource-timer total includes the interrupted-install
recovery, so compare the internal build timer. Receipts: `artifacts/staging-performance/phone-benchmark-threaded/`,
`artifacts/staging-performance/android-threaded-astc-checks/`, and
`1aa2573:.scratch/staging-performance/phone-threaded-verification.json`.

**Verdict:** on the phone, threaded ASTC is byte-identical end to end and cuts the internal build
from 174.7 s to 63.3 s. **User verdict, 2026-10-17:** after opening the game, the user replied
"Works — translation looks right." Individual screens were not separately enumerated.


## 2026-10-17 — Android 15 access APK not debuggable (moto g45 5G)

A user's exported log (moto g45 5G, Android 15 API 35, app 1.6.1.3, game 1.1.1 `774472` sideloaded
2026-09-15 through the package installer) failed APK preparation the way the Infinix X6851 did:
`access not debuggable per Android (its manifest declares debuggable: false; normal manifest: false)`.

| Finding | Evidence |
|---|---|
| The manifest half of that message was always `false` | Kotlin passed the manifest as a Java `byte[]`; Chaquopy hands Python a `jarray`, and `patch(x) == x` against it is never true. It said nothing about the bytes. `is_debuggable` now copies its argument to `bytes` first. |
| The manifest edit is sound on our builds | On the cached `installed.apk` manifest and on rebuilt official, renamed and debug-cleared variants, `patch(…, True)` reads as debuggable both to `is_debuggable` and to a replica of Android's `RetrieveAttributes` walk; a 2 GB `rewrite_apk` reads the patched manifest back unchanged. |
| A flag out of resource-id order is invisible to Android | Android walks `<application>`'s attributes once in ascending resource-id order. A manifest whose `android:debuggable` sits after higher ids (as a tool that appends without sorting leaves it) kept it there: the old `patch` flipped the value in place, and the replica walk still read **not debuggable** — the phone's symptom. `AttributeResolution.cpp` is identical in Android 14, 15 and 16, so the trigger is the phone's game APK, not Android 15. |

Fix: `patch` now treats every `<application>` attribute carrying the debuggable resource id as the flag
and always re-sorts the attributes; already-sorted manifests stay byte-identical (all four variants
above). `prepare_game_apks` reads each written APK's manifest back and refuses an access manifest that
is not debuggable. **Not device-verified**: the phone's own manifest was not in the log, so the
out-of-order flag is the explanation that fits, not a measurement. If the next log still fails, its
manifest line is now meaningful.

## 2026-10-17 — Reverse delta from a staged layer back to the pristine one

Asked whether a language switch could skip clearing the game's data by keeping only what the patch
changed. Offline, `HEAD` `6974ba4`: `build_device_patch.py` over the pristine 1.6.0.1 snapshot
`dist/HOK ACE Patcher Data/pristine/20261016-101124/game` with the cached `installed.apk`
(`29b3ee7e…`), `--catalog resources\catalog`; exit 0 in 75 s, 10 packages, `text_skipped` and
`graphics_skipped` empty, `append_skipped` one table (unchanged). The 14 staged `.db` files were each
compared with their pristine original in 4 KiB blocks, then 64-byte sub-blocks, coalescing changed
runs closer than 256 bytes. The reverse delta is the pristine bytes of every overwritten range, the
pristine bytes past the staged length, and the pristine length; sizes are zlib level 6.

| Staged file | Pristine | Staged | Ranges | Overwritten | Appended | Delta (zlib) |
|---|---:|---:|---:|---:|---:|---:|
| `1/1_0.db` | 29.1 MB | 35.4 MB | 89 | 6.02 MB | 6.29 MB | 5.09 MB |
| `15/15_0.db` | 297.6 MB | 366.5 MB | 12 | 0.03 MB | 68.83 MB | 0.01 MB |
| `19/19_0.db` | 333.2 MB | 336.6 MB | 31 | 0.01 MB | 3.38 MB | <0.01 MB |
| `20/20_0.db` | 204.8 MB | 204.8 MB | 3 | <0.01 MB | 0.05 MB | <0.01 MB |
| `1050016095/1050016095_0.db` | 0.2 MB | 4.9 MB | 5 | 0.02 MB | 4.75 MB | <0.01 MB |
| the other 9: `1/1.db`, `10/10.db`, `10/10_0.db`, `15/15.db`, `19/19.db`, `20/20.db`, `21/21.db`, `21/21_0.db`, `1050016095/1050016095.db` | 60.8 MB | 60.9 MB | 0–56 each | 0.07 MB | 0.07 MB | 0.01 MB |
| **All 14** | **925.7 MB** (zlib 898.3 MB) | | | **6.14 MB** | **83.36 MB** | **5.12 MB** (raw 6.14 MB) |

Round trip: each pristine file rebuilt from its staged file plus the delta alone (truncate to the
pristine length, re-append the pristine tail, write back each range) matches the pristine SHA-256,
14 of 14. No staged file is shorter than its pristine original, and 83 of the 89 MB the patch adds
is appended past the pristine end; the in-place 6.1 MB is almost all `1_0.db`.

The same build with `--catalog resources\catalog_id` (exit 0, 10 packages, the same skip lists)
stages the same 14 files: 76 ranges in `1/1_0.db` instead of 89, **4.67 MB** overwritten, 84.48 MB
appended, delta **3.87 MB** zlib (raw 4.67 MB), round trip 14 of 14. The two languages overwrite
different ranges of `1/1_0.db`, so a delta made for one does not describe the other's install. (A first
Indonesian attempt failed with `WinError 112`: the C: scratchpad ran out of disk; re-run on D:.)

Scripts and output: the session scratchpad's `delta/measure_delta.py` and `delta/roundtrip.py`, not
kept in the repo.

**Verdict:** keeping the pristine layer under a patch costs about 4–5 MB per install, against 898 MB for
copies of the touched files. Offline only: nothing went on a phone, and whether the game accepts a
re-patch over a restored layer without clearing its data is unmeasured.

## 2026-10-17 — What the game's updater records, and what it checks

Offline, for the repatch-after-update design (`docs/features/language-switch.md`). Sources: the
`Watchdog/` of the pristine 1.6.0.1 backup `dist/HOK ACE Patcher Data/pristine/20261016-101124/device-backup.tar`
(taken right after a full re-download), strings in `resources/qtsvfs/QtsVFS.dll`, and
`grid-regression/old-patched-game/1` (10-02, patched) against that pristine package `1`.

| Question | Finding | Grade |
|---|---|---|
| Format of `Watchdog/*.db` | Not SQLite: the QtsVFS shard slot layout (`u32` self offset, `-1`, size, `u64` key, payload) behind a `qtsvfs-watchdog` header record at 0x3630. The repo's package readers do not open them; a slot scan does. | measured |
| `BrokenList.db` | Header only, empty. | measured |
| `PatchList.db` | 214 package names, nothing else; the backup holds 214 package `.db` files. | measured |
| `StorageStatus.db` | 120 package names, each with a timestamp (2026-10-16 10:05:58 +07). | measured |
| `History.db` | 214 merge events, 10:05:35–10:06:03, each `pkg|primeHash|baseHash|curHash|curHash|1|1`; 88 packages moved through 1–7 merges from their prime hash. The other 126 have no merge record (probably downloaded whole). 89 empty `builtin/Merge/<pkg>/` folders and one `CleanCopy/1060000000/`. | measured (field meanings inferred) |
| Per-file checksum, size or version anywhere in `Watchdog` | None. It cannot say which files an update changed or expects. | measured |
| How a diff applies | In place, asset by asset (`VFS_MergeDiffToPackage`, `PatchDiffPage`, `AddNodesAndBlocksAndMove`, `DelNodes`). Each asset is checked against the CRC the package stores for it: `PreCheck hdiff src crc mismatch`, then `dest crc mismatch`, then `Result package-hash mismatch`; the diff's source package hash must equal the package's current hash (`diffHeader_.GetSrcPackageHash() == overridePackage_->GetCurPackageHash()`). | inferred from DLL strings |
| Does our write change a package's hash | No. Package `21` reads `8591676242410099349` in `0/0.db`'s INGQ table (277 packages), the value the 10-01 append cycle logged after our append. | measured |
| Does our write change an asset's stored token | No: the stager never writes the 16-byte token at +52..+67. In the 10-02/10-16 pair, 188 of 404 shared assets changed that token (the updater's doing) and 34 kept it with different bytes (our translations). The token is not CRC32, any CRC64 variant or XXH64 of the raw or compressed bytes. | measured (algorithm unknown) |
| What the updater does when a diff fails | Not logged anywhere in this repo. The repair path in the DLL is `BrokenList` → `fixfilelist.json` → `QtsfFixer::FixFile`, against each asset's stored CRC. | inferred |

`errorCode:361` and the "binary diff" wording in ADR 0002 come from the upstream PC patcher's README
(`9f151a8`) and entered this repo's docs in `732af5d`; no `QtsVFS.log`, `normal1.log` or repair log of a
failed diff was ever saved here, and the force close after an update is a user report. No clean pair of
pre- and post-update bytes of one package exists locally (the 10-16 copy is a fresh download).

**Verdict:** our writes keep each package's hash and each asset's stored check values pristine while the
bytes are ours, so a diff aimed at a patched asset would fail on its bytes; putting pristine bytes back
before the update is what the design needs. Unverified until a device cycle captures an update over a
patched layer.

## 2026-10-17 — The pristine delta shipped

Offline, uncommitted on `fd1a279`, for language-switch (`docs/features/language-switch.md`) tickets 02–05. Pristine 1.6.0.1 snapshot
`dist/HOK ACE Patcher Data/pristine/20261016-101124` with the cached `installed.apk`; no phone touched.

| Check | Result |
|---|---|
| `tools/research/check_pristine_delta.py` (synthetic) | 13 cases OK |
| Same, `--game` round trip | English: 11 files rebuilt + 3 staged unchanged of 14, delta **5.12 MB** encoded (6.14 MB raw); Indonesian: 11 + 3 of 14, **3.87 MB** (4.67 MB raw). Equal to the reverse-delta entry above. |
| Switches via `rebuild`, then a build | English → Indonesian, Indonesian → English, English → English: each stages byte-identical files to a build from pristine |
| Refusals | one byte changed and truncated → `changed`, deleted → `missing`; none touched |
| Text signal (`text_not_pristine`) | from pristine: 94 of 94 catalog tables planned, both languages (reads pristine). Over an English layer: English and Indonesian builds plan none of the tables they read (scan census 389 tables, 2 planned before the uncatalogued drop) → refused |
| `tools/research/check_windows_repatch.py` | 9 cases OK (first install, switch and back, changed file, translated layer without delta, other patcher's layer, bootstrap from a pristine session and not from a translated one, push cut off part way, stale delta after a clear onto newer data) |
| Android bridge on desktop (scratchpad `android_e2e.py`) | English first install from a snapshot of the pristine backup equals the desktop build; `keep_delta` 14 files; Indonesian over a snapshot of that English layer reserves `pristine_copy_bytes` 925 663 232, rebuilds 11 (3 already pristine) and stages byte-identical to Indonesian from pristine; an English layer with no delta is refused by the text signal |
| Android `:app:assembleDebug :app:assembleDebugAndroidTest :app:testDebugUnitTest` | BUILD SUCCESSFUL; `PristineDeltaProbeTest`'s Python body passes on desktop, and on the Xiaomi M2007J3SG (Android 12): `am instrument -e class ...PristineDeltaProbeTest` OK (1 test, 3.0 s). Gradle's `connectedDebugAndroidTest` install failed with `INSTALL_FAILED_VERSION_DOWNGRADE` although no `dev.halixm.hokacepatcher` was installed; `adb install -r -d -t` of both APKs, approved on the phone, worked |

The first desktop end-to-end run failed with `TypeError: build_snapshot() takes from 4 to 5 positional
arguments`: an older `build_snapshot` had been left below the new one in `android_bridge.py`. Removed;
the rerun is the row above. Scripts and output: `dist/delta-check/`, not kept in the repo.

**Verdict:** offline, a language switch over a layer this patcher wrote rebuilds the pristine files
exactly and stages what a cleared phone would get. Whether the game accepts the re-patched layer
without a repair is still unmeasured (ticket 08).

## 2026-10-17 — Remove translation

Ticket 06 of language-switch (`docs/features/language-switch.md`). `tools/research/check_windows_repatch.py`: 11 cases OK, including
Remove after an English install (both files back at pristine, empty delta kept, a second Remove writes
nothing, a following Indonesian patch builds from the pristine layer) and Remove with no record refused.
On the Xiaomi M2007J3SG (Android 12), `am instrument` of `RemovalRollbackProbeTest` and
`PristineDeltaProbeTest`: OK (2 tests, 6.8 s). The removal probe cuts the write-back off after its first
file (that file already pristine on the fake device), and rollback restores all three translated
fixture files; a complete write-back leaves every named file at its pristine SHA-256, and `keep_delta`
then keeps an empty delta. Fixture files only, with a fake device: no game file was written.

**Verdict:** Remove translation reuses each patcher's install path and rolls back like a patch. Whether
the game launches from the restored layer with no repair is unmeasured (the ticket's device cycle).

## 2026-10-17 — Remove translation deletes the delta

The spec owner changed one decision from the entry above: after Remove, each patcher deletes its delta
instead of keeping an empty one. `tools/research/check_windows_repatch.py`: 11 cases OK. After Remove,
neither `delta.bin` nor `delta.pending.bin` is left, a second Remove is refused ("nothing to remove"), and
the following patch run is a first install. That run is refused by a translated summary and builds
Indonesian from a pristine one. `tools/research/check_pristine_delta.py`: 13 OK. `RemovalRollbackProbeTest`
now expects `keep_delta` to delete `delta.bin`. On the Xiaomi M2007J3SG (Android 12), `am instrument` of
`RemovalRollbackProbeTest` and `PristineDeltaProbeTest`: OK (2 tests, 4.4 s).

**Verdict:** offline, Remove leaves the patcher in the same state as one that never translated the phone.

## 2026-10-17 — Language switch without a clear (Windows patcher)

Ticket 08 of language-switch (`docs/features/language-switch.md`), Windows half. Xiaomi M2007J3SG (`f15a72e`, Android 12). The
patcher ran from source (`run.bat`, `master` at `ca2f190`, then `f1ec4de`), working folder
`D:\HOK ACE Patcher Data\cache\HOK ACE Patcher Data`.

| Step | Result |
|---|---|
| Starting layer | English from the Android patcher's benchmark run (no delta on either patcher). A scratch script pushed the pristine snapshot `20261016-101124` (1.6.0.1 r0) back through the access APK instead of a clear: all 549 package files equal `snapshot.json`; `Watchdog/` from the same tar; `needDownloadSize` 0; normal APK reinstalled. Previous layer saved: `D:\scratch\hok-ticket08\before-restore.tar` (2 936 564 736 B). |
| 1. English (session `20261017-214255`) | First install; text signal read the layer as pristine. 388 text tables and 398 textures applied, 1 table left Chinese. Delta 14 files, 6.14 MB of pristine ranges (5 124 701 B file). Launcher `Honor of Kings: ACE`; no repair; Scan to login; START GAME. `normal1.log` +19.6 KB, 0 hits for `QtsfFixer\|FixFile\|crc not match\|errorCode:361`. |
| 2. Indonesian, attempt 1 (`20261017-215340`) | Stopped in `pull_game_data`: renaming the extracted `packages/` to `builtin/` failed; the same rename succeeded minutes later (a transient Windows file lock). Nothing written. The pull grew to 2.76 GB from 2.29 GB after the game's first launch. Fixed in `f1ec4de` (extract straight into `builtin/`). |
| 2. Indonesian (`20261017-220303`) | Rebuilt from the delta. The 14 staged files are byte-identical to `dist/delta-check/from-pristine-id`. New delta 14 files, 4.67 MB (3 870 198 B). No repair, **still logged in**, MULAI GAME with Indonesian text. `normal1.log` +29 KB, 0 hits. |
| 3. English (`20261017-224744`) | Rebuilt from the delta. Catalog commits `20692b0`, `1e7845b`, `90ad4ae` landed between steps 2 and 3, so this English differs from step 1's in `1/1.db` and `1/1_0.db`. Its 14 staged files are byte-identical to English built from the pristine snapshot with the same catalog (`D:\scratch\hok-ticket08\from-pristine-en-now`). Delta 14 files, 6.14 MB. No repair, still logged in, START GAME. `normal1.log` +38 KB, 0 hits. |

Each build writes 14 files. 3 of them (`15/15.db`, `19/19.db`, `20/20.db`) stay at their pristine bytes
in both languages, and English and Indonesian differ in `1/1.db`, `1/1_0.db` and `19/19_0.db`.

**Verdict:** pass. The game accepts a re-patched override layer without a clear: no repair on launch,
and the login survives a switch. A switch stages exactly what a cleared phone would get, including a
newer catalog over the same language. The Android patcher's cycle is still owed.

## 2026-10-18 — Language switch without a clear (Android patcher)

Ticket 08's Android half and ticket 06's device cycle, Xiaomi M2007J3SG (`f15a72e`, Android 12),
continuing from the Windows cycle above. The debug Android patcher was built from `1c0cc28`, and its
catalogs equal the repo's at that commit. `9220c1b` landed afterwards and is not in it.

| Step | Result |
|---|---|
| Remove translation (Windows, session `20261017-230156`) | `delta.bin` and `delta.pending.bin` deleted, `staged-hashes.json` kept. The 14 rebuilt files it wrote back equal `snapshot.json`'s pristine SHA-256. No repair, still logged in, Chinese lobby. `normal1.log` +20.6 KB, 0 hits for `QtsfFixer\|FixFile\|crc not match\|errorCode:361`. |
| 1. English, Android (session `c16050a2…`) | First install (no delta on the Android patcher). Delta 14 files, 6.14 MB of ranges; its pristine side equals the snapshot for all 14, so Remove had left the layer pristine. No repair, still logged in, START GAME. `normal1.log` +21 KB, 0 hits. Ticket 06's last check: a new patch run after Remove succeeded without a clear. |
| 2. Indonesian, Android | Rebuilt from the delta. Delta 14 files, 4.67 MB. The 9 files outside the texture packages are byte-identical to Indonesian built on the desktop from the pristine snapshot with the `1c0cc28` catalog. No repair, still logged in, MULAI GAME. `normal1.log` +27.7 KB, 0 hits. |
| 3. English, Android | Rebuilt from the delta. All 14 staged files are byte-identical to step 1. No repair, still logged in, START GAME. The log rotated at midnight; `normal2.log` (00:00:49–00:19:16) has 0 hits. |

Side finding: the Android patcher's output differs from the Windows patcher's in five texture
packages, `15/15_0.db`, `19/19_0.db`, `20/20_0.db`, `21/21_0.db` and `1050016095/1050016095_0.db`.
Sizes are equal and the bytes differ. The phone engine is deterministic: its English equals the
benchmark run's phone layer (`D:\scratch\hok-ticket08\before-restore.tar`) in 12 of 14 files, and only
package `1` differs, which carries the catalog fixes. The difference predates the delta (the earlier
desktop end-to-end ran the bridge on x86, not on the phone). Each patcher keeps its own delta, so it
does not affect a switch. Which codec step differs is unmeasured.

**Verdict:** pass for both. The Android patcher switches EN → ID → EN without a clear, with no repair
and the login kept, and returns to the same bytes. Remove translation leaves a pristine, launchable
layer, and the next patch run is an ordinary first install.

## 2026-10-18 — Rotate the patcher signer with a v3 lineage

The previous patcher key (`aa67f199…c249`) was committed to public history, so it was rotated to a
new private key (RSA 4096, CN=HOK ACE Patch, SHA-256 `555f2ff4…8ae5`) kept outside the repository.
`apksigner rotate` wrote `android/signing/patcher.lineage`; the previous signer keeps the installed-data
capability and has shared-UID, permission, rollback and auth withheld. Release CI re-signs with
`tools/ci/sign_android.ps1`: v3 only, `--rotation-min-sdk-version 28`, alignment preserved.

| Check | Evidence and verdict |
|---|---|
| Lineage | `apksigner lineage --print-certs` lists signer 1 `aa67f199…` (installed data only) then signer 2 `555f2ff4…`. PASS. |
| Re-signed APK | A copy of `artifacts/dev.halixm.hokacepatcher.apk` (1.6.1.4, previous key) re-signed by the script verifies with `--min-sdk-version 30`: v3 true, v1/v2/v3.1 false, one signer `555f2ff4…`, lineage `aa67f199…` → `555f2ff4…`. PASS. |
| Alignment | `zipalign -c -P 16 4` passes on the re-signed copy. PASS. |
| Device update | Not yet run: installing the rotated APK over the phone's 1.6.1.4 (previous key) without uninstalling, then refusing a previous-key APK over it. |

## 2026-10-18 — Partial pull on the Windows patcher

Question: an install writes 14 files, so why does every run pull the whole override layer (about 2.9 GB)?
The build reads every package, and the pristine checks (`files_at`, the text signal) read the whole
layer. What a run needs is the phone's exact bytes, not a fresh transfer of them. `Patcher.pull_changed`
has the phone hash its layer (`run-as … find . -type f -exec sha256sum {} +`; toybox on this phone has
`sha256sum`, only `md5sum` is missing) and copies each file that the previous session's `staged/` or
layer copy holds at that SHA-256. It pulls the rest with `tar` in batches of at most
`PULL_BATCH_CHARS` characters of names and checks each pulled file against the phone's hash. The
session layer then equals the phone, so every later step reads the same bytes a full pull gives it.
A session with no earlier `pull.json`, hash output that does not parse (any line that is not a digest
and a plain layer path), or a failed or short transfer falls back to the full pull. Only the full
pull writes `device-backup.tar`, so `bootstrap_delta` never picks a partial session.

Offline, `tools/research/measure_partial_pull.py` against the working folder's session
`20261017-224744` (1.6.0.1 r0):

| Stand-in phone | Files | Reused | Pulled | Local cost |
|---|---|---|---|---|
| That session's layer with its `staged/` laid over it (a re-run after its install) | 741, 3031.7 MB | 741 | 0 | hash phone 4.5 s, match 3.5 s, copy 5.7 s |
| The pristine snapshot `pristine/20261016-101124` (a phone after Remove translation) | 549, 2286.6 MB | 549 | 0 | match 3.8 s |

`check_windows_repatch.py` (14 checks) runs the real `pull_game_data` against a fake phone. A first
pull is full; a re-run after an install pulls nothing; a data update pulls exactly the changed and
added files; a file the phone dropped is not carried over; garbled hashes, a `..` path and a truncated
tar each fall back to the full pull and leave no `pull-*.tar`; 400 changed files go in several batches.
The fallback check found a bug, fixed before commit: after a failed partial pull, the full pull's
`mkdir` of `game/WXQ_Data/Package` raised `FileExistsError`.

A file the previous session holds only in its pristine form, while the phone holds the translation, is
pulled again. That happens after a run stopped between `restore_pristine` and the push. It costs one
transfer and does not affect correctness.

On the phone (Xiaomi M2007J3SG, Android 12, 1.6.0.1 r0), source runs of `Patcher.run` (English), each
from the working tree, in order. The phone started translated by the Android patcher, which the Windows
patcher has no delta for, so the first two runs refused; the Android patcher's Remove translation then
gave it back pristine.

| Run | Pull | Pristine | Push |
|---|---|---|---|
| `20261018-021756` | Full: 741 files, 3032.5 MB tar, 209 s (no earlier `pull.json`) | Refused: 6 files at recorded staged hashes, no delta, no bootstrap source | Nothing (refused) |
| `20261018-022517` | Partial: 741 of 741 unchanged, pulling 0, 17 s (phone `sha256sum` plus local copy) | Refused, as above | Nothing (refused) |
| *Android Remove translation (1.6.1.4)* | | 11 files restored, its delta deleted | |
| `20261018-025809` | Partial: 730 unchanged, pulling 11, 919.2 MB, 57 s | No delta: first install | 3 already on the phone, 9 written; package 1050016095 (2 files) failed: the `adb` server dropped (cannot connect to daemon). The pending delta stayed |
| `20261018-030412` | Partial: 0 pulled (the 9 written files matched the last session's `staged/`) | Rebuilt 9 from the pending delta, 5 already untranslated | 12 already on the phone, package 1050016095 written; delta of 14 files kept |
| `20261018-030800` | Partial: 0 pulled, 23 s | Rebuilt 11, 3 already untranslated | 14 already on the phone, nothing written, `Watchdog/` left alone |
| `20261018-031204` (Remove translation) | Partial: 0 pulled | Rebuilt 11, 3 already untranslated | 11 written back; delta deleted |

Each build took 40 to 50 s and gave 388 text tables, 398 images and 1 table left in Chinese, the same
counts as the Android patcher's install. The adb drop was outside the patcher (no other adb was running
afterwards); it showed the pending delta working on a phone: the next run rebuilt the half-written
layer and finished the install.

Why the first runs refused: `bootstrap_delta` found no source. `20261017-224744`'s own backup holds 11
files at recorded staged hashes (it was pulled from a phone already translated), and 5 of its staged
`_0.db` files differ from the phone. `20261017-230156` has no `staged/`.

Afterwards the Android patcher translated the phone to English again, so it holds its own delta as before.

**Android patcher: not changed.** Its snapshot is a copy inside the phone, not a USB transfer, and
it is also the rollback source: `GameFileTransaction.verifyOriginals` checks the whole file set,
`Watchdog/` included, before it restores. Since the 2026-10-06 storage reclaim, a resolved session
keeps no game data, so there is no earlier copy to reuse. Reusing one would mean keeping about 3 GB
across runs, and that space is what the reclaim gave back to users. It would also need a rollback
built from the files a run writes rather than the whole set.

**Verdict:** shipped for the Windows patcher. A same-version re-run transfers only the phone's hash
list instead of about 2.9 GB. The first run after updating the patcher, and any run the check cannot
trust, still does the full pull.

## 2026-10-18 — Repatch after an in-game update, offline

Question: after an update the game finished over a patched layer, can a run repatch without a clear,
and when must it still refuse? Until now, any file the delta names at neither its staged nor its
pristine bytes refused the run while some file still held this patcher's bytes. Text has a witness, the
text signal, but textures have none, so the delta now records per staged package each asset the
install changed: the SHA-256 of its uncompressed bytes on both sides (`tools/asset_fingerprints.py`,
the header's `assets`). Old readers ignore the key. `pristine_delta.accept_replaced` takes a package
the update changed as its new pristine only when none of its files is still at the staged bytes,
index and shards are present (or the whole package is gone), and no recorded asset is still at its
staged bytes. The run must then pass the text signal. Both patchers call it.

The record on the real install of session `20261017-224744` (1.6.0.1): 787 assets in 7 packages
(`1`: 387, `15`: 302, `1050016095`: 72, `19`: 22, `10`, `20`, `21`: 1 each). It takes 12.7–14.1 s on
this PC, because stored chunks are compared first and only differing assets are decoded (43 s when
decoding everything).

`tools/research/check_update_repatch.py` fakes updates on copies of those real packages. It writes
asset bytes in place with `device_extensions.write_assets`, which moves chunks and rewrites the index
as a merge does:

| Faked update | Decision |
|---|---|
| None | Rebuilds all 11 files the install changed |
| A Chinese asset merged into package `10` over the patched copy | Refused: `10/10.db` still at staged bytes |
| Packages `1` and `15` replaced (pristine plus a merged Chinese asset) | Accepted `1/1_0.db`, `15/15_0.db` (their indexes read as pristine) |
| Repair put back 151 of the 302 textures in `15`, then a merge | Refused: 151 assets still translated |
| Repair put back all 302, then a merge | Accepted `15/15_0.db` |
| `21/21.db` still at staged bytes, its shard changed | Refused |
| Package `1050016095` removed | Accepted |
| `19/19_0.db` missing beside its index | Refused |
| The replaced case with a delta made without the asset record | Refused for `1` and `15` |

The Android bridge's `_restore_pristine` gives the same six decisions it was run on. Its pristine copy
holds exactly the files in `sha256` at those hashes, and replaced files are left out, so the build reads
them from the snapshot.

The Windows patcher's own steps over the replaced case, with a fake phone, the real build and the
cached APK:

| Run | Pull | Rebuild | Build and checks | Push |
|---|---|---|---|---|
| 1 | Partial: 21 of 24 files copied from the install's session, 3 pulled (327.2 MB) | 2 replaced accepted, 8 rebuilt (4 already untranslated) | 49 s; text signal pristine; the new delta's pristine side of both replaced files equals the update's bytes | 3 files written, 11 already on the phone |
| 2 | Partial: 0 pulled | 11 rebuilt from the new delta, nothing replaced | text signal pristine | Nothing written |

Limits: the updates are faked. Whether a real update leaves packages clean (every translated asset
repaired, or the package downloaded whole) or mixed, which still refuses, is ticket 01's open
question. Not measured here: the asset record's time on the phone, and a device run.

**Verdict:** shipped in both patchers, offline. After an update that leaves no trace of the translation
in the packages it changed, a run repatches without a clear and pulls and pushes only what changed.
Mixed packages and deltas made before the record still refuse.

## 2026-10-18 — Lobby "match" tab and rank-title spacing (Windows patcher, device)

The Xiaomi M2007J3SG lobby (data 1.6.0.1) read `Ranking  match  Training  Custom` and `Supreme StarIII`.

- `娱乐` was `match` upstream; `catalog_rewrites.json` now gives `Match` / `Pertandingan`.
- The rank title is not a catalog string. `PVPRankDataClass` (Lua `6CB505C6553141B4`, package `10`, in the
  override layer) builds it as `string.format("%s%s", Localize.GetString("RankLevel<n>"), romanCArray[level])`
  in `vGetRankTitle` and `vGetTitleByRankOrLevel`; Chinese reads `至尊星耀III`. `extra_text.SCRIPT_EDITS` makes
  both `"%s %s"`. Read back through the B-tree slot map (`qts_relocate.install_btree_slot_map`): the
  runtime's plain `build_slot_map` returns the stale slot after an in-place relocation and reads the old bytes.
- Install: the work folder had staged hashes but no pristine delta, so the patcher refused a translated
  phone. The phone's layer matched the kept session `20261017-230156` (1.6.0.1) in all but 11 files, every one
  in a staged package, and none of that session's files sits at a staged hash. The patcher ran headless with
  those 11 swapped in after the pull; its text signal read pristine, it wrote 7 packages (389 text tables,
  398 textures, 1 table left Chinese) and kept a pristine delta of 14 files (6.15 MB). One earlier attempt
  lost USB mid-pull (`device offline`) before writing anything; the normal APK was reinstalled by hand.

**Verdict:** pass. After *Scan to login* the lobby reads `Ranking  Match  Training  Custom` and
`Supreme Star III | 80/120`.

## 2026-10-18 — Android patch run: stage timings and five fewer passes

The patch-speed scripts and receipts left the tree when the investigation closed. Paths below written
`be15bd3:.scratch/patch-speed/<file>` are read with `git show be15bd3:.scratch/patch-speed/<file>`;
restore the folder with `git restore -s be15bd3 -- :/.scratch/patch-speed` before running a
command that names one. The investigation's record is `docs/features/patch-speed.md`.

Question: where does an Android patch run spend the time outside its build, and how much of it can go
without weakening a check? Phone: **Redmi Note 9 Pro `ebad528e`, Android 15 (custom ROM), 8 cores**. This
is not the device of record. English, data `1.6.0.1`. Every timing comes from `adb logcat` lines that
`DiagnosticTrace` already writes (worker progress and engine-call durations), split into stages by
`be15bd3:.scratch/patch-speed/timeline.py`. Runs were started by `start_patch.sh` (UI taps), after checking that the
game was closed and `needDownloadSize` was 0.

Source inspection (`be15bd3:.scratch/patch-speed/findings.md`) counted about 13 full passes over the game layer and
19 over the 2 GB APK per run. The changes, all in the Android bridge and coordinator:

1. `estimate_snapshot_build` reads the snapshot manifest without rehashing it. `build_snapshot` still
   verifies the snapshot and the APK right before the build, and `build_scratch`, called from it, no
   longer hashes them a second time. The pristine-copy files are still hashed.
2. `_restore_pristine` finds files at staged hashes from the just-verified manifest
   (`mobile_snapshot.package_files_at`) instead of rehashing every package file.
3. The snapshot streams through a pipe into `unpack_snapshot_stream`, and both ends' bytes and SHA-256
   must agree. No `snapshot.tar` is written, read back, hashed again or extracted from disk.
4. The access APK stays installed through the build, as on Windows. The normal install after the
   snapshot and the access install before the apply are gone; `validateGameSnapshot` before the first
   write stays, and it fails unless the access APK is installed.
5. `finishApply` reuses the originals verified before the apply. The access install reuses the
   identity it checks itself instead of re-reading the session APK first.

| Patch flow (s) | Baseline 1, HEAD `d749ac3`, first install | Baseline 2, HEAD, rebuild from delta | Optimized 1, rebuild | Optimized 2, rebuild |
|---|---:|---:|---:|---:|
| Preparing recovery material | 51.1 | 67.2 | 80.6 | 70.3 |
| Access install | 50.2 | 47.4 | 50.2 | 54.9 |
| Measuring, snapshot and everything up to the build | 251.8 | 249.5 | 93.1 | 92.6 |
| `estimate_snapshot_build` (inside the above) | 30.8 | 31.7 | 5.4 | 5.6 |
| `unpack_snapshot` / `_stream` (inside the above) | 64.9 | 64.6 | 67.0 | 66.1 |
| `build_snapshot` | 258.4 | 291.3 | 239.5 | 245.1 |
| Internal build timer (`metrics.json`) | 120.7 | 112.9 | not exported | not exported |
| Second access install and layer check | 74.5 | 76.0 | — | — |
| Package writes and `finishApply` | 76.7 | 75.3 | 62.8 | 61.5 |
| Final normal install | 56.7 | 61.3 | 52.4 | 58.1 |
| **Total** | **854.5** | **905.8** | **616.1** | **620.6** |
| Free space, start → lowest (GiB) | | 13.97 → 4.76 | 15.32 → 9.84 | 13.37 → 6.06 |

Every run reports 389 text tables, 398 applied textures, 1 skipped table and 0 skipped textures, and keeps
a pristine delta of 14 files. Optimized 1 was the first run of a new engine, which re-extracts its assets
(+13 s in preparation). Between baseline 2 and the optimized runs, 156 s goes from the snapshot up to the build,
52 s from `build_snapshot`, 76 s with the second access install and 13 s from the apply. The internal build
time is about 113–121 s, so `build_snapshot` spent roughly 140–180 s on checks and delta work outside it.

| Verification | Result |
|---|---|
| Staged bytes, desktop | The real `build_snapshot` of HEAD and of the change, over the pristine `20261018-071235` layer and the cached `installed.apk`, gives equal staged SHA-256 for all 14 files, an equal pristine report, counts, skip lists and normalized full summary, both as a first install and rebuilding from the Windows delta with its staged files laid over the layer (`be15bd3:.scratch/patch-speed/bridge-*.json`). The rebuilt output also equals the first-install output. |
| Staged bytes, phone | Not hash-compared: the journal keeps no file hashes, and the export has no `staged-hashes.json`. The device's own read-back (`sha256sum` of each written file, then `validateGameSnapshot` of the applied manifest) passed on every run. |
| Streamed snapshot | A 2.95 GB tar of the real layer (741 files) through an OS pipe gives the same manifest as file extraction, and its stream identity equals the tar's. Truncated, header-cut and oversized streams are refused and leave no destination (`tools/research/check_mobile_snapshot.py`, 8 tests). |
| Manifest lookup | `package_files_at` equals `pristine_delta.files_at` on a pristine layer (741 files, none staged) and a staged one (all 11). |
| Process killed during the build | `am force-stop` of the patcher 60 s into a build, with the access APK installed (`DEBUGGABLE`). The reopened app showed *Finish your game safely*. Recovery reinstalled and verified the normal APK, the session became `CANCELLED`, it freed 2.7 GB, and `DEBUGGABLE` is absent afterwards. |
| Other checks | `check_pristine_delta` (15), `check_staging_contract` and `check_references` pass. `:app:assembleRelease :app:assembleDebugAndroidTest` builds. The instrumentation probes: see the phone check of the fix below. |

**Side finding: the launcher pins replaced game APKs.** Free space fell from about 18 GB to 2.03 GiB over
these runs, although each run freed its 3.0–3.3 GB of temporary files. A baseline retry was refused (7.46 GB
required, 6.89 GB available), and so was a third optimized run (8.09 GB required, 4.21 GB available). Both
refusals came before any write and restored the normal APK. Force-stopping the idle patcher freed
nothing, and a desktop run shows the engine holds no file after a build (`open_after_build.py`).
`am force-stop com.google.android.apps.nexuslauncher` freed **9.45 GiB at once** (2.03 → 11.48 GiB). Each game
install leaves the replaced ~2.4 GB APK held until the launcher restarts. The old flow installs the game four
times per run and the new one twice. Fixed in the same change: the privileged worker force-stops the
default home app after each game install (`releaseReplacedGameApks`), and the coordinator and the APK
preparation call it once more before their first storage budget. It skips an unresolved home (the
chooser), the game, the patcher and Shizuku. Other launchers are unmeasured.

**Phone check of the fix (same phone, same day).** The branch release build (SHA-256 `25ca590a…1568`,
patcher key) ran one English rebuild from the delta. The run completed with 389 tables, 398 applied
textures, 1 skipped table and 0 skipped textures, and kept a 14-file delta. The patch flow, from the start
command to the result, took 603 s, in line with the 616–621 s above. The worker restarted
`com.google.android.apps.nexuslauncher` three times: before the first budget, and after each of the two
installs. Each restart took about 0.3 s and measured 0–12 KiB freed within its 1 s window. Free space went
from **15.66 → 10.24 (lowest) → 15.66 GiB**, so the run ended with no net loss. Before the fix, every run
lost the replaced APKs. A manual `am force-stop` of the launcher afterwards freed nothing (−4 KiB), so no
replaced APK was still held. Receipts: `be15bd3:.scratch/patch-speed/launcher-run-logcat.txt` and
`launcher-run-free-space.txt` (phone epoch seconds, KiB free).

Probes on the same phone (debug app plus its `androidTest` APK, `am instrument`): 17 of 18 pass, in 7.8 s.
The classes are `TransactionProbeTest`, `RemovalRollbackProbeTest`, `JournalProbeTest`, `SnapshotProbeTest`,
`PristineDeltaProbeTest`, `StorageProbeTest`, `EmergencyRestoreProbeTest`, `SessionPublicationProbeTest` and
`CoordinatorSourceGuardProbeTest`. The one failure, `CoordinatorSourceGuardProbeTest`, stops in
`ApkIdentity.read` on its hard-coded 1.4.0.2 recovery APK (`b0b08f4a…`), which this phone does not have.
`CoordinatorRecoveryProbeTest`, `FullCoordinatorProbeTest` and `ApkPreparationProbeTest` need the same
1.4.0.2 fixtures under `files/scratch` and were not run (`be15bd3:.scratch/patch-speed/launcher-probes.txt`).
Afterwards the release build was reinstalled and the test package removed.

**Verdict:** shipped in source, uncommitted at the time of writing. On this phone a rebuild-from-delta run
takes 616–621 s instead of 906 s (−32%), peak free-space use drops by about 3.7 GiB, coverage is unchanged
and recovery from a kill during the build works. Single runs on one phone, not paired trials; not measured
on the device of record.

## 2026-10-19 — Android 15 reads every APK file as not debuggable (realme RMX3830)

Two exported logs from a realme RMX3830 (Android 15 API 35, build `AP3A.240905.015.A2`, app 1.6.1.7, game
1.1.1 `774472`; the second after a fresh install of the official APK) stop APK preparation four times with
`access not debuggable per Android (its manifest declares debuggable: true; normal manifest: false)`.
The 2026-10-17 attribute-order fix holds: the engine's parser now reads the manifest as debuggable. Android
still does not.

| Finding | Evidence |
|---|---|
| The manifest edit is right | The cached official `installed.apk` (same `774472`), relabelled then patched, reads as debuggable to `aapt2 dump badging` and to `getPackageArchiveInfo` on an Android 16 emulator (`Medium_Phone_API_36`, `app_process` probe), both manifest-only and as the full 2 GB signed access APK, with flags `0` and with `GET_SIGNING_CERTIFICATES`. |
| The failure depends on the Android version, not the vendor | Preparation passed on Android 12 (Xiaomi), 14 (Infinix X678B, TECNO KL7) and 16 (Infinix X6853), and failed on every Android 15 phone: Infinix X6851, moto g45 5G, realme RMX3830. |
| The cause is in AOSP | `PackageManager.getPackageArchiveInfo` in `android-15.0.0_r1` builds the `PackageInfo` without `pp.hideAsFinal()`. Only `hideAsFinal()` runs `assignDerivedFields2()`, which sets `mBaseAppInfoFlags` (`AppInfoUtils.appInfoFlags`, the one place `FLAG_DEBUGGABLE` is derived), and `toAppInfoWithoutState()` copies that field into `flags`. So an APK file's `flags` are always `0`. `android-15.0.0_r20`, `r36` and `android-16.0.0_r1` make the call. An installed package's flags come from system_server and are unaffected. |

Fix: `ApkIdentity.read` resolves `android:debuggable` itself, by resource id, through
`getResourcesForApplication` + `openXmlResourceParser("AndroidManifest.xml")` + `obtainAttributes`, the
same attribute walk the package parser uses, after checking that the parsed `<manifest package>` is the
archive's own. On the emulator it matches Android's flag for the source, normal, access and full access
APKs (about 15 ms each). Until this change the checks that a source or normal APK is *not* debuggable were
vacuous on these phones. **Not yet verified on an Android 15 phone.**

## 2026-10-19 — A written translation stuck in recovery (realme RMX3830)

One exported log (`hok-ace-recovery-log (5).txt`) from the same realme RMX3830, app 1.6.1.8, game 1.1.1
`774472`, session `2d94919d`. The translation reached the phone; the run never resolved, so its files stayed.

| Time | Event |
|---|---|
| 13:58 | All 14 package files written; `finishApply` verified the payload (`packages_dirty` false, `patch_payload_verified` true). |
| 14:06 | Final normal install `INSTALL_FAILED_INSUFFICIENT_STORAGE`: 2295067367 bytes required, 1896398848 available. Forward recovery's audit and the emergency restore were refused on the same budget. |
| 14:08–14:22 | Recovery 1: access APK installed, then `Session journal read-back differs`; the emergency restore verified the normal APK. The screen was resumed at 14:15:23 and 14:15:24, while the worker wrote the journal. |
| 15:55–16:07 | Recovery 2: access APK installed, then the applied-layer audit failed with `Game file set changed` (the file count under `packages/` and `Watchdog/`); normal APK verified again. The game was most likely opened in between (the user saw the translation); the log records no game launch. |
| 16:10 | Export: `sessions/` 3051692931 bytes, `recovery/` 2026632169, `preparations/` 2026633208; 5418131456 bytes free. No `pristine/` folder: the session's `pristine-delta.bin` was the phone's only delta. |

**Read-back.** The UI polls `SessionJournal.pending` every second. `AtomicFile.readFully()` is not a
pure read: on API 31+ `openRead` deletes an existing `.new` (the worker's in-flight write), and on API 30
it moves `.bak` back over the base. The writer's `finishWrite` then renames a missing file, which
`AtomicFile` only logs, so the old bytes stay and `persist`'s read-back refuses. The same read served the
worker state, setup, request, receipt and recovery records, where a lost write had no check. Fix: every
read goes through `DurableFiles.readCommitted`, which reads `.bak` if present, else the base, and
touches nothing.

**Audit.** Forward recovery re-checks the whole applied layer, Watchdog included (cleared by the apply),
before it reports `COMPLETE`. Once the game has run, that check cannot pass again, and a clean run had no
other way to resolve. Fix: in forward recovery, the audit's own game-changed reasons (`Game file set
changed`, `Game file changed:`) close the run `CANCELLED` with `layer_unconfirmed`, status
`recovered_unconfirmed`; any other audit failure still stops. Its pristine delta is promoted, because
each entry applies only while its file holds the staged bytes it records. *Free up space* closes the same
kind of run (no package mid-change, normal APK verified installed) without an install, then frees what a
run frees before its first budget. A run with a package mid-change is refused.

Verified: `compileReleaseKotlin` and the JVM unit tests pass; `CoordinatorRecoveryProbeTest` compiles
with four new cases. **Not run on a phone**, and the instrumented cases were not run.

**Saved APKs.** The export's `preparations/` and `recovery/` hold one APK each (2026633208 and
2026632169 bytes, two files per folder): the access APK and the normal APK; the prepared normal copy is
deleted once `RecoveryStore.adopt` holds it. *Free up space* gained an opt-in that removes both once the
installed game is verified as the saved normal APK; the next preparation then copies the installed app
again and budgets four APK sizes. Compiled with a fifth instrumented case; not run.

## 2026-10-19 — vivo refuses profile 10 without a SecurityException (vivo V2561)

One exported log (`hok-ace-recovery-log (6).txt`): vivo V2561, Android 16 API 36, app 1.6.1.10 (57),
Shizuku granted as uid 2000, the worker binder connected each time. Three preparations stopped in
`checkGameProfiles` (`ApkPreparation.kt:152`) with `Device command failed (1): Error: Shell does not
have permission to access user 10`. Profile 10's type and whether it holds the game are not in the log.

| Finding | Evidence |
|---|---|
| The fallback never ran | `profileDenied` required `SecurityException` in the text; vivo prints only the `Error:` line. A replay against the compiled 1.6.1.10 class returned `false` for the logged message. |
| Nothing was written | The profile check precedes the APK copy; the log lists no preparation, session or recovery material, and the later recovery actions found no pending work. |
| The screen offered recovery anyway | Every stopped run showed the "Game won't open?" card, whose installer and verify actions need a retained APK. |

Fix: `profileDenied` also accepts the plain line when it is the command's whole output, for that user id
only (`user 10` never matches 100 or 101); the guarded `dumpsys package` fallback is unchanged, so denial
alone never counts as absence. The guard moved into `FirstSetupPackagePolicy.requireNoOtherUsers` with
the commands passed in, and `FirstSetupProfileTest` runs it on a fake device: a denied profile measured
`installed=false` passes; `installed=true` is refused; a dump missing the profile, conflicting,
truncated, malformed or unreadable is refused; no record passes only when `pm list packages -u` agrees;
other failures propagate without the fallback. Without the new matcher branch five of the fifteen cases
fail. The recovery card now follows `RecoveryMaterial` (above).

Verified: `testDebugUnitTest` (42 cases), `assembleDebug`, `compileDebugAndroidTestKotlin`,
`check_ui_strings.py`. **Not run on a phone**; the next log from this vivo should show the profile check
passing or naming the profile it could not check.


## 2026-10-19 — vivo stops first setup after the uninstall (vivo V2561)

Next exported log from the same phone (`hok-ace-recovery-log (7).txt`, app 1.6.1.11 (58)). The profile
fix above held: `prepare` passed `Checking other Android profiles for the game` and prepared
`1b9c8756` with `requires_signature_conversion: true`. `first_setup` then removed the game (`pm uninstall`
returned `Success`) and stopped 18 s later with `Cannot verify installed game packages`. Its automatic
recovery and two `setup_recover` runs stopped on the same line. The journal sits at `UNINSTALL_INTENT`,
the environment block reads `game: not installed`, and the normal APK is retained.

| Finding | Evidence |
|---|---|
| The absence check failed, not the uninstall | The message comes only from `containsPackage`, so `pm list packages -u <game>` exited 0 with a line that is not `package:…`. Each run calls `firstSetupGameAbsent` first; recovery never reached an install. |
| Only the form without `--user` is affected | Before removal the dump still had a record, so this listing never ran; `--user 10` exits 1 with the plain `Error:` line (entry above). On the Redmi Note 9 Pro (API 35, single user) the form without `--user` and the `--user 0` form print the same thing, exit 0. |
| The rejected line is not in the log | The message carried no output. Assumed to be vivo's `Error: Shell does not have permission to access user 10` printed for the all-profiles walk; **not measured**. |

Fix: `FirstSetupPackagePolicy.gameAbsent` lists `pm list packages -u --user 0 <game>`, used by
`firstSetupGameAbsent` and by `requireNoOtherUsers`'s no-record cross-check, which had the same command.
The refusal now quotes the first rejected line (`listed: …`, 160 characters) so the next log names it.
`FirstSetupProfileTest` gains a vivo-after-uninstall fake device; before the fix both new cases failed
with `Cannot verify installed game packages`.

Verified: `testDebugUnitTest`. **Not run on the vivo**. Updating the app and tapping recovery should
install the retained normal APK from `UNINSTALL_INTENT`. If it stops again, the `listed:` text says
whether hypothesis 2 (vivo prints a non-package line for every listing) holds.


## 2026-10-20 — Android home screen on a phone, every state (Redmi Note 9 Pro)

Shared-design ticket 13. Debug build 1.6.1.12 (58), installed **over** the release 1.6.1.10 (57)
with `adb install -r`: signed with the patcher key and its lineage (`tools/ci/sign_android.ps1`),
so the update kept the app's data and no uninstall was needed. The pristine delta was then copied off
with `run-as` (`files/pristine/delta.bin`, sha256 `ef927ebe…0d06`) and read back unchanged after every
probe run. Instrumentation ran through `am instrument`, not Gradle's connected task, which would
reinstall with the SDK debug key.

`HomeStatesCaptureTest` draws the 13 states of the home screen brief (idle, Install Shizuku, Start Shizuku,
running, recovery, storage shortfall, interrupted, success, removed, written, space freed, notice,
failed) as full pages in English and Indonesian, and fails on any shown text that is ellipsized,
broken inside a word, taller than its view or wider than the page. Run at font scale 1.0 and 2.0
(the largest on this Android 15), stock density 440; each of the 52 captures was looked at.

| Finding | Evidence |
|---|---|
| The footer broke words at font scale 2.0 | Every state, both languages: "Technic\|al tools", "pembar\|uan", "Kosongk\|an ruang". The first fit check missed it (no ellipsis); the word-break check then failed on the unfixed build, 26 captures. |
| Fix: the footer stacks | `GuidedHome.FooterRow` keeps the three side by side while each label's longest word fits its share, else stacks them one per line. Side by side at 1.0, stacked at 2.0; the check passes at both. |
| The log's first line touched its caption | 8 dp top margin on `live-log-scroll`. |
| Nothing else clips | The check passes for all 13 states at both sizes in both languages; no overlap was seen in the captures (the check does not test overlap). Indonesian "2.0 / GB" wraps across lines in the storage message (not a clip). |

`InterfaceProbeTest` (7, its footer case now accepting the stacked row and checking no label breaks
inside a word), `GuidedHomeProbeTest` and `HomeStatesCaptureTest` pass at both font sizes, which also
runs ticket 12's tag, callback and 60 dp checks on a phone for the first time.

`/impeccable critique` on the Android home screen, from these captures: **29/40**, up from 26/40 on
2026-10-19 (H1 +1, H4 +1, H8 +1). Remaining issues are P2/P3: the ② eyebrow "READY TO PLAY" on
failure and result states, two "Save log for help" in the failed state, and "Show recovery options"
keeping its label when open. Snapshot in the local, untracked `.impeccable/critique/`.

Follow-up the same day, the critique's three P2s: the ② eyebrow now names the state (`READY TO
PLAY`, `IN PROGRESS`, `DONE`, `NEEDS ATTENTION`; `GuidedHome.Stage`). The recovery toggle reads *Hide
recovery options* while open. The recovery group's *Save log for help* is hidden while the error card
or ② offers it. Four new Android strings, the Indonesian marked draft. `InterfaceProbeTest` checks
each of the three, and it, `HomeStatesCaptureTest` and `GuidedHomeProbeTest` pass on the same phone
at font scale 1.0 and 2.0. The critique was not re-run.

## 2026-10-20 — Android home screen wording and notices, re-checked on a phone (Redmi Note 9 Pro)

Debug build 1.6.1.12, signed with the patcher key and lineage (`tools/ci/sign_android.ps1`) and
installed over the previous debug build with `adb install -r`, app and test APK both. The pristine
delta read sha256 `ad345ade…ed56` before and after the runs. Instrumentation through `am instrument`.

Changes checked:

| Change | What the phone shows |
|---|---|
| *Work stopped* with recovery on offer | ② reads *Open recovery options* (*Buka pilihan pemulihan*) and opens the warning card instead of *Try again*. With nothing to recover it still reads *Try again* (storage state). |
| Shizuku states | *Install Shizuku* and *Start Shizuku* sit under `02  /  NEEDS SHIZUKU` (`PERLU SHIZUKU`), not READY TO PLAY (`GuidedHome.Stage.SHIZUKU`). |
| Language note without a delta | One conditional line: "If another patcher or an older version translated this game, clear its data before you switch languages." `InterfaceProbeTest` checks both variants in both languages. |
| Notices | `ink`, not `text-muted`. A failure notice leads with a warning disc (`ic_notice_warning`, `warning` fill, `ink` mark), sized to the text and centred on its first line at both font sizes; an informational notice has none. |

`HomeStatesCaptureTest` now draws 14 states (adds *notice-info*; *failed* mirrors the recovery
label). It, `InterfaceProbeTest` (7) and `GuidedHomeProbeTest` pass at font scale 1.0 and 2.0 in
English and Indonesian: 9 of 9 at each size, so the clip check passes on all 56 captures. Four were
looked at by eye (notice EN 1.0, notice ID 2.0, failed ID 2.0, Install Shizuku EN 1.0). The phone's own font scale (1.15) was restored afterwards.

Open: in the failed state, while the warning card is folded, ② *Open recovery options* and the card's
*Show recovery options* do the same thing. The critique was not re-run.

## 2026-10-21 — Lineup screen: the official lineups are local, player lineups come from the server

- **Screen:** Lineup → Official recommendation, Newbie and Advanced. The tab labels and the 【Lineup ideas】 /
  【Equipment analysis】 headers are English. The lineup names (`三分登场流`, `大河图腾流`, `日落海整备流`) and the
  text after each header are Chinese. A report said the game reads all lineup details from the Ying Di
  (`com.tencent.gamehelper.smoba`) API.
- **Ying Di APK:** none of `三分登场流`, `大河图腾流`, `日落海整备流`, `阵容思路`, `装备分析` or `万象棋` appears in any of
  its 9,974 files, in UTF-8 or UTF-16.
- **Where each tab reads from** (Lua in package `10` of the 1.6.0.1 dump, decoded through `QtsPackage`):
  - *Official recommendation* is `EMBATTLE_TYPE.AIGuide`. `EmbattleData` (`C09C9A2A56F35B98`, lines
    2399–2412) reads `ResSeasonAILineupDataBin.GetMulti_BySeasonID` and decodes each entry's
    `FormationDataCode` on the phone. Newbie / Advanced is the entry's `LineupTabType`. There is no request.
  - *More lineups* (player and master lineups) is the game server: `CSQueryPlayerLineupV2` and
    `CSQueryLineupDetail`, then each code through a signed CDN link (`CSLineupFetchPresignCosURL`).
  - *My lineups* is the game server (`CSQueryMyLineups`). Submitting one goes to Ying Di:
    `CSSubmitCampLineup` returns a Ying Di `DocID`. `ReqH5EmbattleFormation` has no handler.
- **The share code:** `EmbattleFormationDataClass:_decode` (`2AA6E0613FA44093`) strips non-base64 characters,
  base64-decodes, inflates (`StringHelper.DecompressDeflate`) and parses `OSProto.OneLineup`. `Name`,
  `SimpleDesc`, `PositionDesc`, `EquipDesc`, `TalentDesc` and `EffectCardDesc` come from it. This is why a
  raw byte search finds none of the lineup text.
- **Source: three config bins in package `1`**, found by decoding every asset in every package and
  trying each base64 run of 120 characters or more as raw deflate:

  | Asset | APK copy | Override copy | Codes | Notes |
  |---|---|---|---|---|
  | `F79FB1A213A9DA90` | 37,208 B | 37,266 B | 28 | 15 distinct names; every name on the screen and the `芈月` tactic-card text |
  | `6A2B886E5DCF22DC` | 24,063 B | 24,031 B | 10 | |
  | `C0C56FEFDCA0EA5D` | 7,330 B | 5,566 B | 4 | |

  Each bin is one chunk and sits in both layers, and the two copies differ. None is a catalog table or on
  `SAFE_ASSETS` / `CANDIDATE_ASSETS`. `F79FB1A213A9DA90` is the one whose codes carry the screen's names;
  which table each bin is was not confirmed by name. Other base64 runs that inflated were
  `1020003203_9D9C02C2C6EBBB90` (1 code) and `1020005002_02A585B84C10C92A` (1 code), with no CJK text.
- **Package `19`:** `5C00D3EC7B0EF53E` holds `【王者万向棋】【三分登场流】` plus a code. It is the import dialog's
  placeholder ("复制阵容后点击我的-新建-编辑-导入使用"), not lineup data. That code does not inflate.
- **Verdict:** the official lineups are reachable in principle, as an uncatalogued config bin whose strings
  sit inside share codes. Player, master and own lineups are server text and out of reach. Nothing went on
  a phone. Tickets 01–05, now `docs/features/official-lineups.md`.
- **Size of the lineup text** (decoded offline from the 1.6.0.1 layers, 2026-10-21): the three bins
  together are 68,601 B in the APK copy (45 codes inflate, 68,659 B, of which 52,008 B is CJK text in
  UTF-8) and 66,863 B in the override copy (42 codes, 60,925 B inflated, 45,555 B CJK). A report of a
  friend's lineup patch put it at 5–6 MB of text, about 100 times all the shipped lineup text. Our own
  full English install overwrites 6.14 MB of ranges (ticket 08 device run, 2026-10-17), so
  that figure matches a whole-game text patch, not the lineup bins. It says nothing yet about whether the
  game accepts a rewritten lineup bin (ticket 02).

## 2026-10-21 — The three lineup bins mapped (official-lineups ticket 01)

Offline, from the 1.6.0.1 layers of session `20261017-224744` (override: its `game`; prime: its
`build/prime`), with `tools/research/lineup_bins.py`. Outputs: `lineup-bins.json`
and `lineup-strings.json` in its `--out` folder (regenerate them; the ticket folder is gone). Nothing went on a phone.

- **Which `ResData` type each config bin holds.** Each bin is a protobuf with `1` = a 32-hex MD5, `2` = the
  rows, `3` = an index blob and `4` = a number. Every row's field numbers and wire types were matched
  against all 1,382 `---@class ResData.*` annotations in package `10` (`16432EB6150E3704`), taking a class's
  field numbers from its declared order. In each bin exactly one fitting class declares a share-code field,
  and the package-`1` data-bin registry (`4B15FC0D7596513F`, `ResData.<Type>` → file name) lists it:

  | Asset | Type | Code field | Rows = codes | Chinese row fields |
  |---|---|---|---|---|
  | `F79FB1A213A9DA90` | `ResSeasonAILineupDataBin` (Official recommendation) | `FormationDataCode` #4 | 28 | `LineupDesc` #9 |
  | `6A2B886E5DCF22DC` | `ResRecommendLineup` | `Encode` #11 | 18 | none (`LineupName` #22 and `LineupDesc` #23 hold no Chinese) |
  | `C0C56FEFDCA0EA5D` | `ResHeroStrategyDataBin` | `LineupCode` #5 | 5 | `Title` #7 (`小妲己测试`, test rows) |

  The rows' contents agree with the declared names: in `F79FB1A213A9DA90`, #9 is Chinese prose and #13
  (`LineupKey`) is `"1"`…`"28"`. In `C0C56FEFDCA0EA5D`, #4 is a `.usm` video path, #5 a share code and #8–9
  `ArtHub/Icon/...` paths: `VideoUrl`, `LineupCode`, `BgImage` and `PCBgImage` in `ResHeroStrategyDataBin`.
  The only other class that fits it by wire type, `FaceToFaceRedPackDataBin`, would call #4 and #5
  `RedPacketIcon` and `RedPacketTip`. Two limits remain. Declared order is assumed to be field numbering
  for these types, which the annotations do not state. And how a registry file name becomes an asset hash
  is unknown, so the registry shows the type exists but not that it is this asset. Both layers hold the
  same row and code counts: **51 codes**. The earlier counts (28 / 10 / 4, and 45 / 42 in the size bullet
  above) came from a scan for base64 runs of 120 characters or more and are superseded.
- **`OneLineup` field numbers, measured.** The annotations give order, not numbers, so each number was read
  from the decoded codes and named by the field the wire type and content fit, in declared order:
  `Name` 1, `Provider` 2, `PreviewHeroes` 3, `Type` 4, `SimpleDesc` 5, `PositionDesc` 6, `EquipDesc` 7,
  `OperationDetails` 8, `LordInfos` 9, `Version` 14 (`1.0.0.1:745297`), `SeasonID` 15 (override layer only).
  No shipped code carries 10–13, so `TalentIDs`, `EffectCardIDs`, `TalentDesc` and `EffectCardDesc` are
  10–13 by order only. `STLineupHero` skips 2: `ID` 1, `Level` 3, `EquipIDs` 4 (packed), `Type` 5, `IsEvo` 6,
  `Desc` 7, `PositionX` 8, `PositionZ` 9. `STOperationDetail`: `Index` 1, `BeginRound` 2, `EndRound` 3,
  `MainHeroIDs` 4, `SubHeroIDs` 5, `Desc` 6. `STLineupLordInfo`: `LordID` 1, `Desc` 2. No other field number
  appears.
- **Chinese text.** In codes it is in `Name`, `Provider`, `SimpleDesc`, `PositionDesc`, `EquipDesc`,
  `OperationDetails.Desc`, `LordInfos.Desc`, `PreviewHeroes.Desc` and `OperationDetails.MainHeroIDs.Desc`.
  In rows it is in `LineupDesc` and `Title`. That is 254 (bin, field, string) entries, **201 distinct
  strings, 25,322 B** of UTF-8. The layers differ in 19 entries: 17 in `ResHeroStrategyDataBin`, whose
  codes differ between the layers (`图腾成长流` is in 3 prime codes and 1 override code), and 2 in
  `ResRecommendLineup`. Three strings exist in one layer only. A pass has to read each layer's own codes.
  The 芈月 tactic-card text is ordinary `EquipDesc` / `SimpleDesc` / `OperationDetails.Desc` text, not
  `EffectCardDesc`.
- **Round trip, all 51 codes in both layers.**
  - *Base64:* standard with padding, with no other characters. It re-encodes identically.
  - *Deflate:* raw (`wbits -15`). `zlib` levels 5–9, memLevel 5–9 and the default strategy reproduce every
    stream byte for byte; zlib's default (level 6, memLevel 8) is one of them.
  - *Protobuf:* re-serializing the parsed fields in their stored order gives identical bytes, so lengths
    and varints are minimal and nothing else is in the framing. The stored order differs from code to code
    (for example `5, 9, 14, 1, 3, 8, 6` and `1, 4, 3, 5, 8, 7, 9`), and no code is in field-number order.
    Whatever the encoder does, a rewrite that keeps each code's order reproduces the untouched bytes,
    and one that sorts the fields does not.
- **Nothing in a row is derived from its code.** No row field equals any of these, as a number, a string
  or a raw fixed-width value: the code's length, the deflate or protobuf length, a CRC32 or MD5 of the
  code or protobuf, or the encoder's salted MD5 (`GetMd5WithSalt`: `md5(#code .. code .. "osgame")`,
  characters 3 onwards). `LineupKey` is a sequence. `_decode`'s salted-MD5 pre-check is commented out, and
  `Encode` computes the hash and then discards it. The bin-level fields 1, 3 and 4 belong to ticket 02.

## 2026-10-21 — Config bin checksums recomputed (official-lineups ticket 02)

Offline, from the same two 1.6.0.1 layers as ticket 01 and the cached `installed.apk`'s
`lib/arm64-v8a/libGameCore.so`, with `tools/research/config_bin_checksum.py`. Nothing went on a phone.

- **Every config bin stores two digests.** The layout is `1` = 32-character upper-case hex, `2` = rows,
  `3` = an index (`1` = packed uint32 keys, `2` = entries of key and packed uint32 values) and
  `4` = a uint32. All 1,182 bins of package `1` in the prime layer and all 311 in the override layer have
  this layout, the three lineup bins included. The loader checks no per-row value: it folds each row's raw
  bytes into field 4 (below). The package-`1` registry's entries hold only fields 1, 2 and 3 (type name,
  file name and a small integer), with no digest.
- **Field 1 is `MD5` of the rows' bytes concatenated**, in stored order, as upper-case hex. It matches on
  1,182 / 1,182 and 311 / 311 bins. This explains the 2026-10-16 note that it is "not `md5(rest of the
  bin)`": it covers the row payloads only, without their tags and lengths.
- **Field 4 is the value the game checks.** In libGameCore, `PBDatabinLoader.cpp` `DecodeFromStream`
  (`0x4ac16fc`) seeds a state with `0x01234567` (`0x4189134`) and folds in data through the stub
  `0x31ccce0`. The stub jumps through a GOT slot whose relative relocation points at `0x31ccc4c`, which
  computes `h = (h ^ byte) * 0x89ABCDEF` for each byte. It folds every row's bytes, then each index key as
  4 little-endian bytes, then each index entry's key and values the same way. The native code walks the
  index entries as a map; the port takes them in file order, which the full match shows is the same order.
  It then compares the result with a value at offset `0x78` of the decoded message (`0x4ac1aa4`). Field 4
  is that value: no other field reproduces it. On a mismatch it logs `[DATABIN] {0} checksum mismatch {1} {2} {3}`,
  sets status 3 and frees the bin instead of marking it loaded (`0x4ac1b20`), so what the bin feeds goes
  empty; that is read from the code, not yet seen on a phone. A Python port matches the stored value on
  1,182 / 1,182 and 311 / 311 bins. That match is the
  evidence, since the game's pipeline wrote those values. The port was not run against the native function
  (no emulator here).
- **The index depends on the rows' keys only.** Of the 292 bins present in both layers, 109 differ in
  their rows but keep an identical index. A rewrite that changes no key keeps it.
- **The loader does not compare field 1.** `DecodeFromStream` reads only field 4. Whether anything else
  reads field 1 is unknown, so a reseal recomputes both.
- **The share code has no checksum of its own.** `GetMd5WithSalt` is the share-code helper in package `10`.
  `_decode`'s check with it is commented out, and `Encode` / `EncodeForShare` compute it and discard it
  (ticket 01).
- **Offline proof, both layers, all three lineup bins.** The test changes `OneLineup.Name` of the first row's
  code to `Checksum test`, keeping field order, re-deflates at zlib's default and re-encodes as base64. It
  then rebuilds the row and reseals fields 1 and 4. Results: the unchanged bin reseals to itself byte for
  byte, the stale field 4 no longer matches, the name decodes back, and every other row and the index keep
  their bytes. That the resealed bin "passes" only shows the reseal agrees with the port. The evidence
  that the port is the game's check is the 1,493-bin match above.
- **Verdict: recomputable.** Ticket 04 can rewrite the lineup bins and reseal fields 1 and 4. A phone has
  not yet confirmed that a resealed bin loads (ticket 05).
- **Lead beyond this ticket.** The withdrawn config bins were dropped with symptoms that fit this check:
  the Talent Card grid and the Diamond Frenzy Starting Lineup drew empty (ADR 0005, 2026-10-16). Those
  rewrites left field 4 stale. A resealed rewrite of one of them is an untested device cycle. ADR 0004 and
  ADR 0005 stand until one is run.

## 2026-10-21 — Lineup share-code pass built offline (official-lineups ticket 04)

Offline, from the 1.6.0.1 layers of session `20261017-224744` and its cached `installed.apk`, with
`tools/build_device_patch.py` and `tools/research/check_lineup_cycle.py`. Nothing went on a phone.

- **The pass.** `--cycle-asset` on a lineup bin rewrites it through `extra_text.rewrite_config` →
  `lineup_codes.rewrite_bin`: text translated inside each share code with the stored field order kept,
  raw deflate at zlib's default, padded base64, row text fields translated, fields 1 and 4 resealed
  (`config_bin`, which `config_bin_checksum.py --check` shows still reproduces 1,182 / 1,182 and 311 / 311
  stored digests).
- **Coverage** (distinct Chinese strings in codes and row text fields; translated in English and in
  Indonesian, from the catalog plus `catalog_supplement`'s "Official lineups"): `F79FB1A213A9DA90` 118 / 118
  (264 fields) in both layers, `6A2B886E5DCF22DC` 94 / 94 (196), `C0C56FEFDCA0EA5D` 36 / 36 (45) override and
  35 / 35 (76) prime.
- **Read-back, all three bins, both layers, both languages:** sealed, index kept, old field 4 stale; every
  code decodes by the game's steps with the same fields in the same order; every text field reads back as
  its target and every other field is byte-identical (`F79FB1A213A9DA90` override: 264 text, 3,151 other;
  `6A2B886E5DCF22DC`: 196, 2,310; `C0C56FEFDCA0EA5D`: 48, 557); no Chinese left; the pass on its own output
  changes nothing. Sizes grow: `F79FB1A213A9DA90` override 37,266 → 39,582 B English, 40,040 B Indonesian.
- **Builds** under `D:\scratch\hok-lineups\`: `en-control`, `en-cycle`, `id-control`, `id-cycle`, the cycles with
  `--cycle-asset F79FB1A213A9DA90`. Each cycle differs from its control in `1\1.db`, `1\1_0.db` and the
  summary only. In package `1` (711 readable entries in each), one asset differs, the candidate: the control's
  copy is the game's, the cycle's is the pass's output for it. `extra_text_candidates.py` still ends
  `without a cycle the pass plans 0 assets`.
- **Not tested:** the append path for a lineup bin, because all three sit in both layers; and whether the
  game loads a resealed bin (ticket 05).

## 2026-10-21 — The Official recommendation bin cleared on a phone (official-lineups ticket 05)

On the phone: Xiaomi M2007J3SG, Android 12, game 1.1.1 (versionCode 774472),
data 1.6.0.1 r0 (`packages/1/1.info`; `NewVersionInfo.json` `needDownloadSize` 0). Builds from ticket 04
under `D:\scratch\hok-lineups\`: `en-control`, `en-cycle`, `id-control`, `id-cycle` (the cycles with
`--cycle-asset F79FB1A213A9DA90`). Each was pushed whole through the access APK (`push_translation`'s
sequence), package `1` read back by SHA-256 against the build, `Watchdog/*` cleared, and the normal APK
reinstalled in a `finally`. The user walked the screens; logcat was recorded for each run.

- **Backup:** `packages` + `Watchdog`, 745 files, 3,032,500,736 B, SHA-256 `86BA8E49…5028`. A first attempt
  was cut short at 1,408,913,408 B when the phone dropped off USB mid-`tar`; the `finally` could not
  reinstall the normal APK while the phone was gone, so the access APK stayed installed until the phone
  came back and the backup was retaken. A cycle script has to wait for the device before its restore.
- **Control, both languages:** the Official recommendation names and 【Lineup ideas】 text read Chinese;
  Newbie, Advanced, a lineup's detail, *Use* loading it onto the board in a match, copy and import into
  My lineups, and a match to its end all work; no QTS-failure popup.
- **Cycle, English:** names and 【Lineup ideas】 read English; every screen above draws and works as on the
  control; a match ends with no popup. After play, package `1` still matches the build and the QtsVFS
  scan reads `brokenFiles count 0`.
- **Cycle, Indonesian:** the Official recommendation reads Indonesian, the same screens work, no popup.
  A lineup detail first showed **English**: that lineup had been added to My lineups during the English
  cycle. Removed and added again, it reads Indonesian (screenshot: "Tim Empat Chang Xiao'e", 【Analisis
  arena】, with *Hapus* and *Edit*). My lineups is the server's copy (`CSQueryMyLineups`), so a lineup
  keeps the text it was added with. Package `1` matched the build after play, 0 broken files.
- **Logs:** logcat on all four runs (1,119,175 / 512,261 / 928,688 / 1,705,143 lines, 1,784 / 577 / 508 /
  929 game lines) holds no `[DATABIN]`, `QTSFailure`/`QtsFailure` or `errorCode:361` line. The game's
  `[DATABIN]` log goes to its compressed bqLog appender, not to logcat or `ccs_log/normal*.log`, so the
  absence of a checksum line is not itself evidence; the drawn screen is (a failed check frees the bin
  and the tab would draw empty, ticket 02).
- **Restore:** the backup pushed back through the access APK; all 745 files hash equal to the tar, none
  extra; normal APK installed.
- **Not watched:** the Announcement screen. This bin feeds the lineup tab (`EmbattleData`), not the
  news header the withdrawn rule-pages bin broke.
- **Verdict: cleared.** `F79FB1A213A9DA90` moves from `CANDIDATE_ASSETS` to `SAFE_ASSETS`. This is the
  first device evidence that a resealed config bin loads: fields 1 and 4 recomputed is enough here.
  `6A2B886E5DCF22DC` and `C0C56FEFDCA0EA5D` stay candidates, with no screen yet for either.
- **Normal run after the move (offline):** each language, the same session and APK, no `--cycle-asset`
  (`D:\scratch\hok-lineups\en-safe`, `id-safe`). In each, all 14 staged `.db` files are byte-identical to
  that language's cycle build; the summary differs only in `cycle_assets` (`[]`) and the work-directory
  paths. Both logs read `package 1: 1 extra assets translated`. So a normal run now ships the bytes the
  phone cleared.

## 2026-10-21 — run-as refused on an Infinix; who can read the run-as rules (Infinix X6833B, Redmi Note 9 Pro)

- **Report (log 8, Infinix X6833B, Android 16, patcher 1.6.1.13):** both patch runs install the access APK,
  then the first `run-as com.tencent.tmgp.osgame` (snapshot estimate) fails:
  `seapp_context_lookup_internal: No match for app with uid 10478, seinfo default:targetSdkVersion=30:fromRunAs`.
  Recovery reinstalls the normal APK and verifies it each time; no game file was written. The same build
  passes this step on the vivo V2561 (Android 16, logs 6 and 7). The phone is an Infinix X6833B (the
  reporter, and log 9's model fields), yet log 8's `Build` model fields read `nubia NX809J`, a nubia gaming
  phone, with an Infinix Android 14 fingerprint on an Android 16 build. Logs 8 and 9 share the build
  incremental `1783308526`. A model that changes between exports is spoofed, which usually takes a root or
  LSPosed module, so the phone may be rooted. Cause not settled: the log has no policy lines.
- **Log 9 (1.6.1.14):** the same refusal, now for uid 10420 after first setup reinstalled the game, so stale
  package state is ruled out. The export read `shell run-as policy: unavailable (Shizuku service not
  connected)`: the screen bound its Shizuku service only on a permission result, so a recreated screen
  (the language change at 00:52:37) or a restarted process with permission already granted never bound
  it. The screen now binds whenever Shizuku is running and allowed, and the export binds on demand.
- **Root confirmed (reporter, 2026-10-22):** the phone runs Vector, JingMatrix's LSPosed successor, a Zygisk
  module that needs Magisk or KernelSU. No public report links Vector to run-as. Zygisk does not inject
  into run-as, so the root tool's live policy or a module replacing rule files is the closer suspect.
  Next: retry with every module off, then the policy lines from the next export.
- **Who can read the rule files (Redmi Note 9 Pro, Android 12, over adb):** shell (`u:r:shell:s0`, the
  domain Shizuku's worker runs in) reads `plat_`, `system_ext_`, `product_` and `vendor_seapp_contexts`.
  An app process (`runas_app`, via `run-as` of a debuggable app) gets `Permission denied` on
  `plat_seapp_contexts`. Its run-as lines: `user=_app minTargetSdkVersion=28 fromRunAs=true domain=runas_app
  levelFrom=all` and `user=_app fromRunAs=true domain=runas_app levelFrom=user`.
- **Change:** the shell service's `diagnostics()` now returns `run_as_policy` (enforcement, each file's
  numbered run-as lines, `su` on shell's path). *Save log for help* writes it as `shell run-as policy`
  when Shizuku's service is connected. The next log from a phone that refuses run-as names its rules.

## 2026-10-22 — 1.7.0.1: pristine snapshot, 335 untranslated strings, package `1` append refused

- **Snapshot:** Xiaomi M2007J3SG, data `1.7.0.1` revision `0` (`packages/1/1.info`), APK still 1.1.1 / 774472
  (SHA-256 equal to the cached `installed.apk`). The user removed the translation, then let the in-game update
  download. Pulled through the cached access APK (`run-as` tar of `packages` + `Watchdog`, 3 060 319 744 B),
  normal APK reinstalled and its hash checked on the phone. Saved as
  `dist/HOK ACE Patcher Data/pristine/20261022-1.7.0.1`: all 768 package files equal the phone's own
  `sha256sum`, none missing or extra (`snapshot.json`). Read as pristine: the scan counts `already_english`
  2307 (EN catalog) against the 1.6.0.1 pristine dump's 2303.
- **Offline builds** (`build_device_patch.py --apk`, English and Indonesian, `D:\scratch\hok-1.7.0.1`): both
  succeed. Census 99 tables, 187 975 records, 183 466 translated, **1229 unknown**. Package `1`: 11 tables
  relocated, `text_skipped` empty. The extra-text pass and the textures stage as before (302 + 22 + 1 + 1).
- **Regression: package `1`'s append is refused whole.** `append_skipped`: package `1`, 289 assets, reason
  `1_0.db: only a single-leaf tree can be split (root type 2, 3 table rows)`. On 1.6.0.1 the same pass added
  293 there. The update grew `1_0.db`'s index past one leaf, so its root is already internal and the leaf an
  appended key lands in is full; `insert_key` splits only a root leaf (`qts_relocate.split_root_leaf`), and a
  leaf under an internal page is an unmeasured layout. Every prime-only table of package `1` (the
  chessplayer names among them) stays Chinese on this data. Packages `10`, `1050016095` (71) and `21`
  still append.
- **Leftover census** (each catalog table of the override layer with the staged output laid over it, CJK
  strings, CJK inside a `{token}` not counted): **335 distinct strings, 759 table rows, in 49 tables, all
  package `1`**, the same 335 for English and Indonesian; 314 are new in 1.7.0.1, 21 were already in the
  1.6.0.1 sources. Diff of the two pristine layers: 427 distinct strings added, 126 removed; 5 catalog tables
  new in 1.7.0.1 (`0FE1CF4423F97FB6`, `5560E5A826433EFA`, `A4FDF25E51B190AC`, `B990CF372E5633C5`,
  `F1FA25BE131758CC`). What the leftovers are:
  - card and talent rewordings repeated in every per-mode card dictionary (`28D9F8B02CAA94E2` /
    `A336359CD92A858E` 105 each, `A07B2B9F994FB0ED` and its siblings 15-19 each, `C9BC3381603BDDB3` /
    `EABE356D0A0BB65F` 33 each, the `C4E32B49AE8B7FFB` group 7-8 each);
  - a new **Super Hero** (`超级英雄`) mode: its card-tag tables `5560E5A826433EFA` (39) and
    `B990CF372E5633C5` (37), quests `049FDCA512DC8897`, promos `79E3F2A531266997` / `5E72CA8CAF015FDE`;
  - hero skill rewordings (`8B5FA32BAA3913D9` 19; `58B4B182D74B34B0` group 11-14);
  - room settings and King of Kings matchmaking UI (`DD5B5EDFBB69FEED` 52, `C680921B0DEC5BE9` 8), the lineup
    recommendation rework (`CEB1AA41B4D8A0F3` rules, `EE5CF72D67A94C1F` achievements), a new starter pack
    (`1FFFD61DB73C942F`), the Yuhuan skin `幻彩音阶` (`EBB4B2DDCD3E736F`, `76E7CED2AB798CC0`), music titles
    (`E88B57D296721DC0`).
  The list with tables per string: `.scratch/data-1.7.0.1/leftovers.json`. Not yet supplied in
  `tools/catalog_supplement.py`; no device verdict.

## 2026-10-22 — Package `1` appends again on 1.7.0.1: a full leaf under the root splits

- **Cause, measured:** `1_0.db` was already one internal root over two leaves on 1.6.0.1 (333/337 keys);
  1.7.0.1 starts at 345/341, and the appended keys fill the lower leaf. Only a root leaf could split.
- **Page table read:** each row's last three words are a red-black tree over the rows in logical order
  (parent with bit 31 = black, left, right; header word 3 = root row). All 814 tables of the 1.6.0.1 and
  1.7.0.1 pristine layers (1-82 rows, up to 81 leaves under one internal root) equal the tree built by
  inserting the rows in order, and hold every invariant of `tools/research/check_btree_split.py`.
  Allocation: `+0x18` advances one pair per page and is 0xffffffff once the region before the page table
  is used up (packages 11, 15: `0x17000` with 11 rows; 12, 14, 21: 0xffffffff).
- **Change:** `qts_relocate.Shard.split_leaf`. The lower half stays, the upper half takes the next
  logical page, chained after the leaf, and the root gains its bound. `_write_table` writes the
  red-black words for both splits.
- **Offline, pristine 1.7.0.1 + cached APK, English and Indonesian** (`D:\scratch\hok-1.7.0.1\out2-*`):
  package `1` `added-from-apk` 288 of 289 (the one left out is the known encoder refusal,
  `3A70308AAF6F18F8` / `0196F0E230EC1C70`), entries 442 → 730, none lost, every pristine entry still
  reads; tree 3 leaves of 257/255/490 (ID 256/255/491). The staged page table and header `+0x10..+0x1f`
  equal package `4`'s Tencent-built 4-row index byte for byte. Other packages and counts unchanged
  (`text_skipped`, `graphics_skipped` empty). **No device verdict yet.**

## 2026-10-22 — Device cycle: the non-root leaf split on 1.7.0.1 — pass

| Step | Result |
|---|---|
| Phone | Xiaomi M2007J3SG, data `1.7.0.1` r0, `NewVersionInfo.json` `needDownloadSize` 0; launcher name already rewritten in `installed.apk` |
| Backup | Live layer (`packages` + `Watchdog`) hashed through the access APK: equal to `pristine/20261022-1.7.0.1/device-sha256.txt` in every file, so that snapshot's `device-backup.tar` is the rollback |
| Push | English build `D:\scratch\hok-1.7.0.1\out2-catalog` (commit `2db5266`): 14 `.db` files in packages `1`, `10`, `1050016095`, `15`, `19`, `20`, `21`, each read back on the phone at the staged SHA-256; Watchdog cleared. A first push from Git Bash failed on `/d/...` paths before any package file was written; re-run with `D:/...` paths |
| Normal APK | First `adb install -r` failed with no reason given; the retry succeeded. Not debuggable, SHA-256 `29b3ee7e…defdc` |
| Launch | Past startup, still logged in. Process alive throughout (same pid), logcat: no FATAL/SIGSEGV, no QtsVFS error lines; `normal1.log` 0 `errorCode:361` |
| Screens | Encyclopedia → ACE Tournament → Hero Card: English (Fang's Awaken line `整备…古币` is a known 1.7.0.1 leftover). **Chessplayer Card: names, skills, card text and Category in English**, the prime-only content package `1` gets only by append. Lobby menu: English |

Verdict: **pass**. The phone now carries this hand-pushed English build, which no patcher holds a
pristine delta for; roll back with the snapshot's tar before the next patcher run. Screenshots:
`D:\scratch\hok-1.7.0.1\cycle\`.

## 2026-10-22 — 1.7.0.1: the 335 leftover strings supplied, English and Indonesian

- **Change:** `tools/catalog_supplement.py`. 63 of the 335 are the catalog's own two-line talent texts
  (`<series header>\n<effect>`) split apart: 1.7.0.1's tables hold the effect alone and the series name
  untagged (`╬整备系列`). `derived` now takes both halves from the catalog, and only where a half keeps its
  source's markup. The other 272 are listed in `TEXTS`, each worded after its closest catalog string
  (most card texts differ from one by a number or a keyword). The four long Wish and event rules (Sun & Moon
  Traveler, Line Puppy Sky Screen, Ace Duel support, Hero Match-Up) are the catalog's own text with the new
  dates and numbers substituted.
- **Checks:** `check` passes for both languages; every supplement target (listed and derived, both
  languages) passes `adaptive.validate_translation`: 0 failures. All 335 have an entry in both languages.
- **Offline, pristine 1.7.0.1 + cached APK** (`D:\scratch\hok-1.7.0.1\out3-*`): log `catalog supplement:
  1866 strings` in both. Summary `unknown` **1229 → 0** in both; `text_skipped` and `graphics_skipped` empty;
  package `1` `added-from-apk` 288 of 289 (the known encoder refusal). `already_english` 2307 (EN) / 2274 (ID).
- **Leftover census** (staged output over the override layer, the 288 appended tables included): **1253
  rows / 338 distinct → 40 rows / 5 distinct in 19 tables**, the same for both languages. All 5 are
  translated `╆Fleeting` card texts whose only CJK is inside a `{推演战术:-5}`-style token: the 3 known false
  positives plus 2 variants (`-10`/`-20`) in the newly appended tables. No Chinese left in catalog tables.
  **No device verdict yet.**

## 2026-10-22 — Device cycle: the 1.7.0.1 supplement (`out3-catalog`) — pass, three leftovers outside it

| Step | Result |
|---|---|
| Restore | The phone carried the hand-pushed `out2-catalog` build. Access APK installed; `packages` + `Watchdog` cleared and `pristine/20261022-1.7.0.1/device-backup.tar` extracted on the phone (pushed to `/data/local/tmp`, then removed). All 772 files equal `device-sha256.txt`. A first try streaming the tar through `adb exec-in` from Git Bash stopped after 30 files with exit 0; pushing the tar first works |
| Push | English build `D:\scratch\hok-1.7.0.1\out3-catalog` (commit `415c143`): 14 `.db` files in packages `1`, `10`, `1050016095`, `15`, `19`, `20`, `21`, each read back at the staged SHA-256; Watchdog cleared. `adb shell run-as … sh -c '…'` from Git Bash splits the quoted command: pass the whole remote command as one string |
| Normal APK | First `adb install -r` did not replace the access APK (still `DEBUGGABLE`, no error printed); the retry succeeded. SHA-256 `29b3ee7e…defdc` on the phone, not debuggable |
| Launch | Same pid through the walk, logcat 0 FATAL/SIGSEGV, 0 QtsVFS error lines, `normal1.log` 0 `errorCode:361` |
| Screens, English | Hero Card: Fang's Awaken line (last cycle's leftover) reads "Prepare: Use 2 Ancient Coins on the nearest [Central Plains] Hero". Talent Card: Restrictive Evolution reads the new 3-card text. Lineup: strategy tags "Group Hero Upgrade \| Upgrade Bonus Stats". Lineup Recommendation Revamp Notes, both pages. Team room: "Recent" tab, the King of Kings tutorial hint, Room Settings rules (all four items). Career Rules overview. Achievement list and tiered titles. Lobby, mode select |

Verdict: **pass** for the supplement: every 1.7.0.1 string it supplies that a reachable screen shows reads
English, and nothing crashed or was repaired. Super Hero is not open on the server today, so its screens were
not seen. Three things stay Chinese, none of them in a catalog table:

- **Diamond Frenzy talent cards: the series line.** "General Series" / "Starting Lineup Series" (the
  `derived` split) is drawn over a dim Chinese `通用系列` / `初始阵容系列`. `初始阵容系列` is in no other asset
  of the override layer, the APK's prime layer or any APK entry (searched decoded assets and every zip entry,
  UTF-8 and UTF-16), and the staged tables hold neither string, so the dim copy is most likely the card art's
  watermark (like "TALENT" behind the name). Untranslated, the two coincided.
- **Room Settings option labels** (`自动接受匹配`, `免邀进入房间`, `好友`/`亲密关系`/`关闭`,
  `允许玩家加入我的王中王队伍`, `不匹配王中王玩家`): table `77A17DCDAE26967F`, which the catalog has no record
  for; the build log already names it "needs an extra_text cycle".
- **Official recommendation lineups**: 1.7.0.1 rewrote `F79FB1A213A9DA90` (allowlisted). Staged, it still
  holds 58 distinct Chinese runs: about 30 new lineup descriptions, the `官方推荐` suffix, the `简单`
  difficulty and community creators' nicknames (`抖音…`). The census counts catalog tables only, so these were
  outside the 335.

Screenshots: `D:\scratch\hok-1.7.0.1\cycle3\`. The phone now carries `out3-catalog`, which no patcher holds a
pristine delta for; roll back with the snapshot's tar before the next patcher run.

## 2026-10-22 — 1.7.0.1's official lineups translated: 330 strings, three more fields

- **What 1.7.0.1 put in `F79FB1A213A9DA90`:** 57 rows (was 28), 633 Chinese text fields, 460 distinct
  (`lineup_codes.strings` on the pristine override layer, after the schema change below). The handoff's 58
  "runs" came from a byte search, which cannot see inside the deflated codes. The prime layer's copy is
  still the 1.6.0.1 bin (264 fields), already covered.
- **Three fields no shipped code carried before:** `TalentDesc` (12) and `EffectCardDesc` (13) inside the
  codes (24 and 19 strings; every code also holds packed `TalentIDs` 10 and `EffectCardIDs` 11 now), and the
  row field `Author` (19, the 19th field `ResSeasonAILineupDataBin` declares), which the card draws after
  the name (`…-官方推荐`, `…-抖音一茗`). Added to `lineup_codes.ONE_LINEUP` and the bin's `text_fields`.
- **The `· 简单 ·` badge is not text in this bin.** `Difficulty` (12) is an integer. Searched every decoded
  asset of the override layer and the prime layer for `简单` as a whole string: only `LordChooseDiffy1` in
  `DD5B5EDFBB69FEED` (staged as *Easy* already), a battle enum in package `10` (`F80CD24476DB5836`,
  `TargetSearchConditionCollectionType_Simple`) and AI nicknames (`ZG.简单`). So the badge is most likely art,
  like the `常小娥` title. Not pursued.
- **Choices:** creators' nicknames stay as written (the user's call): 27 distinct in 52 fields. `官方推荐`
  takes the catalog's *Official recommendation*. Inside a sentence `adaptive.validate_translation` refuses
  any Chinese (`still_chinese`), so a handle there is romanized: `抖音搜肝帝` → *search Gandi on Douyin*,
  `抖音-强者无敌` → *Douyin: Qiangzhe Wudi*. Slang item names the catalog lacks are described, not named
  (`变猪` *pig-transformation item*, `鸡爪` *a claw*); `大书` is Savant's Wrath, `圣杯` Broken Grail, `机械头`
  Robot Head, typos read as their hero (`奕星` Yixing, `阿珂` Arke, `亚联` Allain).
- **Change:** 330 entries in `catalog_supplement.TEXTS`, both languages, each under its field (new sections
  `EffectCardDesc`, `TalentDesc`). 7 are 1.6.0.1 descriptions minus the final `。` and reuse those targets.
  `check` passes; all 660 targets pass `adaptive.validate_translation` (one shortened for
  `extreme_expansion`).
- **Offline per bin:** `tools/research/check_lineup_cycle.py` over the 1.7.0.1 dump and its prime layer:
  every bin, both layers, both languages sealed, index kept, every text field reads back as its target,
  no other field differs, rerun a no-op. Override `F79FB1A213A9DA90`: 635 text fields, Chinese left 0
  besides the 27 nicknames (the check now counts `Provider`/`Author` nicknames apart).
- **Offline build, pristine 1.7.0.1 + cached APK** (`D:\scratch\hok-1.7.0.1\out4-*`): `catalog supplement:
  2196 strings` (was 1866), `unknown` 0, `text_skipped` and `graphics_skipped` empty, package `1`
  `added-from-apk` 288 of 289 (the known encoder refusal), `already_english` 2307 / 2274, as before. Staged
  `F79FB1A213A9DA90`: 84 975 bytes (EN) / 86 016 (ID), sealed, Chinese left = the 27 nicknames only.
- **Leftover census:** 40 rows / 5 distinct in 19 tables in both languages, the same `{推演战术:…}` token
  false positives as before.

**No device verdict yet.** The longest new names (*Strongest Yixing Card-Steal Central Plains*, 42
characters) were not checked on the narrow card, and the `TalentDesc`/`EffectCardDesc` text has not been
seen on a screen.

## 2026-10-22 — Device cycle: 1.7.0.1's official lineups (`out5-catalog`) — pass

| Step | Result |
|---|---|
| Phone | Xiaomi M2007J3SG, data `1.7.0.1` r0 (`packages/1/1.info` SHA-256 equal to the dump's), `needDownloadSize` 0. It carried the hand-pushed `out3-catalog` |
| Push 1 | English `out4-catalog` (commit `539c63d`): 14 `.db` files in packages `1`, `10`, `1050016095`, `15`, `19`, `20`, `21`, each read back at the staged SHA-256; Watchdog cleared; normal APK reinstalled at the first try, not debuggable |
| Wording fix | `小菟` (Chang Xiao'e's rabbit) read *Little Dodder*, after the catalog's standalone entry, a misreading of 菟 as in 菟丝子. The user chose *Little Rabbit*, the catalog's name for `小菟助力`; 5 entries changed in both languages. English rebuilt as `out5-catalog`: only `1/1_0.db` differs from `out4`, summary unchanged (`unknown` 0, `text_skipped` empty, `added-from-apk` 288) |
| Push 2 | `1/1_0.db` from `out5-catalog`, read back equal, with `1.db`, `10_0.db` and `19_0.db` spot-checked equal; Watchdog cleared; normal APK at the first try |
| Logs | logcat (12 055 lines, `D:\scratch\hok-1.7.0.1\cycle4-logcat.txt`): 0 FATAL/SIGSEGV, 0 QtsVFS errors, 0 `QTSFailureTips`. The run's game log is `normal5.log` (the newest; `normal1.log` is from 2026-10-17): 0 `errorCode:361`, 0 repair lines |
| Screens (user) | Lineup → Official recommendation: names, descriptions and the author suffix read English; a lineup's detail reads English; no popup |

Verdict: **pass**, English, beside `F79FB1A213A9DA90` in `extra_text.SAFE_ASSETS`. Indonesian was not walked.
The phone now carries the hand-pushed `out5-catalog`, which no patcher holds a pristine delta for; roll back
with `pristine/20261022-1.7.0.1/device-backup.tar` before the next patcher run.

## 2026-10-22 — An update stuck on translated files, and Re-download

The user's Redmi Note 9 Pro (Android 15), translated in English by Android patcher 1.7.1.1 on data
`1.7.0.1` r810723. At 14:50 the in-game update stopped with "资源修复失败，请清理资源后重新下载资源"; Remove
translation then refused three times (14:56–14:58; the reason is in the patcher's private trace, not read).
Evidence in `D:\scratch\hok-update-fail\`.

| Question | Finding | Grade |
|---|---|---|
| Did any of the update apply? | No. `0/0.info` and `1/1.info` stayed at r810723; the game's logs kept the `r810723` name. The update is all or nothing. | measured |
| What the updater recorded | `Watchdog/BrokenList.db` (64 KB, was header only) holds 388 asset records, every one in package `1`. Record layout: `u32` 8, `u32` 60 + name length, the `u64` asset hash at +16, the package name at +64 (`tools/broken_list.py`). A copy sits in `Watchdog/collection/`. | measured |
| What package `1` held | The translation as staged: of the pristine 442 assets, 396 unchanged, 46 changed, plus 288 appended. The 388 broken assets are the 288 appended, 44 of the changed and 56 unchanged. | measured |
| `normal1.log` | No repair or `errorCode` line; the failure is not logged where the device cycle looks. | measured |

**Re-download, by hand.** With a debuggable copy of the phone's own APK installed: package `1` (`1.db`,
`1_0.db`, `1.info`) and `Watchdog` backed up, then deleted (the whole `Watchdog`, as every patch run
clears it), normal APK reinstalled. The user opened the game: `needDownloadSize` 48 577, then
"游戏资源更新完毕，请您退出后重启游戏" (update finished, restart). After the restart the login screen; logs named
`r815437`.

| Check after | Result |
|---|---|
| `0/0.info` | r815437 |
| package `1` | back, 442 assets, 441 equal to the untranslated r815437 copy from the M2007J3SG this morning, 0 appended. The one other asset (`56077AC5D3F0B677`) matches neither that copy nor the translated one: the game's own per-phone difference |
| `BrokenList.db` | 16 KB, header only |

**Verdict:** an update stuck on a translated package finishes, without clearing the game's data, once that
package's files are deleted and `Watchdog` is cleared: the game downloads the package whole. The login was
not checked (the user reached the login screen). Measured on one phone, one package (`1`); a stuck texture
package is unmeasured. The Android patcher's Re-download damaged files (`docs/features/update-stuck-redownload.md`)
does the same; its own run on a phone is not yet tested.

## 2026-10-22 — Asset restore offline: mixed packages back to pristine from kept chunks

`tools/research/check_asset_restore.py` on the 1.7.0.1 pristine snapshot (`20261022-1.7.0.1`) and the
English install from it (`D:\scratch\hok-1.7.0.1\out5-catalog`). A mixed package is faked from the staged
one by rewriting one never-translated asset one byte shorter with `device_extensions.write_assets`, for the
five packages the r815437 update left mixed. No real mixed package exists here (the 16:30 phone was not
pulled), so this is not the spec's Cycle 0. ADR 0008.

| Question | Finding | Grade |
|---|---|---|
| Delta growth | 5 270 726 B → 69 084 027 B; kept bodies 63 774 737 B for 427 modified assets (`1`: 100, `10`: 1, `15`: 302, `19`: 22, `20`: 1, `1050016095`: 1). `make` 17 s | measured |
| Pristine and staged index records of a modified asset | Differ only in the raw length (+44) where it changed; the check token (+52..+67) and chunk size are equal (`10`, `19`, `20` sampled) | measured |
| Which packages restore takes | `15`, `19`, `20`; `10` and `21` refuse (an appended asset survives) | measured |
| Restore | 302, 22 and 1 assets back at their pristine SHA-256 and stored chunks; every other asset's stored chunks unchanged; shards +55.6 MB, +1.3 MB, +16 KB; 1.6–2.8 s each; idempotent | measured |
| Refusal and Re-download | `UPDATE_MIXED` names package `10, 21`; Re-download plans their 4 files only (22 s, mostly the trial restore) | measured |
| Whether the next update accepts a restored package | Not measurable offline (spec, Cycle 3) | unmeasured |

## 2026-10-23 — An update over a patched layer, captured end to end (Round A)

language-switch (`docs/features/language-switch.md`) ticket 01, first half. Xiaomi M2007J3SG (`f15a72e`), game 1.1.1 / 774472, Android
patcher 1.7.1.3. Each step captured with `tools/research/update_cycle.py` (layer hashes on the phone,
`Watchdog/`, `QtsVFS.log`, `normal1.log`, `NewVersionInfo.json`, and the package bytes no snapshot holds), in
`D:\scratch\hok-update-cycle\<label>`.

| Step | Finding | Grade |
|---|---|---|
| `push` | The phone held 1.7.0.1 r0 + English (11 files differ from `20261022-1.7.0.1`, backed up). Pristine 1.6.0.1 (`20261016-101124`) pushed: all 549 package files equal `snapshot.json` | measured |
| `after-patch` | The Android patcher took the stale delta as a first install and patched English: 11 files in `1`, `10`, `1050016095`, `15`, `19`, `20`, `21`; `Watchdog` cleared | measured |
| Update prompt | None. Opening the game started the download at once; `NewVersionInfo.json` was byte-identical before the update, after it and after it finished (`isNeedUpdating` 1, `needDownloadSize` 0). Nothing on the phone said an update was waiting before it ran | measured |
| `after-update` | `History.db`: 38 merges from 13:19:24 into 38 packages, every translated one but `1050016095` among them (`1`, `10`, `15`, `19`, `20`, `21`). `1.info` → 1.7.0.1; 542 of 564 package files equal the 1.7.0.1 snapshot. The game then showed "资源修复失败" | measured |
| Why it stuck | `QtsVFS.log` (from the game start at 13:20:28; the merge's own log was overwritten): `detected db corruption 1_0 … Get item failed`, scan 338 broken files, all package `1`; each `QtsfFixer::FixFile` then fails `put page failed (corrupted)` and the fix ends `with db-corruption`. Package `1` carries appended assets and a split index; the repair cannot write into it | measured (the cause inferred from the log) |
| Mixed packages | `10`, `15`, `19`, `20`, `21` match neither pristine 1.7.0.1 nor the install: the merge applied around the translated assets. `BrokenList.db` named none of them, and the game reached the login once `1` was fixed | measured |
| Re-download, first | The patcher reported the stuck update and deleted package `1`'s three files only, `Watchdog` cleared. The game downloaded `1` whole (7 merges from its prime hash at 13:48), `BrokenList` empty, login screen. `1.db` equals the r815437 copy from 2026-10-22 | measured |
| Start | `UPDATE_MIXED`: `10` (2 translated assets, 1 appended) and `21` (1, appended) | measured |
| Re-download, second | `10` and `21` deleted and downloaded whole; login screen | measured |
| `after-repatch` | Start patched Indonesian over the result, no clear; packages `15`, `19`, `20` taken by asset restore (no refusal named them) | measured |

**Verdict:** an update run over a translated layer merges into the translated packages instead of skipping
them, leaves package `1` corrupt for the game's own repair and the texture packages mixed, and the Android
patcher recovers without a clear in two Re-downloads (packages `1`, then `10` and `21`) and one asset restore.
Signal (ii) of ticket 07 holds: `History.db` carries merges dated after the install. `NewVersionInfo.json` is
no signal. The two Re-downloads could be one: `10` and `21` were already mixed when the update stuck; since
2026-10-23 `plan_redownload` takes them in the same run (`tools/research/check_update_redownload.py` on these
captures: `after-update` plans `1`, `10`, `21`, `after-finish` plans `10`, `21`). The user checked the game
reads Indonesian after the repatch. The pristine write-back before an update was not run: no signal on the
phone precedes the update, so the patcher has no moment to write it (ticket 07 dropped it).

## 2026-10-23 — 1.7.0.2: pristine snapshot after a data clear

- **Snapshot:** Xiaomi M2007J3SG, data `1.7.0.2` revision `0` (`packages/1/1.info`), APK still 1.1.1 / 774472
  (SHA-256 `29b3ee7e…`, equal to the cached `installed.apk`). The user cleared the game's data, and the game
  downloaded 1.7.0.2 in full (`NewVersionInfo.json` `needDownloadSize` 0). Pulled through the cached access APK
  (`run-as` tar of `packages` + `Watchdog`, 2 202 533 888 B), normal APK reinstalled and its hash checked on the
  phone. Saved as `dist/HOK ACE Patcher Data/pristine/20261023-1.7.0.2`: all 527 package files equal the
  phone's own `sha256sum`, none missing or extra; the layer did not change during the pull. `BrokenList.db` empty.
- **Against 1.7.0.1** (768 files, 288 packages): 208 packages, none new; 149 files byte-equal, the rest
  changed (base packages `0`–`30` among them). The 80 absent packages (`10001`, `1010010090`…, `1020001004`…)
  are listed in `NewVersionInfo.json`'s `subidFilesizePtr`: downloaded on demand and not yet fetched since the
  clear. A patch built from this snapshot sees only the 208 present packages.

## 2026-10-23 — One Re-download takes a stuck package and the mixed ones together (Round A repeated) — pass

Round A again, with the debug Android patcher built from `48f10fa` (`plan_redownload` in one run): code 73,
SHA-256 `58b6801c…f10f`, signed with the private key and lineage, installed over 1.7.1.3 in place; the
packaged `android_bridge.pyc` equals a fresh compile of the source. Xiaomi M2007J3SG, game 1.1.1 / 774472.
Captures in `D:\scratch\hok-update-cycle-2\<label>`; the patcher's `trace.log` is saved in
`after-redownload` and `after-repatch`.

| Step | Finding | Grade |
|---|---|---|
| `push` | The phone held pristine 1.7.0.2 (equal to `20261023-1.7.0.2`). Pristine 1.6.0.1 (`20261016-101124`) pushed: all 549 package files equal `snapshot.json` | measured |
| `after-patch` | The patcher patched over the stale delta: 11 files in `1`, `10`, `1050016095`, `15`, `19`, `20`, `21`; `BrokenList.db` empty | measured |
| `after-update` | The game updated 1.6.0.1 → 1.7.0.2 (`1.info`) by itself and, unlike Round A, did not show "资源修复失败": its scan at the next start (19:24) counted 0 broken files. `BrokenList.db` still names 50 assets of package `1` (kind 6 records at 19:21:33). `1`, `10`, `15`, `19`, `20`, `21` were merged around the translation: none of their `.db` files equals pristine 1.7.0.2 | measured |
| Start | Refused before any write: "The game's update stopped on translated files: package 1 (50 assets)", with Re-download damaged files | measured |
| Re-download | `plan_redownload` 38 s; deleted `1`, `10`, `21`, all 9 files, in one run (`"redownloaded":9,"packages":3`); Round A's build deleted `1` alone. The game then removed and downloaded the three whole (19:43:04–19:43:33); `1.db` equals pristine 1.7.0.2 | measured |
| `after-finish` | Game opened to the login screen and closed: `needDownloadSize` 0, `BrokenList.db` empty, scan 0 broken files | measured |
| `after-repatch` | Start patched English with no `UPDATE_MIXED` and no clear; asset restore wrote back `15`, `19`, `20` ("which a game update kept partly translated"). Counts: 390 text tables, 398 textures applied, 1 table and 0 textures skipped; a new 14-file pristine delta. 9 files changed in `1`, `10`, `15`, `19`, `20`, `21` | measured |
| In game | The user checked the game reads English after Scan to login, and the login survived the repatch | measured (user) |

**Verdict:** pass. One Re-download takes the stuck package and the mixed packages restore cannot take
(`1`, `10`, `21`), where Round A needed two. The stuck-update refusal also fires when the game itself did not
stop: its broken list named package `1` although its own scan found nothing. Recovery from an update over a
translated layer is now one Re-download, one game start and one Start, with no clear.

## 2026-10-23 — 1.7.0.2: six leftover strings supplied, English and Indonesian

- **Offline builds, pristine 1.7.0.2 + cached APK** (`build_device_patch.py --apk`, `D:\scratch\hok-1.7.0.2\out1-*`),
  before the change: both succeed. Census 99 tables, 187 980 records, **6 unknown** (1.7.0.1: 187 975 records,
  1229 unknown before its supplement). `already_english` 2307 (EN) / 2274 (ID), `text_skipped` and
  `graphics_skipped` empty. Package `1` `added-from-apk` 288 of 289, `append_skipped` only the known encoder
  refusal (`3A70308AAF6F18F8` EN / `0196F0E230EC1C70` ID); `10` 1, `1050016095` 71, `21` 1. Textures 302 + 22
  + 1 + 1, extra-text one asset each in `1` and `10`, package `1` full 88 + relocated 11: every package entry
  and count equals 1.7.0.1's `out5`. No regression.
- **What 1.7.0.2 changed in the catalog tables:** the same 100 catalog tables as 1.7.0.1's layer, none new,
  none missing; 11 distinct Chinese strings added, 58 removed. The 80 on-demand packages absent from the
  snapshot hold no catalog table (every catalog table of the 1.7.0.1 layer is present). Five of the 11 are card
  texts the catalog already translates (`你的召唤单位…+5`, `朋友多多…4张`, `×1.5`, `开战时…传送`, Arthur's
  `回复最大生命值`), in `666DC40230B31A30` / `F628F40CE23D983E`.
- **Leftover census** (each catalog table of the override layer with the staged output laid over it, 388
  tables with the appended ones; CJK inside a `{token}` not counted): **6 distinct strings, 6 rows, 1 table**
  (`DD5B5EDFBB69FEED`, package `1`), the same for both languages, all new in 1.7.0.2: Lineup Recommendation
  hints and errors (`EmbattleClassicLineup_SelectLord`, `EmbattleClassicLineup_Desc`,
  `ERR_USE_LINEUP_RECOMMEND_CARD_INVALID`, `ERR_LINEUP_RECOMMEND_CARD_ITEM_NOT_ENOUGH`,
  `ERR_LINEUP_RECOMMEND_UNLOCK_SLOT_REACHED`, and `点击下方头像添加棋手`). List:
  `.scratch/data-1.7.0.2/leftovers.json`.
- **Change:** the 6 listed in `catalog_supplement.TEXTS`, both languages, worded after the catalog's
  `点击下方头像添加推荐棋手`, `导入阵容`, `阵容推荐卡解锁` and `物品不足`, with 棋手 as *Chessplayer* like the rest
  of the Lineup Recommendation section. `check` passes for both languages; all supplement targets pass
  `adaptive.validate_translation` (0 failures).
- **Offline again** (`out2-*`): `catalog supplement: 2202 strings` (was 2196), `unknown` **6 → 0** in both;
  everything else as above. Only `1/1.db` and `1/1_0.db` differ from `out1`. Census: 0 rows; the 5 token-only
  `{推演战术:…}` texts in 19 tables are the known false positives.
- **Outside the catalog tables, unchanged from 1.7.0.1:** `F79FB1A213A9DA90` is byte-equal to 1.7.0.1's
  (`check_lineup_cycle.py`: 635 text fields read back, 0 Chinese besides the 27 nicknames, both languages);
  the uncatalogued `77A17DCDAE26967F` (Room Settings), `3914DBBFECD1E54D` (`高光表情`) and `63922EF4D4C86526`
  (`幻化`/`夺宝`/`限时`) are byte-equal too and stay Chinese until an extra-text cycle.

**No device verdict yet.**

## 2026-10-23 — Latin line breaks: what `TextRendering.SetFlag` does, read statically

Read from the 1.7.0.2 cached APK (`libunity.so`, `libil2cpp.so`, `global-metadata.dat` v29, packages `1` and
`10`) with capstone. No phone. Record: `docs/features/latin-line-breaks.md`.

- **The rules object.** `TextRendering::SetFlag` and `::LoadLinebreakingRules` (icall table in `libunity.so`)
  call into one object held at `.bss` `0x1D5D148`, built at `0x158DEE0` with vtable `0x1C72578` and its byte at
  `+0x80` zeroed. Slot 7 parses the three TextAssets; slots 8/9/10 are set lookups (leading `+0x08`, following
  `+0x30`, number `+0x58`); slot 11 is `SetFlag(bool)`: `strb w1, [x0, #0x80]`; slot 12 reads it back.
- **Parsing.** Each TextAsset is converted to UTF-16 and every code unit except `\n` and `\r` joins the set
  (spaces included). A null asset returns before clearing, leaving that set as it was. TalkHelper's Lua
  (`B8F9CB837E428E71`) states the same rule.
- **Shipped lists (package `1`, `1_0.db`, LZ4 SerializedFiles).** `Font/NumberCharacters` holds only block
  glyphs (`▁ ▂ ▃ … ▏ ▓ ▔ ▕ ■`), no Latin letters. `Font/LineBreakingLeadingCharacters` holds opening brackets
  and quotes, CJK and ASCII.
- **What the flag changes** (`TextGenerator`, `0x158BE5C`):
  - Flag on: a character in `'/'..'9'` or the number set extends a run, and every other character is a break
    point. On overflow the generator backs over the run to its start and consults the following set
    (slot 9). Latin letters are each a break point, which yields "Coi n".
  - Flag off: the first non-space after a space records the word start. On overflow `0x158A96C` breaks there,
    or at the current character when the line has no word start. This is ordinary word wrap. No rule set is
    consulted on this path.
- **Who sets the flag: no caller found.** `libil2cpp.so` has the icall string for `LoadLinebreakingRules`
  but none for `SetFlag`, so no compiled managed code calls it. No native code calls slot 11, and no Lua
  names it. The object's constructor writes 0.
- **The contradiction.** Flag off should wrap English at spaces, but the Card screen splits words. TalkHelper's
  comments also describe the following-set bug, which only the flag-on path can reach. Either a setter exists
  that this pass missed, or card text is wrapped by something other than this generator. The binary alone
  cannot settle which.
- **Levers re-weighed.**
  - A Lua `LoadLinebreakingRules(nil, nil, TextAsset(...))` cannot work: `UnityEngine.TextAsset` has no
    constructor in this build (stripped).
  - `SetFlag` is `public static` in the metadata, but with no compiled body an xLua call to it may fail.
  - Adding `A–Z a–z` to `Font/NumberCharacters` is harmless when the flag is off (the set is never read) and
    would keep words whole when it is on. It is a new asset kind (a TextAsset in package `1`) and needs a
    device cycle.

**No device verdict yet.**

## 2026-10-23 — Device cycle: the Latin line-break probe (`SetFlag(false)` from Lua) — partial

- **Setup:** Xiaomi M2007J3SG, data `1.7.0.2` revision `0` (`packages/1/1.info`), APK SHA-256 `29b3ee7e…`
  (the cached `installed.apk`, launcher already `Honor of Kings: ACE`). The phone held an English patch from
  21:06 that is not byte-equal to a PC build. Only package `10` was replaced, with `out-probe/10`
  (`tools/research/latin_line_break_probe/`; `10.db` `9cb31d84…`, `10_0.db` `473f8513…`, read back on the phone).
  The other packages were left as they were. Backup of `packages` + `Watchdog` (3.1 GB):
  `D:\scratch\latin-line-breaks\backup-before-probe.tar`. The normal APK was reinstalled.
- **Launch:** loading reached 100% with no repair, and the login screen is English. The probe's
  `script loaded` line appeared at startup. The lobby alone did not call `GetRankTitle`; opening a screen
  showing the rank did. (In xLua here, `os.date` printed `0`.)
- **Probe log** (`tools/research/latin_line_break_probe/evidence/latin_line_break_probe.txt`; font `OSGameFont_Content` 20 from `Txt_Num`,
  one-line width 1157.3, widths 254.6 / 405.1 / 578.7):
  - **As started:** `midword` 3 / 1 / 1 ("Chang'an An|cient", "thi|s levels", "perma|nently").
  - **`SetFlag(true)`:** the same lines, character for character.
  - **`SetFlag(false)`:** `midword` 0 / 0 / 0, breaking at spaces ("Chang'an |Ancient Coins").
  - `CS.UnityEngine.TextRendering` and `SetFlag` both resolve from xLua, and both calls return without error.
- **Verdict:**
  - **The flag is on in the shipped game.** The static entry above ("no caller found") is wrong about the
    state; the setter is somewhere that pass did not read.
  - **Lever 1 works.** One Lua `SetFlag(false)` gives word wrap.
- **Card screen with the flag off** (`tools/research/latin_line_break_probe/evidence/card-screen-flag-off.jpg`, Card > All): all ten visible
  descriptions wrap between words ("Gain 1 Free / refresh.", "Su Lie's Level / permanently +2.").
  No word is split.
- **Not checked in this cycle:**
  - Chinese text that remains, which loses its line-start rules with the flag off.
  - Chat, which TalkHelper tunes for the flag-on generator.
  - Indonesian.
  - Whether a later scene sets the flag on again. The probe ran once, before the Card screen.
- **Later in the same session the flag is on again** (user report, then screenshots
  `tools/research/latin_line_break_probe/evidence/encyclopedia-effect.jpg`, `encyclopedia-hero.jpg`, `card-screen-reopened.jpg`):
  - Encyclopedia > Effect Card breaks mid-word ("+3 lev / els", "effect ite / ms").
  - Encyclopedia > Hero Card breaks the same Su Lie text the Card screen had wrapped whole
    ("Su Lie's Level pe / rmanently +2.").
  - Reopening Card > All breaks it too ("Ancient Coi / n", "Free refres / h").
  - So something turns the flag back on during a session, after the probe's single `SetFlag(false)`.
- **No setter was found.** It is not in the 1.7.0.2 Lua (override layer and APK: only TalkHelper's comments).
  None of the 66 text-rendering icalls writes the flag byte or calls slot 11.
- **Verdict: partial.** `SetFlag(false)` works and is reachable, but a single call does not hold for the
  session. A fix has to re-apply it, or find and answer the setter.

## 2026-10-23 — Device cycle: probe v2, the flag read and reset on every UI create — pass on the Encyclopedia

- **Build:** `build_probe.py --v2` (`tools/research/latin_line_break_probe/`). It adds `probe_v2.lua` to
  `UIPrefabClass` (`3482BF89614B5ABB`, prime-only), which reaches the phone through the append pass
  (package `10` "added from the APK" went from 1 to 2). It runs at the top of `UIPrefabClass:Create`:
  - reads the flag by laying out a sample (a break inside a word means on);
  - calls `SetFlag(false)`;
  - logs class and path.

  Only package `10` was pushed (`10.db` `5b531cd2…`, `10_0.db` `47d3f05d…`), over the same phone and data as
  probe v1. The normal APK was reinstalled.
- **Log** (`tools/research/latin_line_break_probe/evidence/latin_line_break_probe_v2.txt`): 938 creates, 196 found the flag on, no errors, no
  `?`.
  - The first create (`UILockInput`) found it on, then it stayed off through login and the lobby.
  - It comes back on only after specific Encyclopedia (`GameAtlas`) list items are created. The create right
    after each one finds it on: `UIGameAtlasEffectItem` → `UICommonHeroCardLevel` (20),
    `UICommonHeroCardLevel` → `UIGameAtlasHeroItem` (27), `UIGameAtlasHeroItem` → `UICommonHeroCardAvatarItem`
    (24), `UIGameAtlasTalentItem` ↔ `UITalentItemStyle` (32 + 28), `UIGameAtlasEquipItem` ↔
    `UICommonEquipmentItem1` (16 + 10), `UIGameAtlasLordItem` (8).
  - These scripts share no Lua call, so the setter runs while those prefabs are instantiated, from a C# or
    native component. The setter is still unidentified.
- **Screens with v2:** Encyclopedia > Effect Card, Simple Collaboration: "Target 1 Hero to gain +3 / levels,
  and 1 Random Hero / to gain +2 levels.", Related "effect / items, etc." (probe v1: "+3 lev / els", "g / ain",
  "ite / ms"). Support Tactics wraps between words. Hero Card, Mulan: "cards used / this Round", "Front / row"
  (v1: "Front ro / w"). Evidence: `v2-encyclopedia-*.jpg`.
- **A match was not played in this cycle** (user, same day), so in-match text is untested with v2.
- **Verdict:** a reset at every `UIPrefabClass:Create` keeps the Encyclopedia and Card text wrapping between
  words. The match is not yet covered.

## 2026-10-23 — The line-break reset as a `SCRIPT_EDITS` entry, offline

- **Change:** `extra_text.SCRIPT_EDITS[0x3482BF89614B5ABB]` (`UIPrefabClass`). A module-level local is declared
  above `apply_decoration()`. On the first `Create`, it resolves `CS.UnityEngine.TextRendering.SetFlag`
  inside `pcall`, lazily as probe v2 did. Every `Create` then calls it with `false` (again inside `pcall`)
  before `vGetPath()`. There is no logging.
- **Offline checks:**
  - The edit applies once to the APK's 41 029-byte script (→ 41 304), compiles under Lua 5.3, and a second
    pass changes nothing.
  - Run against a mocked engine, it turns the flag off, and `Create` still runs when `TextRendering` is
    missing.
- **Builds** (1.7.0.2 snapshot + cached APK, `D:\scratch\latin-line-breaks\out-fix-catalog` and
  `out-fix-catalog_id`): both exit 0, and package `10` has 2 assets added from the APK (control: 1).
  - Read back, `UIPrefabClass` holds the call once and compiles, and the rank-title edit is intact.
  - Against `out-control`, only `10/10.db`, `10/10_0.db` and the summary's package-`10` append count differ.

**No device verdict for the shipped edit yet.**

## 2026-10-23 — Device cycle: the line-break reset as shipped (`out-fix-catalog`) — pass

- **Setup:** the same M2007J3SG, data `1.7.0.2` revision `0`. Only package `10` from `out-fix-catalog` was pushed
  (`10.db` `0fdd72f2…`, `10_0.db` `09cb7cdc…`, read back on the phone), replacing probe v2. The normal APK was
  reinstalled (`29b3ee7e…`). The game started and logged in.
- **Screens** (user report): Card, Encyclopedia and a match all wrap English between words.
- **Verdict: pass.** The `UIPrefabClass` `SCRIPT_EDITS` entry fixes the mid-word breaks. The verdict is beside
  the entry in `tools/extra_text.py`.
- **Not checked:** re-login and scene changes beyond the match, chat (`TalkHelper` tunes punctuation runs for
  the flag-on generator), Chinese that the catalog leaves untranslated (it loses the line-start rules), and
  Indonesian (`out-fix-catalog_id`, built and read back only).

## 2026-10-23 — Shell providers: the test phone's starting state

- **Phone:** Redmi Note 9 Pro (`ebad528e`, joyeuse, arm64-v8a), PixelAge custom ROM on Android 15 (SDK 35),
  kernel `4.14.357-openela-kinesis-omega-r8.0`. SELinux enforcing.
- **Root:** KernelSU, `ksud 3.3.0-55`. `su` is exposed only to apps granted in its Superuser list; with Shell
  granted, `adb shell su -c id` reports `uid=0 context=u:r:ksu:s0`.
- **Game:** `com.tencent.tmgp.osgame` 1.1.1 (`versionCode 774472`), uid 10246, already re-signed by the
  patcher; data `1.7.0.2` revision `0`. Package files are owned by `u0_a246` and labelled
  `u:object_r:app_data_file:s0:c246,c256,c512,c768` (the label a root write must end with).
- **Patcher:** `dev.halixm.hokacepatcher` 1.7.2.1, with a pristine delta (`files/pristine/delta.bin`). Its last
  run ended in `PatchError`: the update stopped on translated files in package `1` (324 assets).
- **Shizuku:** 13.6.0.r1086 installed, not running. Wi-Fi connected; wireless debugging on.
- **Baseline backup:** `packages` (2.9 GB) and `Watchdog` streamed with `su -c tar` to
  `D:\hokace-work\redmi-ebad528e\baseline-2026-10-23.tar` (3 147 747 328 bytes, 1178 entries). It is the
  rollback for every shell-provider cycle on this phone.
- **Not measurable here:** WeChat/QQ direct login under root, since the game is already re-signed.

## 2026-10-24 — Shell providers ticket 01 on a phone (`c69c251`) — pass

- **Phone:** Redmi Note 9 Pro (`ebad528e`), state as in the 2026-10-23 entry. Debug app and `androidTest` APK built
  from `c69c251` installed over 1.7.2.1; Shizuku 13.6.0 started from adb (`libshizuku.so`, server uid 2000).
- **Probes:** 17 run, 15 pass. Both failures are `WorkerProbeTest`, whose expected normal-APK hash (`b0b08f…`) is
  another phone's; the pre-01 app (`9bcdee0`) fails the same two the same way.
- **Picker, driven by `uiautomator`:** placeholder guides and a refusing Start for Root and Wireless debugging; the
  choice persists in `shared_prefs/shell-provider.xml` across a force-stop; options disabled during a run.
- **Rooted Shizuku:** server restarted with `su -c` (uid 0). ③ shows the refusal string, and no `:device` worker
  process appears after Start.
- **Diagnostic export:** second line `Shell provider: shizuku`.
- **Shizuku end to end:** the first patch refused, as before the ticket: *update stopped on translated files:
  package 1 (324 assets)*. Re-download (9 package files) → game opened and updated to the login screen (v1.7.2) →
  patch `complete` at 01:07:51: 4 files rebuilt from the delta, package 19 written back to pristine, a 14-file pristine
  delta kept, normal APK restored and verified. Game started (no `errorCode:361`, no QtsVFS errors in logcat), the
  session was still logged in, and the lobby reads in English (`D:\hokace-work\redmi-ebad528e\t01\lobby2.png`).
- **Verdict: pass.** Recorded in `.scratch/shell-providers/issues/01-provider-picker.md`.
- **Not checked:** the launcher name, and a Shizuku authorization prompt (Shizuku already allowed HOK ACE).

## 2026-10-24 — Shell providers ticket 02 on a phone (`9aa1b4e`) — pass

- **Phone:** Redmi Note 9 Pro (`ebad528e`), as in the 2026-10-23 entry, on Wi-Fi (`192.168.0.249`). Debug app and
  `androidTest` APK built from `9aa1b4e` installed over the ticket 01 build. Shizuku's server stopped for the test.
  `worker-state.json` (the `WorkerProbeTest` error left at 01:10) removed first.
- **Probes:** `WirelessProviderProbeTest` 3/3; `GuidedHomeProbeTest`, `InterfaceProbeTest`,
  `DiagnosticLogExportProbeTest` 12/12.
- **Pairing:** notification inline reply with Settings' code, paired in 350 ms (`adb: Paired with wireless debugging`).
  Settings lists `hokace-patcher`. The Developer options highlight extra is ignored on this ROM.
- **End to end:** worker over ADB in 112–284 ms, attached as uid 2000. Patch `complete` at 12:05:02: 391 text tables,
  398 textures applied, 1 table skipped; 11 files rebuilt from the delta; normal APK restored and verified; 14-file
  delta kept. Game started without `errorCode:361` or QtsVFS errors, to an English login screen (logged out;
  `t02\game1.png`).
- **Loss:** `adb_wifi_enabled 0` during prepare → `cancelled`, no game files changed. During the write step (12:22:24,
  package 10) → loss logged at once, `recovery_required` at 12:22:46, ③ shows the wireless disconnected line; with it on
  again, *Restore interrupted patch* → `recovered` at 12:28:39, normal APK verified.
- **Refusals:** Wi-Fi off, Wireless debugging off, pairing forgotten in Settings: each refuses with its own line and
  starts no worker; a forgotten pairing clears the paired flag (refused in 400 ms). Re-paired afterwards.
- **Verdict: pass.** Recorded in `.scratch/shell-providers/issues/02-wireless-debugging-provider.md`, with the minor
  findings (port `-1` in the log, `null` loss reasons, the generic line for a loss during prepare).
- **Evidence:** `D:\hokace-work\redmi-ebad528e\t02\` (`trace.log`, `logcat-run.txt`, `game1.png`).

## 2026-10-24 — Shell providers ticket 03 on a phone (`eb1943d`) — fail

- **Phone:** Redmi Note 9 Pro (`ebad528e`), KernelSU (`ksud` 3.3.0). Debug app and `androidTest` APK built from `eb1943d`
  installed over the ticket 02 build; provider set to Root.
- **Grant:** before KernelSU's Superuser was turned on for HOK ACE (uid 10229), the Root start refused with the
  *not available* line. Turned on while the patcher ran: `su` still not found (`error=2`) until the app was restarted;
  KernelSU exposes `su` to a granted uid only in processes started after the grant.
- **Worker:** `su -c id` → `uid=0(root) … context=u:r:ksu:s0`; starter up in 213 ms, binder after 1203 ms, worker
  uid 0; `copyGameApk` and the installed-app check passed; closed with exit 0, no worker left.
- **Patch:** stopped at the snapshot estimate: `cd: /data/user/0/com.tencent.tmgp.osgame: No such file or directory`.
  Entering the patcher's mount namespace as root (`nsenter -t <pid> -m`): `/data/user/0` and `/data/data` hold only
  the patcher and GMS (app data isolation); the game's data is at `/data_mirror/data_ce/null/0/com.tencent.tmgp.osgame`.
  KernelSU `su` lists `-M, --mount-master`. Nothing was written; the journal recovered at once.
- **Verdict: fail.** Recorded in `.scratch/shell-providers/issues/03-root-provider.md`.
- **Evidence:** `D:\hokace-work\redmi-ebad528e\t03\` (`run1-logcat.txt`).

## 2026-10-24 — Shell providers ticket 03 on a phone (`75a7f69`) — pass

- **Phone:** Redmi Note 9 Pro (`ebad528e`), KernelSU, HOK ACE granted Superuser; debug app from `75a7f69` installed
  over `eb1943d`, app restarted; provider Root.
- **Fix under test:** the root worker enters `/data/user/0/<game>` or, when app data isolation hides it, falls back to
  `/data_mirror/data_ce/null/0/<game>`.
- **Patch:** worker uid 0 in 212 ms; snapshot 13:22:21, build 13:24:16, apply 13:29:21–13:29:47, `complete` with 391 text
  tables, 398 textures applied, 1 table skipped; 11 files rebuilt from the delta; 14-file delta kept; no APK installed.
  All 1314 entries under `files/` are `u0_a246` with `app_data_file:s0:c246,c256,c512,c768`; none root-owned.
- **Game:** English login screen, no QtsVFS errors (`run2-login.png`, `run2-game-logcat.txt`). A second patch over the
  translated layer also completed.
- **Loss:** `pkill -9 -f hokacepatcher:worker` at 13:55:07 during the write (after `15/15_0.db`) → `recovery_required`,
  `packages_dirty`; error `null; recovery: null` (dead-object call, no message), so ③ showed the generic line.
  *Restore interrupted patch* → `recovered` at 14:02:12; the game started English (QTS scan `errorCode=0`); 1322
  entries kept the game's owner and label.
- **Verdict: pass.** Recorded in `.scratch/shell-providers/issues/03-root-provider.md`, with the minor findings.
- **Evidence:** `D:\hokace-work\redmi-ebad528e\t03\` (`run2-game-logcat.txt`, `run2-login.png`, `run3-loss-logcat.txt`,
  `run3-recovered-game-logcat.txt`, `run3-recovered-login.png`).

## 2026-10-24 — Shell providers tickets 02 and 03, independent retest (`1f5301a`) — pass

- **Phone:** Redmi Note 9 Pro (`ebad528e`), KernelSU, HOK ACE granted Superuser, Wi-Fi on, paired with Wireless debugging,
  Shizuku not running. Debug app and `androidTest` APK built from `1f5301a` (unit tests pass) installed over `75a7f69`.
  Run by a separate test session; UI driven through `uiautomator`.
- **Fix under test:** a worker that dies mid-call (`DeadObjectException`, no message) is journalled as *Worker
  disconnected*, so ③ reads the provider's lost-connection line.
- **Root:** patch `complete` 14:27:43 (391 text tables, 398 textures applied, 1 table skipped; 11 rebuilt from the delta;
  14-file delta; no APK installed); 1320 entries under `files/` all `u0_a246` with `app_data_file:s0:c246,c256,c512,c768`;
  English login, QTS scan `errorCode=0`. `pkill -9 -f hokacepatcher:worker` at 14:38:15 after `15/15_0.db` → error
  *Worker disconnected; recovery: Worker disconnected*, ③ *Root access stopped…*. *Restore interrupted patch* →
  `recovered` 14:41:07; 1327 entries kept owner and label; English login, `errorCode=0`.
- **Wireless debugging:** worker over ADB in 716 ms, uid 2000; patch `complete` 14:58:20 (same counts), normal APK restored
  and verified; English login, `errorCode=0`. `adb_wifi_enabled 0` at 15:12:22 after `15/15_0.db` → `recovery_required`
  22 s later, error *Worker disconnected; normal APK restore: Worker disconnected before normal APK restoration*, ③
  *Wireless debugging disconnected…*. Back on, *Restore interrupted patch* → `recovered` 15:18:24, normal APK verified;
  English login, `errorCode=0`.
- **Verdict: pass** for both, recorded in `.scratch/shell-providers/issues/02-wireless-debugging-provider.md` and
  `03-root-provider.md`. The connection log still reads `port -1` and `connection lost (null)`.
- **Evidence:** `D:\hokace-work\redmi-ebad528e\retest\` (`root-run*`, `wireless-run*`: traces, logcats, screenshots,
  `stat` listings).

## 2026-10-24 — Shell providers ticket 04 on `ebad528e` (`fd071d1`): cross-provider and screen-off runs — pass

- **Phone:** Redmi Note 9 Pro (`ebad528e`), KernelSU, HOK ACE granted Superuser, paired with Wireless debugging. Debug app
  from `fd071d1` (root results say *The game app was not replaced*; a retained normal APK alone offers no reinstall
  under Root; the wireless log names no port before it finds one). Shizuku 13.6.0 started from adb (`libshizuku.so`,
  uid 2000). UI driven through `uiautomator`.
- **Method:** after each run, the delta header (`HOKACE-PRISTINE-DELTA`, line 2) was pulled and compared per file
  (pristine and staged SHA-256 and length, `body_sha256`, `asset_body_sha256`). The 14 installed package files were
  hashed against its staged SHA-256. The game was then started from adb and its logcat read.
- **Shizuku → Root:** Shizuku `complete` 16:00:09 (11 rebuilt from the Wireless run's delta). Root `complete` 16:10:27
  (391/398, 1 table skipped; 11 rebuilt from the Shizuku delta; no APK installed). Both deltas are identical except for
  `info.made`. Installed files match the delta; 1322 entries `u0_a246` with
  `app_data_file:s0:c246,c256,c512,c768`; English login, QTS scan `errorCode=0`, no QtsVFS errors.
- **Root → Shizuku:** Shizuku `complete` 16:28:12 (11 rebuilt from the Root delta; normal APK restored and verified);
  delta identical except for `made`; files match; English login (`b2-shizuku-game.png`), `errorCode=0`.
- **Root loss after Shizuku:** `pkill -9` of the uid-0 worker at 16:39:12 after `15/15_0.db` → ③ *Root access
  stopped…*; recovery options without *Reinstall saved game app*, retained `recovery/63bec2…` present. *Restore
  interrupted patch* → `recovered` 16:41:30; files match the delta, 1328 entries keep owner and label; English login.
- **Wireless debugging, screen off:** after the patch was confirmed at 16:46:21, `dumpsys battery unplug` and the screen
  turned off. Doze `QUICK_DOZE_DELAY` → `IDLE` by 16:49 (22 of 26 polls `IDLE`); run `complete` 16:59:07, 11 rebuilt,
  delta identical except for `made`, normal APK installed (`63bec2…`), files match. Game start not observed then (phone
  locked); checked later, see the next entry.
- **Verdict: pass.** Recorded in `.scratch/shell-providers/issues/04-device-cycles.md`.
- **Evidence:** `D:\hokace-work\redmi-ebad528e\t04\` (`a1-shizuku-*`, `a2-root-*`, `b2-shizuku-*`, `c1-root-loss-*`,
  `d1-wireless-screenoff-*`, `delta-after-*.json`, `*-packages-sha.txt`, `*-files-stat.txt`, game logcats and
  screenshots).

## 2026-10-24 — Shell providers: a provider lost during prepare, and Wireless debugging switched off at rest (`cfc9890`) — pass

- **Phone:** Redmi Note 9 Pro (`ebad528e`), debug app from `cfc9890` installed over `fd071d1`; translated layer from the
  ticket 04 screen-off run.
- **At rest, switch off:** `adb_wifi_enabled 0` → ③ `NEEDS ACCESS`, *Turn on wireless debugging*; Start refuses with
  *Wireless debugging is off…tap Start again*, no worker. Switch on → ③ back to *Translation added*.
- **Wireless lost in prepare:** switched off at 18:20:29, 2 s after *Checking saved normal and access APKs*; link loss
  `connection lost (EOFException)`; result 18:21:03 `{"status":"cancelled","action":"prepare","error":"Wireless debugging
  disconnected"}`; notice *Wireless debugging disconnected. No game files changed. … then tap Start.* (before the fix:
  *Work stopped… check recovery options below*, `t02\trace.log` 12:09:11).
- **Root lost in prepare:** `pkill -9 -f hokacepatcher:worker` at 18:21:33 during *Copying and verifying the installed
  source APK* → `cancelled`, *Root disconnected*; notice *Root access stopped. No game files changed. … then tap Start.*
- **Ticket 04's missing check:** the game started on the screen-off run's layer (files still match its delta), English
  login, `errorCode=0` (`t04\d1-wireless-screenoff-unlocked-*`).
- **Verdict: pass.** Recorded in `.scratch/shell-providers/issues/02-wireless-debugging-provider.md` and `04-device-cycles.md`.
- **Evidence:** `D:\hokace-work\redmi-ebad528e\t02b\` (`idle-off*`, `prepare-loss*`, `prepare-loss2*`, `root-prepare-loss*`).

## 2026-10-24 — Shell providers: ticket 01's leftovers, `WorkerProbeTest` and the footer (`b167e7b`) — pass

- **Phone:** Redmi Note 9 Pro (`ebad528e`, Android 15), debug app and test APK from `b167e7b`; retained normal APK
  `recovery/63bec2…`.
- **`WorkerProbeTest`:** with the hash taken from the newest retained recovery folder, `OK (2 tests)` in 61 s;
  `worker-state.json` ends `{"status":"verified","action":"verify"}`, so ③ stays *Ready when you are*. Before: both
  failed on the hardcoded `b0b08f…` (`t01/rec.png`, `identity.json: ENOENT`).
- **Footer and the gesture bar:** navigation bar frame y 2341–2400. Scrolled to the end, the footer row ends at 2262; with
  Technical tools open, the page ends at 2262. The earlier captures (`t01/rec.xml`, `tools.xml`, `root1.xml`, bottom
  2400) were mid-scroll: opening recovery scrolls to its top. No code change.
- **Verdict: pass.** Recorded in `.scratch/shell-providers/issues/01-provider-picker.md`.
- **Evidence:** `D:\hokace-work\redmi-ebad528e\` (`t01-footer-before.png`, `t01-footer-tools.png`).

## 2026-10-29 — 1.8.0.1: pristine snapshot, 108 untranslated strings

- **Snapshot:** Xiaomi M2007J3SG, data `1.8.0.1` revision `0` (`packages/1/1.info`), APK still 1.1.1 / 774472
  (SHA-256 `29b3ee7e…`, equal to the cached `installed.apk`). The game downloaded the 1.8.0.1 update itself. A
  streamed `run-as` tar of the layer stopped at 350 MB when USB dropped (the access APK stayed installed until
  the phone was authorized again); the second pull read file by file through the access APK, each file's
  SHA-256 checked against the phone's own and retried on a mismatch, then reinstalled the normal APK and checked
  its hash. Saved as `dist/HOK ACE Patcher Data/pristine/20261029-1.8.0.1`: 618 package files (622 with
  `Watchdog/`), all equal to the phone's, none missing or extra; the layer did not change during the pull.
- **Offline builds, pristine 1.8.0.1 + cached APK** (`build_device_patch.py --apk`, `D:\scratch\hok-1.8.0.1\out1-*`):
  both succeed. Census 100 tables, 187 892 records, 184 195 translated, **409 unknown**; `already_english` 2307
  (EN) / 2274 (ID), equal to 1.7.0.2's, so the layer reads as pristine. `text_skipped` and `graphics_skipped`
  empty; `append_skipped` only the known encoder refusal (`3A70308AAF6F18F8` EN / `0196F0E230EC1C70` ID).
  Package `1` `added-from-apk` 287 of 288, `10` **2** (1.7.0.2: 1), `1050016095` 71, `21` 1.
- **Leftover census** (every catalog table of the override layer, then of the APK's prime layer where the
  override lacks it, read through `translate_table` with the supplement and glossary loaded; a lookup that
  returns nothing, CJK inside a `{token}` not counted): **108 distinct strings, 409 rows**, all package `1`,
  all in the override layer, the same set for English and Indonesian; the rows equal the build's `unknown`.
  The census reads 0 on pristine 1.7.0.2. What they are:
  - the new chessplayer Wufeng (`武凤`): quests `049FDCA512DC8897`, promos `79E3F2A531266997`, intro
    `4E0F1B7C13F264AE`, event rules `1586D98CC6E0B77E`;
  - card and talent rewordings in all 12 card dictionaries (`23C9A9DEBB3BF40C` and siblings,
    `04F21C6735D0D555` and siblings): Sun Shangxiang, Fengyewu (`枫叶舞`), Qiaoxi's `潮汐的交响`, the `三分` banner;
  - 52 in `DD5B5EDFBB69FEED`: diamond vouchers (`钻石抵扣券`), stealth reminders (`隐身`), shared-score invites
    (`有分同享`), market price ranges, the image cache folder, team requeue prompts, ranks with a number
    (`最强王者{0}`);
  - chat quick lines (`6BF1BDFB7C267E09`), 7-day trial cards (`12EBE81B167C5D69`, `1FFFD61DB73C942F`), the News and
    Events tabs (`4C8CDABFC4BE8C4D`), Mi Yue's servant (`8B5FA32BAA3913D9`).
  List with tables: `.scratch/data-1.8.0.1/leftovers.json`. All 108 are now supplied in English and Indonesian by
  `tools/catalog_supplement.py` (2202 -> 2310 entries); offline rebuilds of the same snapshot then left 0 unknown and no
  skipped text table in both languages.

## 2026-10-29 — Wireless debugging: discovery missed this phone's own service; ③ offered no Start after a refusal

Xiaomi M2007J3SG (`f15a72e`, Android 12 API 31), Android patcher 1.7.2.3 (code 82), Wireless debugging provider,
during the update cycle in `D:\d\scratch\hok-update-cycle-3`.

| Finding | Evidence | Grade |
|---|---|---|
| Start refused at Unlock access with *Wireless debugging is off…* although the switch was on (`adb_wifi_enabled` 1) | patcher log 13:41:07, `WirelessWorkerStarter.start` | measured |
| `adbd` served wireless debugging on **41031**: `adb connect 192.168.0.118:41031` from the PC connected; the only TCP listener on the phone besides Shizuku's | `/proc/net/tcp6` `A047` | measured |
| Discovery of `_adb-tls-connect._tcp` found **only the Redmi Note 9 Pro's** service (`adb-ebad528e-3DLiDu`, `Android.local.`, 38621) at 13:40:57, 13:55:42 and 13:56:47; this phone's own (`adb-f15a72e-m6pQX5`, `Android-2.local.`, 41031) only at 13:39:57, the one run that connected. `AdbMdns.find` rejects another device's record, silently, and then had nothing | `NsdService` lines in logcat | measured |
| After the refusal ③ read *Work stopped* with **Open recovery options**, no Start: the branch chose its button from `RecoveryMaterial.read().any`, which earlier installs' records make true, though the refusal's own line says *tap Start again* and comes before the worker starts | screenshot 13:38, `MainActivity` | measured |

**Change (debug code 84, signed with the patcher key and lineage, installed in place):** when discovery names no
live port on this phone, `AdbMdns.scan` finds the ports something listens on in the kernel's ephemeral range (bind
test) and takes the first that answers CNXN with STLS; `find` now traces each record it rejects. A shell provider's
refusal (`WirelessDebugging.REFUSALS`, `RootWorkerStarter.REFUSALS`) leads ③ to Start. Unit test: the scan takes the
STLS port and skips a closed port and a CNXN (`adb tcpip`) port; 86 unit tests pass.

**On the phone:** ③ showed Start under the saved refusal. Start then connected both times by scan (trace 13:55:53 and
13:56:58, *found wireless debugging on port 41031 by scan*), about 11.8 s each (the 10 s discovery wait, then about
1.8 s of scan), and patched English over pristine 1.7.0.2: 391 text tables, 398 textures, 1 table skipped, a pristine
delta of 14 files. **Verdict: pass.**

## 2026-10-29 — Update cycle 1.7.0.2 -> 1.8.0.1 over an English install; Start during a background download — pass

Xiaomi M2007J3SG (`f15a72e`, Android 12), Wireless debugging provider, game 1.1.1 / 774472, normal APK `29b3ee7e…`.
Captures and compares in `D:\d\scratch\hok-update-cycle-3` (`update_cycle.py`).

| Step | Evidence | Grade |
|---|---|---|
| English over pristine 1.7.0.2 (debug 84): 11 files in packages 1, 10, 1050016095, 15, 19, 20, 21; 391 tables, 398 textures, 1 table skipped | `after-patch` | measured |
| The in-game update to 1.8.0.1 failed its merge on 46 assets of packages 1 and 10 (*PatchFileUpdate failed … record to broken*); FixFileJob ran (result 1) yet `BrokenList.db` still named 46; 217 files equal pristine 1.8.0.1; 15, 19, 20 mixed | `after-update`, `compare-patch-update.txt` | measured |
| Start refused before any write: *update stopped on translated files: package 1 (45 assets), 10 (1 assets)*; 0 files changed | `after-refusal` | measured |
| Re-download deleted 3 packages (9 files); the game downloaded them back to the login screen: `1/1.db` equals pristine 1.8.0.1, `BrokenList.db` empty, 26 new History records | `after-finish` | measured |
| Start (debug 85) stopped in `estimate_snapshot_build` with `FileNotFoundError` for `packages/1060101007/1060101007.db`: the game was still downloading new 1.8.0.1 content, and the snapshot held the folder before its index. The worker recovered by itself (normal APK verified); ③ then offered only *Open recovery options*, no Start, because the retained normal APK makes `RecoveryMaterial.any` true for good | trace 15:07:26-15:08:11; folder whole at 15:14 | measured |
| Start (debug 88): *Rebuilt 2 files from the pristine delta*; 6 replaced files carried none of the translation; asset restore wrote the original bytes back into packages 15, 19, 20; applied packages 1, 10, 1050016095, 15, 19, 20, 21. 391 tables, 398 textures, 1 table skipped, 0 textures skipped; a pristine delta of 14 files | trace 15:33:47-15:35:24 | measured |
| After the run: 9 package files rewritten (1, 10, 15, 19, 20, 21), 102 files of 34 packages the game had downloaded meanwhile (`10601*`, `10602*`), `BrokenList.db` empty, `needDownloadSize` 0 | `compare-error-repatch.txt` | measured |

**Changes:** debug 86 refuses a snapshot with a package folder missing its `<package>.db`
(`android_bridge.DOWNLOAD_UNFINISHED`, checked in `estimate_snapshot_build` and with the stuck-update check) and shows
③'s *Finish the game update* card. Debug 88: an `error` with nothing pending (no unfinished session, setup or emergency
restore) gives ③ *Try again* and the matching line; the recovery options stay below. Debug 85 carries the 108
1.8.0.1 strings. **Verdict: pass.** Not checked: the new strings on the game's screens.

## 2026-10-30 — Card Stats lines join the operation and the card name ("BuyBiron")

**Symptom (user screenshot):** a match's Card Stats panel reads "BuyBiron", "UseBiron", "UseLittle Rabbit Assist".
**Source:** package 1 table `DD5B5EDFBB69FEED` (prime-only, catalogued), row `Dps_CardOperate`:
`<color=#ffffff>{0}</color><color=#FFFFFFB2>{1}</color>`, {0} the operation (`CardStaticsOperate_Buy` 购买,
`_Use` 使用), {1} the card name. No Chinese in the row, so no catalog string reaches it.
**Change:** `catalog_updates` adds an exact `english_updates` row (asset, key, that format) whose target has a space
between the two colour spans, for both languages. A five-field row with an empty source is refused as
`invalid_translation`; the four-field row is taken.

| Check | Evidence and verdict |
|---|---|
| Offline table | `translate_table` on the APK's `DD5B5EDFBB69FEED` through `load_catalog`: English and Indonesian translated 13 770 → 13 771, the staged row reads the spaced format, the old one is gone; a second translation is byte-identical. |
| Merge | `apply` adds 23 rows (English: 22 Yao + 1) and 1 (Indonesian), then 0 on a second call. |
| Not changed | Six other rows of the table join placeholders with no Chinese (`SubTitleLimitBuff`, `SubTitleLimitBuff_Skin`, `FlowBottomTitle`, `LordCheerBannerNames`, `OverviewPanel_6`, `EmbattleTip16`); what fills them is not measured, so they are left. |
| Device | Not run. The screenshot's lowercase "auction" header looks like the round label 1.8.1.2 capitalises (not measured on this panel). |

## 2026-11-02 — Latin letters in `Font/NumberCharacters` (lever 2), offline

- **Why:** on 1.8.0.1 wrapped English still splits inside words "sometimes" (user report). The
  `UIPrefabClass` reset only runs at `Create`, so text laid out after something turns the flag on and before
  the next `Create` (pooled rows, labels changed on an open screen, the prefab that turned it on) still wraps
  the flag-on way. Record: `docs/features/latin-line-breaks.md`.
- **The asset:** `Font/NumberCharacters` is `494CB30B4C009479`, package `1`, prime-only in the 1.8.0.1 APK
  (compression 4, 268 bytes): a one-object Unity 2022.3.5f1 SerializedFile, class 49, `m_Script` 99 bytes
  (BOM, 19 block glyphs one per line, `.`). Its siblings are `9C52088BFB999C79` (Leading) and
  `1A0BDD5539B4D8E7` (Following), also prime-only.
- **Change:** a `line_break_rules` module (withdrawn, never committed) adds one line of A–Z, a–z, the
  Latin-1 letters (no `×` `÷`) and `'` `’`: 268 → 452 bytes, object 124 → 308. A second pass returns None; a different hash returns None.
- **Build** (pristine 1.8.0.1 + cached APK, English, `D:\scratch\hok-1.8.0.1\out3-catalog`): exit 0, package
  `1` added from the APK 288 (control `out2-catalog`: 287), the known encoder refusal unchanged. Read back
  through `QtsPackage`, the staged asset is the 452-byte file. Only `1/1.db`, `1/1_0.db` and the two summaries
  differ from the control.

**No device verdict yet.** To check: Card, Encyclopedia, an open screen whose labels change, a match; and
whether the game reads the rules from the override layer at all.

## 2026-11-02 — Device cycle: `Font/NumberCharacters` with Latin letters (lever 2) — fail; probe v3 built

- **Setup:** Xiaomi M2007J3SG (`f15a72e`), data `1.8.0.1` r0 (`1.info` `31a114d0…`, equal to the snapshot's),
  normal APK `29b3ee7e…`. The phone carried the English `out2-catalog` patch: package `1` index equal, and
  every asset of package `1` decodes equal to `out2-catalog`'s (its shard differs only in bytes no asset
  reads). Backup of `packages` + `Watchdog`: `D:\scratch\latin-line-breaks\backup-before-rules.tar`
  (3 289 302 016 bytes, 1172 entries). The test package was the phone's own package `1` with only
  `494CB30B4C009479` appended (`D:\scratch\hok-1.8.0.1\out4-rules\1`, `1.db` `cee3805b…`, `1_0.db` `3e214c6d…`,
  read back on the phone). Watchdog cleared, normal APK reinstalled. `update_cycle.py shell` failed to put
  the normal APK back twice at the start of the cycle; a plain `adb install -r` did.
- **Result** (user, same day): wrapped English **still splits** inside words. No repair (`errorCode:361`
  absent from `normal1.log`); logcat names neither the asset nor the rules.
- **Verdict: fail.** The game either never reads the appended copy (the rules are loaded from somewhere the
  override layer does not reach, or before it mounts) or the number set does not act as the static reading
  says. One cycle cannot tell which.
- **Probe v3, built, not run** (`build_probe.py --v3`, `probe_v3.lua`): once, at the first `UIPrefabClass:Create`
  with `AssetService` and a live `UI.Text`, it reads `Font/NumberCharacters` through
  `AssetService:LoadPrimitiveAsset` (the route `TalkHelper` uses for its sibling), logs whether it holds the
  letters, lays out the probe sentence with the flag on, calls `TextRendering.LoadLinebreakingRules(nil, nil,
  asset)`, lays it out again with the flag on, then leaves the flag off. Compiles under Lua 5.3 (lupa) inside
  the edited script; against a mocked engine it runs once, and with every call throwing it logs and returns.
  Build `D:\scratch\latin-line-breaks\v3\out` (exit 0); its package `10` (`10.db` `e8ab79c6…`, `10_0.db`
  `98d12a39…`) differs from the phone's own package `10` only in `3482BF89614B5ABB` (41 304 → 47 139 bytes,
  the reset kept). To run: push that package `10` over the current phone state (package `1` with the letters),
  launch, open any screen, pull `files/latin_line_break_probe_v3.txt`.

## 2026-11-02 — Device cycle: probe v3 — the game serves the APK's `Font/NumberCharacters`

- **Setup:** the same phone and data, over the lever-2 state above (package `1` with `494CB30B4C009479`
  appended). Pushed `D:\scratch\latin-line-breaks\v3\out\10` (`10.db` `e8ab79c6…`, `10_0.db` `98d12a39…`, read
  back on the phone with package `1` unchanged). Watchdog cleared, normal APK reinstalled (`29b3ee7e…`). The
  game was closed (launcher in front) before the access APK went on.
- **Log** (`files/latin_line_break_probe_v3.txt`, first `Create` at clock 35.6 s, in the lobby):
  - `SetFlag` and `LoadLinebreakingRules` both resolve from xLua.
  - `AssetService:LoadPrimitiveAsset("Font/NumberCharacters")` returns **96 characters with no `A`, `z` or
    apostrophe**: the APK's 99-byte script less its BOM, not the appended copy.
  - Flag on: midword 2 / 0 / 2 ("Chang | 'an", "a | re", "pla | yed", "permanentl | y"). After
    `LoadLinebreakingRules(nil, nil, served asset)` the same lines, character for character (the served
    asset has no letters). Flag off: midword 0 at every width.
  - No repair (`errorCode:361` absent).
- **Scan:** every built-in package of the APK, assets up to 4 KB: the three rule TextAssets exist only in
  package `1` (`494CB30B4C009479`, `9C52088BFB999C79`, `1A0BDD5539B4D8E7`). Seven packages did not read
  (`21`, `1010000000`, `1010010320`, `1020000000`, `1020002501`, `1020003401`, `1020003501`, `1020003801`) and
  are unscanned. Not in the APK's loose Unity files either.
- **Verdict:** lever 2 as an appended override asset **does not reach the game**: the copy `AssetService`
  hands out is the APK's, although the appended record is on the phone and appended tables and scripts in
  packages `1` and `10` are read. Most likely the rule assets are loaded at startup, before the override
  layer is read, and kept resident; not proven. The probe also confirms the symptom: flag on breaks inside
  words, flag off does not.


## 2026-11-02 — Device cycle: probe v4 — reset the line-break flag every frame (lever 3)

- **Setup:** the same phone and data, over the probe-v3 state (package `1` still with the unused letters
  asset). Pushed `D:\scratch\latin-line-breaks\v4\out\10`, whose package `10` differs from the phone's own
  only in `3482BF89614B5ABB` (41 029 → 48 492 bytes, the shipped `Create` reset kept). Watchdog cleared,
  normal APK reinstalled (`29b3ee7e…`); the game was closed (launcher in front) before the access APK went on.
- **Log** (`latin_line_break_probe_v4.txt` in the external files dir, 180 lines, about 140 000 frames over
  lobby, Card, Encyclopedia, lists and a match):
  - `CoroutineService:AddLateUpdate` registers at frame 460; the runner was never replaced in the session.
  - `CS.UnityEngine.Canvas.preWillRenderCanvases` is **nil from xLua** (not in the generated wrappers), so
    that hook is out; every check ran in LateUpdate, before the reset.
  - The flag was **on at the LateUpdate check in 100 of about 139 400 checked frames**, in bursts of 1–16
    within a few hundred frames (for example 10257/10258/10268/10303, 46046–46448), with long runs of none.
    So something turns it on mid-frame, often repeatedly, and the old `Create`-only reset left it on until
    the next `Create`.
- **Verdict (log only):** the per-frame reset catches each turn-on within the frame. Unity rebuilds canvases
  after LateUpdate, so text laid out that frame sees the flag off, unless the turn-on comes later in the same
  LateUpdate than this handler. Whether words still split on screen is the user's report, recorded below.
- **User report:** no word split on screen in the session. **Verdict: pass.** Shipped as the LateUpdate
  handler in `extra_text.SCRIPT_EDITS[0x3482BF89614B5ABB]` beside the `Create` reset, without the logging
  (offline: 41 029 → 41 658 bytes, compiles, mock passes; the shipped build has not run on a phone).


## 2026-11-02 — The match-end "Exit now" button, offline

- **Symptom (user, 1.8.0.1):** the 3rd-place ranking toast's button reads `现在退出` in English.
- **Data** (`pristine/20261029-1.8.0.1` + `installed.apk`, every asset of both layers searched for the
  UTF-8 and UTF-16 bytes):
  - package `1`, `DD5B5EDFBB69FEED` (catalogued, both layers): row `PVPSettleNowQuitBtnTxt` = `现在退出`.
    The shipped catalog translates it (`translate_table`: 14 179 of 14 973 rows, this row "Exit now"). No Lua
    in package `10` reads that key; `F9F96D4591099EF7` maps it only to a sound.
  - package `19`, five prefabs carry the text as their own default (`74572CDF38E25C2D`, `7B2D17B2B4573660`,
    `ACD2F400B87B1552`; `8FA4B44623772B14` and `EFEFA2527D45FD00` as `现在退出 10秒`). Prefabs are not
    rewritten (`prime-rebuild.md`, `[S3]`).
  - package `10`, prime-only: the toasts `UIPvpSettlementRankingToastTopShowClass` (`08C73100FB914BF2`,
    shows the button at rank 3) and `UIPvpSettlementRankingToastOtherShowClass` (`2D8E478FEE87C03D`). Their
    AutoBind (`C64992B1AEE17D03` for the first) binds the watch button's text (`watchBtnStr`) and nothing for
    the exit button, so the prefab default is what draws.
- **Change:** `extra_text.SCRIPT_EDITS` entries for both toasts: at the top of `RefreshBtnText`, inside a
  `pcall`, the first `Timi.TimiText` under `widgetCommonBtn_Style3_Big` (inactive included) gets
  `Localize.GetString("PVPSettleNowQuitBtnTxt")`. The lookup idiom is the game's own (`86DC648C3D66DC7E`).
  `rewrite_script` applies each once (2 867 → 3 133 and 4 412 → 4 678 bytes).
- **Not yet run on a phone.** Untouched: the OSH mode's exit button (`9B634A19372BEBAB`, same unbound
  button) and the two `现在退出 10秒` prefabs, whose screen is not identified.

## 2026-11-05 — 1.9.0.1 pristine snapshot and 213 missing strings

- **Snapshot:** `D:/scratch/hok-1.0.9.1`, despite its folder spelling, reports `1.9.0.1` revision `0`.
  The update reported `needDownloadSize == 0`; every numeric package folder had its index. The pull
  began over wireless debugging and resumed over USB: 784 files, 3,135,635,739 bytes, all SHA-256
  equal to the phone before and after the copy. Normal APK restored and verified as
  `29b3ee7e5a0d21de7d1282d704416402d341b651da95af2eeb5b274c818defdc`.
- **Before:** `census_catalog.py`, both languages, pristine override + unchanged APK: 101 override
  tables and 397 prime-only tables, 351,420 rows. 213 distinct missing Chinese sources / 640 rows;
  all in package `1`, same sources in English and Indonesian. `4B15FC0D7596513F` is refused as an
  ambiguous localization table, separately from those 498. Sources retained in
  `.scratch/data-1.9.0.1/leftovers.json`.
- **Change:** 213 English/Indonesian pairs in `catalog_supplement.TEXTS`: blind boxes, Faction
  Highlights, Double Energy Storage missions, card and skill rewordings. Supplement log 2310 → 2523.
  All supplement entries pass `adaptive.validate_translation` and the markup check; each new pair
  preserves numeric bracket expressions. Upstream catalogs are unchanged.
- **Initial build checks (superseded):** both builds succeeded, but the reused-output counts and
  zero-Chinese read-back conclusion were incorrect. The fresh-build and actual-byte checks in the
  following entry replace them. The original local reports are retained for comparison.
- **Release scope:** checks use the committed `extra_text.py`, excluding earlier local match-end
  button edits from this release. No phone game data was written; watched-screen acceptance for
  1.9.0.1 remains pending. UI-string and staging-contract checks pass. Patch version `1.9.1.1`.

## 2026-11-05 — 1.9.1.2: two lineup descriptions and corrected read-back

- **Additional strings:** the allowed Official recommendation bin `F79FB1A213A9DA90` contains
  `开局拥有额外能量，秘技能复制其他棋手的秘技。` and `阵容构筑简单，合成就能一直升级`, once each.
  They now have English and Indonesian supplement entries. This makes 215 new sources in total:
  213 catalog-table strings plus these two descriptions; supplement log 2523 → 2525.
- **Lineup verification:** the override has 643 Chinese fields / 462 distinct sources. The only
  retained Chinese after rewriting is 27 creators' nicknames in 53 fields. `check_lineup_cycle.check_bin`
  passes for this allowed bin in both layers and both languages: override 58 codes, 645 text fields
  reading back as their targets, 6959 other fields unchanged; prime 28 codes, 264 text fields,
  3145 other fields unchanged. Seals verify, indexes and field order are kept, no other Chinese
  remains, and a second rewrite changes nothing. Evidence: `.scratch/data-1.9.0.1/lineup-followup.json`.
- **Census correction:** the first overlay check translated the bytes again before counting Chinese.
  It measured resolvable translations rather than what the game would actually read, so its zero-Chinese
  claim was wrong. `census_catalog.py --overlay` now reads the effective bytes directly and checks the
  allowed lineup bin too. Actual read-back leaves one Chinese row per language: English
  `“兴之所至，心之所安。”` (`3A70308AAF6F18F8`, `#8CDB6BD5FFC4F383#`); Indonesian
  `通关{0}回合后返还` (`0196F0E230EC1C70`, `#77F586615325EAA7#`). Both already have catalog
  translations; their prime-only payloads cannot be re-encoded. No encoder or package rule was changed.
- **Fresh builds:** reused output directories also suppressed append counts and could retain an earlier
  language's prime-only assets. Each final build therefore starts with an empty generated output folder.
  Both succeed: 391 text tables and 398 textures applied; `unknown` 0; `text_skipped` and `graphics_skipped`
  empty; one encoder refusal in `append_skipped`. Final actual-byte censuses read 387 override + 111
  prime-only catalog tables, find only the one encoder-refused row, and no non-nickname Chinese in the
  allowed lineup bin. These replace the earlier reused-output counts.
- **Evidence:** `census-final-en.json`, `census-final-id.json`, `verified-final-en-summary.json` and
  `verified-final-id-summary.json` under `D:/scratch/hok-1.0.9.1`. Final `out-en` holds Indonesian.
  All supplement targets pass markup/runtime validation. UI-string, staging-contract and reference
  checks pass. No phone game data was written. Screen acceptance remains pending. Version `1.9.1.2`.

## 2026-11-06 — Update 1.9.0.2 → 1.9.1.3 over an English install: placeholders, and no Re-download offered

- **Screen:** the game offers `检查到有资源损坏，是否下载修复？`, then reads `/未翻译UI/<key>` (`RankLevel8`,
  `GameCenterTip15`, hash keys) across the lobby. Phone capture on the Xiaomi M2007J3SG: `1/1.info` `1.9.1.3`.
- **Damage:** at 09:02 `MergeDiffToPackageJob` for `1_1_9_0_2_to_1_9_1_3_diff` ended `errorCode=124`, with
  `PatchModifiedBlocks different src size` per asset (`482008, 521229`: the translated size against the size the diff
  expects) and `PatchFileUpdate failed … record to broken`. `BrokenList.db` named package `1` only: 332 assets at 09:43,
  327 after the game's own repair. Package `1` then mounts `state:64`, and reads fail with `QtsfFile.cpp` `errorCode:20`.
  The game's fix job does not converge (`FixFileJob` `errorCode=361`, 9 files left at each launch). Unlike 2026-10-22, the
  game opens instead of stopping on `资源修复失败`.
- **Why nothing was deleted:** the 09:31 patcher run (1.9.1.2) refused correctly with `UPDATE_STUCK: package 1
  (332 assets)`, writing nothing. Recovery's normal restore at 09:40 then failed with `INSTALL_FAILED_USER_RESTRICTED`;
  the emergency restore verified the normal APK at 09:43, but the journal stayed `RECOVERY_REQUIRED`. `StopCard` reads
  `UPDATE_STUCK` only under status `error`, so the screen said the phone blocked installation and offered no Re-download.
- **Change:** `PatchCoordinator.closeIfNothingToRecover` closes such a run once the normal APK is verified and no game
  file is mid-change or written. Compiled and unit-tested; not yet run on a phone.
- **Then automatic:** at the user's request, a patch run whose build refuses with `UPDATE_STUCK` or `UPDATE_MIXED` now
  deletes those packages in the same run, with no second approval and no second snapshot.
- **Offline check of that path:** on the captured layer, with a staged hash standing in for the private delta,
  `build_snapshot` refused `UPDATE_STUCK` (package `1`, 327 assets), `clear_build` cleared it, and `plan_redownload`
  named `1/1.db`, `1/1.info`, `1/1_0.db`. No phone run yet.
- **Catalog census of the captured layer (partial):** 378 override and 111 prime-only tables read. One distinct string
  (11 rows, none in a broken asset) has no entry in either language: the `{DaQiao_TideTimes:3}` variant of a
  line the supplement holds at `:3` without its last clause and at `:4` with it. 326 of the 327 broken assets are
  catalogued, and they did not take the update, so their new text is unmeasured; 9 of them do not read as a table at all.
- **Not measured:** the patcher's private delta (release build), and the census over a clean package `1`.

## 2026-11-11 — Symphony of Tides (`潮汐的交响`) description after its nerf

- **Symptom (user):** in the Card Changes notice (`UICardUpdatePop`, ACE Tournament tab) Qiao Xi's Secret
  Technique card shows its name and description in Chinese, the description shrunk to one unreadable line. The
  Encyclopedia's Chessplayer tab shows the description as `场上随机英雄等级+5，触发2次，若对象为<b>温柔呼唤</b>的英雄则额外等级+3，每次使用后，触发次数+2（优先随机温柔呼唤的英雄）。`
  (screenshot): 2 triggers and an extra +3, where 1.9.0.1 had 4 and +5.
- **Where it reads** (`hok-1.0.9.1` + `installed.apk`, every asset's effective bytes searched): card `92210`'s
  config in `A8BDAC34F65B9406` (package `1`, uncatalogued) names `#BCDE583674AE0861#` and `#BCDE0ECA9D08EDEC#`,
  rows of `04F21C6735D0D555` only. On 1.9.0.1 all 25 tables holding the name or description stage English. The
  notice's title (`卡牌更新公告`) and its `削弱` headers are in no game data; they come from the server's news feed.
- **Cause:** the nerf rewrote the line, so no catalog or supplement entry matches it. The `{DaQiao_TideTimes:3}` form
  the 2026-11-06 census measured on 1.9.1.3 was also still unsupplied.
- **Change:** `catalog_supplement.TEXTS` gains that measured form, plus the nerfed line in the three shapes its earlier
  rows used (plain count with and without the final `。`, and `{DaQiao_TideTimes:2}`). All seven forms of the line
  resolve in English and Indonesian and pass `validate_translation`. The nerfed forms come from a screenshot, not a
  data capture. **Not measured:** the nerfed data itself, and a phone run.

## 2026-11-11 — Symphony of Tides' title is a baked sprite

- **Symptom (user):** with its description now English, Qiao Xi's Secret Technique card still shows `潮汐的交响`
  as its title, gold on the card face. No text table holds it there: the card face is the package-`19` prefab
  `UICardLordSkill_Secret_Daqiao92210` (`0DC65BAEC80F297C`), whose `Title` Image draws sprite `Image_608660137`.
- **Atlas.** The sprite belongs to `UIResources/CardComponent/LordSkillCard/Atlas/LordSkillCardAtlas`. Its 38
  Sprite objects plus the Texture2D header (`LordSkillCardAtlas`, 1024x1024, format 48 = ASTC 4x4, 1 048 576 B,
  stream `assets/3a/3a215b08d2c6e31459c709fec16b4042.resS`) are `F86A7241DD039F73`; the SpriteAtlas is
  `EFF7C954C6C31786`. Pixels: **`0B4DA7A85D27E87A`**, package `19`, override layer only (package `19` is not in
  this APK's prime layer). Found by decoding every 1 MiB asset of every override package. Ranked by alpha
  outside the sprite boxes alone, the best was 23 %, and the known Career atlas also scores 23 % by that
  measure, so that score cannot find an atlas. Requiring art in all 38 boxes *and* little alpha outside them
  ranks `0B4DA7A85D27E87A` alone: 0.15 % outside, next 14 %. The decoded texture is bottom-up; the title box is
  top-down (778,48)-(978,96), 200x48.
- **What the atlas holds:** about 33 Secret Technique titles (`永恒时之回环`, `超级扭蛋机`, `神奇小鹿·重装` …), the
  `棋手·秘技` strip beside `SIGNATURE SKILL` / `HONOR OF KINGS: ACE`, the `灵感爆发` calligraphy art and two
  chessplayer portraits. The catalog has no edit for it.
- **Style:** the title is a black heavy sans with a semi-transparent grey edge (pixels at alpha ≥ 240 are black;
  the edge is grey near 100 at alpha 150-200, about 2 px); ink rows 5-42 of 48. Greyscale throughout, so the
  card's material supplies the gold.
- **Change:** `mobile_graphics.LABEL_ATLASES` + `label_atlas` (an atlas carried by `ATLAS_LABELS` alone, drawn at
  the device's sprite rects, refused whole if a label's sprite is missing or resized), the sprite table in
  `REGION_SPRITE_ASSETS`, and the render `SYMPHONY OF TIDES` (Barlow Condensed ExtraBold 25 pt, 188 px wide, one
  line, black with a 2 px grey edge at alpha 170) from `atlas_sprites.py labels --out`. `port_atlas` now shares
  the label drawing and the block re-encode with it.
- **Measured offline:** the three catalog atlases port byte-identical before and after the refactor;
  `check_graphics.py` `[11]` passes (label mean 0.76 after ASTC, nothing outside its blocks changes, re-run
  idempotent, refusals hold); on the dump's own atlas 459 blocks change and the neighbouring titles do not; a full
  English `build_device_patch` run stages 23 textures in package `19` (22 before) and reports
  `count_translated` (393, 399), with `graphics_skipped` empty.
- **Not measured:** the card on a phone, and whether a 25 pt Latin line reads at the card's on-screen size.

## 2026-11-11 — all 32 Secret Technique titles

- **Request (user):** after SYMPHONY OF TIDES, draw the atlas's other card titles in the same style (one
  line, caps, Barlow Condensed ExtraBold, kept over four other styles the user compared). Then: Indonesian
  uses the English titles too.
- **Titles.** `0B4DA7A85D27E87A` holds 32 title sprites (rects recorded then in a fixture
  since replaced by the pristine Sprite table fixture `F86A7241DD039F73.bin`; 38 sprites in all). Each wording is the English
  catalog's name for the card, in caps (`ATLAS_LABELS`, Chinese beside each). The Indonesian catalog names
  five differently (e.g. `为我所用` *Pakai untuk diri sendiri*); those stay English, as the Career labels do.
- **Style measured off the Chinese art:** most titles are black with the grey edge; six (the five `神奇小鹿`
  cards and `心之引力`) are bevelled, with a warmer edge and a gold top highlight. Renders: edge
  (110,101,74,190) and a 2 px gold (183,158,88) top highlight for those six; 1.5 px read too faint beside the
  originals.
- **Layout:** one line up to 30 pt; under 18 pt, two lines when they set larger (split after a colon or at
  the most balanced break): MOMENTUM CONTROL, MYRIAD MIRRORS, PUFFERFISH BACKPACK, MOMENT OF APOTHEOSIS.
  Smallest one-liners: WEAPON MODIFICATION 18 pt, JING HONG DIAO 19 pt. The first two-line renders touched
  the box edge (`labels --check` failed the transparent ring on three), so every render now keeps 2 px
  (`TITLE_CLEAR`) clear top and bottom.
- **Idempotence on real bytes.** On the dump's atlas a second `label_atlas` pass changed one block (raw block
  41783, top-down (220,368), in `Image_15320793`, half inside the box): mean 8.0 after the first encode,
  0.0 after the second, because the half outside the box is then the encoder's own output. A third pass
  changed nothing. Keeping the device block when a fresh encode is no closer, or also encoding the block
  alone, did not settle it (the second pass's target differs). `label_atlas` now redraws until nothing
  changes (`LABEL_PASSES` = 4); `port_atlas` and the shared `_reencode` are unchanged, so the three catalog
  atlases' bytes do not move. The synthetic `[11]` fixture had not caught it.
- **Measured offline:** `labels --check` 34 ok; `check_graphics.py` passes offline and with `--game` (`[11]`:
  32 labels, worst 2.04, Indonesian equal to English, re-run unchanged; `[8]` unchanged: 318 ported, 3 by
  sprite); on the dump's atlas 14 943 blocks change, none outside the title boxes, the six other sprites
  untouched, 3.4 s; full `build_device_patch` runs in English and Indonesian: package `19` 23 textures,
  `graphics_skipped` empty, `count_translated` (393, 399), each staged atlas equal to `label_atlas`'s output
  and unchanged by a redraw. `validate_assets.py --delivered` passes for the Career labels.
- **Not measured:** the cards on a phone, and how the 18-19 pt lines read at the card's on-screen size.

## 2026-11-11 — device cycle: Secret Technique titles

- **Phone:** Xiaomi M2007J3SG (`f15a72e`), Android 12. Game data `1.9.2.4` (`packages/1/1.info`), newer than
  the `1.9.0.1` dump, and already translated by an earlier run today (layer written 11:41), so the dump's
  staged packages could not be pushed. Normal APK on the phone = the cached `installed.apk` (2 026 564 305 B);
  its launcher label needs no rewrite.
- **Staged:** the phone's own package `19`, pulled with the access APK (backup of `packages/19` and
  `Watchdog`: `D:\scratch\hok-1.9.2.4\backup-19-watchdog.tar`), through `port_graphics` with the catalog's
  graphics emptied, so only `0B4DA7A85D27E87A` was written (`1 textures translated`, none skipped). The
  phone's sprite table took all 32 labels. Read-back: the staged atlas equals `label_atlas`'s output; no
  other asset of the package changed. Pushed by `push_translation`'s sequence; SHA-1 on the phone equals
  the staged files; `Watchdog` cleared; normal APK reinstalled (`run-as` refused again).
- **Launch:** `ScanJob done system=builtin ... errorCode=0`; the game resumed logged in.
- **Seen (Chessplayer → Skill → Secret Skill):** Qiao Xi SYMPHONY OF TIDES; Yaria MAGIC DEER: HEAVY ARMOR,
  TWIN, RESONANCE, DEVOTION (bevelled, gold highlight visible); Jing MYRIAD MIRRORS (two lines, small in its
  narrow box). Each in the card's gold, in the Chinese title's place, nothing clipped. **Pass** for those six.
- **Also seen:** the small description on Qiao Xi's card face still reads Chinese: a text table, from the
  layer already on the phone, not this atlas.
- **Not seen:** the other 26 titles; the 18-19 pt lines. The Android patcher's delta does not know this
  package-`19` write: roll back from the backup before that patcher next runs.

## 2026-11-11 — Secret Technique titles: fill the box, rename eleven cards

- **Why:** on the phone the English titles read smaller than the Chinese. The first layout capped a line
  at 30 pt and kept the full width as margin.
- **Options shown** (sheet of all 32 at 1.0x / 1.3x / 1.6x sideways squeeze): the user took **1.3x**
  (`TITLE_MAX_STRETCH`). Now: ink fills the box height less 2 px top and bottom (`TITLE_CLEAR`), width
  less 4 px (`TITLE_MARGIN`), no point cap; two lines only when they set larger. Three titles split:
  HARNESS / MOMENTUM, MYRIAD / MIRRORS, MOMENT OF / SANCTIFICATION. 29 squeeze between 1.17x and 1.3x.
- **Renamed** (user's wording): Many Friends → Friends Galore, Use for My Own → Make It My Way, Little
  Rabbit Gift → Bunny's Blessing, Dreamlike → Dream Illusion, Build Upgrade → Construct Upgrade, Momentum
  Control → Harness Momentum, Moment of Apotheosis → Moment of Sanctification, Supreme Decisions →
  Ultimate Decree, Supernatural Detector Overhaul → Paranormal Detection Mod, Magic Deer → Magical
  Deerie, Little Rabbit Assist → Bunny's Aid. Atlas titles in `ATLAS_LABELS`; card text through
  `terminology.CARD_NAMES`, English only.
- **Text:** on the English catalog 110 unique strings and 108 update rows change; 0 fail
  `validate_translation`; a second pass changes nothing; `INDONESIAN_TERMS` holds none of them.
- **Checks:** `labels --check` 34 ok; `check_graphics.py --skip-slow` all pass (`[11]` worst mean 2.35);
  `check_ui_strings.py` OK. Offline English build over the 1.9.0.1 dump with its APK: exit 0, package
  `19` 23 textures, nothing skipped, `count_translated` (393, 399).
- **Box size:** a render must equal the device sprite's size or `label_atlas` refuses the atlas (skip,
  no error). The on-screen size is the prefab's `Title` RectTransform, so filling the box is the only
  way to a larger title.
- **Phone** (`f15a72e`, data 1.9.2.4): the new atlas staged from the backup's original package `19`,
  read back equal to `label_atlas`, pushed (SHA-1 matches), normal APK reinstalled; lobby reached with
  scan `errorCode=0`. The cards were **not seen**: `input tap/swipe` now fails with "Injecting to another
  application requires INJECT_EVENTS permission" (Xiaomi's USB debugging (Security settings) toggle).
  Text renames need a patcher run to reach the phone. Roll package `19` back from
  `D:\scratch\hok-1.9.2.4\backup-19-watchdog.tar` before the Android patcher next runs.

## 2026-11-11 — Secret Technique titles: one size for all

- **Why:** filling each box set short titles far larger than long ones (TIME LOOP and FATE GIFT 50 pt,
  HARNESS MOMENTUM 22 pt). Preview of fill vs one size shown; the user took **one size**.
- **Now:** `TITLE_POINTS = 22`, the largest size every title reaches (`largest_shared_points`). One line
  where it fits at 22 pt, else two; the same three titles split. Squeeze up to 1.3x kept.
- **Also:** 朋友多多 is **Friends Galore** (the user's correction of Friend Galore), in the title and in
  `CARD_NAMES`.
- **Checks:** `labels --check` 34 ok; `check_graphics.py --skip-slow` all pass (`[11]` worst mean 1.83).

## 2026-11-11 — larger uniform title preview

Preview only: all 32 titles render at 32 pt when both sprite dimensions are multiplied by 1.5. Script and comparison: .scratch/title-size/preview_larger.py and larger-comparison.png. Resampling those drafts into the original display boxes leaves the apparent text size nearly unchanged; the larger display boxes are an illustration, not a phone measurement. No shipped label, sprite table, prefab or phone data changed. A real larger display requires investigating the prefab layout and atlas allocation; this experiment does not establish that such changes work in the game.

## 2026-11-11 — phone experiment: enlarge Qiao title through RectTransform

On Xiaomi f15a72e, backed up the current package 19 and Watchdog to files/title-test-backup.tar inside the game sandbox. Starting from the matching 22 pt package (shard SHA1 165d84e242a1c60032664a0080debdc5d1f324c9), changed only localScale.x/y from 1 to 1.5 in RectTransform path ID -1317143860891741464 of prefab 0DC65BAEC80F297C. Raw file length unchanged; staged readback matched. Test shard SHA1 c51ddb12b35faf690515b8df1dabab4cfca51b47 matched on phone. Normal APK restored before launch; QtsVFS ScanJob errorCode=0. Opened Qiao Xi Secret Skill preview and Encyclopedia: title rendered without clipping, but was not visibly larger (consistent with runtime resetting scale or another render path; cause not established). Screenshot .scratch/title-size/phone-qiao-full.png. Verdict: launch passes, enlargement unsuccessful; do not ship this prefab edit. Restoring pre-test package before ending the cycle.

Rollback completed: package 19 restored from the phone backup; shard SHA1 again 165d84e242a1c60032664a0080debdc5d1f324c9. Normal APK installation succeeded, run-as refused as non-debuggable, and game relaunched. The experimental prefab edit is no longer on the phone. The earlier manual 22 pt atlas remains, so the existing pristine-delta caveat still applies before the Android patcher next runs.

## 2026-11-11 — Secret Technique card prefabs: where the title box is set

- **Read** from the phone's package `19` (data 1.9.2.4) with `unity_text.SerializedFile`: 35 card prefabs
  `UICardLordSkill_Secret_<hero><id>`, plus `UICardLordSkill_Secret` and `UICardLordSkill_SecretShell`.
  Each card root is 420x588 (BG 428x596, art `ImgMG` 380x356 at y 116, `BottomDec` 396x32 at y -266).
- **`Title`**: a RectTransform centred on the card at y -45 (x 0, or -1 on two cards), scale 1. Its
  size equals its sprite's size on every card checked: 84-312 wide, 44 high (48 on Qiao Xi and Zhuangzhou).
  The art circle's bottom edge is about y -62, so the box already sits on it.
- **The Image is Tencent's own component, not uGUI's sprite field.** It holds the sprite by name as
  text (`UIResources/CardComponent/LordSkillCard` + `Image_608660137`), and native code loads it while
  the game runs. No Lua in packages `1`, `2`, `3`, `10` names these prefabs. Whether that loader sizes the
  box to the sprite is not established.
- **Every card prefab carries an Animation component** (class 111, clip in another file). It is a
  candidate for why the `localScale` 1.5 test above showed no change; not established.
- **Untested:** a `sizeDelta` edit (e.g. Qiao Xi's 200x48 → 300x72, sprite unchanged). It would show
  whether the box can grow at all: larger means the prefab route works; unchanged means the loader or the
  animation overrides the layout, or the screen does not use this prefab.

## 2026-11-11 — phone experiment: grow Qiao Xi's title box through `sizeDelta`

- **Change:** on the 22 pt package `19` (shard SHA-1 `165d84e2…`), only Qiao Xi's prefab
  `0DC65BAEC80F297C`: `Title` RectTransform (path ID -1317143860891741464) `sizeDelta` 200x48 → 300x72.
  Sprite and atlas unchanged. Written with `device_extensions.write_assets`; read back equal; no other
  asset changed. Test shard SHA-1 `af9f2db8…` matched on the phone.
- **Launch:** normal APK reinstalled; QtsVFS `ScanJob done ... errorCode=0`; the game reached the
  Encyclopedia.
- **Seen:** Qiao Xi's card in the Encyclopedia preview draws SYMPHONY OF TIDES **1.5x larger** in both
  directions, in the same place, nothing clipped; the edge is softer, as the 200x48 sprite is stretched.
  Before/after: `.scratch/title-size/phone-sizedelta-compare.png`.
- **Verdict:** the box can grow, through `sizeDelta`. The game does not reset it to the sprite's size, so
  the earlier `localScale` result was not the loader. To ship it: each card prefab's `Title` box enlarged
  (35 prefabs, a new asset kind), and the sprites redrawn at the new size so they stay sharp, which needs
  the atlas re-packed or a larger atlas. Not on the shipping path yet.
- **Restore:** reinstalling the access APK was refused on the phone (`INSTALL_FAILED_USER_RESTRICTED`),
  so the test package is still on the phone at the time of writing.

## 2026-11-11 — Secret Technique titles: shaded edge

- **Why:** the user saw that the Chinese titles' edge is dark above each stroke and bright gold below.
- **Measured** on the phone's pristine atlas (`D:\scratch\hok-1.9.2.4\phone\packages\19`), average colour
  by distance from each black run, `时之回环` (plain): 1 px out all round dark (68-87 at alpha 180-234);
  above, 2-4 px: 57 → 37 at alpha 135 → 82; below, 2-4 px: 159 → 184 → 169 at alpha 154 → 113 → 81;
  sides mid grey (91-114). `潮汐的交响` and `朋友多多` read the same. Bevelled `神奇小鹿·重装`: warmer, below
  126-143 at alpha 150-194, above 44-53 at alpha 178-190 past the gold highlight.
- **Now:** four layers (ring, shade moved up 1 px, light moved down 1 px, 1 px outline), reaching 3 px.
  Laid out with a 2 px edge as before, so the edge takes 1 px of `TITLE_CLEAR` and the size stays 22 pt;
  a 3 px layout reach would have dropped the shared size to 19 pt. Alphas tuned so the stacked layers
  land near the Chinese: TIME LOOP below 2-4 px reads 144 → 172 → 155.
- **Checks:** `labels --check` 34 ok (the bevelled six first failed the black-share check at 51-53 %
  with higher alphas; lowered); `check_graphics.py --skip-slow` all pass (`[11]` worst mean 2.18).
- **Not on the phone yet.**

## 2026-11-11 — phone experiment: one line at Symphony of Tides' size, atlas repacked

- **Ask:** every title at the size SYMPHONY OF TIDES reached in the 300x72 test (about 33 pt), on one line,
  drawn sharp at full size rather than stretched.
- **Change** (prototype, scratch script only, not the pipeline), on the pristine package `19`:
  - atlas `0B4DA7A85D27E87A` repacked at scale 1.0. The six art sprites are fixed obstacles (inflated
    1 px, block-aligned); the 32 titles are placed MaxRects best-short-side-fit by area, 4-aligned, edge to
    edge, kept apart by their own 2 px transparent rim. 4 px padding did not fit at full size;
  - each title drawn one line at 33 pt, height 72, width its own one-line need;
  - Sprite table `F86A7241DD039F73`: each title Sprite's `m_Rect`, vertices, `textureRect` and
    `uvTransform`;
  - TimiAtlas `EFF7C954C6C31786`: each title's rect and pivot;
  - 33 card prefabs: `Title` `sizeDelta` set to the new sprite size (old size asserted first). The shared
    template `UICardLordSkill_Secret` (`8A2936518633CA63`, one 196x44 box for all 32) left unchanged.
  - 36 assets written, 0 refused, read back equal, no other asset changed. Shard SHA-1 `95f8282e…`
    matched on the phone.
- **Launch:** normal APK reinstalled; QtsVFS `ScanJob done ... errorCode=0`; the game reached the
  Encyclopedia.
- **Seen** in the Encyclopedia preview, each title on one line, sharp, in the card's place, nothing clipped,
  no overlap with the art: GRACEFUL STEPS: FLOW, ULTIMATE TREASURE IS HERE, HARNESS MOMENTUM, MYRIAD
  MIRRORS, SYMPHONY OF TIDES, and all five MAGICAL DEERIE cards (bevelled; HEAVY ARMOR, the longest, fits
  the card width). The large spaced words behind the art (GRACEFUL STEPS, HARNESS MOMENTUM, MAGICAL
  DEERIE) are the cards' own art, not this atlas. The Encyclopedia list's round thumbnails crop the atlas
  and show title fragments, as before.
  Screens: `.scratch/title-size/phone-repack-one-line.png`.
- **Not seen:** the in-match hand card, and whatever screen uses the shared template prefab.
- **Verdict:** the repack works on the device. Shipping it needs the Sprite table, TimiAtlas and prefab
  writes as new asset kinds in the pipeline (an ADR), the staging contract, `check_graphics` coverage and
  the labels re-shipped at the new sizes. Not on the shipping path yet.
- **On the phone:** the prototype package. Backups: `D:\scratch\hok-1.9.2.4\backup-before-repack.tar`
  (the 300x72 test), `backup-19-watchdog.tar` (before this session's tests). The Android patcher's
  pristine delta does not know about these writes; restore before running it.

## 2026-11-11 — phone experiment: titles as tall as the Chinese

- **Ask:** the English letters as tall as the Chinese characters, still one line.
- **Measured** (black fill rows, pristine atlas vs render): Chinese 34-36 px on every title; English at
  33 pt 22-24 px. 50 pt gives a 35 px capital; the box is 44 px tall, as the Chinese.
- **Width:** at 50 pt the long titles outgrow the card (about 400 px on screen; HEAVY ARMOR would be
  586 px). Each title is capped at 352 px and squeezed sideways to fit: HEAVY ARMOR 1.66x, AFTERGLOW 1.6x,
  PARANORMAL DETECTION MOD 1.57x, about 20 titles in all; short ones are not squeezed. Options compared in
  `.scratch/title-size/chinese-height-options.png` (squeezed one line vs two lines).
- **Packing:** MaxRects did not fit at full size; shelf packing (44 px shelves through the gaps the art
  leaves, widest title into the tightest gap) fits with the 352 px cap (360 left 304 px gaps the two
  312 px titles could not take).
- **Change:** same asset set as the 33 pt repack (atlas, Sprite table, TimiAtlas, 33 card prefabs'
  `sizeDelta`), from pristine. 36 written, 0 refused, read back equal, no other asset changed; shard
  SHA-1 `f2666876…` matched on the phone. Measured English fill 34-36 px.
- **Launch:** `ScanJob done ... errorCode=0`. **Seen:** MAKE IT MY WAY and GRACEFUL STEPS: CHARGE (1.35x
  squeeze) at the Chinese height, inside the card, sharp: `.scratch/title-size/phone-chinese-height.png`.
  `adb shell input` was refused again (`INJECT_EVENTS`), so the most-squeezed titles (HEAVY ARMOR,
  AFTERGLOW) are not seen on the phone yet.

## 2026-11-11 — phone experiment: 36 pt for every title, no squeeze

- **Ask:** one size for all, 36 pt, no sideways squeeze.
- **Sizes:** capital fill 25 px (Chinese 34-36); box 36 px tall; width each title's own one-line need,
  from 140 (FATE GIFT) to 424 (MAGICAL DEERIE: HEAVY ARMOR). The prototype asserts one line and stretch
  1.0 on all 32. Measured fill 24-26 px (the bevelled six 24, their top is gold). Shelf packing fits.
- **Change:** same asset set as before, from pristine; 36 written, 0 refused, read back equal, no other
  asset changed; shard SHA-1 `f1b23384…` matched on the phone. `ScanJob ... errorCode=0`.
- **Seen:** MAGICAL DEERIE: TAUNT (328 px) sits well inside the card; MAGICAL DEERIE: RESONANCE (396 px)
  reaches the card's gold edge on both sides: `.scratch/title-size/phone-36pt.png`. HEAVY ARMOR (424 px)
  and AFTERGLOW (412 px) are wider than the card (about 400 px) and not seen; expected to run past the
  edge. `adb shell input` refused again after one tap.

## 2026-11-11 — phone experiment: 36 pt, MAGICAL DEERIE and GRACEFUL STEPS on two lines

- **Ask:** keep 36 pt and no squeeze for all; the ten MAGICAL DEERIE / GRACEFUL STEPS titles on two lines
  (broken after the colon), the rest one line.
- **Sizes:** one-line boxes 36 px tall, widths 140-400; two-line boxes 68 px tall, 232 (DEERIE) and 244
  (STEPS) wide. The prototype asserts the line count and stretch 1.0 on all 32. Two-height shelf packing
  (68 px shelves first, then 36) fits.
- **Change:** same asset set, from pristine; 36 written, 0 refused, read back equal, no other asset
  changed; shard SHA-1 `0845bb53…` matched on the phone. `ScanJob ... errorCode=0`.
- **Seen:** GRACEFUL STEPS: / REBIRTH and MAGICAL DEERIE: / HEAVY ARMOR on two lines, centred, clear of
  the art and the description; SYMPHONY OF TIDES on one line, also in the Chessplayer screen's card pop-up
  (a second screen drawing these titles): `.scratch/title-size/phone-two-line.png`.
- **Not seen:** the in-match hand card. Still a scratch prototype; the phone holds it.

## 2026-11-11 — the title relayout built into the pipeline, phone test of its output

- **Change:** the two-line 36 pt prototype moved into shipping code: `tools/card_titles.py` (`relayout`),
  `resources/sprites/0B4DA7A85D27E87A/layout.json` (from `atlas_sprites.py layout --pristine`), wired into
  `device_extensions.port_graphics` beside the atlas (ADR 0009). The layout differs from the prototype only
  by five swaps of equal-width titles; the 32 labels are pixel-identical to the prototype's renders.
- **Offline:** texture pass over the phone's pristine package `19` (1.9.2.4): 14 textures translated, none
  skipped, 35 layout assets moved; 49 assets changed, none outside the layout and the catalog textures;
  `relayout` over the output returns nothing; a re-run writes nothing. `check_graphics --skip-slow`
  `[11]` worst 2.80, 23 264 blocks allowed; `[12]` all pass.
- **Phone:** that output pushed as package `19`; shard SHA-1 `d9f4a2a1…` matched; `ScanJob ...
  errorCode=0`. **Seen:** SYMPHONY OF TIDES whole on Qiao Xi's card (Chessplayer screen). Two-line titles
  not re-seen from this output (seen on the prototype). The phone holds this test package; restore a
  backup before the next patcher run.

## 2026-11-11 — Ying Lu's decree names made consistent with Ultimate Decree

- **Ask:** the Secret Technique card reads Ultimate Decree; "Supreme Decision Maker" and the card's
  other names should match it.
- **Found:** the English catalog already read Ultimate Decree for `至高决策`. Off were `最高决策者`
  (Supreme Decision Maker, both catalogs), `决策颁布者` (six English names, three Indonesian), "4 final
  decisions" in the card text, and Indonesian's Supreme Decision for the card itself.
- **Change:** terms in `tools/terminology.py`: Ultimate Decree Maker, Decree Maker, and Ultimate Decree for
  Indonesian. English 9 strings + 1 update row, Indonesian 19 + 3; all pass `validate_translation`; a
  second pass changes 0; no old form left in any string whose source names the decree.
- **Then:** `战略决策` Strategic Decision → **Strategic Decree**, to match (English 8 strings + 1 update row,
  Indonesian 5; same checks pass; no Strategic Decision left).
- **Then:** `特权决策` Privileged Decision → **Privileged Decree** (term). The phone's Resource
  Redistribution card read "get5 Energy and1Basic Equipment plate.Additional Privileges for
  decision-makers:For Special Equipment plate…", so its five texts, the untagged Privileged Decree line
  and `决策颁布` (Decree Issued) were rewritten in `catalog_rewrites.json`, both languages, and applied
  with `apply_catalog_fixes.py` (7 changed per catalog; a re-run changes 0; `make_language_payloads
  --check` ok). Loaded with the terms, every decree string passes `validate_translation`.
- **Not changed:** Ying Lu's own name still varies in these strings (Ying Lu, Ying Lü, Ying Law, Qin Lu).
  Not seen on a phone.

## 2026-11-11 — Card screen faction tabs overlap: one shared name size that fits every tab

- **Seen:** phone screenshot, data 1.9.2.4, English. On Card the faction tab bar reads "All", "Three
  Kingdoms", "Zhulu Plateau", "Riverlands", "Central Plains", "Sunset", "Factionless"; "Three Kingdoms"
  runs under the Zhulu Plateau icon and the long names crowd their neighbours.
- **Cause** (Lua, package `10`, prime-only, read from the 1.9.0.1 prime layer):
  `UICollectionTopCampTabClass` (`678810D31DBD5621`) sets `layout.space = (list width - n * 195) / (n - 1)`,
  so each tab is a fixed 195-unit cell. `UICollectionCampTabItemClass` (`A7D00B2D657BB71F`) sets the name
  from `ResRelationConfDataBin.RelationName` and never sizes it. The expanded filter bar
  (`UICollectionTopCampTab2Class`) uses a different item and was not seen overlapping.
- **First try, replaced the same day:** an edit on the tab item (`A7D00B2D657BB71F`) shrank each name on
  its own, so "Three Kingdoms" would read smaller than "Sunset". Asked for one size on every tab, the fit
  moved to the bar. Its phone run was cut off when the patcher was swiped from Recents (`SwipeUpClean`,
  16:13:36); the patcher recovered the normal APK.
- **Second try, replaced the same day:** the fit on the bar, `678810D31DBD5621`: after `SetData`, every
  tab's name (`GetItemByIndex(i).realItem.name`), re-run on the next two frames. Pushed from the PC as an
  appended package `10`, it changed nothing on the phone: the list creates its items asynchronously, so
  none was bound when the bar ran.
- **Change:** a `SCRIPT_EDITS` entry back on the tab item, `A7D00B2D657BB71F`, at the end of
  `CMLTSetData`. Each item measures on its own label every name the bar shows (`HeroCollect_Filter_RelationAll`
  and the `RelationName` of each faction in `GetTgtSeasonRelationArray` for the current season) at the
  prefab's size, against 195 less the icon width less 24, and takes `floor(size * tightest room / width)`
  (floor 16). Every item reaches the same size from the same list without waiting for its neighbours. The
  prefab's size is kept per label (list items are reused), the item's own name is put back, and a failure
  is logged (`HOKACE camp tab fit`) and changes nothing.
- **Offline:** both anchors occur once in the 1.9.0.1 script; the edited script compiles (Lua 5.5 via
  `lupa`). The 1.9.2.4 script was not read (the installed game is not debuggable).
- **Phone (2026-11-11, 1.9.2.4):** package `10` built on the PC (`extract_prime`, the edit, `add_assets`,
  read back equal) and pushed through the access APK (`10.db` `86c90357…`, `10_0.db` `703f0db4…`), normal
  APK reinstalled and its hash checked. On Card all seven tabs read at one size with clear space between
  them; nothing overlaps. The names are visibly smaller than the other tab text.
- **Measured** (a scratch build that wrote the numbers into the All tab): prefab size 33, icon 42,
  preferred widths at 33: All 39, Three Kingdoms 263, Zhulu Plateau 224, Riverlands 167, Central Plains
  223, Sunset 112, Factionless 185; scale 0.49, so every name sat at the floor, 16. Icon and name sit
  centred in the cell, so a name may spill into the space between cells.
- **Bigger:** the bar's edit (`678810D31DBD5621`, after the `layout.space` line) records the spacing in
  the global `HOKACE_CampTabSpace`; the item's room is `195 + space - icon - margin`. With a 40-unit
  margin the names reached only about 17 (spacing about 25 units, by that result). With an 8-unit margin
  (`10.db` `3ef3443f…`, `10_0.db` `4231554e…`) the names read at about 21: "Three Kingdoms" is about a
  quarter wider on screen than at 16, all seven at one size, and the tightest gap, Three Kingdoms to the
  Zhulu Plateau icon, stays clear (about 50 px). The preferred width runs wider than the drawn text.
- **Bigger again, kept:** room `195 + space - icon + 16` (`10.db` `6f08fcb1…`, `10_0.db` `3742f6f5…`):
  the names read at about 24; "Three Kingdoms" draws 191 px wide (162 at the 8-unit margin), and the
  Three Kingdoms to Zhulu Plateau gap is about 26 px, still clear. Near the limit: a larger allowance
  would close that gap.

## 2026-11-11 — Lobby: top-bar icons clear of their names, one size for the bottom-right buttons

- **Seen:** phone screenshot, data 1.9.2.4, English, 2400 x 1080 (one canvas unit is one pixel; the left
  safe inset is 56). The Menu button's three-bar icon ran about 7 px into "Menu", Mall's yellow red-dot cart
  touched "Mall" (Event's balloon sits 12 px from its name), and bottom right "Chessplayer" read far
  smaller than "Card" and "Lineup".
- **Cause** (Lua in package `10`; prefabs read from the phone's package `19` with `unity_text.SerializedFile`):
  - Bottom right, `UILobbyBtnItemClass` (`EFB633FD63FC35CF`, prime-only): prefab `UILobbyBtnItem`'s
    `Txt_Title` is a 111 x 42 box with best fit (max 33, min 10, centred); `List_LobbyBtn` spaces the
    111-unit cells 57 apart (pitch 168). Only "Chessplayer" needs best fit.
  - Top bar, `UILobbyMenuItemClass` (`2C5B589676763044`, in the 1.9.2.4 override): prefab
    `UILobbyMenuItem`'s `Stack` is a horizontal layout group, padding 9/15, spacing -4.5; the 78-unit icon
    sits in a 60-unit `IconAndRedDot` slot. While the red dot shows, `effectLoader` replaces the icon with a
    larger effect.
  - Menu, `UILobbyClass` (`FC07FFAAB85F0418`, in the 1.9.2.4 override): prefab `UILobby`'s `Btn_Storage`
    (188 wide) places `Img_GoMenu` (35 x 22, carries an Animation) and `Txt_Name` (72 x 44, 36 pt,
    overflowing) at fixed offsets; the divider `Split` is its sibling at x 160.
- **Change:** three `SCRIPT_EDITS` entries. The bottom buttons turn best fit off, overflow their box, and
  take one size: the largest at which any two neighbours' average name width fits one cell less 16. The
  top items add 16 to the spacing while the red dot shows. The Menu name moves 18 right, and `Split` and
  the rest of the row (`Left`) 36 right, to the Chinese gaps. Anchors occur once in both the 1.9.0.1 prime scripts and the phone's 1.9.2.4
  override copies; the edited scripts compile (Lua 5.5, `lupa`).
- **Phone cycles** (package `10` pulled from the phone through the access APK, the two override scripts
  rewritten in place with `write_assets`, `EFB633FD63FC35CF` appended from the APK with `add_assets`, read
  back equal, pushed, Watchdog cleared, normal APK reinstalled; backup of the original package `10` and
  Watchdog kept):
  1. Red-dot spacing +8; icon -8, name +10, `Split` +6; bottom fit measured every unlocked
     `LobbyBottomRightFirstLayer` entry and took the spacing as 0 when no group was found. Menu improved
     but still touched, the cart moved only about 3 px, and all three bottom names read at about 22
     (the user: too small). Which of the two inputs shrank them was not isolated.
  2. Red-dot spacing +16; icon -14, name +12, `Split` +8; the bottom fit measures only the bound buttons
     (each registers and refits the others; the items are created asynchronously) and falls back to 57.
     All three bottom names read at 33, "Chessplayer" about 23 px short of "Card"; the cart sits about
     8 px from "Mall". The Menu icon did not move: its Animation holds `Img_GoMenu`'s position.
  3. Superseded (`10.db` `da480734…`, `10_0.db` `b1238f3c…`): the whole `Btn_Storage` moves 12
     left, `Txt_Name` 24 right within it, `Split` 8 right. The three-bar icon ends about 13 px before
     "Menu", and the name stays clear of the divider. Top bar, bottom row and Mall as in cycle 2.
  4. Bottom fit rule changed to one cell less 16 (cycle 2's size, the user: too large; they preferred
     cycle 1). All three bottom names read at about 21 and equal.
  5. Chinese reference: the user restored Chinese and the screenshot measured three-bar icon, 12 px,
     name, 37 px, divider, 40 px, Event icon (columns above 200 in y 28-80; divider columns above 140).
  6. **Kept** (`10.db` `de801de0…`, `10_0.db` `9179d478…`, SHA-256): `Btn_Storage` left in place,
     `Txt_Name` 18 right, `Split` and `Left` 36 right. Measured: icon, 15 px, "Menu", 37 px, divider,
     40 px, Event icon. Bottom names small and equal; Mall's cart clear of its name.
- **Not seen:** a top-bar entry whose red-dot effect is wider than Mall's; Indonesian.

## 2026-11-12 — Data 1.10.0.1: 158 missing sources translated offline

- **Source:** read-only copy of package `1` from Android patcher session
  `63ff0ad4-1b7e-44a8-9ed1-bbbe1dcb63fb` snapshot on `f15a72e`. `1.info` reports
  `1.10.0.1`, revision `0`. Saved with SHA-256 provenance under
  `D:/scratch/hok-data-1.10.0.1/game`. No live game files or patcher state changed.
- **Before:** `census_catalog.py` with the cached `dist/HOK ACE Patcher Data/installed.apk`:
  107 readable override tables + 391 prime-only tables, 352540 rows. Same 158 missing sources /
  929 rows / 44 override tables for both languages. Asset `4B15FC0D7596513F` is refused separately
  as ambiguous. The allowed Official recommendation lineups have zero missing translations.
  This copies package `1` only; other override packages were not captured.
- **Change:** 158 English/Indonesian pairs in `catalog_supplement.TEXTS`, for Duo Festival,
  Super Weekend, Quick Match, Intimacy gifts and reworded card/talent effects. Supplement log
  2529 -> 2687; upstream catalogs unchanged. All 1523 literal supplement pairs pass
  `adaptive.validate_translation` and exact markup/placeholder comparison in both languages.
- **Offline staging:** fresh `build_device_patch.py` runs, package `1` only and no APK, both
  succeed: 96 tables in place + 11 relocated, `unknown` 0, empty `text_skipped`. Each scan reads
  192510 override rows. These are scoped text checks, not full-install or texture measurements.
- **Actual-byte verification:** `.scratch/data-1.10.0.1/verify.py` opens each staged package via
  `QtsPackage` / `read_raw`, decodes the 44 affected tables, verifies unchanged row-key sets,
  and compares all 929 new rows to the catalog's final targets, with resource tokens expanded.
  Both languages: all 158 sources present, all 929 rows match, none remains Chinese. No second
  translation pass is used to count saved output. Bracketed numeric formulas are preserved.
- **Evidence:** `.scratch/data-1.10.0.1/{leftovers,translations,verification}.json`, `stage-en.log`,
  `stage-id.log`; large work/output folders `D:/scratch/hok-data-1.10.0.1/{work-en,work-id,out-en,out-id}`.
  Initial temporary staging outputs were superseded after aligning Treasure Chest and Coupon names
  with the catalog. Final checks read the `D:/scratch` outputs.
- **Verdict:** new measured text is staged correctly offline in both languages. No installation,
  release, prime-only encoding re-test or watched screen acceptance was performed.
- **Repository checks:** `check_ui_strings.py` (400 shared keys), `check_references.py`,
  `check_staging_contract.py` and scoped `git diff --check` all pass.

### 2026-11-12 — Automatic continuation, corrected Wireless build and apply

Phone `f15a72e` (Xiaomi M2007J3SG, Android12), Wireless provider uid2000, patcher vc100,
full codecs, installed patcher SHA256 `0d680ed2c8f4a3b763f3ad13a4809782a4abb0f574fd749835ede34935f7431a`.
Run `63ff0ad4-1b7e-44a8-9ed1-bbbe1dcb63fb`, final attempt
`f95fb7c3-9f3b-4dc9-901a-c43ac68b61ea`, completed16:30:07 WIB.

The prior real build failed because final payload validation counted the runtime's
`package1_stage_manifest.json` as a game file. All14 private staged package hashes independently
matched their recorded hashes. A regression reproduced the exact failure; strict separation of
known retained runtime diagnostics from payload passed18 bridge checks. Unknown extras, malformed
reports, changed payload and receipt corruption remain refused. No runtime binary was edited.

| Observation | Result |
|---|---|
| Result counts |398 text tables;318 textures applied;1 table skipped;0 textures skipped|
| Full source / applied manifest |794 originals /790 expected files after Watchdog clearing|
| Writes / identical skips |11 files,943,570,944B /3 files,6,635,520B|
| Measured coordinator time |647.399s (single retry observation, including audits)|
| Minimum sampled free space |4,115,369,984B|
| Maximum sampled RSS |973,788KiB; lifetime high water1,052,932KiB|
| Normal APK |Full SHA256 matches pinned `29b3ee7e5a0d21de7d1282d704416402d341b651da95af2eeb5b274c818defdc`; debuggable=false|
| Kept pristine delta |55,029,830B;14 entries;751 asset fingerprints;49,756,557B kept bodies|
| Delta SHA256 |`b5eeb8214a6152d71e962ef944ae8049c0559dd7ba4191ca8b9394e55d80fb6c`|

RunStore/journal agree complete, full payload and normal APK verified, metadata finalized with no
pending intent, receipt outcome verified_complete. Independently rehashed active delta/staged record
match completion; copied delta decodes and copied applied manifest exactly equals receipt.expected.
Raw evidence: `D:/scratch/hok-ac-pass2/device-cycles/c2-fixed-20261112-1630` (run, journal, completion,
applied manifest, resource metrics, trace, delta and staged record). No comparative speed claim.
User confirms normal launch, reports some Chinese and an update to1.10.0.2 on launch. New update
translation coverage and further real interruption/provider gates remain open; this is one cycle,
not a release verdict.

### 2026-11-12 — Follow-up run blocked by storage before C3

User finished the1.10.0.2 update and started run `e64b26df-33c6-48fa-9ee3-8a9963fb01ba`.
The planned build interruption was not performed: the snapshot storage gate refused first.

| Observation | Evidence |
|---|---|
| Required / initially available |8,214,798,243B /4,489,297,920B|
| Previous resolved session retained |4,666,457KiB; snapshot3,037,880KiB; build-attempts1,628,107KiB|
| Unexpected automatic retry |Snapshot attempts2; access installs2; recovery normal restores2|
| Settled state16:42 |Run waiting explicit_retry; journal CANCELLED; normal_verified=true; packages_dirty=false; service stopped|
| Independent safety read-back |Installed normal SHA256 `29b3ee7e...defdc`; active delta `b5eeb821...fb6c`; staged record `78a54b0d...e078`, all unchanged from C2|

Raw interim evidence: `D:/scratch/hok-ac-pass2/device-cycles/c3-storage-20261112`.
Storage must wait without automatic operation retries; explicit Free up space must be able to evict
the removable newest resolved cache. Focused corrections/tests in progress. No phone cache or delta
was deleted. C3 and changed-data output verification remain open.

## 2026-11-12 — Recovery log: package 15 graphics relocation, reproduction pending

Source: `recovery-log/hok-ace-recovery-log-latest.txt`, exported by Android patcher
1.10.1.1 (101) on Redmi 2312DRA50G. Export timestamps use +0900; this entry uses
the investigation date in Asia/Jakarta. Raw exported journals are unvalidated evidence.

| Check | Observation |
|---|---|
| Latest failure | `qts_relocate._repoint` through `port_graphics`: `15_0.db: slot 0x1dd2c4 (key DD242E3E) not in the B-tree` |
| Reported recovery | Normal APK verified afterward; latest journal says `CANCELLED`, `packages_dirty=false`, no committed files |
| Available comparison | `D:/scratch/hok-1.0.9.1/game/WXQ_Data/Package/builtin/15`: the same slot/key belongs to texture `0111F5872C9B2275` and is live |
| Offline replay | `.venv/Scripts/python.exe .scratch/graphics-btree/reproduce.py --package D:/scratch/hok-1.0.9.1/game/WXQ_Data/Package/builtin/15` passes in 3.80 s: real `port_graphics` writes one texture, and `QtsPackage`/`read_raw` reads back exactly the expected translated bytes |
| Device availability | ADB lists M2007J3SG, not the affected Redmi. No device game files or patcher state changed |

The replay uses a temporary package copy, removed on exit. Initial sandbox execution
was blocked creating its temporary output; the permitted offline replay passed.
No command has reproduced this failure against the affected phone's bytes, so the
diagnosis remains at Phase 1: no ranked hypotheses or shipping fix. Need the failing
package `15` directory (`15.db` and every shard), ideally from its saved snapshot,
and its pristine delta if asset restore participates. The export reports that the
latest run's temporary snapshot was removed. No regression claim or device verdict.

### 2026-11-12 — Recovery-log follow-up: scoped fallback, not an updater diagnosis

The user cannot connect the Redmi and asked for targeted Re-download recovery. Investigated the
failure-handling boundary rather than claiming to reconstruct the missing corruption history.

| Hypothesis / check | Measured result |
|---|---|
| Generic staging error bypasses recovery | Red run of `check_unreachable_redownload.py`: exact logged RuntimeError escaped the real `build_checkpoint` seam instead of becoming a recoverable PatchError |
| Typed failure can preserve measured scope | Green: 8 cases pass in 2.585 s; exact failure → verified package 15 → failed-attempt reset → real planner, 3 files only; source manifest unchanged; discovery writes no deletion record |
| Cleanup / stale evidence | Parent-session marker survives reset. Changed engine, delta records or verified snapshot, malformed marker, plain error-text lookalike and a package absent from the snapshot offer no plan |
| Existing checkpoint invariants | `check_bridge_continuation.py`: 25 cases pass in 28.689 s |
| Relocation compatibility | `check_btree_split.py`: 3 cases pass in 0.694 s; healthy real package-15 texture replay passes again in 6.95 s |
| Android recovery routing / download answer | Focused `StopCardTest` (18) and `RedownloadSourceAnswerTest` (3): 21 JVM cases pass; build successful in 53 s |
| Shared copy and contracts | `check_ui_strings.py`: 400 bilingual strings pass; references resolve; staging contract check passes |

`UnreachableSlot` retains the error's path, key and offset. Android accepts only a shard inside this
attempt's staged package with the same shard in the verified snapshot. `package-refused.json` binds
the refusal to that snapshot, resolved path, engine and kept delta/records. Existing exact-plan approval,
live hash checks, journaled deletion, rollback, normal APK restoration and download readiness remain.

User then requested **Review Re-download and direct deletion → open the game to download → return and
continue**. The card now shows scope and consequences before **Delete and re-download**, without an
extra dialog. That tap approves the displayed run id and digest; a changed plan is shown again.
The download card offers **Open game** and **Downloads finished**, with direct continuation on the
latter. Returning alone grants nothing. Old declined plans remain reviewable, and Stop still applies.

An isolated emulator preview uses app-id suffix `.recoverypreview`; its build plus instrumentation
APK compile successfully in 3 min 41 s. No connected-phone game files or installed patcher state
were modified. English recovery review and download screenshots were inspected without clipping.
API-36 emulator instrumentation completed in 308.154 s: **26 tests pass** (`HomeStatesCaptureTest`
and `RunStoreProbeTest`). All 38 home-state captures fit at font scale 1.0 in English and Indonesian.
Direct review, Open game and Downloads finished button routing passes; a following completed result
resets the reused secondary button to Start. Store probes include changed-digest rejection, Stop,
spent approvals and the one-snapshot source-download answer. The four new review/download screenshots
were visually inspected in both languages, with no clipped text. Screenshots are retained under
`.scratch/graphics-btree/ui-captures/`. These probes performed no game-file writes, package deletion,
game installation or game launch.
The emulator was closed afterward. A normal `:app:assembleDebug` then passed in 21 s, restoring the
standard output APK to application id `dev.halixm.hokacepatcher`; the preview suffix is not shipped.

This is a recovery fallback. The older patcher's role and the affected Redmi's original package bytes
remain unverified; no affected-device deletion, game download or resumed patch cycle was performed.

### 2026-11-12 — One review checks mixed packages and missing texture slots

User asked to check both before deletion, avoiding mixed-package recovery followed by a second
Re-download for package 15. The existing `_restore_pristine` refusal precedes texture staging, so
merging only previously recorded errors could not discover that later problem.

| Check | Result |
|---|---|
| Red loop | `check_unreachable_redownload.py UnreachableRedownload.test_mixed_refusal_also_finds_broken_graphics_before_any_build`: FAIL in 0.263 s; review contains mixed package 19 but omits package 15 |
| Minimal seam | Actual planner and current B-tree bytes; synthetic index reader returns the exact logged missing key/slot; no game or full historical corruption simulation |
| Combined-discovery regression | Expanded suite: 15 tests pass in 4.608 s; mixed + broken graphics share a plan; multiple broken packages collected; live slots and packages repaired by a real file delta are not added; incomplete mixed/tree inspection refuses a partial plan |
| Healthy real data | Read-only scan of `D:/scratch/hok-1.0.9.1/game/WXQ_Data/Package/builtin`: 290 packages, 402 graphics targets from both catalogs, zero false deletion candidates in 14.99 s |
| Checkpoint compatibility after final inspection guard | 25 bridge checks pass in 36.743 s |
| B-tree compatibility | 3 synthetic split checks pass in 1.267 s |
| Android build | Normal `:app:assembleDebug` passes in 2 min 10 s; APK producer hash matches the current bridge and its packaged B-tree checker matches the current source |
| Copy and contracts | 402 bilingual strings pass; staging contract and reference checks pass; scoped diff has no whitespace errors |
| Historical mixed-update cycle | Not rerun: `D:/scratch/hok-update-cycle/after-update/capture.json` is unavailable. Its research engine setup now includes both catalogs needed for candidate enumeration |

The ranked predictions were inspection before review finds both problems, reconstructing a suspect
before selecting it avoids a needless deletion, and collecting failures finds all broken packages
rather than only the first. All pass at the planner seam. `unreachable_slots` reads only current tree
metadata through the corrected slot map. `_inspect_graphics_packages` scans packages not already in
the stuck/mixed/recorded-failure plan; suspect delta packages are rebuilt or asset-restored in private
disposable copies and checked again. No completed inspection record is kept outside the bound plan.
Both mixed and graphics inspections must finish; neither unknown result is silently dropped.

No live game bytes, normal/access APK behavior, consent, plan identity, rollback, update readiness or
UI flow changed. This inspects current reachable texture chunks; it cannot predict an unrelated
future staging failure or a later game update. The affected Redmi's recovery cycle remains untested.

## 2026-11-12 — Recovery-only release for missing texture slots

The user supplied a Redmi recovery log ending at `15_0.db: slot 0x1dd2c4 (key DD242E3E)
not in the B-tree`. The affected phone is unavailable. The reported older-patcher/update history
is plausible but unverified; this change provides recovery and does not claim to fix the original
corruption cause. The release is based on `bb7e4ea` (1.10.1.1), excluding the original checkout's
unfinished automatic-continuation work at the user's explicit request.

The double-download risk had a concrete cause: mixed-package refusal can stop staging before graphics,
so the missing slot is not discovered until after the first download. Planning now reads the remaining
texture targets before review and combines their measured missing slots with stuck/mixed packages.
A suspect package the delta can repair is checked in a disposable rebuilt/restored copy and excluded
if healthy. An incomplete inspection refuses a partial plan. A typed staged relocation failure also
records its verified source package; arbitrary log text cannot create a deletion plan.

The existing Android pipeline now waits at a durable inline review with the normal APK restored.
Approval names the exact displayed session/scope digest. Snapshot, engine, kept records and live data
are rechecked before deletion. After direct deletion, an explicit Downloads finished answer continues
the existing translation flow. Completed deletion survives final-verification recovery; rollback must
clear the deletion-complete marker so restored files never appear as successfully deleted.

| Check | Result |
|---|---|
| Offline recovery regression | 18 pass; real relocation, snapshot hashes, delta rebuild, combined scope, stale approvals |
| B-tree split regression | 3 pass |
| Healthy dump, 1.0.9.1 | 290 packages, 402 texture targets, zero false deletion candidates; 25.75 s |
| Android JVM unit tests | 99 pass |
| Shared UI strings | 356 bilingual entries pass |
| References and staging contract | Pass |
| Emulator recovery coordinator | 4 pass: exact approval, changed live data, interrupted deletion rollback, completed deletion recovery |
| Emulator UI | All home states and action dispatch pass; four recovery cards in en/id captured and visually checked, no clipped text |

The emulator uses an isolated `.recoverypreview` app ID, fake root transport and private fixture files.
Initial test-harness execution/global-scope and JSON-slash escaping mistakes were corrected; a later
emulator GPS watchdog restart required a cold boot. The final targeted run passed all 5 tests in
135.802 s (four coordinator checks plus bilingual screen captures).

The synthetic slot fixture matches the logged key/offset failure through the actual Shard.relocate
call. Index/candidate enumeration is replaced only for synthetic inspection cases; B-tree reads and
file-delta reconstruction are real. Nothing was installed or deleted on the connected physical phone.
Future updates or unrelated failures can still need another repair; one combined review is not a
promise that all possible corruption is detectable. The reported Redmi's real deletion/download/
repatch cycle remains unverified.

Superseded on `feat/automatic-continuation`: the merge of this release keeps the combined
scope but deletes it automatically (see the 2026-11-13 entries below); the inline review card and the
`review_redownload` bridge call were not carried over.

## 2026-11-12 — Automatic continuation: Wireless debugging interruption cycles C3–C8 — pass

Phone `f15a72e` (Xiaomi M2007J3SG, Android 12), Wireless debugging provider (worker uid 2000), game
data 1.10.0.2 then the 1.10.2 lobby after a scoped Re-download, normal APK `29b3ee7e…` throughout. The
first C3 ran on the build installed before 18:05 (SHA-256 `c7f24249…`); every later cycle ran on
patcher `a4dff827…` (build fixes-1920, signed `555f2ff4`). Probes on `a4dff827…`: `RunStoreProbeTest`,
`StorageRetentionProbeTest`, `EngineProbeTest`, **OK (35 tests)**
(`D:/scratch/hok-ac-pass2/logs/fixes-1920-probes.log`). Where the cycle names a forced interruption, the
coordinator caused it from the host (`am force-stop`, or killing the `:worker` process) at the stated
progress line. Evidence: the coordinator log (the feature's scratch `coordinator.md`, in git history before its promotion to [automatic-continuation](features/automatic-continuation.md)), raw
captures under `D:/scratch/hok-ac-pass2/device-cycles`.

| Cycle | Run | What was done | Result |
|---|---|---|---|
| C3 force-stop during build | `248572aa` | Force-stop at 18:22:13, about 100 s into `build_checkpoint` (access APK installed, no game write) | Reopen 18:22:38 resumed the saved action (*Resuming the saved action after restart: CONTINUE*), one worker, snapshot reused (44 s, no recopy), fresh build attempt. **Pass** for continuation. Defect: `reset_checkpoint_attempt` raised `FileNotFoundError` on a killed attempt without `build-owner.json` (non-fatal); fixed in the bridge (`check_bridge_continuation` 21/21) |
| Scoped Re-download | `248572aa` | Reviewed approval after `UPDATE_STUCK` package 1 | 3 files of package 1 deleted, normal APK restored, game updated to the 1.10.2 lobby, *Downloads finished*. **Pass**. A build refusal *Snapshot, kept delta or pinned APK changed during build* (`redownload.json` unlinked mid-build) was fixed in `a4dff827…`; the automatic retry rebuilt 9 files and kept the 2 update-replaced files |
| C4 Stop during apply | `248572aa` | Stop at 19:13:59 | Both payload files (`1/1.db`, `1/1_0.db`) had finished; `stopped_consistent`. The journal shows `patch_payload_verified=true`, `finalized=true`, so the game kept the translation while the home said *Stopped safely*. Copy defect, fixed in the next entry |
| ID, then ID again | `a123804e`, `48fcabc6` | Indonesian Start, then a repeat | Complete 398/318, 1 table skipped; wrote `1/1.db`, `1/1_0.db`, `19/19_0.db`. The repeat wrote no file (idempotent), complete |
| C7 Stop mid-apply | `468d719c` (EN after ID) | Stop 0.3 s after *Applying 1/1.db* (20:18:51) | `1/1_0.db` written, `19/19_0.db` never. `stopped_consistent`; journal CANCELLED, `packages_dirty=false`, `normal_verified=true`; one original-hash pass over 790 files / 3.17 GB, `written_files=2`. Delta `e42eb6a8…` and staged-hash record `abc206d7…` unchanged. The next EN Start (`923ad9ad`) rebuilt 11 files from the delta, wrote 3, complete 398/318. **Pass**. Gap: no progress line named the rollback (about 3 min of *Stopping safely*), fixed in the next entry |
| C5 worker loss mid-apply | `28932a16` (ID after EN) | Killed the `:worker` process 0.1 s after *Applying 1/1.db* (21:04) | `recovery_required` *Worker disconnected*, `packages_dirty=true`, no false *installed app changed*. Automatic retry 3 s later reconnected the same provider by port scan (21:05:08), rolled back (about 3 min), verified the normal APK, reused the verified build (*Reusing the verified build from the interrupted run*), wrote 3 files, complete 398/318. Attempts: apply 2, build 1, access_install 2, recovery_normal_restore 1, final_install 1. **Pass** |
| C6 force-stop in the final normal install | `6a664446` (EN after ID) | Force-stop 2 s after *Restoring normal game APK* (21:38:27), game left on the access APK `593ec269…` | Reopen 21:38:46 resumed, *Restoring consistency before continuing* (about 2.5 min, no file written), normal APK restored and verified, complete 398/318. No snapshot, build or apply repeated (each attempt count 1). **Pass**. Notes: no *Kept the pristine delta* line on this path; the session has no `resource-metrics.json` |
| C8 Remove | `93d5aad3` | Remove, one confirmation | Rebuilt the originals from the pristine delta, wrote 11 files (packages 1, 10, 15, 19, 20, 21, 1050016095), normal APK verified, *no pristine delta is kept*; complete, removed 11. `files/pristine` keeps only `staged-hashes.json`. **Pass** |
| C3 recheck from pristine | `ddfda089` (EN after C8) | Force-stop 100 s into `build_checkpoint` (22:36:00) | Reopen 22:36:19 resumed, access already open, snapshot revalidated (85 s, no unpack), fresh build (build attempts 2, snapshot 1), *No pristine delta for this phone*, wrote 11 files, complete 398/318. No `FileNotFound`, exception or traceback line after the stop. **Pass** |

- **C8 byte proof:** the EN delta that `ddfda089` built from the files exactly as Remove left them has
  `body_sha256` `6318dd32…` and `asset_body_sha256` `257e90a5…`, identical to the EN deltas built
  from the delta-rebuilt pristine layer (`923ad9ad`, `6a664446`). Remove restored the pristine bytes
  exactly. The ID delta's body is `320472122d…` with the same asset body hash: ranges differ by language
  by design. The delta file's own hash changes every run (header `info.made` and `info.language`).
- **Timings:** each run without an interruption took 17–19 min from Start to complete (ID 19:20–19:38, ID repeat
  19:39–19:58, EN 20:24–20:43, Remove 22:07–22:24); interrupted runs took longer by their recovery
  (C6 21:19–21:44, C3 recheck 22:25–22:51). One observation each; no comparison with the historical
  616–621 s, which measured other code, data and phone.
- **Storage:** from 20:50 every run logged *Freed 5.7 GB of files left by earlier runs*: the previous
  run's kept snapshot is released at the next run's measured shortage. Between runs the patcher holds
  about 5.7 GB more until the next Start.
- **Limits:** one phone, one provider. Not exercised: the home screen's priority of recovery over
  Re-download (the automatic retry took over first). Shizuku, Root and the Windows patcher had no cycle.

## 2026-11-13 — Stop reporting fix on build 21f51bb2: late Stop and mid-write Stop — pass

The C4 and C7 defects above: a Stop that lands after the payload is verified now reports the
translation as added (`WorkerStatus.afterStop`, `stopped_after_finish`), and recovery names its two
slow steps (*Checking the original game files*, *Restoring the original game files*). Build
stopfix-2350: app `21F51BB2…C6AE`, version 1.10.1.1, signed `555f2ff4`, built from `413a837` plus the
uncommitted Stop fix; phone `f15a72e`, Wireless debugging, 2026-11-12 23:50 to 2026-11-13 00:38. Probes
`RunStoreProbeTest`, `StorageRetentionProbeTest`, `EngineProbeTest`: **OK (35 tests)**
(`D:/scratch/hok-ac-pass2/logs/stopfix-2350-probes.log`).

| Case | Run | Observation | Verdict |
|---|---|---|---|
| Late Stop | `497229f9` (ID) | Stop at 00:12:07 during the final *Restoring normal game APK*. Result `complete`, phase CANCELLED, `stopped_after_finish: true`, counts present; the screen read *SELESAI — Terjemahan diterapkan* with the counts. After a force-stop and reopen: no resume, lifecycle stopped, continuation false | **Pass** |
| Mid-write Stop | `f7a510aa` (EN after ID) | Stop at 00:34:10.58, between `1_0.db` and `19_0.db`. Progress: *Checking the original game files* 00:35:03, *Restoring the original game files* 00:35:39, *Restoring normal game APK*, *Normal game APK verified* 00:38:19. Result `stopped_consistent`, CANCELLED, *Stopped safely. Start when you want to patch again.*; home back to Ready with the beta caveat; the game back on the ID layer | **Pass** |

- **Limits:** the screen heading stays *Stopping safely* during rollback; only the activity log shows the
  new lines. Instrumentation beyond the three classes above was not re-run on this build.

## 2026-11-13 — Old data 1.8.0.1 → 1.10.1.2: the old patcher's Re-download leaves package 15 unpatchable; the new planner repairs it — pass

Reproduction of the Redmi 2312DRA50G field report on `f15a72e`, Wireless debugging, with the user's
consent ("Use 1.8.0.1, go ahead"). Small-state backup: `D:/scratch/hok-ac-pass2/phone-backup-20261113-redownload`
(delta `5048e550…`, runs, journals, prefs). Captures: `D:/scratch/hok-ac-pass2/device-cycles/redownload-1801`;
logs `D:/scratch/hok-ac-pass2/logs/redownload-1801-*`.

1. **Setup:** pushed pristine `20261029-1.8.0.1` (618 files equal), normal `29b3ee7e…` verified. Uninstalled
   the patcher; MIUI refused the USB install of release 1.8.1.2 (`INSTALL_FAILED_USER_RESTRICTED`), so the
   user installed it from Download (SHA-256 `c0f35204…`, signer `555f2ff4`).
2. **Old patcher, then the update:** release 1.8.1.2 patched English. The in-game update went 1.8.0.1 →
   1.10.1.2: 471 of 736 package files changed, and `BrokenList` held 68 assets (package 1: 67, package 10:
   1). The 1.8.1.2 re-patch refused `UPDATE_STUCK` 1, 10. Its Re-download deleted packages 1, 10 and 21
   (9 files). Every re-patch after the download failed with
   `15_0.db: slot 0x1dd2c4 (key DD242E3E) not in the B-tree`: the field bug, reproduced.
3. **Build 21f51bb2 over it:** it detected package 15, but `redownload_plan` crashed with
   `ValueError: invalid literal for int() with base 10: 'builtin'` (the `packages/builtin/Globalindex`
   folder) in `_inspect_graphics_packages`. Same bug as the Redmi report, fixed by `77461c4`
   (hotfix/redownload-global-index, release 1.10.1.3; PR 16 merged to origin/master as `8582585`).
   Rebuilt with the fix as `ddfed788…` (signed `555f2ff4`) and installed.
4. **Run `c26b206d` on `ddfed788…`:** the review card showed; the user approved. It deleted `15/15.db`,
   `15.info`, `15_0.db`, restored the normal APK and waited (`redownload_download_required`). The user
   downloaded and tapped *Downloads finished* at 11:07. Fresh snapshot, build, applied 1, 10,
   `15/15_0.db`, 19, 20 and 21. Complete 398/318, 1 table skipped, 0 textures skipped; *Translation added*
   at 11:18.

- **Verdict:** pass. The `15_0.db` B-tree failure is repaired end to end on a phone.
- **Limits:** the affected Redmi itself was not available; this is the same failure from the same
  update path on another phone.

## 2026-11-13 — Automatic Re-download on build 38c31162: stuck and B-tree packages in one round — pass

The user's 2026-11-13 decision: Re-download deletion runs without a review, at most once per package
per run (`RunStore.automaticRedownloadAllowed`). Build autoredownload-1130: app `38c31162…`, test APK
`55F9B522…`, both signed `555f2ff4`. Probes `RunStoreProbeTest`, `StorageRetentionProbeTest`,
`EngineProbeTest`, `CoordinatorRecoveryProbeTest`: **OK (56 tests)**, but `CoordinatorRecoveryProbeTest`'s
19 cases were fixture-skipped, so an interrupted automatic deletion was not exercised on the device
(`D:/scratch/hok-ac-pass2/logs/autoredownload-1130-probes.log`). MIUI blocked the USB install of the new
test package; the user installed it from Download.

1. **Setup:** the first push stalled at 13:37 (an `exec-out` pull hung after a USB drop, with the access
   APK installed); stopped, normal APK reinstalled (`29b3ee7e…` verified), push re-run into
   `D:/scratch/hok-ac-pass2/device-cycles/autoredownload-1801b`: 618 files equal.
2. **Old patcher, then the update:** release 1.8.1.2 patched English; the update went 1.8.0.1 → 1.10.1.2
   (444 of 709 package files changed), `BrokenList` 68 assets in packages 1 and 10. No old re-patch this
   time.
3. **Run `99584a53` on `38c31162…`** (installed over 1.8.1.2, keeping its delta). The only taps: Start
   15:22, Open game 15:43, Downloads finished 15:45.

| Step (trace time) | Observation |
|---|---|
| Snapshot | `unpack_snapshot_stream` 56.6 s; `snapshot_checkpoint` 65.4 s |
| Build refusal 15:30:31 | `build_checkpoint` failed after 117.8 s: *The game's update stopped on translated files: package 1 (67 assets), 10 (1 assets)* |
| Plan | `redownload_plan` 47.9 s: packages 1, 10, 15 and 21, 12 files, 499,515,540 B, plan `fda5ab3f…` |
| Deletion 15:31:53–15:31:59 | *Damaged game files found; deleting them so the game downloads them again*; 12 files deleted with no review. The run record has approval source `automatic`, `redownloaded_packages` [1, 10, 15, 21], `redownload_delete` 1 |
| Wait 15:32:25 | Normal APK restored; result `waiting`, `redownload_download_required`, state `deleted` |
| After *Downloads finished* | Continued in the same run without another tap; fresh snapshot (61.3 s), build 345.5 s: *Rebuilt 2 files from the pristine delta*; *8 file(s) the game update replaced hold none of this patcher's translation*; *Wrote the original bytes back into package 19, 20* (asset restore) |
| Apply 15:57:51–15:58:04 | 1/1.db, 1/1_0.db, 10/10.db, 10/10_0.db, 15/15_0.db, 19/19_0.db, 20/20_0.db, 21/21.db, 21/21_0.db |
| Complete 15:59:23 | 398/318, 1 table skipped, 0 textures skipped; *Kept the pristine delta*; *Translation added* |

- **Verdict:** pass for automatic deletion and for stuck plus B-tree packages in one round; also the
  first phone run of asset restore (packages 19 and 20).
- **Timing:** 37 min from Start to complete, of which about 13 min was the user's in-game download.
- **Limits:** not phone-tested: the loop-guard fallback (a package still damaged after its own download)
  and an interrupted automatic deletion. A screen briefly showed *Finish your game safely / Continue
  saved work* after *Downloads finished* (0.4 s, then it continued on its own).

## 2026-11-13 — Android Remove after the automatic cycle — pass

Run `665f5998`, 16:44, `f15a72e`, Wireless debugging, patcher `38c31162…`: complete, removed 11, pristine
delta cleared (only `staged-hashes.json` kept), normal `29b3ee7e…` verified. The phone now holds the
pristine 1.10.1.2 layer and the Android patcher with no delta. No byte proof is recorded for this
Remove; the C8 byte proof above is on the 1.10.2 data.

## 2026-11-17 — Append pass checked offline on 1.8.0.1: re-run adds nothing, existing assets unchanged — pass

`tools/research/check_append.py --game <pristine 1.8.0.1 game> --apk installed.apk` (APK `29b3ee7e…`,
the one every local pristine snapshot was read with), English catalog, staged to a temporary folder.

| Package | First run | Second run over the same output | Existing assets after |
|---|---|---|---|
| `1` | 287 of 288 appended; `3A70308AAF6F18F8` refused by the encoder (the known refusal) | 0 appended; the same 1 refusal reported again | 453 of 453 read back byte-identical |
| `1050016095` | 71 of 71 textures appended | 0 appended, 0 skipped | 2 of 2 read back byte-identical |

- **Verdict:** pass. A re-run re-offers what the encoder refused and reports it again, because that
  asset still stays Chinese; it appends nothing twice.
- **Synthetic cases** (7, run in CI): a `TreeFull` package lands in `append_skipped` and the run goes
  on; the copy the pass created is removed and an earlier pass's copy kept; a re-run appends only what
  the staged copy lacks; refused shares are reported. Each case was shown to fail on a mutated
  `add_prime_only` (staged entries not subtracted, `TreeFull` not caught, the created copy left behind,
  an earlier copy removed).
- **Not covered:** a real `TreeFull` (no local layer has a leaf at 510 keys) and a multi-shard device copy.

## 2026-11-17 — What the frozen exe needs from `app/build_exe.py`: `HIDDEN_IMPORTS` yes, two codec collections no

Four builds of `app/build_exe.py` (PyInstaller 6.22.3, `pyinstaller-hooks-contrib` 2026.7, Python 3.12,
Windows 11), each followed by the frozen `--smoketest`, which imports the pipeline and the runtime's
`adaptive`, `qtsvfs` and `unity_package_installer`, reads both catalogs and runs lz4, zstandard, pypinyin,
an ASTC encode and decode and a PNG save once:

| Build | `--smoketest` |
|---|---|
| unchanged | pass, about 10 s |
| without `--collect-all pypinyin` | pass: pypinyin ships its own hook (`pypinyin/__pyinstaller/hook-pypinyin.py`) |
| without `--collect-all astc_encoder` | pass: PyInstaller still bundles all four CPU variants (`_encoder_avx2/none/sse2/sse41.pyd`); the flag adds only their `.iobj`/`.ipdb` debug files |
| `HIDDEN_IMPORTS` emptied | **fail**: `import wxq_patch.adaptive` → `gemini` → `asyncio`: `No module named '_overlapped'` |

- **Verdict:** `HIDDEN_IMPORTS` is load-bearing; the `pypinyin` and `astc_encoder` collections are not,
  on these versions. Both stay in as margin. `ooz` and `texture2ddecoder` were not built without their
  flags, so their need is unmeasured.
- **Limit:** the smoke test catches imports made when a module loads, not ones inside a function it never
  calls; the frozen `--selftest` over a dump stays the release check.

## 2026-11-17 — Frozen `build.bat` and `--selftest` on 1.8.0.1: identical to source — pass

`build.bat` at `96c4613` (clean tree, PyInstaller 6.22.3, 354 s) built `dist\HOK ACE Language Patcher.exe`
(SHA-256 `a3eefa572e25eb34…`). Its `--smoketest` passed 12/12. Then `--selftest` over the pristine
1.8.0.1 layer (`pristine/20261029-1.8.0.1/game`), against `hok_patcher.py --selftest` from source on the
same layer:

| Run | Result | Time | Staged files |
|---|---|---|---|
| Source, English | `ok`, packages 1 (89, 11, 1), 1050016095 (1), 15 (302), 19 (23), 20 (1), 10 (3) | 182 s | 14 |
| Frozen, English | same list | 164 s | 14, every SHA-256 equal to source |
| Source, Indonesian | same list | 177 s | 14 |
| Frozen, Indonesian | same list | 235 s | 14, every SHA-256 equal to source |

- **Verdict:** pass. The two languages differ in 5 of the 14 files, so the equality covers both catalogs.
  No traceback in either frozen log.
- **Limits:** `--selftest` passes no APK, so the append pass (prime-only content) is not exercised frozen;
  `check_append.py --game --apk` covers it from source (entry above). Timings are single runs, and the
  frozen Indonesian run overlapped the source Indonesian run.

## 2026-11-18 — Windows source producer identity from a checkout — pass after rename

`run_artifacts.windows_producer_identity` returned None for every Windows source checkout:
`relative_path` refuses non-ASCII names, and 8 tracked PNGs under `tools/research/career_atlas/originals/`
had Chinese names. A None identity turns off snapshot, build and signing reuse for source runs.

- **Change:** the 8 files renamed to ASCII; `relative_path` unchanged.
- **Result:** from this checkout, each of `app`, `tools` and `resources` passes `tree_manifest`, and the
  identity is `windows-source` (182 s to compute, single run).
- **Guard:** `check_run_artifacts.py` now fails on any non-ASCII tracked path under those three folders;
  a temporary file with a Chinese name, added under `tools/research/` with `git add -N`, made it fail as expected.
- **Limit:** untracked files in those folders are hashed too, so a local non-ASCII file still returns None.

## 2026-11-18 — `compare_continuation_controls.py capture` on an APK build — pass after fix

`capture` refused every build run with `--apk`: a package added from the APK records
`source_package` as `<work>/prime/<id>`, outside `WXQ_Data/Package/builtin/`. The Pass 2 parity
captures used an external wrapper that normalized that one form.

- **Change:** `capture` normalizes it itself, only for `mode` `added-from-apk` with a path ending
  `prime/<package_id>`; `compare` no longer gates on the `normalizations` list.
- **Runs:** `--apk`, the 1.8.0.1 fixture, this checkout, 15 output files each:

| Language | Build | Capture | Against Pass 2 same language (baseline `f369e14`, current) | Against Pass 2 other language |
|---|---|---|---|---|
| English | 53 s | 23 s | PASS, PASS | FAIL (delta, output, summary) |
| Indonesian (`resources/catalog_id`) | 84 s | 32 s | PASS, PASS | FAIL (delta, output, summary) |

- **Verdict:** pass. The Pass 2 captures were made through the wrapper, so the built-in normalization gives
  the same reports, and the compare still separates the two languages.
- **Limit:** single run per language.

## 2026-11-18 — Legacy (schema-1) session recovery retries on Android: review — keep unchanged

Ticket 14 left the safety-only retry policy of schema-1 sessions as it was and made any migration a review
gate. A schema-1 session is an interrupted session written by an Android patcher from before run records,
so it has no RunStore record and no `initial plus one` safety budget. Code read at `c132935`:

| Question | Finding | Where |
|---|---|---|
| Can it start or continue a patch? | No: no run id, so the worker accepts it for safety recovery only | `PatchWorkerService.dispatchRun` |
| Is a failed recovery retried by itself? | No: the result carries no `run`, so `retryAutomatically` returns false and the automatic flow stops | `MainActivity.retryAutomatically` |
| What does one attempt do? | Checks the access APK is installed and that there is space, then installs the normal APK and verifies it | `PatchCoordinator.recoverLocked`, `restoreNormalAfterFailure` |
| What starts an attempt? | The player: **Restore interrupted patch**, or the automatic route after they tap Start | `GuidedHome`, `AutomaticRoute.choose` |

- **Verdict:** keep unchanged (user decision, 2026-11-18). Repeated attempts come only from the player,
  and each one is the restoring install. A budget would need a new counter in the schema-1 journal for a
  case that exists only on phones that updated the patcher mid-run.
- **Limit:** review only; no schema-1 session was run on a phone or emulator.

## 2026-11-18 — Windows Remove on real 1.8.0.1 data, offline — pass

`tools/research/check_windows_remove.py`: a stand-in phone (the adb stand-in from `check_windows_repatch.py`)
holds the pristine copy of the 7 packages a build touches (14 files, about 0.9 GB). The real Windows
install (`check_first_delta`, `push_translation`) writes the build, then the real Remove (`restore_pristine`,
`write_back_pristine`) runs on a fresh pull. Builds: the 2026-11-18 `--apk` outputs at `c132935`.

| Build | Changed by install | Removed | After Remove | Install | Remove |
|---|---|---|---|---|---|
| English | 11 of 14 | 11, the same files | all 14 byte-identical to pristine, no delta left | 326 s | 323 s |
| Indonesian | 11 of 14 | 11, the same files | all 14 byte-identical to pristine, no delta left | 283 s | 292 s |

- **Verdict:** pass. Remove must return pristine bytes, so this also settles Remove output parity with the
  baseline: both trees have to produce the same pristine layer.
- **Limits:** untouched packages are left off the stand-in phone; the APK install steps and the phone itself
  are not exercised; timings are disk copies on the stand-in, single runs; Android Remove is not covered here.

## 2026-11-18 — Android Root real cycles on a KernelSU phone — pass

Phone `ebad528e`: Redmi Note 9 Pro, Android 15 (API 35), KernelSU (`su` context `u:r:ksu:s0`). Game
data 1.10.1.2, starting from the pristine layer the user pulled (`20261118-1.10.1.2`, 794 recorded files, all
matched before the first run) and the re-signed normal APK `63bec243…` installed. Patcher: debug build of
`cda1f22`, versionCode 108, `9292ec63…`, signed with the patcher key `555f2ff4…` and installed as an update over
release 1.10.1.3. Provider Root. Taps, force-stops and the worker kill were driven over adb by a loop on the
phone that watched `files/trace.log`.

| Cycle | Run | What was done | Result |
|---|---|---|---|
| R1 fresh EN | `272bb82e` | `am force-stop` 115 s into `build_checkpoint` | Reopen: "Resuming the saved action after restart: CONTINUE", one uid-0 worker; snapshot reused (no unpack; identity 53 s, checkpoint 93 s), fresh build; "No pristine delta for this phone"; 11 files written; complete 398/318 (1 table skipped). Attempts build 2, snapshot 1, apply 1 |
| EN repeat | `bb3c531a` | none | Rebuilt 11 files from the delta, wrote none (identical), complete 398/318 |
| R4 force-stop after the writes | `4b0be5f0` (ID) | `am force-stop` 37 s after the last write began, before the installed-app check | Reopen resumed; payload not yet verified, so it restored the originals ("Restoring the original game files", ~2 min), verified the app, reused the build ("Reusing the verified build from the interrupted run"), wrote 3 files, complete. Attempts apply 2, build 1 |
| R3 root worker killed mid-apply | `bfc9ab24` (EN) | `kill -9` of the uid-0 worker 50 ms after "Applying package file 1/1.db" | `recovery_required`, `packages_dirty=true`; automatic retry 1 s later on Root with a new uid-0 worker; rollback, build reused, 3 files written, complete |
| R2 Stop mid-apply | `7c4cfff4` (ID) | Stop safely tapped 0.24 s after the first write | "Stopping safely"; originals restored; `stopped_consistent`, journal CANCELLED, lifecycle `stopped`, `stop_requested` true, continuation false; every game file byte-identical to the EN layer before the run |
| R6 force-stop at the final check | `be986db2` (ID) | `am force-stop` 2 s after "Checking the installed game app" | Reopen: "Restoring consistency" with no restore, no rebuild, no write; app verified; complete in 2 min. Attempts apply 1, build 1 |
| R5 Remove | `55dbee52` | Remove translation, one confirmation | Snapshot, "Rebuilding the original game files from the pristine delta", 11 files written, "no pristine delta is kept", complete `removed` 11. Every package file byte-identical to the pristine record |

- **Zero installs:** after every run the game APK hashed `63bec243…` and its `lastUpdateTime` stayed 11:12:58;
  each run logged "Skipped Unlock access" and "Skipped Restore game app: Root never replaced the game app".
- **Owner and SELinux:** after R1 and after Remove every file under `files/QtsVFSCache` is owned by uid/gid
  10246 and labelled `u:object_r:app_data_file:s0:c246,c256,c512,c768`, the game's own. Files the patcher
  writes are mode 0666 where the originals were 0600, as the Root worker's `umask 000` (matching `run-as`)
  gives.
- **After Remove:** the four `Watchdog/*.db` files stay absent (every patch clears Watchdog, as on Wireless
  debugging) and the empty `.hok-ace-patcher.lock` (`GameFileLock`) stays.
- **Delta:** each run kept one delta; the file hash differs between runs of the same language (it records its
  time), so it was not compared further here.
- **Timing (single runs, one phone):** a fresh run is about 18–19 min: prepare 40 s (first run only),
  snapshot about 6 min (unpack 78–84 s, identity 54–57 s, checkpoint 144–150 s), build 534–564 s, writes
  2–3 s, final check about 1 min. Resuming a killed or force-stopped run costs about 10 min (rollback about
  2 min, snapshot recheck about 2.5 min, build inspection about 2.3 min). Remove took 15.7 min.
- **Seen in passing, not defects:** the first Start waits behind Android's notification prompt (declined
  here); "Start another patch" starts a run in the selected language at once; in the Indonesian interface the
  activity log lines stay English.
- **Verdict:** pass. Root continues, stops, recovers and removes without installing anything, and keeps
  the game's owner and labels.
- **Limits:** one phone, one root manager (KernelSU); revoking root mid-run was not tried (killing the worker
  stands in for it); game not launched afterwards.

## 2026-11-18 — Android fixture-gated probes, first run — fail (probe defects, one possible app gap)

- **Setup:** the KernelSU Redmi Note 9 Pro from the Root entry, `cda1f22` debug app and test APK. Private
  fixture at `files/probe-fixtures/automatic-continuation/`: the dist `normal.apk` (63bec243…, version code
  774472) hard-linked from the app's own preparation, and an access APK (71608bac…) made by
  `apk_tools.rewrite_apk` + `sign_v2` with `resources/key`; descriptor schema 1 with no source fixture.
- **Results:** `CoordinatorSourceGuardProbeTest` pass. `PatchRequestProbeTest` 1 of 2:
  `legacyConfirmationCannotBecomeFreshPermission` passes; `claimBeforeJournalIsRecoverableAndCannotRetarget`
  fails at its repeat dispatch (`Duplicate dispatch reached device`) after its claim, reclaim and retarget
  assertions pass. `CoordinatorRecoveryProbeTest` 7 of 19.
- **Causes:**
  - The PatchRequest case expects a repeat dispatch on a clean, correlated journal to return
    `recovery_required` without touching the device. Since ADR 0010 `dispatch` continues such a journal
    (`continueExisting` → `continueLocked` → `checkpoint()` reads the binder). Stale probe.
  - 11 CoordinatorRecovery cases (the 10 built by `linkedVerified` and
    `testInterruptedRedownloadDeletionRollsBackThroughThePinnedPlan`) fail `Private path alias` in
    `RunStore.safe` when reading `resultRoot` or `redownloadPlanRoot`. Their journals sit under the raw
    `getFilesDir()`; production sessions sit under `RunStore.privateRoot`, the canonical folder. Probe
    defect; the 7 passing cases never read either root.
  - `testCoordinatorRetriesInterruptedWholeSetRollback` fails `Legacy journals carry no continuation
    checkpoints`: `recover()` on a legacy (no run id) dirty journal reaches `recoverLocked`, which records
    `recovery_original_hash_passes` through `SessionJournal.record`, and `record` refuses legacy journals.
    Possible app gap: a dirty schema-1 session left by an older build may fail its safety recovery. Not
    confirmed on a real schema-1 session.
- **Not run:** `ApkPreparationProbeTest` refused on storage (`StorageBudget$Shortage`, 8,511,853,917 bytes
  required, 2,567,680,000 available with the 4 GB fixture present); the phone cannot hold both.
  `FullCoordinatorProbeTest` needs a source fixture, not built.
- **Storage:** each `AuthorizedProbeRun` copies both APKs (about 4 GB) into its own folder and the probes
  never delete their folders; a first combined run filled `/data` to 1.0 GB free. Probe folders and the
  fixture were deleted afterwards (8.6 GB free; the preparation's `original.apk` back to one link).
- **Verdict:** fail. The gate stays open until the probes are corrected and re-run, and the legacy-recovery
  question is settled.

## 2026-11-18 — Android fixture-gated probes, corrected and re-run — pass (one app fix)

- **App fix:** `recoverLocked` now records `recovery_original_hash_passes` only for a journal with a run id.
  Since `d1033eb` that metric went through `SessionJournal.record`, which refuses legacy (schema-1)
  journals, so the safety rollback of a dirty schema-1 session failed after verifying its originals and
  before restoring them. Only the probe exercised it; no schema-1 session was run on a phone.
- **Probe corrections, each to documented behaviour:**
  - `PatchRequestProbeTest`: a repeat dispatch attaches to the same child and continues it (ADR 0010). With
    a device that refuses every call it now expects the continuation to fail, one child and the same run id
    and authorization key. An `@After` deletes the probe's folders (each authorized run copies about 4 GB).
  - `CoordinatorRecoveryProbeTest` and `FullCoordinatorProbeTest` root their fixtures at the canonical files
    folder, as `RunStore.privateRoot` does; the linked fixture creates the build attempt's `result` folder
    before pinning it, as the engine does.
  - The two late-Stop cases expect `complete` with `stopped_after_finish` (`WorkerStatus.afterStop`), the
    journal `CANCELLED` and the run `stopped`.
  - The retention case, renamed `testFreeSpaceReleasesEveryResolvedSessionsBulk`, expects Free up space to
    release the newest resolved session's bulk too (`releaseResolvedSessions(keepNewest = false)`, as its
    docstring says). The keep-newest rule at a patch run's start has no probe.
- **Results** (same phone and fixture, app with the fix, test APK with the corrections):
  `PatchRequestProbeTest` 2/2, `CoordinatorRecoveryProbeTest` 19/19, `CoordinatorSourceGuardProbeTest` 1/1.
  `:app:testDebugUnitTest` passed.
- **Not run:** `ApkPreparationProbeTest` (storage: about 8.5 GB beside the fixture) and
  `FullCoordinatorProbeTest` (no source fixture); the FullCoordinator root change is compiled, not run.
- **Cleanup:** probe folders and the fixture deleted; 8.5 GB free; the preparation's `original.apk` has one
  link, mode reset to 0600 after the fixture's `chmod`.
- **Verdict:** pass for the three classes run; the gate stays partly open for the two not run.
- **Addendum, same day:** after the user freed space (13 GB free), `ApkPreparationProbeTest` ran on the same
  APK-only fixture: 1/1 pass (8.8 GB free during the run); its 2 GB probe folder was deleted afterwards.
  `FullCoordinatorProbeTest` still does not fit: its source fixture (the 2.9 GB `packages/` layer) plus the
  2 GB access APK, then per case a recovery copy of the normal APK and an authorized run (about 6 GB of APK
  copies), the 2.9 GB snapshot and the build's work, comes to roughly 16 GB. The phone's SD card cannot hold
  any of it: the coordinator works only in app-private internal storage (`RunStore.privateRoot`), and the card
  is exFAT, mounted `noexec`, with no owner or SELinux labels.

## 2026-11-18 — Changed engine/game real controls, offline — pass

- **Tool:** new `tools/research/check_changed_input_controls.py`. It drives the real `android_bridge`
  checkpoint functions (`checkpoint_identity`, `snapshot_checkpoint`, `build_checkpoint`,
  `inspect_build_checkpoint`, `copy_completed_checkpoint`) on the Android debug build's own engine assets at
  `0d59ba5`, checked against this checkout's `tools/`. Only the Kotlin side is stood in for: the measured live
  files, the producer record and the target. Game A is the pristine 1.8.0.1 dump
  (`dist/HOK ACE Patcher Data/pristine/20261029-1.8.0.1`, with the cached `installed.apk`), game B the
  pristine 1.10.1.2 dump (`20261118-1.10.1.2`, its own `normal.apk`). English, five real builds.
- **Results, 15/15 PASS** (`D:/scratch/hok-ac-controls2/report.json`):
  - Same inputs: the saved build is reused with no staging call.
  - Game A to B: the identity over the old snapshot is refused (`Snapshot differs from current measured game
    files`) and so is the old build (`Inputs changed`). The rebuild in the continued session equals a fresh
    build of B in a new session: 14 files, the same staged hashes, delta entries, bodies, counts and skipped
    lists (tables 107, translated 189211).
  - Same-size game change (one hash of `packages/0/0.db` at the same size): refused.
  - Engine change (取消 "Cancel" to "CANCEL" in the English catalog's `unique` table): the saved build is refused
    (`Inputs changed`), the completed-output copy is refused (`Completed build inputs changed: translation`)
    and the snapshot is kept. The rebuild equals a fresh build with that engine, and differs from B's build in
    `1/1_0.db`, so the change reaches the output.
  - Same-size engine change (one byte of a comment in `tools/languages.py`): refused under the old producer
    (`Current engine differs from producer evidence`), and the saved build is refused.
  - Windows: `windows_producer_identity` over three copies of `app`/`tools`/`resources` (base, catalog change,
    same-size change) gives three different keys, and a staged receipt published under the base producer is
    refused under each of the other two (`Inputs changed`).
- **Build times** (s): A 112; B rebuild 114, fresh 115; engine-2 rebuild 131, fresh 109. One run each, the same
  PC; not a performance comparison.
- **First run, discarded:** it changed an `english_updates` row. That edit is refused as an input change, but
  it never reached the output (`changed_files: []`): an update replaces only a previously installed
  translation, so a build from pristine data never applies it. The tool now changes a `unique` row and fails
  if the output does not move. Its Windows fixture also lacked the summary and output manifest a staged
  receipt needs; it now writes the layout `Checkpoints.publish_build` writes.
- **Not covered:** a changed engine reached through the Kotlin coordinator on a phone, and a real Windows
  build reused across an engine change (the Windows case checks the identity and the receipt only).
- **Verdict:** pass.

## 2026-11-18 — Interrupted automatic Re-download and its loop guard on a Root phone — guard needed three cuts (fixed)

- **Setup:** KernelSU phone (Redmi Note 9 Pro), Root provider, Android patcher `c921bf9` (debug, versionCode 109,
  signed with the patcher key). Pristine 1.8.0.1 pushed with `tools/research/update_cycle.py push`
  (`D:/scratch/hok-ac-loopguard/push.log`), patched English (run `8bd89f44`, complete, 398/399, 1 table and
  0 textures skipped), then the game updated itself to 1.10.2 data over the translation. The game APK stayed
  1.8.0.1 normal (`29b3ee7e`).
- **Re-patch (run `ca6306b0`, 21:26):** the build refused the stuck update (package 1, 67 assets; 10, 2 assets),
  and the run planned Re-download of packages 1, 10, 15 and 21 (12 files, 499 MB) and approved it automatically.
  A root watcher (`cut-delete.sh`) force-stopped the app and killed the worker at the first *Deleting package
  file* line, three times (21:40:58, 21:49:56, 21:57:41; `cut1.log`–`cut3.log`).
- **Each cut:** on reopen the run continued by itself (*Game app verified; interrupted session recovered*),
  rolled back the partial deletion (`1/1.db` back, checked with a root capture) and continued *the approved
  Re-download*. After cut 1 the re-measured plan differed (*The game files changed since the Re-download was
  approved; nothing was deleted*, then *Re-download planned again*), and the automatic re-approval reset
  `attempts.redownload_delete`: 1 after cut 2, 2 after cut 3 (`run-after-cut2.json`, `run-after-cut3.json`).
- **Guard:** only after the third cut (22:00:49) did the run stop with *The approved Re-download was interrupted
  twice; it needs a new approval* (`redownload_consent_required`) and show the review card
  (`review-card.txt`: Files 12, 499 MB, packages 1, 10, 15, 21). Tapping *Delete and re-download* saved the
  user's approval; the deletion finished (22:08:05), the game downloaded the files (root captures
  `rcap/after-delete` 786 files, `after-download` 804), and *Downloads finished* continued the same run to
  completion at 22:34:25: 398/318, 1 table and 0 textures skipped, *Rebuilt 2 files from the pristine delta*,
  8 replaced files taken as the update left them, *Wrote the original bytes back into package 19, 20*, 9 files
  applied (`rcap/after-finish` 800 files).
- **Timings after Downloads finished** (one run): snapshot stream 81.6 s, identity 50.7 s, snapshot checkpoint
  144.5 s, build 571.5 s, write 22:33:02–22:33:23; Downloads finished to complete 18 min 45 s.
- **Finding 1, loop guard:** the guard is bounded, but a re-measured plan's automatic re-approval re-armed the
  deletion budget, so it took three interruptions, not two. Fixed: `RedownloadConsent.keepsDeleteAttempts`
  keeps the count when an automatic approval replaces an unconsumed plan; the user's approval and a plan after
  a consumed one start fresh (`AutomaticRedownloadTest`, two new cases). Re-check on the phone: next entry.
- **Finding 2, screen:** after *Delete and re-download* and after *Downloads finished* the idle saved-work
  screen (*Finish your game safely*, *Continue saved work*) showed for 2 to 4 s before *Checking game files*.
  `UiTaskRunner` refreshed the screen before its follow-up resumed the action; it now runs the follow-up first
  (`UiTaskRunnerTest`).
- **Evidence:** `D:/scratch/hok-ac-loopguard/` (`trace-full.log`, cut logs, run records, root captures).
- **Verdict:** interrupted deletion: pass (every cut rolled back and continued, no dialog, no lost file). Loop
  guard: fail as built (three cuts), fixed in code.

## 2026-11-18 — The loop guard fix and the screen fix re-checked over a second real update, Root phone — pass

- **Setup:** the same phone and provider, the patcher with both fixes from the entry above (debug, versionCode
  109, signed with the patcher key, uncommitted on `c921bf9`). Pristine 1.8.0.1 pushed again (`push.log`: 618
  files equal the snapshot), patched English (run `214b1089`, 23:03–23:21, complete, 398/399, 1 table and 0
  textures skipped), then the game updated itself to 1.10.2 data over the translation (root capture
  `after-update`: 718 files, 442 package files changed).
- **Storage:** the `update_cycle.py capture` after the update could not reinstall the normal APK: the phone had
  0.9 GB free, and the access APK stayed installed. *Free up space* freed 6.6 GB of earlier runs' files (trace:
  `space_freed`, 7.65 GB free after); the normal APK went back with `adb install -r` and was checked
  (`29b3ee7e`). Later captures used root reads (`rcap-pull.sh`), which install nothing.
- **Re-patch (run `4ff4c6ff`, 23:41):** it planned Re-download of packages 1, 10, 15 and 21 (12 files, 499 MB),
  as on the first cycle, and approved it automatically. Cut 1 at the first *Deleting package file 1/1.db*
  (23:54:45); on reopen (23:57:51) the run continued by itself, rolled back and continued *the approved
  Re-download*; the re-measured plan differed again (*Re-download planned again*, 00:02:40) and the automatic
  re-approval kept the count. The watcher's second cut never fired (its start-time guard compared clock
  strings and skipped every line after midnight), so the re-planned deletion ran to the end (00:03:42).
- **Loop guard:** the run record after the deletion holds `attempts.redownload_delete: 2` (one cut plus the
  finished deletion; the build before the fix reset it to 1 here) with `approval.source: automatic`
  (`run-after-delete.json`). A third deletion of the same approval is therefore refused, which the first
  cycle's third cut showed on the phone; the unit cases cover the count itself. No second interruption was
  measured on this build.
- **Screen:** *Downloads finished* (00:19:48) went straight to *Checking game files* and *Continuing saved
  work*; the trace has no *Finish your game safely* screen between them (`trace-full.log`).
- **Completion:** complete at 00:39:16, 398/318, 1 table and 0 textures skipped, *Rebuilt 2 files from the
  pristine delta*, 8 replaced files taken as the update left them, *Wrote the original bytes back into package
  19, 20* (root capture `after-complete`, 799 files). Timings (one run): snapshot stream 77.6 s, identity
  51.3 s, snapshot checkpoint 155.2 s, build 602.6 s; *Downloads finished* to complete 19 min 28 s.
- **History check:** `check_update_redownload.py` over this cycle's captures (`--expect-update 1,10,15,21
  --expect-finish ""`; `after-finish` is the root capture once the game downloaded the four packages again)
  passes: `after-update` plans 1, 10, 15 and 21 (12 files), as the phone did; a second plan in the same
  session reuses the mixed-package decision (trial restores 4, then 1: the graphics inspection's own trial
  restore is not kept, and the check now says so); `after-finish` plans nothing (refused with *No game files
  hold a translation the patcher cannot rebuild*). The 2026-10-23 captures it was written for are gone, so
  this run's captures replace them. The check also had to claim build ownership before `clear_build`.
- **Indonesian:** *Start another patch* starts a run in the selected language at once (as on 2026-11-13); Stop
  safely during Root preparation (00:45:59) stopped it with nothing written (*Stopped safely*), though the
  result records a bare `Check failed.` from `RunStore.bind`, which checks that the run may continue: a stop
  that lands between preparation and authorization surfaces there instead of as *Preparation cancelled* (wording
  only, not fixed). Picking *Bahasa Indonesia* redrew the screen at once; the EN to ID switch (run `10c70338`,
  00:47–01:05:59) showed every step, the result card and its buttons in Indonesian (*Patch selesai. Aplikasi
  game tidak diganti.*, 398/318, 1 table and 0 textures skipped, *Rebuilt 11 files from the pristine delta*);
  the activity log lines stay English, as recorded on 2026-11-13. Screens: `screens/en-*.png`, `id-*.png`.
- **Evidence:** `D:/scratch/hok-ac-loopguard2/` (`trace-full.log`, `cut1.log`, run records, `cycle/`,
  `rcap/`, `history.log`, `screens/`).
- **Verdict:** pass. The count holds across an automatic re-plan, and the follow-up runs before the screen
  refreshes. Limits: one phone, one cut on this build, single-run timings.

## 2026-11-19 — Data 1.11.0.1: 203 missing sources translated offline — pass

- **Source:** package `1` as the game re-downloaded it after the patcher's automatic Re-download
  (run `98387d89-3200-4ef3-b71e-6e893097b5e5`), pulled with `adb exec-out` before any patch was
  written. `1.info` reports `1.11.0.1`, revision `0`. SHA-256 in `.scratch/data-1.11.0.1/leftovers.json`.
- **Why a re-download:** the live package `1` after the in-game update held seven text tables
  (`04F21C67…`, `27BBF8CD…`, `42E8DB43…`, `5EB61A02…`, `A336359C…`, `C4E32B49…`, `F628F40C…`)
  that spliced the update's Chinese chunks with chunks of the earlier Indonesian translation; they did
  not parse. Restoring the delta's kept bodies put back 53 of 108 assets, not these (their records were
  replaced). The phone build refused the stuck update (package `1` 57 assets, `10` 1) and deleted
  packages `1`, `10`, `21`. A pull with `adb shell cat` corrupts binaries; use `adb exec-out`.
- **Before:** `census_catalog.py` with the cached `installed.apk` and the old supplement:
  109 override + 389 prime-only tables, 352833 records; the same 203 sources / 292 rows / 49 override
  tables missing in both languages. Only `4B15FC0D7596513F` refused. Lineups: zero missing.
- **Change:** 203 English/Indonesian pairs in `catalog_supplement.TEXTS` (Starry Brocade Wish and
  gifting, ACE Quick Match, Weaving the Stars mansions, Super Weekend, top-up event, team queue,
  Overtime, cosmetics, two card texts). Supplement log 2687 -> 2890. All 1726 literal pairs pass
  `adaptive.validate_translation` and exact markup comparison in both languages.
- **After:** the same census with the change: 0 sources remaining Chinese in both languages.
- **Offline staging:** fresh `build_device_patch.py`, package `1` only, no APK, both languages:
  98 in place + 11 relocated, `unknown` 0, 8 uncatalogued tables unstaged as before.
- **Actual-byte verification:** `.scratch/data-1.11.0.1/verify.py`: both languages, 203 sources,
  292 rows in 49 tables match the catalog's final targets, row keys unchanged, none Chinese.
- **Evidence:** `.scratch/data-1.11.0.1/{leftovers,translations,verification}.json`, `stage-en.log`,
  `stage-id.log`; large folders `D:/scratch/hok-data-1.11.0.1/{game,out-en,out-id,census-*.json}`.
- **Phone (Root, English):** the 1.11.0.1 run `98387d89…` waited at Downloads finished while the
  new build (versionCode 110) was installed over it; it continued on that build and completed: 398 text
  tables, 318 images applied, 1 table and 0 images skipped. `census_catalog.py --overlay` on the phone's
  patched package `1` (pulled with `adb exec-out`) against the pristine one: 0 of the 203 new sources
  remain Chinese; the one Chinese row left is the known refused prime row in `3A70308AAF6F18F8`.
- **Verdict:** pass offline in both languages and on the phone in English. Not run: Indonesian on the
  phone, screens in the game.

## 2026-11-19 — The catalog supplement's pairs moved into data files — pass

- **Change:** `catalog_supplement.TEXTS` (1726 pairs, 55 commented groups) and `LEADERBOARDS` (4)
  moved verbatim into `resources/catalog_supplement/texts.json` and `leaderboards.json`, each a list of
  `{note, texts}` sections, generated from the module's own literals with `ast` and `tokenize`. The
  module reads them at import (refusing a repeated source) and keeps the generators.
  `tools/catalog_supplement.py`: 6038 -> 257 lines. Shipped by `--add-data` in `app/build_exe.py` and
  `engine/catalog_supplement` in `android/app/build.gradle.kts`; the exe's `--smoketest` now imports it.
- **Pairs:** `entries(unique, code)` for `en` and `id` (4018 each, with the shipped catalogs) and
  `TEXTS`/`LEADERBOARDS` dumped before and after: byte-identical JSON, order included.
- **Builds:** `build_device_patch.py` with the cached APK over `D:/scratch/hok-data-1.11.0.1/game`,
  before and after, both languages: `compare_continuation_controls.py compare` PASS identical input,
  output, normalized summary and pristine delta controls. `.scratch/data-1.11.0.1/verify.py` on the
  new outputs: 203 sources, 292 rows, 1726 pairs validated, 0 Chinese, in both languages.
- **Patchers:** frozen exe `--smoketest` ok (`catalog supplement` among its checks);
  `:app:testDebugUnitTest :app:assembleDebug` (full codecs) pass, the APK carrying
  `assets/engine/catalog_supplement/{texts,leaderboards}.json.payload`.
- **Verdict:** pass offline. Not run: a patch on a phone with this build.

## 2026-11-19 — Root on KernelSU, provider switch and direct login under Root on 1.11.1.1 — pass (user's report)

- **Source:** the user's report on the Android patcher 1.11.1.1, KernelSU phone. No logs or screenshots
  were taken in this session.
- **Root on KernelSU:** patches complete on the latest patch.
- **Provider switch:** switching between Shizuku and Root works (first measured 2026-10-24, ticket 04).
- **Direct login:** direct WeChat/QQ login works after a Root patch when the installed game APK is the
  game's original, never re-signed. As ADR 0007 predicts, Root writes the override layer itself and
  installs no APK, so the game keeps its own signature. Closes the last root item of shell-providers
  ticket 04.
- **Graphics B-tree:** the unreachable-slot case (`.scratch/graphics-btree/`, ticket 01) is reported
  solved on the latest patch; its original corruption diagnosis was not re-measured.
- **Verdict:** pass, on the user's report. Not run: Magisk, APatch, a second phone maker.

## 2026-11-19 — The pristine layer verdict shared between the patchers — pass

- **Change:** `pristine_delta.layer_verdict` decides, in one order, what Windows `restore_pristine` and
  Android `_restore_pristine` read the layer as (first install, stale delta, mixed, the three refusals,
  rebuilt). Each keeps its own messages, logs and I/O (tech-debt ticket 03, move 1).
- **Check fix:** `check_asset_restore.py` gave its stand-in engines the catalogs and the supplement.
  Re-download planning reads them since the supplement landed, so on master the check stopped at
  "The English catalog is missing from the engine" (Android part) and failed 15 decision-reuse cases.
- **Before (master `440048c` with only the check fix) and after, same session from the 1.10.1.2 pristine copy:**
  `check_asset_restore` 58 PASS both, same verdict lines; `check_update_repatch --skip-build` identical
  output but timings; `check_windows_remove` same counts (7 packages, 14 files, 11 changed, 11 removed).
- **After only (passed before too):** `check_pristine_delta` 16 tests OK (one new: every verdict and its
  order), `check_bridge_continuation`, `check_windows_checkpoints`, `check_windows_repatch`,
  `check_continuation_controls`, `check_windows_recovery`. One `check_bridge_continuation` run hit a
  Windows rename "Access is denied" in a temp folder while two large checks ran beside it; two re-runs passed.
- **Verdict:** pass offline. Not run: a patch on a phone with this build.

## 2026-11-19 — The pristine knowledge identity shared between the patchers — pass

- **Change:** `pristine_delta.knowledge_identity(keep, names)` gives each kept file's identity, or None
  when absent. Windows `active_delta_identity` (its five names, with `delta.pending.bin`, and its link
  guards) and Android `_delta_identity` (its four names) both call it (tech-debt ticket 03, move 2).
- **Same identity:** on a keep folder with two of the five files, the Windows identity serializes
  byte-identically to the old expression; Android's is the same expression moved. Saved checkpoints keep
  matching. `windows_checkpoints.Run.identity` and `android_bridge`'s `is_file` record keep their own
  shapes, since saved records depend on them.
- **Checks:** `check_pristine_delta` 17 OK (one new), `check_windows_checkpoints`,
  `check_bridge_continuation`, `check_windows_repatch`, `check_continuation_controls`,
  `check_run_artifacts`, `check_windows_recovery` (109) OK.
- **Verdict:** pass offline. Not run: a patch on a phone with this build.

## 2026-11-19 — Android Wireless debugging cycle on 1.11.1.1: force-stop, Remove, worker loss — pass (two storage fixes)

Phone `ebad528e` (Xiaomi Redmi Note 9 Pro, Android 15, 45 GB, 2.1–8.1 GB free), Wireless debugging provider
(worker uid 2000), normal APK `29b3ee7e…`. Patcher debug builds 112, 113 and 114 from `fix/recovery-apk-link`
(signed `555f2ff4`). Interruptions were caused from the host. Evidence: the app's `files/trace.log` on the phone.

| Cycle | Run | What was done | Result |
|---|---|---|---|
| Storage before the snapshot | `a355d2cb` (ID) | Start on build 112 | The snapshot needed 9.7 GB, with 8.1 GB free. The recovery copy `recovery/<sha>/normal.apk` and `preparations/<id>/original.apk` were the same 2 GB twice. **Fixed** in build 113: the shortage reclaim logged *Freed 2.0 GB by sharing identical saved APKs* (21:37) and the snapshot ran. `original.apk` is now a symlink (the phone refused a hard link) |
| Wireless debugging dropped | `a355d2cb` | None: the phone turned Wireless debugging off 8.5 min into the snapshot (21:43:58) | `recovery_required` *Worker disconnected*. No game file was written. The home said to turn it on; *Continue saved process* reconnected in 0.8 s with no new pairing. **Pass** |
| W1 force-stop during build | `a355d2cb` | `am force-stop` 100 s into *Building text and graphics* (22:05:25) | Reopen 22:06:03 resumed (*Resuming the saved action after restart: CONTINUE*), rebuilt 11 files from the delta, wrote 3. Then **fail**: the normal APK install got `INSTALL_FAILED_INSUFFICIENT_STORAGE` with 2.1 GB free, and again with 4.1 GB free after the user freed space. The budget counted one APK. **Fixed** in build 114: *Freed 1.6 GB of finished build work of this run*, normal APK verified, complete 398/318, 1 table skipped (23:26) |
| W2 Remove | `7c3a1e18` | Remove, one confirmation | Saved APKs reused, *Freed 4.5 GB of files left by earlier runs*, 11 originals rebuilt and written, normal APK verified, *no pristine delta is kept*; complete, removed 11 (23:27–23:49). **Pass** |
| W3 worker loss mid-apply | `dbe811da` (EN after Remove) | Killed the shell worker 1 s after *Applying package file 1/1.db* (00:13:30) | `1/1.db` and `1/1_0.db` written; `recovery_required`, `packages_dirty=true`. Automatic retry 2 s later reconnected, restored the originals (about 3 min), verified the normal APK, reused the verified build, wrote 11 files, *Kept the pristine delta*; complete 398/318 (00:31). **Pass** |

- **Install space:** the game APK is 2.03 GB, with 0.40 GB of compressed native libraries (`lib/arm64-v8a`).
  `pm` stages the whole APK before it checks that the installed size fits above Android's 500 MiB
  reserve, so an install holds about 5.0 GB at once. Every install now budgets that
  (`StorageBudget.installAllocations`, `InstallSpaceTest`).
- **Other findings, not fixed here:** APK preparation refuses for space without first running the
  reclaim (`ApkPreparation` "APK preparation" budget). A Start refused for space leaves a pending run, so *Free up space*
  refuses until *Stop safely* (both fixed and passed on the phone 2026-11-20: next entry). A Kotlin incremental local build kept an old `BuildConfig.VERSION_NAME`;
  deleting `app/build/kotlin` and `app/build/tmp/kotlin-classes` fixed it (CI builds clean).
- **Limits:** one phone, one provider. Not done: logging in to check the screens. Shizuku and Root had no cycle.

## 2026-11-20 — PR #36 on the phone: preparation reclaim, Free up space during a storage wait — pass (three more fixes)

Phone `ebad528e` (Xiaomi Redmi Note 9 Pro, Android 15, 45 GB), Wireless debugging provider, normal APK
`29b3ee7e…`. Debug builds 115, 116 and 117 from `fix/storage-wait-reclaim` (signed `555f2ff4`). Evidence: the
app's `files/trace.log`. Shortage was made from the host: the saved preparation's receipt renamed (run 1), and a
filler file in `/data/local/tmp` leaving 1.5 GB free (runs 3 and 4), both undone afterwards.

| Run | Build | What was done | Result |
|---|---|---|---|
| 1 `c476bd2e` (ID) | 115 | Preparation `1a78f05f`'s receipt renamed, so the run prepares again: 8.1 GB needed, 5.3 GB free | The preparation budget reclaimed first: *Freed 5.1 GB of files left by earlier runs*, *Freed 56 MB of engine files* (07:45), then prepared. **Pass.** Then **fail**: sharing identical APKs made the new preparation's `apks/access.apk` a symlink to the hidden one's (*Freed 4.0 GB by sharing identical saved APKs*), and the claim refused it, *Linked private record*. The automatic retry ran every 4 s (13 times) until *Stop safely*: the claim fails before `beginAttempt`, so the retry budget (preparation 1 of 2) never ran out. No game file was written |
| 2 `a9a64e7e` (ID) | 116 | Fresh Start after Stop; reused preparation `0e9e7132`, whose `access.apk` is that symlink | Claim accepted the link (`RunStore.safeShared`), access APK installed from it, *Freed 1.6 GB of finished build work*, complete 398/318 (08:51). **Pass** |
| 3 `d990cc74` (EN) | 116 | Filler; Start | Snapshot budget: reclaimed 4.5 GB, still short (9.4 GB needed, 6.2 GB free): storage wait. *Free up space* ran instead of refusing: `space_freed`, `storage_wait: true`, freed 0 (the run's reclaim had taken it all), run still `claimed`, waiting for storage, saved apps kept. Filler removed, *Try again* continued without a new consent (re-measured, *Enough space now*), complete 398/318 (09:47). **Pass**. The card then read the generic *Work stopped…*: Free up space's result has no error line |
| 4 `10d5c2c1` (ID) | 117 | Filler; Start; *Free up space* during the wait | The card reads *The patcher has nothing more to free…* (`storage_wait_nothing_freed`). **Pass**. Then *Stop safely* |

- **Fixes:** `RunStore.safeShared` (the claim takes a preparation's `access.apk` as a link that resolves to a
  plain read-only private file; `ApkPreparation.load` still verifies its identity), `RunStore.chargeFailure` (a
  failure naming the operation already recorded spends its retry), and the storage card's line after Free up
  space. Host tests: `SharedApkClaimTest` (its two link tests need POSIX links: skipped on Windows, run on CI).
- **Reachability of the link refusal:** reached here by hiding a receipt. Without that, it needs a second
  preparation while an identical one exists, for example when verifying the installed game app fails once.
  Once the link exists, every later Start reuses that preparation and refused the same way.
- **Limits:** the *Freed X* line of the storage card (`storage_wait_freed`) was not reached: the run's own
  reclaim leaves Free up space nothing. *Also remove all saved game apps* was not ticked during the wait.

## 2026-11-20 — The terminology pass skips sources that hold no term — pass

- **Change:** `terminology.apply` scans each source once for any term's Chinese (one alternation regex)
  and skips the per-term loop when there is none. `Term.rewrite` already returned those targets as
  they were, so only the work changes. About 94% of sources hold no term (1971 of 40103 `unique`,
  2091 of 29750 `english_updates` in the English catalog before the supplement).
- **Speed:** `apply` alone, best of 7 on a fresh copy of each shipped catalog, master against this
  change: English 154 -> 70 ms (x2.2), Indonesian 260 -> 104 ms (x2.5). Per load, with the supplement,
  the terminology stage went from 250/281 ms to 107/115 ms. A run loads the catalog at least twice
  (`build_device_patch`, `device_extensions`).
- **Same output:** both catalogs, after `apply`, compare equal to master's, and so do the per-term
  counts (1495 English, 1168 Indonesian changed targets).
- **Checks:** the 12 repository checks the Android workflow runs, all exit 0.
- **Verdict:** pass offline. Not run: a full `build_device_patch` build, the frozen exe `--smoketest`,
  a patch on a phone with this build.

## 2026-11-20 — Offline staging timings, a month after the baseline — measurement

Re-measures the 2026-10-17 offline staging baseline with its own script,
`1aa2573:.scratch/staging-performance/measure.py`, restored for the run and removed after. Code: this
branch (master `d889311` plus the terminology prefilter above). Python 3.12.10, Windows 11 build 26200,
English catalog, no QtsVFS builder, sequential runs with normal Windows caching. Each run used a fresh
directory under `D:/scratch/hok-staging-performance/`; no phone access.

| Input | Wall | Process CPU |
|---|---:|---:|
| `D:/scratch/hok-data-1.11.0.1/game` (package `1` only, so no texture pass), 1.10.1.2 `normal.apk` | 24.1 s | 18.8 s |
| Saved 1.10.1.2 pristine layer (`dist/HOK ACE Patcher Data/pristine/20261118-1.10.1.2/game`, 2.9 GB), its `normal.apk` | 69.4 s | 144.2 s |
| The same, under cProfile (call attribution only) | 73.1 s | — |

The baseline's 180–230 s (1.6.0.1) is not directly comparable: different game data, and the slot-map,
ASTC-threading and ASTC small-input-cache changes landed between them.

Full-layer run, stage wall times exclusive of nested stages:

| Stage | Wall | CPU |
|---|---:|---:|
| Append APK-only assets | 25.9 s | 101.0 s |
| Texture pass and discovery | 21.9 s | 26.7 s |
| Scan and translate text | 7.3 s | 6.9 s |
| Write text packages | 5.8 s | 4.1 s |
| Resource token expansion | 3.8 s | 1.5 s |
| Catalog loading and terminology, three loads | 1.5 s | 1.4 s |
| Extra text, overflow relocation, card repair, the rest | 3.1 s | 2.4 s |

Nested, not to be added: ASTC encoding 9.2 s wall / 89.7 s CPU in the append (72 calls) and 3.7 s /
16.2 s in the texture pass (2843 calls); the small-input cache had 1541 hits, 944 misses, full at 512.
`adaptive.translate_table` 3.9 s (119 calls) in the scan and 1.8 s (391) in the append. Slot maps 8.8 s
over 28 calls.

| Profile evidence | Observation |
|---|---|
| Package indexes | `qtsvfs.parse_index` runs 1295 times: 879 from `adaptive.discover` (the scan, `extend_graphics`, `repair_card_dictionaries`), 293 from `extra_text.extend_text`, 103 from `add_prime_only`. Unprofiled, one parse of all 293 package indexes takes 0.36 s and one `discover` 0.37–0.53 s, so the repeats cost about 1.6 s: the profiler inflated them about six times. |
| File opens | 3298 `Path.open` calls, 6.5 s of internal time; re-reading files a pass has just written is the slowest (`_expand_staged_tokens` 107 reads, 1.8 s; `stage_unity_package` 97, 1.4 s). Not CPU time. |
| Native work | ASTC compress 10.3 s internal (1374 calls), LZ4 compress 3.0 s (623), Windows file copy 2.8 s (206). |
| Staging result | Full layer: package `15` 222, `19` 22 (1 of 23 skipped, `E86DF43167CA2143`), `20` 1 and `1050016095` 1 textures translated; 280 + 7 + 71 + 1 assets added from the APK, the existing encoder refusal `3A70308AAF6F18F8` again. |

**Verdict:** no remaining stage has a small, output-preserving fix that is worth making. The time is
in native ASTC encoding (already threaded and cached), file traffic and the compiled runtime's
translation. Sharing parsed packages between passes would save about 1 s (1.5%), at the cost of
holding runtime objects across passes that write files. Not measured: a phone, where the 2026-10-17
run's build took about 4 min 41 s.

## 2026-11-20 — The token walk skips messages with no token — pass

- **Change:** `resource_tokens.expand_tokens_in_message` returns a message unchanged, count 0, when its
  bytes hold none of the language's tokens, instead of walking it. A string field's bytes sit unbroken
  in its message at any depth, so such a message has nothing to expand. A malformed message without a
  token now raises no `NotMessage` and logs no `token expand skipped`; its three callers leave it
  byte-for-byte alone either way.
- **Inputs:** a full English build of the 1.10.1.2 pristine layer with its `normal.apk` walks 388
  messages, 24.1 MB. 337 of them (7.5 MB) hold no token. Recorded on master by wrapping the function:
  none of the 337 changed, raised or came back different from its input; no `token expand skipped`.
- **Same output:** the same build on master `70950ed` and on this change: all 15 package files under
  `out/` byte-identical (SHA-256), `device_patch_summary.json` identical once the run folder name is
  normalized, build logs identical. The 388 inputs, captured during the second build, replayed through
  both walkers: 388 of 388 identical results.
- **Speed:** the byte check costs 12.7 ms over all 388. Replaying all 388, best of 7, four paired runs:
  master 1592 / 2390 / 1860 / 2767 ms, this change 1421 / 1465 / 1413 / 2333 ms, so 0.17–0.93 s saved.
  This machine was noisy (master varied by 74% between runs), so the saving is the 337 messages no
  longer walked, about 1% of the 69 s build, rather than a precise figure.
- **Checks:** the 12 repository checks the Android workflow runs, all exit 0.
- **Verdict:** pass offline. Not run: the frozen exe `--smoketest`, a patch on a phone with this build.

## 2026-11-20 — Wireless debugging re-patch baseline setup on `ebad528e` — pass

- Build `121` from master `2938ec2`, with Android host tests passing. `update_cycle.py push` verified
  package hashes against the 1.10.1.2 snapshot and restored the normal APK (`29b3ee7e…`).
  *Free up space* freed 2.0 GB and left 10.9 GB free with recovery copies kept.
- English setup run `94124358` took 25 min 18 s from *Start* to worker completion. Snapshot stream
  106.3 s, identity 51.9 s, snapshot checkpoint 135.1 s, build checkpoint 503.9 s. The normal APK was
  verified. Output was 398 text tables and 318 applied textures, with 1 table and 0 textures skipped.
- The normal game downloaded its update and reached the v1.11.2 login screen. This run prepared
  the input for the timed Re-download. Evidence is under
  `D:/scratch/hok-ac-repatch-speed/baseline-2938ec2-121/` (`setup-trace.log`, `setup-update-latest.png`).
- The first `after-update` capture ran out of space while reinstalling the normal APK. With the game
  closed, *Free up space* reclaimed 4.8 GB and the normal APK was reinstalled and checked by SHA-256.
  The same capture code completed with read-only Root reads, leaving that APK installed. The capture
  records game data 1.11.0.2, 803 files and no unfinished package folders.

## 2026-11-20 — Wireless debugging re-patch baseline on `ebad528e` — waiting for storage

- Run `140b468b` on build `121` paused 8 min 24 s after *Start*, before taking a snapshot or deleting
  packages. The app needed 9,332,576,002 B for the snapshot, build and normal restore and had
  6,787,031,040 B with access open. It restored and verified the normal APK (`29b3ee7e…`) as it paused.
- The phone had 8,815,943,680 B free after restoring the normal APK. *Free up space* reclaimed 0 B
  and retained the saved recovery files. Asked for 3 GB more to cover the observed shortfall.
  Evidence is `D:/scratch/hok-ac-repatch-speed/baseline-2938ec2-121/storage-wait-trace.log`.

## 2026-11-20 — Root re-patch baseline on `ebad528e`

Build `121` from master `2938ec2`, run `43db02ab`, English. The user approved Root for both
timed runs after confirming the phone could not free 3 GB more. The Wireless debugging run
stopped safely before package deletion. Root used the same updated game layer and installed APK.

| Stage | Observed |
|---|---:|
| Start at 12:40:50.649 to the download card at 12:55:30.012 | 14 min 39.363 s |
| First snapshot stream and unpack | 85.271 s |
| First checkpoint identity | 53.454 s |
| First snapshot checkpoint | 150.416 s |
| First build, through refusal for packages 1 and 10 | 227.585 s |
| Re-download plan | 68.855 s |
| Deletion | 9 files, 121,323,631 B, packages 1, 10 and 21 |
| Second snapshot stream and unpack | 85.707 s |
| Second checkpoint identity | 52.772 s |
| Second snapshot checkpoint | 144.109 s |
| Successful build checkpoint | 570.957 s |
| First through last of nine writes | 20.484 s between write starts |
| Downloads finished to Translation added | 21 min 15.816 s, including the manual recovery |
| Retry to Translation added | 19 min 19.538 s |
| Start to Translation added | 38 min 39.290 s |

The game reached login after the Re-download. *Downloads finished* failed twice at the saved
Root APK claim with `Linked private record`. Shortage cleanup had replaced `original.apk` with a
symlink to an identical saved APK. With both apps stopped, a hard link to the existing read-only
recovery APK restored the expected path. Its SHA-256 and size matched the run's bound identity.
The retry at 13:00:10.401 continued run `43db02ab` and started its second snapshot. The trace
records 1 min 56.278 s between *Downloads finished* and the retry, counted separately when
comparing patch stages. The worker completed at 13:19:27.547 with 398 text tables, 318 applied textures, one
table skipped and zero textures skipped. Root verified the installed APK and did not replace it.
Evidence is under `D:/scratch/hok-ac-repatch-speed/baseline-2938ec2-121/`.

The first snapshot had 803 files. The second had 798 files and 3,272,213,201 B. The two
manifests differ at 15 paths, nine in Watchdog and six in packages 1, 10 and 21. The changed
paths present in the second snapshot total 114,999,296 B (3.5% of its bytes). This compares
actual SHA-256 values and includes paths added or removed.

The phone's sampled build log first reported translation around 4 min 19 s into
`build_checkpoint`, and reported its final pipeline counts around 2 min 2 s later. The exact
pre-download snapshot was also reconstructed and verified offline from the capture. A master
profile on the PC counted five full snapshot reads in checkpoint publication and six more
before the stuck-update refusal. The Re-download plan spent 39.0 s of its 53.9 s of profiled PC
time inspecting mixed packages and selected the same nine files. The PC profile explains the
work inside the recorded phone stages.

The after-complete capture verified the normal APK (`29b3ee7e…`) and matched all 14 staged
hashes to files on the phone. The normal game reached the English v1.11.2 login screen.
`normal1.log` contained zero occurrences of `errorCode:361` before and after this launch.

### 2026-11-20 — Candidate preparation on ebad528e

A swipe after baseline verification accidentally started another run at 13:34:39. Stop safely
resolved it during saved APK preparation, before snapshot or game writes. Built-in Free up space
kept the recovery copy and raised `/data` free space from 4,572,620 to 10,462,680 KiB.

An offline build on the exact second snapshot reached receipt publication and caught metrics
being written after the output manifest. The failing continuation test now checks that the manifest
includes the metrics file's final digest. The candidate writes metrics before sealing.
The offline Windows output had five different package body hashes and differences within package
summaries. Phone-to-phone parity is the release check. The offline candidate profile spent 71 s
cumulatively in slot-map construction, 58 s making the pristine delta, and 41 s classifying mixed
packages. These calls overlap other profile rows and are not phone timings.

### 2026-11-20 — Root force-stop checks on ebad528e

Version 123 (`87a3064`) restored the same official 1.10.1.2 package fixture for setup. Run
`3a451b1f` started at 13:59 before the timed re-patch. The game stayed closed.

| Force-stop | Automatic resume after opening the patcher |
|---|---|
| Root claim at 14:00:11, after its worker attached and before preflight | Continued at 14:00:14 and reached the snapshot space check. |
| Checkpoint identity at 14:07:31 | Continued at 14:07:33. The check finished at 14:09:24. |
| Snapshot checkpoint at 14:09:29 | Continued at 14:09:32. Receipt publication finished at 14:12:49. |
| Build checkpoint at 14:13:01 | Continued at 14:13:04. Build finished at 14:20:32 and the app showed Translation added at 14:23:21. |

After the first resume, storage was 263 MB short of the 7.25 GB required. The unused cached
access APK matched the Windows copy byte for byte (`71608bac…`). Moving that cached copy off
the phone made 2.03 GB available. The active Root preparation's `original.apk` remained linked
to the read-only verified recovery copy. Reopening the app at 14:04 continued the same run.

The setup patch completed with 398 tables, 318 applied textures and skips of one table and zero
textures. The verified normal game then updated itself from v1.10.2 to v1.11.2 and reached login.
The after-update capture had the same 803 paths as the baseline and data version `1.11.0.2`.
Sixteen hashes differed across the two live updates, five Watchdog files and 11 package files.
The captures and restart trace are in `D:/scratch/hok-ac-repatch-speed/candidate-837bc9a-122/`.

### 2026-11-20 — Timed Root candidate on ebad528e

To control for those differences, the timed run used the baseline's actual post-update capture.
With both apps stopped, the 16 differing files and the two retained original-data records were
restored from that capture. All 803 game-file hashes and both retained-record hashes were
verified before Start. The game's Re-download runs live. `controlled-input.json` records the
restored paths and hashes beside the two live captures.

Run `82719ef9` used build 123 and Root. Before Start, `/data` had 12,659,444 KiB free. The
first snapshot matched all 803 baseline hashes. Start at 14:33:09.880 to the Re-download card
at 14:43:03.498 took 9 min 53.618 s. The stream took 88.515 s, checkpoint identity 49.484 s,
snapshot checkpoint 91.676 s, build refusal 49.986 s, and planning 77.714 s. The plan again
deleted nine files (121,323,631 B across packages 1, 10 and 21).

The game opened at 14:43:46.773 and reached the v1.11.2 login screen. Its `normal1.log`
contained zero occurrences of `errorCode:361`. Downloads finished at 14:45:49.094 resumed
the same run and started the second snapshot.

| Stage | Observed |
|---|---:|
| Second snapshot stream and unpack | 86.954 s |
| Second checkpoint identity | 51.135 s |
| Second snapshot checkpoint | 92.908 s |
| Successful build checkpoint | 357.359 s |
| Finalization plan | 7.426 s |
| First through last of nine writes | 22.740 s between write starts |
| Downloads finished to Translation added | 14 min 41.010 s |
| Start to Translation added | 27 min 20.224 s |

The worker finished at 15:00:28.154 and Translation added appeared at 15:00:30.104. Output
was 398 tables, 318 applied textures, one skipped table and zero skipped textures. The second
snapshot had the same 798 paths and byte sizes as the baseline. Five package hashes (one in
package 1 and two each in packages 10 and 21) and two Watchdog hashes differed after the
game's live download.

The completed phone capture verified the normal APK (`29b3ee7e…`) and matched all 14 staged
hashes to installed files. The same five paths with changed download bytes had different
staged hashes from the baseline. The skip lists matched. The summary differences were the
source/output hashes recorded within one package and the number of retained delta bytes.
The normal game opened to the English v1.11.2 login screen and `normal1.log` showed zero
occurrences of `errorCode:361`. Evidence is `after-complete/capture.json`, `parity.json`,
`final-login.png` and `final-login-normal1.log` in the candidate evidence directory.

### 2026-11-20 — Same-input Root build on ebad528e

The candidate's signed instrumentation used the same installed patcher build (123) and ran the
production snapshot checkpoint and build in an isolated app folder. Its snapshot had the 798
baseline file identities, including all seven paths that differed after the live download. Its
normal APK, kept pristine records, requested action and target matched the master run's build
identity. The installed game stayed closed and untouched during the test.

| Check | Result |
|---|---|
| Staged SHA-256 | 14 of 14 matched the master and the phone's staged receipt |
| Bridge and pipeline summaries | Identical after normalizing each attempt's local paths |
| Counts and skip lists | 398 tables, 318 applied textures, one skipped table, zero skipped textures |
| Instrumentation | 1 test passed in 587.151 s, outside the journey timing |

Evidence is `exact-input-probe.log`, `RepatchParityLocalProbeTest.java` and
`exact-input-parity/` in the candidate evidence directory. The phone's completed candidate
attempt was archived and verified on the PC during the probe to make room for its private build.

## 2026-11-20 — PC edition ticket 01: engine hooks, the per-install catalog, BC7 ports — measurement

- **Inputs:** a copy of the PC edition's packages `0`, `1`, `10`, `15` and `19` (2.7 GB) and
  `LocalFileList.json`, read from the installed game and copied to
  `D:/scratch/pc-edition-01/pc-game`. Nothing ran against the installed game. The mobile byte check
  used the pristine layer at `D:/scratch/layer-verdict/session/game`. The azydev fork is
  hok-ace-patcher 1.10.1.3, run read-only from its own folder with bytecode writing off and its work
  folder outside it.
- **Token hook:** the engine records no replacement hash between `adaptive.scan` and `commit`. That was
  read from the disassembly of `wxq_patch.adaptive`. A `scan` wrapper may therefore rewrite the
  materialized replacements, as `build_patch` already does in place.
- **Mobile unchanged:** `--selftest` from source before and after the change, English and Indonesian.
  `selftest.json` is identical (packages `1` 96, `1` 11, `1050016095` 1, `15` 222, `19` 22, `20` 1,
  `1` 1, `10` 3), and all 14 staged files have identical SHA-256. Re-run after the last edit.
- **BC7 encoder quality**, mean premultiplied difference per block, Career atlas English (8404 blocks):

  | Encoder | Mean | p90 | Worst | Blocks over 6 | Time |
  |---|---:|---:|---:|---:|---:|
  | The fork's mode 6 alone | 11.5 | — | 89.7 | — | — |
  | Modes 6, 5, 4 (Python) | 0.77 | 2.75 | 12.0 | 147 | 20.4 s |
  | Modes 6, 5, 4, 7 (Python) | 0.27 | 0.88 | 7.6 | 5 | 31.4 s |
  | etcpak first, Python modes past 6 | 0.44 | 1.75 | 7.4 | — | 8.8 s |

  Every mode decodes bit-exact through texture2ddecoder, checked on 300 random blocks each. The
  mode-7 partition and anchor tables were read back from that decoder. The game's own encoder wrote
  most Career label blocks in modes 4 (2506), 5 (498) and 7 (4906).
- **The threshold BC7 cannot meet:** the Secret Technique title atlas left 2077 distinct blocks above
  6 levels. All of them carry alpha, and each re-run re-encoded them. The Python encoder with 4, 16
  or all 64 mode-7 partitions left 2077, 1986 and 1962 above 6 (median 7.4, worst 13.9). etcpak at
  uber levels 0, 2 and 4 left 2060, 2053 and 2053 (median 12.1). The better of the two per block left
  2075 (median 7.5, worst 13.9). Bleeding the color of low-alpha pixels toward the block mean made
  etcpak worse (median 12.9 to 14.8). Verdict: this is BC7's limit on anti-aliased edges over
  transparency at this measure, not the encoder's. BC7 blocks are judged by `BC7_MATCH_MEAN` = 14,
  and ASTC keeps 6 (user's decision).
- **etcpak 0.9.15** (`etcpak-0.9.15-cp37-abi3-win_amd64.whl`, MIT): `compress_bc7` takes RGBA in
  the texture's row order. Its `decompress_bc7` raised MemoryError on one 4x4 block and crashed the
  process in a loop, so blocks are decoded with texture2ddecoder.
- **`check_graphics.py` `[13]`** runs on a synthetic BC7 texture (all 13 sections pass, 136 s):

  | Encoder | Career port | Career re-run | Titles | Titles re-run |
  |---|---|---|---|---|
  | The fork's mode 6 | English mean 28.8 | 3354 blocks | — | 9471 blocks |
  | Python modes 6, 5, 4, 7 | 9168 blocks, 33.7 s | 221 blocks | 25898 blocks, 241.2 s | 2634 blocks |
  | etcpak first, threshold 6 | 9168 blocks, 12.7 s | 220 blocks | 25893 blocks, 103.5 s | 2629 blocks |
  | etcpak first, BC7 threshold 14 | 9168 blocks, 11.0 s | 0 | 23264 blocks, 51.0 s | 0 |

  With the threshold at 14, English stands at every Career device box (worst 2.83), and both labels
  are within 0.71. Titles are within 3.25. 64 English blocks round-trip at mean 0.30 and worst 5.44
  premultiplied. A plain RGBA mean reads up to 30.4 on blocks with transparent pixels.
- **Timings on the same copy**, seconds:

  | Run | Fork `prepare_catalog` | This repo `pc_catalog.build` |
  |---|---:|---:|
  | English, first build | 37.0 (cold), 32.1 | 124.1 |
  | Indonesian, first build | 31.4 | 81.7 |
  | Again, nothing changed | 27.7 (no cache) | 0.03 English, 0.02 Indonesian |
  | English, Python encoder only | — | 453.6 (atlases 446.1) |
  | Indonesian, Python encoder only | — | 327.2 (atlases 320.5) |

  Assets patched: fork 12 English and 13 Indonesian; this repo 48 and 49. This repo adds the Secret
  Technique titles and their relayout (whole-file entries) and the Lua label and edits. The fork spends
  37.5 s of a profiled 62 s encoding 10372 blocks in mode 6, plus 16 s on two package slot maps.
  This repo's English build profiled at 241 s. The title atlas took 178 s and the three catalog
  atlases 46 s. 29960 blocks went to `encode_block`; etcpak took 1.2 s for all of them. The 7548
  blocks it left above 6 went through the Python modes, and mode 7 took 174 s. Two slot maps took
  12 s, the Lua 2 s and the hard-linked stage 3 s (400 payloads linked, 0 copied).
- **Cache check cost:** re-reading the 52 input assets walks every chunk of packages `19` and `10`
  (`QtsPackage.build_slot_map`), which took 64 s unprofiled. With the record's file stamps, the
  first check re-hashed in 41 s and wrote the stamps. Later checks took 1.6 s for the whole process
  and 0.03 s inside `build`.
- **Refused:** the ready atlas `E86DF43167CA2143`. Its installed source does not match the catalog's
  `source_sha256`, and its sprite table has no `Image_1585869273` (*confirm
  choice*). It is dropped from the per-install catalog (ADR 0006). The mobile full layer skips the
  same atlas.
- **Verdict:** pass offline. BC7 was the slow step; with the user's approval etcpak was added and
  the remaining time is the Python fallback's mode 7. Not run: an engine install on the PC edition
  (ticket 02) or the frozen exe with etcpak.

## 2026-11-20 — PC edition ticket 02: the PC workflow on a scratch copy — pass

- **Inputs:** a full copy of the PC edition (14.5 GB, 1905 files) at `C:/scratch/pc-edition-02/game`,
  copied from the installed game with `robocopy` once its download had finished. Every job ran on the
  copy; nothing ran against the installed game. The launcher was closed for the run.
- **What the engine writes:** one English install changed 16 files in packages `1`, `10`, `15`, `19`,
  `20`, `21` and `1050016095`, each package's index (`<id>.db`) and every shard. **All 16 are listed in
  `LocalFileList.json`**, contrary to the fork's note that the patched packages are not. Each kept its
  exact listed size. The shards also kept their modification times; only the indexes got new ones.
  `LocalFileList.json` was left alone (`launcher_manifest.updated` false), and the engine deleted the
  four unlisted QtsVFS watchdog ledgers (`QtsDataFolder/QtsVFSCache/Watchdog`, 80 KB). ADR 0011 was
  reworded from *never write a listed file* to *keep every listed file at its listed size* (user's
  decision). Whether the launcher accepts this is for a PC cycle to confirm.
- **Receipts:** one install receipt holds the 16 originals (4.0 GB). A restore writes its own receipt
  beside the install receipt it undid, and the engine prunes both on its next install or restore
  (7.9 GB at the peak). `pc_edition` therefore lets a completed restore cancel every install receipt
  before it.
- **Foreign install:** the engine's scan reads the same with no receipts of ours. On the untranslated
  game it counts 248321 strings to translate and 32617 already English; after an install, 0 and 276513.
  *Foreign* is "no receipts of ours, and more strings already in the language than left to translate",
  or a changed window title.
- **Process guard:** `CreateToolhelp32Snapshot` listed seven `王者万象棋.exe` processes while the
  launcher was open, and a `--pc-job status` from source answered `pc_close_game` with that name.
- **`tools/research/check_pc_install.py`, both orders (`en:id,id:en`): OK.** Restore returned every
  file under `builtin` to its starting SHA-256, the second install changed nothing, each switch ran a
  restore and then an install, `replacements` was empty at every engine start, and `LocalFileList.json`
  and every listed size held. Times in seconds; the stage was cached unless noted:

  | Step | `en` then `id` | `id` then `en` |
  |---|---:|---:|
  | Check, untranslated | 27.8 | 130.8 (stage re-hashed) |
  | Install A | 481.5 | 631.0 (`id` stage built) |
  | Check, installed | 37.9 | 57.3 |
  | Install A again | 71.7 | 103.4 |
  | Install B (restore, then install) | 4200.5 (standby, below) | 608.2 |
  | Check after the switch | 70.9 | 38.8 |
  | Restore | 42.1 | 840.6 (standby, below) |

  Install A includes the scan for a foreign install (about 30 s) and the engine's own install. Two
  timings are void: the computer was in Modern Standby from 15:58 to 16:55 and from 17:26 to 17:39
  (the System log, Kernel-Power 506/507), inside those two jobs. The first, a probe on the same copy,
  restored in 36.0 s, and the English install it undid took 627.8 s with a stage build of 135.3 s.
- **The frozen exe** (PyInstaller 6.22.3, 64.0 MB): `--smoketest` gives `ok` with 18 checks, among
  them `import pc_edition` and `bc7 round trip`. `--pc-job status` on the untranslated copy answered
  *not installed* in 49.7 s (56 s with start-up). `--pc-selftest` staged and verified both languages
  in 1002 s without writing to the copy: 396.3 s for English and 393.9 s for Indonesian at the engine,
  the same seven packages (`1` 396, `10` 10, `1050016095` 71, `15` 219, `19` 57, `20` 1, `21` 1) and
  the ready atlas refused in each. Its first try ran C: out of space (`WinError 112`): the engine
  stages whole packages in the working folder (4.2 GB) and copies one to `%TEMP%` to hash it. That
  failure now has its own message, `pc_disk_full`.
- **Not run:** the fork's PC page on the same copy (the speed comparison is ticket 05's PC cycle), a
  launcher start after an install (PC cycle), and the interface (ticket 03).

## 2026-11-21 — PC edition ticket 05: one PC cycle per language on the installed game — pass

- **Inputs:** the installed PC edition at `D:\WXQ`, **launcher 26111.0.4.30004** (`launcherConfig.json`'s
  `launcherExePath`), **game data 1.11.0.2** (`Version.txt`, `QtsPackageConfig.json`). The launcher read
  26102.0.2.30004 at the first Check and updated itself when the user opened it to run Repair, before any
  install; the data version did not change. Every job ran from source at `586fb71` (ticket 04's branch),
  `app\hok_patcher.py --pc-job <action> D:\WXQ D:\scratch\pc-edition-05\work <answer> <language>`, with
  the working folder on D: (receipts in `<work>\pc\receipts\dd68449755176798c59093de\`). The user closed
  the launcher and the game before each job and started and watched them at each checkpoint; nothing
  was edited by hand. The answers, job logs and SHA-256 lists of `builtin` are kept outside the repo in
  `D:\scratch\pc-edition-05\evidence\`.
- **Starting state:** Check read *not installed* (95.1 s, stage built), then the user ran the launcher's
  Repair. `builtin` held 592 files; `LocalFileList.json` (1250 entries, SHA-256 `80d9b6b5…`) kept these
  bytes through every step below, and every listed file stayed at its listed size after each install.
- **Jobs**, in order (seconds are the job's own `seconds`; the stage was reused unless noted):

  | Step | Answer | Seconds |
  |---|---|---:|
  | Check, before | *not installed* | 95.1 (English stage built) |
  | Install English | *installed*, `en`: 248321 strings, 359 graphics, 36 unknown left Chinese | 410.2 |
  | Check | *installed*, `en` | 34.6 |
  | Install Indonesian (restore `en`, then install) | *installed*, `id`, 359 graphics | 509.4 (`catalog_id` stage built) |
  | Install English (restore `id`, then install) | *installed*, `en` | 410.6 |
  | Check | *installed*, `en` | 29.5 |
  | Remove translation | *not installed*, "Saved originals restored and verified" | 31.2 |
  | Check, after | *not installed* | 35.2 |

  The English install changed 16 files in packages `1`, `10`, `15`, `19`, `20`, `21` and `1050016095`,
  as on the scratch copy. After the switch back, every file under `builtin` had the same SHA-256 as after
  the first English install; after Remove, every file had its starting SHA-256. Receipts: 4.0 GB after an
  install, 7.9 GB after Remove (the engine prunes the pair on its next run). The ready atlas
  `E86DF43167CA2143` was refused at this installation's sprite table in both languages, as offline. The
  engine's own message reads "English installed and verified" for the Indonesian install too; that text
  is the runtime's, and the answer's `language` is `id`.
- **In the game (user's observations), English:** the launcher reached its start button with no repair;
  the lobby is English and the window title stays 王者万象棋; text wraps cleanly; card text shows no raw
  `{Energy}`/`{LordHp}`/`{LordExp}`; the Career atlas labels and the Secret Technique titles are English
  and in place. **Pass.**
- **In the game, Indonesian:** the launcher reached its start button with no repair; the lobby is
  Indonesian; wrapping, token expansion and the atlases as in English. **Pass.**
- **MULAI GAME / START GAME:** the lobby shows an event skin of the start button (开始游戏 over "Super
  Weekend Perks Are Here!", the user's screenshot), a texture the catalog does not carry, so it stays
  Chinese in both languages, and on the phone as well since the last update (user's report). It hides
  the two catalog textures. Both are written: read back from package `19`, `863114A42F12EF76` and
  `C9F49510F2F67402` match the stage's `patched_sha256` in English (`c6c0b356…`, `a2f7c57d…`, the atlas
  ported at the PC sprite `Image_1845319953`) and in Indonesian (`8c9a9db1…`, `625a12c4…`). MULAI GAME is
  therefore verified on disk, not on screen. The user's decision: the cycles pass, and the event button
  is a coverage gap shared with the mobile edition, outside ticket 05. The room screen's event line
  `翻牌钻石翻倍 0/3，有分同享不限亲密度` stays Chinese too.
- **Remove translation:** the launcher accepted the restored files and reached its start button with no
  repair. **Pass.**
- **ADR 0011 holds:** the launcher compares listed sizes, not bytes. It started without a repair after
  the English install, the Indonesian install and Remove translation.
- **Not run:** *After a launcher update* (Check reads *replaced by an update*, then Install). The one
  update in this window shipped before any install, so it replaced no translated file; the step waits for
  an update that ships while a translation is installed. Not run either: the frozen exe (the jobs ran
  from source) and a match start and end.

## 2026-11-21 — Event start button: the Super Weekend label found and drawn from repo art — measurement

Offline only; nothing read from `D:\WXQ` or the phone. Inputs: the PC scratch copy
`D:\scratch\pc-edition-01\pc-game` (package `19` hashes equal to the 1.11.0.2 starting state of ticket 05),
the phone's pristine snapshots `20261029-1.8.0.1` and `20261118-1.10.1.2`. Plan and renders:
`.scratch/event-start-button/`; builds under `D:\scratch\event-start-button\`.

- **The label.** Package `19` holds twelve 151,776 B assets (372x102 RGBA32). Ten are catalog edits; the
  uncatalogued ones are `A71C734D3EFAFBFF`, 开始游戏 in a warm cream gradient (the Super Weekend skin), and
  `0915100A62E078D8`, 确认选择. All twelve are loose sprites under `UIResources/GameCenter`; no prefab names
  the event sprite, so the event code swaps it in. On the phone `A71C734D3EFAFBFF` is in package `19` at
  1.10.1.2 (16,864 B, ASTC 6x6, the same image) and absent at 1.8.0.1.
- **Not a revision of START GAME.** Against `863114A42F12EF76`, 57 % of alpha values are equal (max
  difference 255), and the colour is a warm row gradient (about (233,224,221) bottom to (255,244,234) top).
  So no `DEVICE_REVISIONS` alias.
- **The subtitle** "Super Weekend Perks Are Here!" is the supplement's `超级周末，特权开启！`, already text.
- **The room line** `翻牌钻石翻倍 0/3，有分同享不限亲密度` comes from package `1`'s `9E924AAB5066EE19` (293 B,
  phone 1.10.1.2 on), a sealed config bin of 7 perk rows (`翻牌钻石翻倍 %d/%d`, `有分同享不限亲密度`, …) the
  room joins with `，`. Not in the catalog's `table_hashes`, none of the 7 strings in the catalog or the
  supplement. Only the allowlist reaches it, and `rewrite_config` would first need a reseal for sealed
  bins other than the lineup bins. Left open; the user has not decided.
- **The pass** (`mobile_graphics.LABEL_TEXTURES`, `label_texture`): art re-shaded from the catalog's
  START GAME / MULAI GAME renders to the event's row colour, approved by the user as drafts.
  - `check_graphics.py`: all checks pass, with the new [14] (art per language, whole replacement at 6x6,
    decode mean 1.31 from the art, re-run unchanged, PC rows bottom-up, wrong size refused).
  - `atlas_sprites.py labels --check`: both files ok.
  - **Phone, offline, 1.10.1.2 layer, no APK**, `build_device_patch.py` in English and Indonesian: package
    `19` "23 textures translated, 1 of 24 skipped (`E86DF43167CA2143`)"; 111 tables and 247 textures in
    each. The staged `A71C734D3EFAFBFF` reads back (with `install_btree_slot_map`) as START GAME /
    MULAI GAME. It differs from the same art encoded in another process in 1 / 4 of 1054 blocks, at most
    one level per channel. So `label_texture` keeps an existing texture within `LABEL_TEXTURE_KEEP` (2),
    and a re-run over the staged output then returns it unchanged.
  - **PC, offline**, `pc_catalog` on the scratch copy: English stage 49 assets patched, Indonesian 50
    (ticket 05: 48 and 49), the ready atlas refused as before. The new package-`19` entry's payload
    applied to the installed source gives its `patched_sha256`, and the source and payload hashes match
    too, in both languages. The copy's package `19` hashes are unchanged.
  - The engine's `stage` step did not run: the scratch copy has no `WXQ_Data\Plugins\x86_64` QtsVFS
    runtime (and no `WXQ.exe`, so `--pc-selftest` refuses it as a game folder).
- **Not run:** a phone cycle and a PC cycle with the event live, the engine's own stage verification on a
  full PC copy, and the APK-included phone run.

## 2026-11-21 — Super Weekend room perks `9E924AAB5066EE19`: resealed, device cycle pass, PC cycle skipped

Evidence outside the repo: `D:\scratch\event-room-line\` (bins, build log, phone hashes, screenshots in
`evidence\`). Plan: `.scratch/event-start-button/spec.md`, decision 3.

- **The bin.** Package `1`, 293 B, sealed (`config_bin.is_sealed`), byte-identical on the PC edition
  (1.11.0.2, scratch copy) and the phone (1.10.1.2 snapshot, and the Redmi's 1.11.0.2 pristine layer).
  Seven rows (id, name, sort); the room joins the active names with `，`.
- **Offline, the reseal.** `rewrite_config` with the loaded catalog: English 293 → 375 B, Indonesian
  293 → 400 B, both read back sealed, field 3 (the index) unchanged, no Chinese left. The generic
  `pb_text.rewrite` alone leaves the bin unsealed, the failure mode of the withdrawn bins.
- **Offline, the PC edition.** `pc_catalog --cycle-asset 9E92` on the PC scratch copy: English 50
  assets patched, Indonesian 51 (49 / 50 without it). `--pc-selftest ... --cycle-asset 9E92` on the full
  copy `C:\scratch\pc-edition-02\game` (package indexes equal to `D:\WXQ`'s): `ok: true` in both
  languages, 361 graphics (ticket 05's 359, the start label and this bin), package `1` 397 replacements.
- **Device cycle, English: pass.** Redmi Note 9 Pro (`ebad528e`, KernelSU), original game APK, data
  1.11.0.2. The Android patcher's Remove translation first (03:37), then the pristine `packages` and
  `Watchdog` pulled as root (3.3 GB, the rollback copy) and the phone's `base.apk`. Built with
  `build_device_patch.py --apk ... --cycle-asset 9E924AAB5066EE19`: package `1` "2 extra assets
  translated"; the staged bin reads back sealed and byte-equal to the offline English result. Pushed as
  root (`cat` into the existing files, `chown`/`chcon` to `QtsVFSCache`'s, `Watchdog` cleared).
  A first push was spoiled by the game being opened during the copy (04:16:20): it recreated
  `19_0.db` at 114,688 B. Force-stopped, re-pushed with the game closed: all 14 files match the build.
  In the game (user, screenshot `phone-room-en.png`): the ranked room's event line reads
  "Double Diamonds from card flips 2/3，Shared Score with no Intimacy limit"; the counter moved from 0/3
  over the matches played; a match ended without the QTS-failure popup; the lobby, Card and Chessplayer
  labels are as before. After play the 14 files still match (no repair); `normal1.log` has no
  `errorCode:361`, `QtsVFS.log` no read failure. `9E924AAB5066EE19` joins `SAFE_ASSETS` (mobile).
- **PC cycle: not run** (the user's decision). The bin stays off `PC_SAFE_ASSETS` and on
  `CANDIDATE_ASSETS` for a PC cycle.
- **Seen in passing, the event start button on the phone:** the lobby's Super Weekend button still reads
  开始游戏 (`phone-lobby-en.png`), although this build stages `A71C734D3EFAFBFF` as START GAME (decoded
  from the staged package `19`, whose files match the phone's). So the button on screen does not draw
  that texture at 1.11.0.2; PR #47's label is applied but not what the lobby shows. Resolved in the
  next entry. "万象速决" in the lobby's bottom row is Chinese too.
- **Phone left on** the cycle build; the pristine copy is `D:\scratch\event-room-line\device\pristine-backup.tar`.

## 2026-11-21 — Super Weekend lobby sprites: the button draws the lobby atlas, not `A71C734D3EFAFBFF`; device pass

Redmi Note 9 Pro `ebad528e`, rooted (KernelSU), game data 1.11.0.2, English, the event live. Scratch
`D:\scratch\event-room-line\` (`grep_assets.py`, `dump_asset.py`, `art\draw_sw.py`, `evidence\`).

- **What the button draws.** The lobby script `FC07FFAAB85F0418` (`UILobbyClass`, package `10`) sets the
  label with `SetTextStatus`, which `25D1A19B4BE0B669` maps to `textStatus:SetSimilarSpriteByIndex(0..3)`:
  `StartPlay`, `MatchSpecialTraining`, `SuperWeekends`, `StartPlayTwo`. The lobby prefab `770C8EA0BD10E1F2`
  (package `19`) lists that image's four sprites, all `UIResources/Lobby`: `Image_1845319953`,
  `Image_546530720`, `Image_1495219937`, `Image_2023783232`. `RefreshRightBottomArtFont` shows
  `StartPlayTwo` while `IsSuperWeekendActive()`; the login animation flashes `SuperWeekends` first.
- **Where they are.** All four are sprites of the lobby atlas `C9F49510F2F67402` (sprite table
  `22BD565B3703EDA9`; 1024x1024 ASTC 4x4). Device rects at 1.11.0.2: `Image_1495219937` (1,25)-(373,127),
  `Image_1845319953` (1,130), `Image_2023783232` (1,235), `Image_546530720` (1,340), each 372x102. Pristine
  crops: 开始游戏, 对战特训, 超级周末, warm 开始游戏 (`lobby-atlas-4.png`). The catalog's two regions on this
  atlas are only `start_game` (`Image_1845319953`) and `battle_training` (`Image_546530720`).
- **`A71C734D3EFAFBFF` is the GameCenter twin.** Against the pristine `Image_2023783232` crop its decode
  differs by a mean of 5.2/5.7/5.7/3.0 per channel (ASTC 6x6 against 4x4), the same art. The same
  `Image_` names are listed under `UIResources/GameCenter` too (`751B471494DC6BC6`).
- **Fix.** `ATLAS_LABELS["C9F49510F2F67402"]`: `Image_2023783232` START GAME / MULAI GAME (copies of the
  approved `A71C734D3EFAFBFF` art, per language), `Image_1495219937` SUPER WEEKEND (new draft: Barlow
  Condensed ExtraBold at START GAME's cap height, rows 22-80, filled with the 超级周末 sprite's row colours,
  soft brown shadow; `art\draw_sw.py`). `atlas_art` now reads `labels/<code>/` before the shared file.
- **Offline.** `english_raw` on the dump's lobby atlas ports in both catalogs and is idempotent
  (`staged-lobby-atlas-both.png`); `check_graphics.py` (no `--game`) all checks passed;
  `atlas_sprites.py labels --check` passes. `check_graphics.py --game` on this 1.11.0.2 dump first stopped with a TypeError at
  `E86DF43167CA2143`: its region `confirm_choice` (`Image_1585869273`) is gone from the device's sprite
  table, so `port_atlas` refuses it (ADR 0006), but `skip_reason` took every 4x4 BC7 `.blocks` as ported.
  It now names a region missing or resized in the device table and never reads an unported texture as
  ported; the run then passes every check (238 ported, 2 ported by sprite, 1 replaced, 1 spliced, 1
  skipped: `E86DF43167CA2143`, that reason). The build over the dump with the APK:
  package `19` 23 textures, 1 of 24 skipped (`E86DF43167CA2143`), as before; only `19_0.db` changed
  against the room-perks build.
- **Device: pass.** Root push of package `19` (hashes match the build), game started, notice closed,
  "Click to Enter Game": the lobby's button reads **START GAME** in the cream event art over "Super Weekend
  Perks Are Here!" (`lobby-button-before-after.png`). No crash, no repair. The 超级周末 → SUPER WEEKEND
  flash was not caught between 1.5 s screenshots, so it is verified offline only.
- **PC edition:** the PC per-install catalog ports this atlas with `codec="bc7"` and draws the same
  labels where the installed sprite table carries them. The PC copy's table carries both sprites at the
  phone's rects. `--pc-selftest` on `C:\scratch\pc-edition-02\game`: `ok: true`, 49 assets patched in
  English and 50 in Indonesian, as before (the atlas was already patched). No PC cycle: not seen on screen.

## 2026-11-21 — The ready atlas: a dropped sprite left out instead of refusing; CANCEL READY device pass

Redmi Note 9 Pro `ebad528e`, rooted, game data 1.11.0.2, English, Super Weekend live. The user's
decision: amend ADR 0006 so a region whose sprite the device's table dropped is left out.

- **Symptom.** In a Ranking room, the user ready, the room's button read 取消准备 over "Super Weekend Perks
  Are Here!" (`evidence\room-cancel-ready-crop.png`). It is the ready atlas `E86DF43167CA2143`'s
  `cancel_ready` (`Image_1489283173`), which the build refused whole: its sprite table (`9F240FDA0FA58988`,
  182 sprites) has no `Image_1585869273` (`confirm_choice`). `cancel_ready` (1,16) and
  `waiting_for_players` (608,1) are still there at the catalog's own boxes and size.
- **What sits in CONFIRM CHOICE's place.** `Image_1495219937`, the 超级周末 sprite, at (608,106)-(980,208),
  CONFIRM CHOICE's old box; its pixels differ from the lobby atlas's by a mean of 8/8/8/1. It lies inside the
  old offset port's footprint, so with no restoration crop an input carrying that damage kept the old
  English there: `check_graphics.py --game` measured 3866 blocks, decoded mean 3.98, against clean input.
  Drawing the lobby's SUPER WEEKEND over its whole box (`ATLAS_LABELS["E86DF43167CA2143"]`) brings that to
  2198 blocks at mean 0.019, the same agreement as the other atlases.
- **Code.** `port_atlas` skips a region the table lacks; a resized region, a missing table, or no region
  and no label left still refuse. The fast offset path is taken only when every region is present.
  `check_graphics.py`: `[7]` drops `confirm_choice` from the catalog layout (the others still port, within
  `BLOCK_MATCH_MEAN` of the full port), and a table with none of the regions or a resized one refuses;
  `[10]` now expects a missing Career region left out; `skip_reason` no longer counts a missing sprite.
- **Offline.** `check_graphics.py --game` on the 1.11.0.2 dump: all checks passed, 238 ported, 3 ported by
  sprite, 1 replaced, 1 spliced, 0 skipped. The build: package `19` 24 textures translated, none skipped.
  `atlas_sprites.py labels --check` passes.
- **Device: pass.** Package `19` without the ready atlas's SUPER WEEKEND label (the build before that
  addition) pushed as root, hashes matched; in the same room, ready, the button reads **CANCEL READY**
  (`evidence\room-ready-small.png`). 2026-11-22, the user's report on the same build: **WAITING FOR
  PLAYERS** and **SUPER WEEKEND** show on screen. That build carries the lobby atlas's SUPER WEEKEND but
  not the ready atlas's, so the SUPER WEEKEND seen is the lobby's login flash; the ready atlas's label is
  verified offline only.
- **PC edition, offline:** `--pc-selftest` on `C:\scratch\pc-edition-02\game`: `ok: true`; the per-install
  catalog patches 50 assets in English and 51 in Indonesian (49 and 50 before), with no texture refused:
  the PC table lacks the same sprite. No PC cycle.

## 2026-11-21 — Room: Lineup and Settings clear of their icons, one size for the friend panel tabs

- **Seen:** phone screenshot, data 1.11.0.2, English, 2400 x 1080, the match room. Bottom left, the
  Lineup and Settings icons sit under the first letters of their names. Top right, the friend panel's
  tabs read Friend, Recent and Team at full size and "Recommend" at roughly 20.
- **Cause** (Lua in package `10`, both scripts in the 1.11.0.2 override and stored with CRLF line
  endings; prefabs read from the phone's package `19` with `unity_text.SerializedFile`):
  - `UIPVPRoomLeftDown_NormalClass` (`29FE6D03415A0971`), prefab `UIPVPRoomLeftDown_Normal`
    (`381C56013262A1B3`): `BtnGroup` is a horizontal layout (spacing 20) under a content size fitter;
    each button is a 200 x 104 cell with a `LayoutElement` (preferred width 200). `Img_EmbattleEnter`
    (75 x 72) is centred at x -43.5 and `Img_Setting` (84 x 82) at -45; `Txt_Embattle` and
    `Txt_Setting` are 33-point labels sized by a content size fitter, centred at x 18. Two Chinese
    characters span x -15 to 51; an English name centred on 18 starts inside the icon.
  - `UIPVPRoomNestedRecommendTabItemClass` (`7C2AE97D11BD7B4F`, override only), prefab
    `UIPVPRoomNestedRecommendTabItem` (`86546979A75C9A8B`): `Txt_Title` fills a 146 x 40 item with
    best fit (max 33, min 1, wrapping). `UIPVPRoomNestedRecommend`'s `List_Tab` (518 wide) is a
    horizontal layout that splits its width evenly, about 130 a tab on the screenshot.
- **Change:** two `SCRIPT_EDITS` entries. The room buttons pin each name's left edge at its centre less
  one font size (where the Chinese starts) and grow the cell by what the name needs to end 30 units
  before the divider, moving the icon and name left by half the growth; run when the buttons are shown
  and again on the next tick. The tabs turn best fit off and set every name to the largest size at which
  each of the four names fits the tab's own width less 8 (never below 16). Anchors occur once in the dump's override copies (`D:/scratch/event-room-line/device/game`,
  1.11.0.2); the prime `29FE6D03415A0971` takes only the helper, unused. The edited scripts compile
  (Lua 5.5, `lupa`).
- **On the phone** (1.11.0.2, rewritten package `10` pushed in place through the access APK, normal APK
  reinstalled):
  - First push: Lineup and Settings clear of their icons, the room bar wider. Tabs unchanged.
  - Probe 1 and 2 (visible markers in the tab names, since Lua `Debug.LogWarning` never reaches logcat on
    this build): each tab item sits in a cell of its own, so a group found through the parent held one
    tab; `List_Tab` ignores a `LayoutElement` width and keeps every cell at 129. Changed to measure all
    four names (`RoomRecommendTabFriend`, `…Recent`, `…Player`, `…Room`) on each tab against its own
    label width less 8, then restore the tab's own text.
  - Final push: Friend, Recent, Recommend and Team at one size (about 20); Lineup and Settings still clear.
    Package `10` hashes on the phone: `10.db` `33507622…`, `10_0.db` `8daf3cef…`.
  - Two access installs failed with `INSUFFICIENT_STORAGE` until the phone was rebooted (a failed
    streamed install held about 2 GB).

## 2026-11-21 — Lobby Menu panel: one size for the entry names

- **Seen:** phone screenshot, data 1.11.0.2, English, the lobby Menu panel. Custom, Backpack, Combine,
  Mail, Season, Spectate, Briefing, Guide and Video read at full size; "Achievement", "Encyclopedia" and
  "Announcement" each shrank to its own smaller size.
- **Cause:** `UILobbyMenuLittleItemClass` (`D752489AB26CEFC8`, package `10`, in the override; LF line
  endings), prefab `UILobbyMenuLittleItem` (`52615AAB6C452819`, package `19`): each entry is a 195 x 240
  cell, its name `Txt_UnLockName` a 150 x 44 best-fit box. `UILobbyMainMenuClass`'s `menuRootTimiList`
  holds every entry, four to a row, with blank fillers.
- **Change:** one `SCRIPT_EDITS` entry. Each entry records its name once set (a filler clears its record)
  and refits every recorded entry: best fit off, overflow on, every recorded name measured at the prefab's
  largest size, all set to the size at which the widest fits the cell less 12 (never below 16). Anchors
  occur once in both the prime and override copies; both edited copies compile (Lua 5.5, `lupa`).
- **On the phone** (rewritten package `10` pushed in place through the access APK, normal APK
  reinstalled; `10.db` `7fd52489…`, `10_0.db` `378b2da2…`): all twelve names at one size, about 22, none
  reaching a neighbour. The room edits on the same build were untouched.

## 2026-11-21 — Chessplayer page: wider tabs, sort toggle clear of the back title

- **Seen:** phone screenshot, data 1.11.0.2, English, the Chessplayer page's Combat Power tab. The tab
  names "Chessplayer" and "Combat Power" ran into each other; a dim "Sort by Combat Power" sat under the
  "‹ Chessplayer" back title.
- **Cause** (`UILordListClass`, `428AF2481FE35A3A`, package `10`, in the override, LF; prefabs from
  package `19`):
  - The tabs are a `TimiMenu` (`TabList`, in `UILordList`) of `UILordTotalPowerPaageItem` items
    (`40090008899DA31A`): 197 x 69, name boxes 76 (selected) and 152 (not) wide, the underline stretching
    with the item. `WidgetCommonLine5`, the grey line under them, is 394 wide.
  - The toggle (`WidgetCommonCheckWithLeftTitle` in `UILordCombatpowerList`, `835EF33C7D9684AE`) is
    right-pivoted inside a `Check` group whose left edge, a divider, is where the Chinese back title
    (`UIFullScreenViewTemplate_Back`'s `title`) ends.
- **Changes on the phone, in order:**
  1. Tab names shrunk to fit their cell, measured against the nearest box with a width: that was the
     76-unit name box, so both names fell to 16. Toggle moved past the title: correct.
  2. The user asked for wider tabs and bigger names, with the sort label smaller: tabs widened to the
     longer name plus 40 units a side, kept centred, pushed right only to stay 40 units clear of the
     toggle; label at 80%. Names right, but the grey line sat about 100 units right of the tabs (moved
     by the tabs' offset, from a different left edge).
  3. Line set to the tabs' measured edges in its own parent's space. On this run the label had shrunk
     again and the toggle and tabs had crept right into the total power: the prefab values were kept in
     weak tables keyed by the Lua wrapper, which can be collected, and the next pass read the moved
     layout as the prefab's.
  4. Values keyed by `GetInstanceID()` instead, plus a rerun half a second after opening. Steady after
     leaving and reopening the tab: tabs at full size with the line under them, toggle after the
     title. The same weak-table keying in the room-button edit (`29FE6D03415A0971`) changed with it.
  5. The user saw the tabs centred on the first visit to the Chessplayer page, then moved right once
     Combat Power had been opened, and stay there. The Combat Power page is inactive until first
     shown, so its toggle had no laid-out width and nothing pushed the tabs. The toggle's width is
     now its widest label plus 64 units (box and gap, from the prefab's unselected state), measured
     before layout. The user confirmed the tabs keep the Combat Power position from the first visit.
- Package `10` on the phone, rebuilt from the original with all four 2026-11-21 edits: `10.db`
  `1e515be3…`, `10_0.db` `20d7c307…`.
- **Open:** the older lobby and Card-screen edits keep prefab sizes and positions in the same kind of
  weak table (`_lobbyMenuSpacing`, `_lobbyMenuButtonX`, `_lobbyBtnNameSize`, `_campTabNameSize`); not
  seen to drift.

## 2026-11-22 — Match-end ranking screen: tab cells wide enough for their names

- **Seen:** phone screenshot, data 1.11.0.2, English, the match-end ranking screen after a ranked game
  won (1st, so the Championship tab shows). Top right, "Lineup Combine", "Post-game social" and
  "Championship collection" overlap, the last running off the screen edge.
- **Cause** (Lua in package `10`; prefabs read from the dump's package `19` by their object tables):
  - `UISettleBattle_OSGClass` (`915E19AB90FFA1D9`, in the 1.11.0.2 override, LF) builds the tabs in
    `RefreshTimiMenuOptions` from `PvpSettleBattleTabName_*` keys (`阵容组合`, `赛后互动`, `夺冠收藏`, and
    `支持详情` in an apex room).
  - Prefab `UISettleBattle` (`711122B83B6963AA`): `List_Tab` is anchored top right (pivot 1, 0.5, x -12),
    538 x 60, a `TimiMenu` with a horizontal layout (middle right, spacing 53) under a content size
    fitter. Its left neighbour, the Feedback button (`Btn_Problem`, 155 wide), ends near x 850 of a
    2322-unit top bar; the tab bar starts near 1772.
  - Item prefab `UIPVPSettleBattleTabItem` (`4B32E2DF1E5D842D`): 144 x 60; `Select`, `SelectTxt`,
    `UnSelectTxt` (144 x 44) and the underline `Img_PvpSettle_ToggleLine` (144 x 6) are centred and
    144 wide, so a longer name overflows into its neighbours.
- **Change:** one `SCRIPT_EDITS` entry. After the tabs are set (and on the next tick and 0.5 s later),
  every active item turns best fit off and widens itself, and each centred child of the item's width, to
  its own name plus 24 units a side, at the prefab's size; the layout grows the bar left. If the bar
  would come within 40 units of the Feedback button, all names shrink by one factor (never below 16).
  Prefab sizes and widths are kept by instance id. Both anchors occur once in the dump's override copy;
  the edited script compiles (Lua 5.5, `lupa`).
- **Open:** not yet on a phone.

## 2026-11-22 — Match-end All Things Moment tip: the server's highlight title

- **Seen:** the same screenshot, bottom centre: "五连绝世无人能挡, tap to Generate All Things Moment report".
- **Cause:** `ICreateSDKServiceClass` (`CC55DC213C5C6913`, package `10`, in the 1.11.0.2 override, CRLF)
  builds the tip in `HandleBattleCanGenerateVideoReportNTF` as `data.Response.BubbleText` (the server's
  highlight title) joined to `WanXiangReportShareTips` (`，点击生成万象战报`, translated), or
  `BubbleTextDefault` alone. A search of every package of the dump for `无人能挡` finds only a skin's
  story line, so the titles exist in no asset and no catalog table.
- **Change:** a `SCRIPT_EDITS` entry routes both through `_hokaceMomentTip`, which looks the title up in
  `_HOKACE_MOMENT_TITLES`; `rewrite_script` declares that table at the top of the script from
  `SCRIPT_TRANSLATIONS`, translated by the run's catalog (the pair is a new section of
  `resources/catalog_supplement/texts.json`: "Unstoppable Legendary Penta Kill", "Legendary Penta Kill tak
  terbendung"). An unknown title or default with Chinese in it, while the tip is translated, is dropped
  and the tip shows alone, capitalised. Anchors occur once in the dump's override copy; the edited
  scripts (English and Indonesian) compile, and a Lua run of the helper with a stubbed `Localize` gives
  "Unstoppable Legendary Penta Kill, tap to Generate All Things Moment report" and, for `四连绝世`,
  "Tap to Generate All Things Moment report" (Lua 5.5, `lupa`).
- **Staged with the tab edit:** package `10` from the 2026-11-21 phone build (`1e515be3…`,
  `20d7c307…`) with both scripts rewritten in English: `10.db` `b0838caf…`, `10_0.db` `68277bf1…`
  (`D:/scratch/settle-tabs/stage/10`).
- **Open:** not yet on a phone; other highlight titles join the table as they are seen.

## 2026-11-22 — Room perk line: the `，` joiner

- **Seen:** the PR #49 device cycle (1.11.0.2, English) read "Double Diamonds from card flips 2/3，Shared
  Score with no Intimacy limit": the perks bin translated, the joiner Chinese.
- **Source:** `UIPVPRoomClass:RefreshSettleAddBenefitTip` (`31A01EDC4D72FCCE`, package `10`, the
  1.11.0.2 override's own copy, LF) joins the perks with a literal `"，"`, once per benefit set and once
  across sets. A `SCRIPT_EDITS` entry swaps both for `", "`.
- **Offline** (`D:\scratch\event-room-line\joiner`, the 1.11.0.2 dump plus its APK): the build writes 10
  extra assets in package `10`; the script's newest slot decodes to 42 934 bytes with both joiners `", "`
  and none `"，"`; a second `rewrite_script` changes nothing. Not compiled (no `lupa` in `.venv`).
  `qts_relocate.read_raw` over the staged package, without `qts_relocate.install_btree_slot_map()` first,
  returns a superseded slot of a relocated script (the rank title edit reads unedited the same way); the
  staging contract names that call for exactly this reason.
- **Open:** not yet on a phone.

## 2026-11-22 — ACE Quick Match: the mode's copies of the card tables

- **Seen (user's report):** in an ACE Quick Match (万象速决) every card and text read Chinese, though the
  cards are the normal match's.
- **Source:** the mode (`OSLab10GameplayClass`, the PVP flow under its own gameplay state) reads two text
  tables in package `1` the catalog does not list, so `_drop_uncatalogued_tables` left them Chinese on
  every run: `39E980368CABE4A4` (card names and effects, 8211 rows, 3064 distinct strings; 3051 shared
  with `C13DF45E3492CA0C`, `9C4EC654D5454B46`, `9799DF91AB4F4FA3`, `23C9A9DEBB3BF40C`) and
  `FABFEBEB801B5CD9` (Chessplayer, faction and mode texts, 4102 rows, 3216 distinct; 3212 shared with
  `42E8DB43608C2FF1`, `04F21C6735D0D555`, ...). Dump: the 1.11.0.2 phone pull,
  `D:\scratch\event-room-line\device\game`.
- **Change (the user's decision):** `catalog_updates.MODE_TABLE_COPIES` lists both; `engine_hooks`'
  catalog load adds them to `table_hashes` after the supplement. The 16 strings only the copies hold
  (13 and 3: 快速模式, 屯田令, 烽火令, 磐石灵药, 扶摇研读会, four Fleeting and Temporary Level card texts, the
  mode's rules) are a new supplement section in both languages; all 32 pass `validate_translation` and
  the supplement's markup check. After it, both tables resolve with 0 missing strings in both catalogs.
- **Offline** (`D:\scratch\quick-match-tables`, the dump plus its APK, both languages): `tables` 109 → 111,
  `unknown` 0, 6 uncatalogued tables left (8 before). Read back with `install_btree_slot_map`: same row
  keys; `39E98036…` 8208 of 8211 rows changed, `FABFEBEB…` 3901 of 4102; Chinese left only inside the two
  `{推演战术:-5}` / `{推演高级战术:-10}` placeholders the catalog's own rows keep. Indonesian package `1`
  drops 70 assets and relocates 82 tables; unchanged `master` on the same dump drops 70 and relocates 81
  (its run then stopped on a full disk, after package `1`).
- **Open:** not yet on a phone; the PC edition takes the same catalog load, not checked there.

## 2026-11-22 — Older Lua edits: prefab values kept by instance id

- **Change:** the Card faction tabs (`_campTabNameSize`), the lobby buttons (`_lobbyBtnNameSize`), the
  lobby top-bar spacing (`_lobbyMenuSpacing`), the Menu button offsets (`_lobbyMenuButtonX`), the room
  tabs (`_roomTabNameSize`) and the Menu panel (`_mainMenuNameSize`) now key the prefab's value by
  `GetInstanceID()` in a plain table, closing the open note in the Chessplayer entry above. A weak table
  keyed by the Lua wrapper loses the value when the wrapper is collected; the next pass then reads the
  value it set (best fit already off, a position already moved) as the prefab's, so names could shrink
  step by step and the Menu button parts creep right by 36 units at a time. `_lobbyBtnItems` and
  `_mainMenuNames` stay weak: they only list live items.
- **Staged from the phone's package `10`** (`1e515be3…`, `20d7c307…`): the six scripts re-keyed by the
  same text change in place (they already carried the old edit); for the four with a pristine copy in the
  dump's override (`2C5B589676763044`, `FC07FFAAB85F0418`, `7C2AE97D11BD7B4F`, `D752489AB26CEFC8`) the
  result equals a fresh `rewrite_script`; `A7D00B2D657BB71F` and `EFB633FD63FC35CF` are prime-only. Plus
  the tab and moment-tip edits from pristine. All eight compile (Lua 5.5, `lupa`). `10.db` `b0838caf…`,
  `10_0.db` `81e16c43…`.
- **Pushed** as root (no APK), game stopped, owner and context copied from the cache folder, `Watchdog`
  cleared. A first attempt ran from Git Bash without `MSYS_NO_PATHCONV=1`: the device path was rewritten,
  `adb push` failed, and `cat missing > 10.db` truncated `10.db` to zero bytes before `set -e` stopped
  the script. The second attempt verified both files' hashes in `/data/local/tmp` before writing.
- **On the phone** (Redmi Note 9 Pro, 1.11.0.2, English): the game loads; the lobby's Menu button,
  divider and top bar sit where the 2026-11-21 build put them and stay there after the Menu panel is
  opened and closed (no 36-unit creep); Chessplayer, Card and Lineup at one size; the Menu panel's twelve
  names at one size; the Card screen's faction tabs at one size with "Three Kingdoms" clear of Zhulu
  Plateau. The match-end ranking tabs and the All Things Moment tip need a finished ranked match and are
  not yet seen.

## 2026-11-22 — Career and Chessplayer detail spacing

- **Seen before the fix** (Redmi Note 9 Pro, 1.11.0.2, English, 2400 × 1080). Career's four tabs used
  different sizes, and Match, Like, and Days were much smaller than their counts. The Chessplayer
  detail tabs clipped and overlapped. Difficulty ran into the tags, the skill captions touched, and
  the Combat Power value ran into its info icon.
- **Measured** from the phone's package `19`. Career tab cells are 196 units wide, with selected
  labels in 76-unit boxes. Each stat button is 190 units wide. The Chessplayer tab and difficulty
  rows are 460 units wide. Placing the Career number and unit in separate text fields left the
  three-digit Match count touching its label. Drawing the pair in one text field keeps the gap after
  the count and uses the prefab's localized title. The stat renderer drew the pair about 20 units
  left of the divider midpoint even after moving the text rect. A transparent inset centered the
  visible text without affecting the original buttons. Measuring all three pairs together lets
  the longest label or count set one font size for the row.
- **Staged** the three Lua edits against the phone's package `10`. All three compile, survive a
  package read-back, and match the bytes staged from the 1.10.1.2 dump with the English and
  Indonesian catalogs. A hash-verified backup of the phone's package was kept before testing.
- **Seen on the phone** with the final package. The four Career cells grew from 196 to 252 units so the
  tabs could use larger type at one size. The selection line follows the wider cells. Match,
  Like, and Days use the same font size, sit between their dividers, and stay aligned after switching from Overview to
  Record and back. On Qiao Xi,
  Overview, Skill, and Combat Power align on one row. The difficulty indicators, tags, and skill
  captions have room, and the Combat Power value clears its info icon.

## Career Activate Privilege icon

- **Measured** in prefab `BEED2E58FA20B08A`. The QQ and WeChat icons had fixed positions sized for
  their original labels. The Lua edit in `89729889DF8FCE3B` places the right edge of the icon 12
  units before the translated label and makes the icon receive taps for its parent button.
- **Verified on the Redmi Note 9 Pro (1.11.0.2, English, WeChat)**. The icon clears Activate Privilege,
  and tapping either opens the information popup. The QQ branch was checked against its prefab.
  Both catalogs staged the same Lua bytes as the installed package, and the script compiled and
  passed read-back.

## 2026-11-22 — Encyclopedia mode tabs

- **Measured** in package `19`. The Encyclopedia prefab (`679B314F0818AEBD`) gave each mode a
  272-unit tab. The Lua edit (`FE5A2BCACD864638`, package `10`) gives both labels a font size of 38
  and widens both tabs to fit the longer label, with at least 48 units of space per label.
- **Verified on the Redmi Note 9 Pro (1.11.0.2, English, 2400 × 1080)**. ACE Tournament and
  Diamond Frenzy fit on one line with a visible gap. Tapping each tab changes the page and moves
  the underline. Both catalogs staged matching script bytes. The script compiled, passed package
  read-back, and produced the same bytes when patched again.

## 2026-11-22 — Contract: Resonance description

- **Seen on the Redmi Note 9 Pro (1.11.0.2, English)**. The Diamond Frenzy Encyclopedia card
  preview joined “1 person” to surrounding words. The corrected description fits in four lines
  and explains how Heroes on the player's board and Contract Heroes gain Levels.
- **Staged** the two catalog forms of the effect, with and without the series heading. Both
  catalogs staged the corrected body in the four matching tables in package `1`. The updated
  phone package passed read-back and was backed up before installation.
- **Series heading**. The translated `Txt_OSHType` sits over Chinese text in the `UICardBP` capture
  layer. Disabling `Icon_Capture` removed the duplicate and the card artwork together. The phone
  test restored the capture layer and kept the description fix.

## 2026-11-22 — Encyclopedia Talent Card series headings

- **Measured** `UICardBP` (`7AD07A6D06BFE0DF`, package `19`). The series row is 373 × 33 units.
  The preview's separate art layers rendered blank when enabled in place of the capture. The Lua
  edit (`5471D39F4D9063ED`, package `10`) puts a 44-unit-tall background behind the localized
  text. It matches the colors sampled above and below the series row, fades at all four edges,
  and stays opaque over the Chinese glyphs. It widens for longer headings.
- **Verified on the Redmi Note 9 Pro (1.11.0.2, English)** with Central Plains Strategy, Leverage,
  and Contract: Resonance. Starting Lineup Series, General Series, and Contract Series display
  without overlap. The gradient follow-up was checked on Central Plains Strategy and Contract:
  Resonance. Both catalogs staged Lua bytes matching the installed package and the edit passed
  compile, read-back, and idempotence checks.

## 2026-11-22 — Secret Technique titles in the ACE Tournament hand

- **Seen on the Redmi Note 9 Pro (1.11.0.2, English):** Wu Feng's card read 为我所用 in the
  practice match hand and **MAKE IT MY WAY** in the Encyclopedia. Matching the screenshot to all
  1,471 textures of the same size in package `15` identified `FEE257279B978F15`. Its Chinese title
  is part of the card's 404 × 564 ASTC image. The APK has no package `15`.
- **Measured:** 32 named faces and one blank face share the Secret Technique footer and card art
  style. Each named face matched its Chinese title sprite from package `19`. Their source bytes
  were identical in the 1.10.1.2 pristine dump and the 1.11.0.2 phone copy.
- **Staged offline:** both catalogs wrote all 32 faces and the staged package read each back at its
  expected translated hash. Reapplying the edit preserved those bytes and a changed source was
  refused. The isolated device-cycle output staged only the 32 faces and kept the original index.
- **Verified on the same phone in ACE Tournament Battle Simulation:** Wu Feng's **MAKE IT MY WAY**
  appeared in English when earned, in hand, and when tapped to zoom.

## 2026-11-22 — Windows patch 1.11.2.1 desktop workspace and simulated PC update

- **Inputs:** a separate copy of PC game data 1.11.0.2 from launcher 26111.0.4.30004. The normal
  process guard refused a job while the installed launcher was open. The offline runner bypassed
  the name-only process checks for the isolated copy, which it never launched.
- **Desktop:** English rendered at 1040 × 660 and Indonesian at 620 × 560. The narrow layout
  stacked Setup below the actions. Verified keyboard focus, long folder paths, update actions
  and return to the phone view. The rebuilt executable passed all 18 smoke checks.
- **Game copy:** installed English, replaced one patched file with its original bytes and checked
  that Install and Remove refused the mixed packages without writing. Replaced the remaining patched
  files with their originals to simulate a complete launcher replacement, then reapplied in Indonesian.

  | Step | Verdict |
  |---|---|
  | English install | Check reported English installed. |
  | Partial replacement | Check reported Partly installed. The two refusals left package hashes unchanged. |
  | Complete replacement | Check reported Replaced by an update. |
  | Indonesian reapply | Check reported Bahasa Indonesia installed. |
  | Remove translation | Every package returned to its original SHA-256. |

  `LocalFileList.json` retained its bytes and the listed file sizes held throughout. A live launcher
  update and in-game verification still need a PC cycle.

## 2026-11-26 — Faster PC Check

Timed the English status job from source on a separate copy of PC game data 1.11.0.2.

| Check | Previous | Window path |
|---|---:|---:|
| First check of the untranslated copy | 177.4 s | 41.1 s |
| Saved install fixture, 16 package files totaling 4.2 GB | 41.0 s | 6.4 s |

The first detailed check spent 139.6 s building the per-install catalog. The scan found 248,344
strings to translate and 32,617 already English with either catalog. The saved install fixture
used the actual package bytes and a synthetic state record. The detailed check reused its catalog
and the window's child verified every saved hash. A same-size edit with the original modification
time still changed the status in the fixture. No game files were patched for this measurement.

## 2026-11-26 — Streaming the Windows USB pull

The same local Python child emitted a 128 MiB plain tar (eight 16 MiB package files) for both
changed-pull paths. The old path saved the tar, extracted the batch, then hashed each extracted
file. The streaming path hashed each file while writing it. Runs alternated order, used fresh
output folders on the Windows temporary drive and verified identical digests.

| Producer | Runs per path | Previous median | Streaming median |
|---|---:|---:|---:|
| Limited to 32 MiB/s | 3 | 4.575 s | 4.069 s |
| Uncapped local child | 4 | 0.972 s | 1.119 s |

The changed pull avoids one archive write, one archive read and one package read. This helped the
transfer-limited case. The uncapped local child was faster with the old path on this machine.
These timings measure the transfer and extraction stage. Neither physical USB nor separate HDD and
SSD installs were timed. A full replay of the 3,105,320,960-byte saved 1.10.1.2 device archive
matched all 790 device package digests and reproduced the backup at its original SHA-256.

## 2026-11-26 — PC BC7 mode 7 in Rust (`crates/hok_bc7`)

- **Inputs:** a copy of PC game data 1.11.0.2 (launcher 26111.0.4.30004): packages `0 1 10 15 19`,
  `LocalFileList.json`, `WXQ.exe` and `WXQ_Data\Plugins\x86_64`, copied from the installed game to
  `D:/scratch/pc-bc7-rust/game`. Nothing ran against the installed game. Python 3.12.10, etcpak
  0.9.15, texture2ddecoder 1.0.6, Rust 1.99.1 with PyO3 0.30.1 (abi3, x64 MSVC). CPU: Intel Family 6
  Model 154 (12th-generation Core), Windows 11 Pro 26200. Patcher `VERSION` 1.12.1.1.
- **Two float details the port had to copy.** Python 3.12's `sum()` over floats uses Neumaier
  compensation. Python's `x ** 2` calls the C runtime's `pow`, which gave a different result from
  `x * x` on 2054 of 4,000,000 random values. The crate calls the same `pow`, with the exponent hidden
  from LLVM so it does not fold the call into a multiply.
- **Corpus** (`tools/research/bc7_corpus.py capture`, then named bc7_mode7_corpus, one instrumented cold build per language,
  Python encoder): every block that `encode_block` sent to mode 7, with its candidate, decoded pixels and
  final bytes, in `D:/scratch/pc-bc7-rust/corpus/`.

  | Language | `encode_block` calls | Reached mode 7 | Mode 7 kept | Distinct inputs | Record SHA-256 |
  |---|---:|---:|---:|---:|---|
  | English | 38175 | 8220 | 2487 | 6443 | `12c4eb10027721f6…` |
  | Indonesian | 38360 | 8178 | 2426 | 6401 | `977f17f468795f42…` |

  Mode 7 blocks by atlas, English: `0B4DA7A85D27E87A` 5828, `13C19E4E4486B31C` 1313,
  `C9F49510F2F67402` 771 (Indonesian 729) and `E86DF43167CA2143` 308. The synthetic corpus (13 hand-made
  cases plus 2000 seeded random blocks, seed 7) has 2013 records, SHA-256 `10c9bc347f881f55…`.
- **Parity:** native mode 7 gave the reference bytes and decoded pixels on all 16,398 game records and
  all 2013 synthetic ones, and `encode_block` through native gave every recorded final byte
  (`replay --backend native --final`). `check_bc7_native.py` passes with 314 blocks: both backends,
  the fallback with no extension, `HOK_BC7_MODE7=native` refused when the extension is absent, and
  ValueError on lengths 0, 63 and 65.
- **Mode 7 alone**, the game corpus through `encode_mode7` plus the texture2ddecoder decode, median of
  3: Python 51.2 s and native 1.03 s per language, **50×**. The native call costs about 190 µs a block,
  mostly in `pow`.
- **Cold `pc_catalog.build`**, unprofiled, each run in its own process with a fresh work folder,
  medians of 3 (`time-build`), in seconds:

  | Language | Python total | Native total | Python atlases | Native atlases | Warm re-run |
  |---|---:|---:|---:|---:|---:|
  | English | 80.3 | 27.7 | 78.5 | 26.0 | 0.04 |
  | Indonesian | 77.9 | 30.9 | 76.1 | 29.1 | 0.04 |

  That saves about 50 s a build, 2.9× for English and 2.5× for Indonesian. The 2026-11-20 English
  profile spent 174 s in mode 7. This copy's unprofiled Python build took 80 s, so the historical
  139 s saving does not carry over.
- **Catalogs:** all six cold builds per language (three Python, three native) staged the same 63
  English and 64 Indonesian patched assets. None were refused, and the inputs and package records
  matched. Every payload and the decompressed `catalog.json.gz` are byte-identical. The gzip file
  itself differs from run to run only because its header stores a time, in either encoder.
- **Frozen exe:** `--smoketest` passes with `bc7 native mode 7`. It encodes a fixture block that
  reaches mode 7 and keeps it, checks the native call count and compares the bytes with the Python
  reference. The exe was 63,924,872 bytes, and `hok_bc7.pyd` is 198,144 bytes. The previous build of
  the same day was 63,976,395 bytes, but from a different working tree, so the size change is not
  attributable.
- **Frozen `--pc-selftest`** on the copy: `ok` in both languages, in 13 min 26 s. English took 334.7 s,
  with 301 graphics and no atlas skipped. The copy first needed `WXQ_Data\Plugins\x86_64`, because
  the engine loads QtsVFS from it. `check_graphics.py` passed every section in 92.6 s, against
  136 s on 2026-11-20.
- **Verdict:** ship native mode 7, with the Python reference kept for source runs without the
  extension. Not run: the PC cycle on the installed game, and `check_pc_install.py` on the copy.
  Their staged catalogs are byte-identical to the Python encoder's, so the install path sees the same
  bytes.

## 2026-11-26 — PC BC7 modes 6, 5 and 4 in Rust (`crates/hok_bc7`)

- **Inputs:** the same PC game data 1.11.0.2 copy as the mode 7 port (`D:/scratch/pc-bc7-rust/game`),
  the same machine and toolchain (Python 3.12.10, etcpak 0.9.15, texture2ddecoder 1.0.6, Rust 1.99.1,
  PyO3 0.30.1). Patcher `VERSION` 1.12.1.1. Work folder `D:/scratch/pc-bc7-search/`. Ticket
  `.scratch/pc-bc7-search/`.
- **Where the time was:** an unprofiled cold English build with native mode 7, each phase timed,
  took 33.9 s. `encode_block` took 21.3 s, of which etcpak was 1.1 s. Package slot maps
  (`wxq_patch.qtsvfs`, upstream runtime) took 6.9 s and writing the stage 2.5 s. The rest of
  `encode_block` was the Python modes 6, 5 and 4, about 18 s.
- **Change:** the whole search past etcpak runs natively (`hok_bc7.encode_search`). All four modes
  share one ported line fit. `round()` rounds half to even, alongside the Neumaier `sum()` and C `pow`
  already matched for mode 7. `HOK_BC7_MODE7` became `HOK_BC7_ENCODER`.
- **Corpus** (`tools/research/bc7_corpus.py capture`, one Python-encoder cold build per language):
  every block `encode_block` searched, with the final bytes and each mode's reference block and
  decoded pixels.

  | Language | `encode_block` calls | Searched | Reached mode 7 | Kept 6 / 5 / 4.0 / 4.1 / 7 / etcpak | Record SHA-256 |
  |---|---:|---:|---:|---|---|
  | English | 38175 | 9054 | 8220 | 1178 / 254 / 3085 / 2023 / 2487 / 27 | `81360df81ef98584…` |
  | Indonesian | 38360 | 8990 | 8178 | 1176 / 241 / 3071 / 2032 / 2426 / 44 | `f43b24f2012553cf…` |

  The synthetic corpus (the same 13 cases and 2000 seeded blocks) has 2013 records, SHA-256
  `069a56d557ca7b51…`.
- **Parity:** `replay --backend native --final` matched every mode's block and decoded pixels and
  every final `encode_block` byte on all 20,057 records. That includes mode 7 again, which now runs
  through the shared fit. `check_bc7_native.py` passes with 414 blocks × 5 modes, both backends, the
  fallback with no extension, and the refused lengths and modes.
- **Search alone**, the 9054 English blocks through `encode_block`, one run each: Python 70.0 s
  (Python mode 7 included), native 1.72 s. Of the native time, 0.42 s is the etcpak block, its
  decode and its mismatch, which both backends run.
- **Cold `pc_catalog.build`**, unprofiled, medians of 3 (`time-build --encoder native`), in seconds:

  | Language | Mode 7 native (earlier today) | All modes native | Atlases | Warm re-run |
  |---|---:|---:|---:|---:|
  | English | 27.7 | 15.3 | 13.2 | 0.04 |
  | Indonesian | 30.9 | 13.3 | 11.4 | 0.03 |

  That is 1.8× for English and 2.3× for Indonesian on top of mode 7, and 5.3× and 5.9× against the
  all-Python encoder (80.3 s and 77.9 s).
- **Catalogs:** all three cold builds per language staged the same 63 English and 64 Indonesian
  patched assets. All 462 staged files, with `catalog.json.gz` compared decompressed, are
  byte-identical to the mode-7-only native build from earlier today.
- **Frozen exe:** `--smoketest` passes with `bc7 native search`. Its fixture block runs modes 6, 5, 4
  and 7 natively and keeps mode 7. The exe is 63,948,011 bytes, 23,139 more than the mode-7 build.
  `hok_bc7.pyd` is 248,320 bytes. `check_graphics.py` passed every section in 59.1 s, against 92.6 s
  with only mode 7 native.
- **Frozen `--pc-selftest`** on the copy: `ok` in both languages, 301 graphics each, no atlas
  skipped, the same counts as the mode-7 build. One run each: English 466.1 s and Indonesian
  445.2 s, against 334.7 s and 395.0 s earlier today. The engine (`wxq_patch`) takes nearly all of a
  selftest, and the catalog it stages is byte-identical, so the slower run says nothing about the
  encoder. Its cause was not investigated.
- **Verdict:** ship the native search, with the Python reference kept for source runs without the
  extension. Not run: the PC cycle on the installed game, and `check_pc_install.py` on the copy. The
  staged catalogs are byte-identical, so the install path sees the same bytes.

## 2026-11-26 — Where the Android snapshot step spends its time

Patcher 124 (master `092445c`) on Redmi Note 9 Pro (SM7125, Android 15), Root shell provider, game
data 1.11.0.2: 798 files, 3,384,820,433 bytes under `packages/` and `Watchdog/`. The run resumed at
step 4 and stopped at the build ("cannot rebuild its untranslated game files"; package 10 still holds
a hand-installed probe layout), so the build and install are not timed here.

| Part of "Saving complete game data and Watchdog snapshot" (309.7 s) | Time | Full passes over the 3.4 GB |
|---|---:|---:|
| `unpack_snapshot_stream`: tar from the game, written, hashed, fsynced per file | 91.7 s | 1 live read, 1 write |
| `validateLayer` in `takeSnapshot`, before the rename | ~31 s | 1 live |
| `validateLayer` again in `snapshotStage`, right after | ~31 s | 1 live |
| `checkpoint_identity`: `verify_snapshot`, engine tree, APK | 52.4 s | 1 private |
| `snapshot_checkpoint` (publish): `tree_manifest`, `verify_manifest`, `verify_receipt` | 97.8 s | 3 private |
| `estimate_snapshot_build` | 4.7 s | 0 |

`build_checkpoint` (50.5 s before it stopped) rehashes the snapshot once more through
`checkpoint_snapshot` before staging and once with `verify_snapshot` after it.

Native floors on the same phone, caches dropped before each first pass:

| Native operation over the same files | Time |
|---|---:|
| `cat` of the private snapshot | 12.8 s |
| one `sha256sum` call over all files (twice) | 14.3 s, 13.0 s |
| one `sha256sum` per file in a shell loop, as `validateGameSnapshot` runs it (twice) | 30.7 s, 30.4 s |
| `tar cf - \| tar xf -` to `/data/local/tmp`, then `sync` | 48.1 s |

So each Python rehash pass costs about 32 s against 13 s for native hashing. The CPU reports the
`sha2` extension and the APK carries OpenSSL (`libcrypto_python.so`), so the cause is not measured
yet. Each live validation pays about 17 s for forking one `sha256sum` per file.

## 2026-11-26 — Android snapshot step after the three hashing changes

The same phone, game data and stopping point as the entry above (package 10's probe layout still
stops the build), with a debug build of master `092445c` plus the three changes in
[patch-speed](features/patch-speed.md) ("Snapshot hashing"). One run, a fresh snapshot each time.

| Part | Before | After |
|---|---:|---:|
| `unpack_snapshot_stream` | 91.7 s | 88.2 s |
| Live check(s) between unpack and `checkpoint_identity` | 61.8 s (two) | 15.1 s (one) |
| `checkpoint_identity` | 52.4 s | 49.2 s |
| `snapshot_checkpoint` (publish) | 97.8 s | 1.8 s |
| `estimate_snapshot_build` | 4.7 s | 5.0 s |
| "Saving complete game data and Watchdog snapshot", whole step | 309.7 s | 160.0 s |
| `build_checkpoint` until the same refusal | 50.5 s | 1.1 s |

The refusal is the same text both times. The build and install after it are still not timed.

## 2026-11-27 — A full Android patch after the hashing changes, and the build by pass

The same Redmi Note 9 Pro (`ebad528e`, Root), after its game data was cleared and the in-game update
downloaded, with a debug build of `e0cd32a` (English). One run, completed: 414 text tables and 352
textures applied, 1 table and 0 textures skipped, 543.6 s from start to finish (18–19 min on 2026-11-18,
a different build and game state, so not a like-for-like comparison).

| Stage | Time |
|---|---:|
| Source APK copy | 35.4 s |
| Recovery material | 27.4 s |
| Unlock skip | 10.1 s |
| Snapshot step (unpack 86.7 s, `checkpoint_identity` 51.9 s, `snapshot_checkpoint` 1.9 s, estimate 5.7 s) | 160.6 s |
| `build_checkpoint` | 193.1 s |
| Build end until the first package write | 40.3 s |
| Package writes (`21_0` 14.8 s, `19_0` 6.9 s, `15_0` 5.6 s, `20_0` 4.6 s, rest small) | about 38 s |
| Installed app check | 10.0 s |
| Delta kept | 15.6 s |

The phone logs no per-pass build times, so the same build (`android_bridge._stage_translation`, the
pulled snapshot, the same APK) ran on the PC under cProfile: 133.1 s against the phone's 193.1 s.
Times by build-log line, then by function (cumulative, cProfile overhead included):

| Pass | PC time |
|---|---:|
| Catalog and language load | 4.5 s |
| Text pass (`adaptive.scan`, runtime) | about 42 s |
| Token expansion (`resource_tokens.expand_staged`) | 8.5 s |
| Package staging and relocation | 8 s |
| Texture ports (`device_extensions.extend_graphics`) | 32.7 s |
| Prime-only append from the APK (`package_rebuild.add_prime_only`) | 32.2 s |
| Extra text and the rest | about 5 s |

| Function | Calls | Time | Note |
|---|---:|---:|---|
| `adaptive.translate_table` | 511 | 33.1 s | 14.7 s of it `validate_translation`, 248,413 calls |
| `qtsvfs.parse_index` (via `QtsPackage.__init__`) | 1,313 | 13.3 s | 891 from `adaptive.discover`; each re-reads the index file |
| ASTC `compress` | 1,447 | 11.8 s | already on `ASTC_THREADS` |
| `pathlib.read_bytes` | 1,869 | 14.0 s | `english_raw` 4.5 s (314), `parse_index` 4.0 s, `expand_staged` 3.6 s (111) |
| lz4 `compress` | 648 | 4.5 s | |
| `shutil.copy2` | 212 | 3.5 s | |

Package indexes opened more than once and package bodies read again per texture are the parts this
repo's code controls; the text pass's per-row work is in the runtime bytecode.

## 2026-11-27 — The atlas block scan in Rust (`rust/stale-blocks-rs`)

- **Inputs:** `tools/research/check_graphics.py` with no `--game` (the catalogs, this repo's art and its
  recorded fixtures only; no phone, no game dump). Python 3.12.10, Rust 1.99.1 with PyO3 0.30 (abi3),
  rust-anything 5.0.1. Windows 11 Pro 26200, Intel 12th-generation Core.
- **Profile** (`rust-anything profile`): 106 s under the profiler. The scan `_reencode` runs before every
  re-encode, `_block_mismatch` over each touched block (411,184 calls) and `_premultiplied_diff` over
  each decided pixel (6,476,016 calls), took 20% of the run. rust-anything refuses to bridge anything in
  `tools/` (one 8,900-line unit with regex, monkeypatching and dynamic-code risks), so the scan moved
  unchanged into `tools/block_scan`, with one call per atlas, `stale_blocks`, so the bridge is crossed
  once per atlas and not once per block.
- **Recording:** 242 cases: 11 real calls captured from the check (whole atlases, 400 MB) and 231
  generated, 174 of them raising in Python (`IndexError` past either end or past `Py_ssize_t`,
  `ZeroDivisionError` for an image under 4 px wide). The port keeps Python's floor division, negative
  indexing and the order the errors come in.
- **Result:** `rust-anything diff` 242/242, `gate` passed (fmt, clippy, 4 tests with 13 assertions, 114
  lines for 33). `bench`: 6.54 ms to 0.28 ms per recorded call, 23.2x; `go` measured 28.4x as its callers
  call it. The whole check: 73.7 s before, 36.6 s with the native scan, every check passing on both.
- **Freeze:** `app/build_exe.py` builds the crate into `build/native/stale_blocks_rs/`; the frozen
  `--smoketest` passed "native block scan" and, with `RUST_ANYTHING_MODE=old`, failed on "the native
  block scan did not load". The Android app ships `tools/block_scan` and runs the Python scan.

## 2026-11-27 — `check_graphics.py`'s byte comparison in Rust (`rust/outside-ranges-rs`)

- **Inputs:** `tools/research/check_graphics.py` with no `--game`, the same machine and tools as the block
  scan entry above.
- **Profile:** with the native block scan on, the next hot Python was the check's own comparisons:
  `mean_abs_diff` (22%), `outside_ranges` (18%) and `sprite_diff` (4%). They moved unchanged into
  `tools/research/pixel_diff`, so rust-anything could bridge them; `go` picked `outside_ranges`.
- **Recording:** 455 cases: 247 real calls from the check and 208 generated, 106 raising in Python. Python
  reads the ranges only at a differing byte and unpacks them lazily, so the port raises the same
  `TypeError`/`ValueError` only where Python would reach it.
- **Result:** `diff` 455/455, `gate` passed (2 tests, 11 assertions). `report`: 8.9 ms to 0.18 ms per
  recorded call, 49x; `go` measured 52.2x as its callers call it. The whole check: 42.0 s with
  `RUST_ANYTHING_MODE=old`, 30.2 s with the port on, every check passing on both.
- **`mean_abs_diff`** (`rust/mean-abs-diff-rs`, its own crate: the first port's switch-on block marks the
  package blocked, so it was disabled while `go` bridged this one). 254 cases: 46 real calls and 208
  generated, 33 raising `ZeroDivisionError` on an empty left. `diff` 254/254, `gate` passed (2 tests, 4
  assertions), `go` measured 38.5x as its callers call it. Over the 46 real calls (45 MB compared): 2.0 s
  in Python, 0.037 s native. The whole check swings by about 3 s from run to run (28.2 to 34.5 s with
  both ports on, 43.3 s with both off), so the 2 s saving does not show in one run. Each crate's
  recording fingerprints `pixel_diff/__init__.py` with the other's block in it: both were re-recorded
  with `--inputs <crate>/test-inputs.jsonl` once both were on, and both gates pass. Still Python:
  `sprite_diff`.

## 2026-11-27 — Wave 1 codec checkpoint

- **Offline staging:** forced `HOK_CODECS=native`, `HOK_ASTC_ENCODER=native` and
  `HOK_BC7_ENCODER=native` for both languages on the 2026-11-25 dump and normal APK. All 16
  output hashes per language agreed after replacing the three prime source paths in each
  summary with the baseline's scratch paths. The manifests are in
  `D:\scratch\rust-port\wave1-wired`.
- **Graphics:** the final decoder matched all 26 captured ASTC decodes per language and handled
  6,144 arbitrary blocks without panicking. The forced-native `check_graphics.py` passed,
  including the unrelated-art refusal. All 105 repository PNGs matched Pillow.
- **Windows:** frozen `--smoketest` passed. The full native BC7 path matched all 20,057
  blocks in `bc7_corpus.py replay --backend native --final`, and
  `check_bc7_native.py` passed 414 blocks across five modes.
- **Android:** Gradle assembled the debug APK and verified the JVM test task. All 88 ELF
  files and the APK passed 16 KiB alignment checks. The packaged `hok_codecs` binary's SHA-256
  matched the ARM64 wheel. Android still encodes ASTC through its existing wheel until the
  device cycle.

## 2026-11-27 — Wave 2 runtime readers and table translation

- The Python 3.12 bytecode oracle matched the Rust wire readers on 3,676 generated cases and
  2,578 game cases per language. The Rust validator matched 78,258 pairs. For each language the
  table translator matched 238 calls, including staged bytes and count order.
- The QtsVFS readers matched seven indexes and seven shards, each shard with both reserved-slot
  settings. Ten synthetic position reference cases matched. Internal package hash lookup matched
  17 cases from the installed PC edition's index and synthetic data.
- Native readers and the translator were active for both staged runs on the 2026-11-25 dump and
  normal APK. All 16 file hashes per language matched after accounting for exactly three scratch
  paths in each summary. The pipeline cases took 185.0 s for English and 267.5 s for Indonesian
  while other builds and checks were running. These are replay times for this run.

### Package extraction and live slots

- `runtime_replay` matched all 200 cases across the clean mobile dump, its staged English output,
  PC package 1 and generated fixtures. The staged shards included 453 replacements for
  superseded slots.
- Five warm passes over the dump compared the new operations with the previous app hooks and
  kept all other native readers and codecs enabled. The median for the seven slot maps was
  1,116 ms in Rust and 1,435 ms in Python. Extracting 120 assets took 22.7 ms in Rust and
  25.2 ms in Python. Both measurements include the Python bridge.
- The forced-native pipeline matched all 16 baseline file hashes per language after substituting
  the three scratch paths in each summary. The runs took 154.2 s for English and 333.2 s for
  Indonesian alongside other builds. Synthetic ambiguous slots and an unreadable tree produced
  the same slot maps and fallback diagnostics through both app hooks.
- The frozen exe passed `--smoketest` with native extraction. The Android debug build and JVM
  test task passed. All 88 native libraries and the APK passed 16 KiB alignment checks, and the
  packaged `hok_codecs` binary matched the rebuilt wheel.

### The PC engine's `run`

- `hokace-core::run` matched the runtime's `adaptive.run` on all 42 steps of eight synthetic PC
  installations (`build/wave2-run`): the full status, stage, install, repair and restore cycle;
  a new shard and a removed one; a launcher list whose size went stale after an install; an
  install killed mid-swap and recovered; stale, rolled-back and escaping receipts with leftover
  `.ace-old`, `.ace-new` and engine temporaries; a receipt that will not parse; every error `_run`
  raises on purpose; a lock another handle holds; and staged files on another volume, which
  `commit` copies instead of hard-linking. Each step matched its report, its error, every host
  call and the bytes of every file left in the game, the receipts and the work folder. A second
  replay matched too.
- The first replay matched 39 of 42 steps. The three left were one receipt that will not parse:
  serde words it differently from `json.loads`. `hokace-core::pyjson` now words it as CPython 3.12's
  scanner does, and matched all 2,145 vectors Python gave (`rust/generators/json_errors.py`).

### PC package hooks

- On a scratch copy of PC data version 1.11.0.2, `pc_native_tap.py --hooks` matched Python on all
  36 calls. The JSON recordings match byte for byte after replacing the random temp folder name
  in the package 0 error. Cases include metadata output hashes, failed mounts, corrupt staged
  assets and verification across volumes.
- The Windows bridge passed Clippy and the frozen `--smoketest` confirmed that all three exports
  were active in PC jobs. The ARM64 `hok_codecs` wheel rebuilt with 16 KiB ELF alignment.
  Reports and recordings are under `build/wave2-pc-wire`.
- The first frozen PC staging check passed English and ran out of disk space in Indonesian.
  Rust verification now releases the package descriptions and QtsVFS systems it opens.
  All 36 calls still matched, and the hooked tap could delete each verification folder as soon
  as the call returned.
- The frozen retry passed `--pc-selftest` on the same scratch copy, staging seven packages in
  each language with zero skipped atlases. English took 469.1 s and Indonesian took 444.0 s.
  The report is `build/wave2-pc-wire/selftest-d/pc_selftest.json`.
- `check_pc_install.py` passed on the scratch copy in both language orders, including repeat
  installs, receipt-based switches, and restore. The package SHA-256 hashes returned to their
  originals after each restore. `LocalFileList.json` and the sizes it lists matched at every
  check. The sandbox refused the hardlink for the first commit and its copy fallback ran out of
  space. The retry used normal filesystem permissions with the game and work on the same volume.
  The log is `build/wave2-pc-wire/install-permitted.log`.

### PC package scan hook

- `runtime_tap.py --pc-hooks --stock-slots --scan-runtime` matched 30 of 30 calls against
  Python on the PC scratch copy and synthetic fixtures. Both per-install catalogs matched for
  status and materialized scans, including replacement SHA-256 hashes, fingerprints, counts,
  and skip reports. The B-tree fixtures matched in 24 of 24 calls through the hook, and the
  original mobile core replay matched 30 of 30. Only fixture paths were normalized.
- A non-ASCII package folder exercised the Python fallback. An injected refusal after a write
  confirmed that partial replacements were cleared before retry and existing files were kept.
- In one source run on the English per-install catalog, with the other native hooks active in
  both runs, the status scan took 43.13 s in Python and 30.41 s in Rust. Materializing took
  71.23 s and 39.18 s. Windows and Android builds were running during the measurement.
  Logs and recordings are under `build/wave2-scan-wire`.
- The Windows bridge passed Clippy, the frozen smoke test confirmed the scan hook, and the
  Android ARM64 wheel passed the 16 KiB alignment check. The frozen PC self-test staged seven
  packages per language and matched the previous report on counts, packages and skipped atlases.
  English took 343.3 s and Indonesian took 351.0 s. The successful run used a dedicated C: work
  folder after D: ran out of space and a retry under Windows Temp lost its staged shards.
  The report is `build/wave2-scan-wire/pc_selftest-final.json`.
## 2026-11-28 — Windows PC transaction engine

The Windows engine hook replayed all 42 steps from eight Python fixture installations against
Rust. `rust/harness/pc_run_replay.py` checks callback arguments, reports and file hashes for
status, stage, install, restore, interrupted swaps, corrupt receipts, the Python mutation lock
and cross-volume copies. The app's default launcher check separately rejected a staged size
change before commit. See `build/wave2-run-wire/replay.log`.

The rebuilt Windows EXE passed `--smoketest` with the native PC run hook. The core's 17 unit
tests passed, the Rust workspace checked all targets, and Clippy passed for the Windows bridge.
The CPython 3.12 Android ARM64 wheels rebuilt with 16 KiB alignment.

The frozen `--pc-selftest` passed on PC data 1.11.0.2. English and Indonesian each staged
seven packages. Counts, package results and skipped atlases matched the scan-only build.
The report is `build/wave2-run-wire/selftest/pc_selftest.json`.

`check_pc_install.py` passed on a separate copy of the same data with the native hook required.
Both English-to-Indonesian and Indonesian-to-English used the saved receipts. Repeat installs
kept the package hashes, and both restores returned every package file to its original SHA-256.
`LocalFileList.json` and its listed sizes held throughout. The copy's launcher config records
26111.0.4.30004. The live launcher and game cycle is pending. See
`build/wave2-run-wire/install-cycle.log`.

## 2026-11-28 — Wave 3 pipeline leaves, first two groups

`rust/harness/leaves_tap.py` recorded 21,529 calls of `languages`, `terminology`,
`catalog_supplement`, `catalog_updates`, `resource_tokens`, `axml_set_debuggable`, `axml_label`
and `broken_list`, and `leaves_replay` matched all of them against `hokace-core`
(`build/wave3-leaves`). Both shipped catalogs through the load edits match the Python-edited
catalog byte for byte: English added 2,982 supplement strings and 23 update rows and changed 1,417
Chessplayer targets among 19 terms. The inputs were the 2026-11-25 dump's staged replacements,
both of its APKs' manifests and its `BrokenList.db`, plus generated cases.

Measured on CPython 3.12.10 (Unicode 15.0): `re`'s `\w` on `str` is exactly letters and numbers
(`[\p{L}\p{N}_]`) for every code point. Rust's Unicode `\w` adds combining marks and the
joiners and drops `No`/`Nl`, which changed one English catalog string ("④chess player") until
the port spelled `\b` with Python's class.

## 2026-11-28 — Wave 3 pipeline leaves, third group

The tap now also records `config_bin`, `pb_text`, `lineup_codes` and `unity_text`
(`rust/harness/lineup_cases.py`). `leaves_replay` matched all 43,392 calls against `hokace-core`,
21,863 of them from this group (`build/wave3-leaves`). The inputs:

- the 1,185 package-1 config bins of the prime layer;
- the three lineup bins of both layers;
- the staged replacements, cut short and with bytes changed;
- generated share codes, deflate streams of every block kind, and Unity SerializedFiles.

Python reports 1,188 of the 1,191 real bins as sealed (`is_sealed`). Every lineup bin rewrites and
reseals in both translate modes. `unity_text` was checked on synthetic files only: the pipeline
reads no Unity file.

Measured on CPython 3.12.10, whose zlib is 1.3.1, on the 132 share codes the three lineup bins
carry:

- Python's `encode_code` rebuilds 129 of the 132 codes byte for byte.
- miniz_oxide at level 6 gives 6 of Python's streams, and zlib-rs at level 6, memLevel 8 gives none.
- A port of zlib's `deflate_slow` and `trees.c` (`hokace-core::pyzlib`) gives all 132, and all 228
  recorded inputs up to 300 KB.

`struct.pack_into` with an offset past the end of the buffer reports "pack_into requires a buffer
of at least …". "offset … out of range" is only for a negative offset.

## 2026-11-28 — Wave 3 pipeline leaves, last group

The tap now also records `sprite_table`, `card_titles` and `hand_card_titles`
(`rust/harness/title_cases.py`). `leaves_replay` matched all 46,429 calls against `hokace-core`,
3,037 of them from this group (`build/wave3-leaves`). The inputs:

- the 38 package-19 assets the title passes read, from the 2026-11-25 dump: the four regioned
  sprite tables, the TimiAtlas and the 33 card prefabs;
- the 32 package-15 hand cards, with the shipped `hand_titles` edits;
- cuts and changed bytes of each, 31 changed layouts, and synthetic sprite records.

The dump's `clean-game` and `game` hold the same bytes for all 70 assets, with the titles already
at their new boxes, so the real layout moves nothing there. A third layer was made from Python's
own `relayout`: each title's `was` and `now` swapped, then each card's `Title` box set back to its
recorded `was`. The real layout moves all 35 changed assets of that layer back to the dump's
bytes, byte for byte.

## 2026-11-30 — Rust PC live cycle, English passed

- Launcher `26111.0.4.30004`, game data `1.12.0.3`, `HOK_PC_WORKFLOW=native`.
- The live English install reported Installed after 949 seconds. `LocalFileList.json` kept its SHA-256 and all 1,256 listed files kept their sizes.
- The user reported that the launcher opened without issue, the game reached the lobby in English, and the card, Career and match checks were fine. Post-launch Check reported Installed English.
- Restore returned all 598 package files to their original SHA-256 hashes and preserved the launcher list and all 1,256 listed file sizes. Check reported Not installed. The user confirmed that the launcher reached Start without asking for repair after Restore. Live job results are in `build/pc-live-1.12.0.3/`.

## 2026-11-30 — Standalone PC job and Android checkpoint parity

- `pc_workflow_smoke.py --jobs` compared the Python workflow, the opt-in app entry point with Python workflow and runtime callbacks disabled, and the standalone `pc_engine job` executable. The harness copied packages 0 and 10, the installed QtsVFS DLLs and the launcher file list from game data `1.12.0.3`. All six steps matched reports, logs, saved state bytes and file hashes through English Install, Indonesian Switch and Restore. Restore returned the fixture to its original hashes. The 16 mocked workflow cases and the interrupted-recovery fixture also passed.
- `android_checkpoint_smoke.py` matched all 18 cases with Python input audit and manifest writing disabled on the Rust path. This includes receipt reuse, retained stager reports and refusals for changed input or output. `android_removal_smoke.py` matched all 22 cases with the Python update guard disabled on the Rust path, including Watchdog, Re-download and mixed restore on the November 25 package 10 fixture.
- The updated ARM64 wheel built with NDK 28.2.13676358. Gradle assembled the debug and instrumented-test APKs and passed the JVM tests. `zipalign -c -P 16 4` passed for both APKs. The debug APK contains the exact rebuilt codec binary. Rust and Python produced identical alignment reports for all 88 ELF libraries, with zero failures. Phone verification of this build is pending.

## 2026-11-30 — Android mixed-package selection and restore

- The Windows parity harness matched all 18 Android build checkpoint cases, including kept-delta publication for Translate and Remove with the Python helpers disabled. A changed staged file left the kept records intact. A matching Re-download record was cleared, while a changed record and a copied result preserved it. All 11 reset and snapshot attempt cases passed in both modes. The 71 Rust core tests, 29 Python continuation tests and ARM64 build check also passed.
- Fresh native checkpoint staging matched the Python stager for English, Indonesian switch and Remove on a private QtsVFS fixture. The fixture matched staged payload hashes and delta bytes, verified each published receipt and compared finalization plans and summaries after masking attempt IDs. It checked that snapshot and kept files retained their hashes. The Indonesian switch carried its Re-download claim into the plan. The native path ran with the Python staging helpers disabled.

- With `HOK_MIXED=native`, the Rust binding selects and restores mixed packages for Android build, removal and Re-download planning. `android_removal_smoke.py` matched all 23 cases with the Python selector and asset restore disabled on the native path. The mixed fixtures cover a removed package, an unprovable update, successful restore of carried-over assets from package 10, the prior translated-text refusal and repeat Re-download planning. The harness checks staged hashes and delta bytes and verifies that the kept records and snapshot are unchanged.

- `android_scratch_smoke.py` matched nine Python and Rust scratch attempts under `HOK_SCRATCH`. The English and Indonesian text fixtures and trusted-input variant matched logs, summary, staged file hashes and fresh checkpoint delta bytes. The driver also checks the missing APK, occupied work folder, parent path, source and APK drift, and the non-pristine text refusal. It disables Python staging on the Rust path. Elapsed metrics are checked for presence and validity. The scratch build's ARM64 wheels passed the 16 KiB alignment check. Phone execution of this build is pending.

- `android_translation_smoke.py` matched 14 desktop cases. First English and the retained-delta Indonesian switch matched reports, logs, output bytes, staged hashes, input control and pending delta bytes. The switch carries a rebuilt package index that Indonesian staging does not write. Both paths preserve the private snapshot and kept hashes. The fixture also checks occupied sessions, an accepted mixed replacement, a mixed-package refusal, a stale delta, three text-signal refusals and four update or kept-record refusals, including the original cause for a damaged delta. A modified copy of November 25 package 10 matched when staged translation output had to carry its restored shard. The Rust entry point calls back for mixed-decision evidence and uses the host clock. The updated ARM64 wheels passed 16 KiB alignment. Phone execution is pending.

- `android_mixed_cache_smoke.py` matched 23 desktop cases with the Python cache and selector disabled on the Rust path. Results and counter deltas match for reuse between Re-download planning and build refusal, fresh copies after a successful plan, changes to each of the four kept records and the engine or snapshot manifest, ignored Python bytecode, incomplete evidence, four-entry eviction and worker restart. The 15 relocation and Re-download checks passed in both modes. Translation and removal again passed all 14 and 23 cases, including the November 25 package 10 fixture. The bridge still invokes Rust decision handling and maps the verdict.
- The direct Rust translation staging path matched the 23 mixed-cache cases with the Python decision and confirmation helpers disabled. The Rust removal and translation paths matched all 23 and 14 cases with those helpers disabled, including November 25 package 10. The asset restore also matched with Rust translation or removal staging and the Python decision backend. The checkpoint replay matched all 18 scenarios and checked exact finalization JSON, changed payload refusal, boolean claim size refusal and copied-output claim suppression with the Python finalization helpers disabled.
- The Android checkpoint replay again matched all 18 scenarios after wiring Rust inspection and completed-output copy. Translate and Remove both re-opened the copied result and matched its receipt bytes, kept the original unchanged, suppressed its Re-download claim and never called the stager during reuse. The replay checks noncanonical attempt IDs, wrong snapshot and attempt owners, request and readiness drift, and tampered source and staged output. The 29 bridge continuation tests passed. The Android ARM64 target passed `cargo check`.

## 2026-11-30 — Native Android Re-download planning

- `android_redownload_smoke.py` matched 11 Python and Rust cases using real synthetic package indexes and shard trees. It compared the review and kept evidence, exact staged-hash and summary files, and the completed plan's marker. The private delta rebuild recovered a texture slot, the mixed refusal joined a separate texture failure, and an incomplete scan published no deletion scope. Each plan left the snapshot and kept files unchanged. The checkpoint regression replay also passed all 18 orchestration, 11 reset and snapshot, and 3 real staging cases.
- All 72 Rust core tests, all 15 Python relocation and Re-download checks, and Clippy passed. Gradle assembled the ARM64 debug and instrumented-test APKs. Both passed 16 KiB ZIP alignment, and the debug APK contains the exact rebuilt `hok_codecs` wheel binary. The Rust and Python ELF reports matched for all 88 libraries, with zero failures. No Android phone was attached for device verification.

## 2026-11-30 — Native Android APK preparation

- The desktop bridge matched Python on 14 cases with the Python APK and manifest helpers disabled on the Rust path. The harness checked exact APK bytes for signing alone and reused normal recovery, manifest and entry equality for rewrites, archive alignment, and rollback when either signing role fails. Android SDK `apksigner` verified six Rust APK outputs. The desktop test uses an RSA callback with the Java signer's input and output shape. The device probe is required to verify the actual Java callback.
- All 72 Rust core tests passed with the test temp directory inside the workspace. Clippy passed with warnings denied. Gradle built the ARM64 debug and instrumented-test APKs. Both passed 16 KiB ZIP alignment. The debug APK contains the exact rebuilt Rust wheel binary, and the Rust and Python ELF reports match for all 88 libraries. No phone was connected for the signing probe.

## 2026-11-30 — Android checkpoint identity measurement

- The Rust bridge matched Python on all 16 identity measurement cases. It returned the same identity for Translate and Remove, disabled reuse when producer evidence was absent, refused changed game or engine files, and preserved the damaged delta's error cause. The 18 build checkpoint cases, 11 reset and snapshot attempt cases, and three real staging flows also matched. All 72 Rust core tests, Clippy, 29 Python continuation tests and the 14 APK preparation cases passed.
- The removal instrumentation fixture compares identities built by both backends before staging. Its embedded fixture passed on desktop. Phone verification remains pending.
- The ARM64 wheel and both debug APKs built successfully. Both APKs passed 16 KiB ZIP alignment, the debug APK carried the exact rebuilt Rust binary, and the ELF inventories matched across all 88 libraries. No phone was connected.

## 2026-11-30 — Native Android engine startup checks

- `android_engine_preflight_smoke.py` matched 499 text tables in each catalog and 398 textures against the Python startup check. The Rust entry point ran on the two catalog files alone and left them byte-identical. LZ4 and Oodle stored round-tripped, a known Zstandard frame decoded, and ASTC and BC7 blocks round-tripped. The native bridge still passed with Python diagnostics, catalog loading and compression disabled. Six refusals passed, including missing and corrupt catalogs. All 72 Rust core tests and Clippy passed. The Android instrumentation probe checks the same counts and codec results. No phone was connected.
- All 29 bridge continuation checks passed. Gradle built both ARM64 APKs and compiled the instrumentation probe. Both archives passed 16 KiB ZIP alignment. The debug APK contains the exact rebuilt `hok_codecs` wheel binary, and both ELF inspectors generated identical reports for all 88 libraries.

## 2026-11-30 — Direct Android Rust startup host

- The opt-in Android build calls the startup check through JNI. A plain JVM with `-Xcheck:jni` matched the complete native bridge report and left all catalog bytes intact. It handled a Unicode path and returned the expected missing and corrupt catalog errors. Clippy and all 29 Python bridge continuation checks passed.
- Both opt-in ARM64 APKs built and passed 16 KiB ZIP alignment. Gradle reported 173 unit tests and zero failures. Both ELF inspectors reported identical results for all 89 libraries. The packaged JNI library retained its startup export and links only Android system libraries. No phone was connected for instrumentation.

## 2026-11-30 — Direct Android Rust snapshot host

- A plain JVM with `-Xcheck:jni` matched Python on a 5.12 MB snapshot's byte count, stream digest, extracted files, manifest and checkpoint receipt. Budget overflow and a Java I/O failure left no partial snapshot. Changed inputs, a wrong owner and a damaged receipt were refused. Reset was idempotent. The bridge regressions also matched all 16 identity cases, 18 build checkpoint cases, 11 reset and snapshot cases and three real staging flows. JNI Clippy passed with warnings denied.
- Both opt-in ARM64 APKs built and passed 16 KiB ZIP alignment. Gradle reported 171 passed, two skipped and zero failed JVM tests. Rust and Python reported identical ELF inventories for 89 libraries with zero alignment failures. The packaged JNI binary carried all five exports and links only Android system libraries. The Android snapshot probe compiled. No phone was connected to run it.

## 2026-11-30 — Direct Android saved build and finalization plan

- The plain JVM matched the Python saved-build inspection report, counts, and exact Translate and Remove finalization JSON. Completed output copied into a different run matched every Python output file and receipt byte. The copy could be inspected under its new owner. A wrong owner, missing stage report and changed staged file were refused. Only fresh attempt IDs and their paths differed in the copy comparison.
- All 72 Rust core tests passed. The PyO3 fallback compiled against the shared counters. Both opt-in ARM64 APKs built and passed 16 KiB ZIP alignment. Gradle reported 171 passed, two skipped and zero failed JVM tests. The identical Rust and Python ELF inventories cover 89 libraries, with zero alignment failures. The packaged JNI library matched the stripped build, retained all four new exports and links only Android system libraries. No phone was connected for the instrumentation probe.

## 2026-11-30 — Direct Android checkpoint identity and storage budgets

- The plain JVM with `-Xcheck:jni` matched Python on measured checkpoint identities, English and Indonesian storage estimates, and a nonzero Remove budget. It refused changed input, a damaged delta and an unfinished download. The existing bridge replay matched 16 identity cases, 18 build checkpoint cases, 11 reset cases and three real staging fixtures. All 72 Rust core tests and JNI Clippy passed.
- Both opt-in ARM64 APKs built and passed 16 KiB ZIP alignment. Gradle reported 171 passed, two skipped and zero failed JVM tests. The identical ELF reports covered 89 libraries with zero alignment failures. The packaged JNI library matched the stripped build, retained all three new exports and links only Android system libraries. No phone was connected for instrumentation.

## 2026-11-30 — Direct Android fresh build

- The JVM with `-Xcheck:jni` matched Python on a fresh English build, a switch to Indonesian and Remove. The staged file hashes, delta and finalization plans matched. A wrong pinned APK digest was refused before staging. A failing Java clock preserved the original exception and published no receipt. The existing PyO3 staging fixtures and checkpoint regressions still passed.
- Both opt-in ARM64 APKs passed 16 KiB ZIP alignment. Gradle reported 171 passes, two skips and zero failures. Python and Rust produced identical ELF reports on 89 libraries. The packaged host matched the stripped build, exports the fresh-build entry point and links only Android system libraries.
- The matching-signer debug patcher and test APK installed in place on Android 15. The four private Engine and Snapshot probes passed in 12.921 s. This exercised direct startup and snapshot extraction on ARM64. The phone's game was outside the probes.
- `NativeCheckpointProbeTest` passed in 0.854 s. On ARM64, fresh English, Indonesian switch and Remove matched the desktop Python payload hashes. The probe re-opened all three receipts, rejected a wrong APK digest before producing an attempt and verified that Python stayed stopped. The synthetic fixture was removed from the phone after the test. Live game apply and recovery are separate gates.

## 2026-11-30 — Direct Android Re-download and retained deltas

- The JVM with `-Xcheck:jni` matched all 11 Python Re-download cases, including refusals. It also matched legacy delta promotion and Remove, refused a changed payload, and verified that refusal did not change kept files.
- Both APKs passed 16 KiB ZIP alignment. Gradle reported 171 passed, two skipped and zero failed JVM tests. The Rust and Python ELF reports were identical for all 89 libraries.
- The same-signer debug build ran two private ARM64 tests in 0.899 s. The combined Watchdog and texture fixture matched the Python review, retained evidence and kept marker. English, Indonesian switch and Remove matched reference output hashes and promoted or cleared the legacy kept delta. Python stayed stopped, the private fixture was removed, and no game files were written.

## 2026-11-30 — Direct Android APK preparation

- The desktop harness matched all 14 APK preparation cases against Python and verified the reference signatures with the Android SDK. Both debug APKs passed 16 KiB ZIP alignment. Gradle reported 171 passed, two skipped and zero failed JVM tests.
- `SigningProbeTest#testDirectRustApkPreparation` passed in 2.046 s on ARM64 Android 15 with Python stopped. Rust used the real Java stable-key signer. The outputs matched the Python fixture entry by entry and the Android SDK verified both signatures and the expected certificate. A forced failure on the access signature preserved the original Java exception and removed the incomplete output. The source hash stayed unchanged, the phone fixture was removed and no game APK was installed.

## 2026-11-30 — Rust BC7 capture and PC build timing

Tested English and Indonesian on a disposable copy of the PC packages used for catalog staging. The installed game was outside the test. Both Rust corpora matched the Python reference byte for byte, including every hand-written mode, decoded block and final block.

| Language | Records | Corpus SHA-256 | Rust cold build median | Rust warm build |
|---|---:|---|---:|---:|
| English | 9,070 | `265793cb50f0a6099121d80a5f7637d2f020e99dbfc77422eac47f20d942f15b` | 30.68 s | 0.02 s |
| Indonesian | 9,021 | `4e711a331b4630372cc7a5b2e95ca9b7a6c4135d6ae4aed8ca0658edd11cbc36` | 27.76 s | 0.01 s |

The two cold Rust runs per language matched the Python reference's file lists, payload bytes, decompressed catalog JSON and stage reports. Each staged catalog had 465 files. The warm builds reused the last cold run's catalog. Concurrent verification jobs shared the machine during the timings. The synthetic and replay harness passed 16 scenarios and all 2,013 synthetic records.

## 2026-12-01 — Rust atlas drafts and mobile snapshot checks

- The atlas draft commands emitted identical names, sizes and progress lines for 34 RGBA PNGs. Both Career drafts matched pixel for pixel. Across the 32 unhinted title drafts, the smallest overlap of pixels above half opacity was 94.8%, measured against their union. Visible bounds differed by at most one pixel. The Rust tool refused a draft destination in the approved art tree. The shipped-label check still matched Python for 40 PNGs and the damaged-art fixture.
- The Rust mobile snapshot checker and the eight Python reference tests passed. The check verifies the stream digest covers TAR padding and that truncated, oversized and link-containing archives leave no partial snapshot. All 72 Rust core unit tests passed.

## 2026-12-02 — Android Rust host on the Redmi Note 9 Pro

- The matching-signer native-host debug app and test APKs upgraded in place on ARM64 Android 15 with 4 KiB pages. The phone passed nine engine, codec, package I/O and Rust snapshot tests, plus the direct APK role and signing test. Two test fixture fixes read dictionary keys and place the temporary archive under the canonical app cache. The desktop JVM suite had 171 passes and two skips.
- The game started with APK 1.1.1 (774472), layer 1.12.0.3 revision 0, and zero bytes left to download. All 804 regular files in the package and Watchdog backup were hashed. The starting files matched none of the previous translation's saved hashes. The Root provider reused the verified game APK copy and reclaimed 4.2 GB from resolved sessions for the new snapshot.
- The live English run applied 414 text tables and 352 textures. One table and zero textures were skipped. All 804 live package hashes matched the apply manifest, with 11 files changed from baseline. The game APK hash stayed identical and the game reached the English login screen. Backgrounding and reopening the patcher during staging reattached to the same run.
- The Indonesian switch completed on the phone after USB disconnected. After reconnecting, all 804 package files matched the apply manifest, five differed from English, and the game APK hash stayed identical. The game reached the Indonesian login screen with zero bytes left to download.
- The live Remove restored 11 files from the pristine delta and cleared that delta. All 804 package hashes matched the pre-test baseline byte for byte, Watchdog was empty as at the start, and the game APK hash stayed identical. The restored game reached the Chinese login screen with zero bytes left to download. Automated visual checks stopped at login. The user separately confirmed that the lobby looked right during their manual check.

## 2026-12-02 — The Android app switches to the Rust ASTC encoder (offline; device cycle pending)

- `android/app/build.gradle.kts` now installs `hok_astc-0.1.0-cp312-cp312-android_24_arm64_v8a.whl`
  (`build_rust_wheels.py`; wheel SHA-256 `6f6e7aaa68966db47462e0bc6d1777443218e6309a5423ede3fdcdc97ec080fb`,
  `hok_astc.abi3.so` `36034a56d3dda83021792a108e1c5aab2101d284dbabbbcc8c1981bc41fbc89a`, 16 KiB aligned, with
  astcenc's Apache-2.0 text and NOTICE). `astc-encoder-py` 0.1.12 stays installed as the fallback:
  `mobile_graphics` imports it at load and the codec gate (`REQUIRED_CODECS`) requires it.
- Each phone build writes `ASTC encoder: native|python` as the first line of the session's `build.log`
  and `astc_encoder` into its `metrics.json`; `diagnostics` reports `astc_encoder`.
- Gradle `assembleDebug assembleDebugAndroidTest testDebugUnitTest`: built; 173 JVM tests, 0 failed,
  2 skipped. `check_android_native.py` on the debug APK: 89 native libraries, 0 without 16 KiB
  alignment, `hok_astc.abi3.so` among them.
- `check_graphics.py` with `HOK_ASTC_ENCODER=native`: all checks passed (72.6 s).
- Offline English staging (`rust/harness/pipeline_case.py`, the 2026-11-25 `clean-game` and normal APK):
  `HOK_ASTC_ENCODER=native` and `=python` gave identical manifests, both identical to
  `rust/app-cases/pipeline/en.json`; 16 files, 204 textures in packages 1050016095, 15, 19 and 20.
  This shows the port's Windows bytes; ARM64 bytes are not checked off the phone.
- Not measured: the phone's speed. On ARM64 the port runs plain-Rust lane kernels (no NEON), against
  the phone wheel's NEON build; on Windows the port runs at the wheel's speed. The two staging runs
  above (120.6 s native, run first; 91.5 s Python) shared the machine with other work and are not a
  comparison.
- Device cycle on the Redmi Note 9 Pro: pending (`.scratch/android-native-astc/issues/01-device-cycle.md`).

## 2026-12-02 — Mi 10T Pro baseline before the Rust ASTC switch

Patcher 141 (1.12.1.1, debug, installed 13:57, carries the Rust engine host `libhok_android.so`;
ASTC still through the `astc_encoder` wheel) on the Mi 10T Pro `f15a72e` (M2007J3SG, Snapdragon 865
`kona`, Android 12), Wireless debugging shell provider. Fresh English patch, session `0c73f9b8`,
after a Re-download of packages 1 and 10 earlier the same afternoon. One run, read from the app's
`trace.log`, `journal.json` and `resource-metrics.json` (copies in `D:\scratch\timed-run\mi10tpro-baseline`).

| Stage (Start pressed 14:40:01) | Time |
|---|---:|
| Worker connection over Wireless debugging | 16 s |
| Recovery material, engine startup checks, language | 73 s |
| Opening game data access, measuring space | 72 s |
| Snapshot: `unpack_snapshot_stream` | 125.1 s |
| Snapshot: live check between unpack and identity | 50.7 s |
| Snapshot: `checkpoint_identity` / `snapshot_checkpoint` / estimate | 20.1 / 32.7 / 0.9 s |
| Build: `build_checkpoint` | 205.1 s |
| Finalization plan, then access APK install until the first write | 71 s |
| Writing 11 package files (1.30 GB; 3 identical files skipped) | 104 s |
| Restoring the normal game APK | 255 s |
| Pristine delta kept, final check | 59 s |
| **Start to complete** | **1,088 s (18 min 8 s)** |

- Counts: 414 text tables and 352 textures applied, one table and zero textures skipped.
- Metrics: elapsed 998.8 s from the coordinator's start, sampled RSS peak 1,046,076 KiB, lowest free
  space 4.85 GB, battery at most 42.2 C, thermal status 0.
- The build is 205 s of the 18 minutes. The normal APK reinstall (255 s), the snapshot (231 s) and the
  connection and checks before the snapshot (161 s) together take longer than the build. A faster ASTC
  encoder can shorten only part of the build.
- The unpack took 125.1 s here against 58.7 s and 69.1 s in the two snapshot attempts earlier the same
  afternoon on the same phone, so the variation between runs is large. This run is the baseline for the
  Rust ASTC run on this phone, not a benchmark.

## 2026-12-02 — Mi 10T Pro with the Rust ASTC encoder

Patcher 142: the debug APK from `8baa5fa` (`claude/exciting-bohr-49ce82`) with the Rust engine host,
signed with the patcher key by `tools/ci/sign_android.ps1`, installed in place over 141. Its
`classes.dex` and `libhok_android.so` are byte-identical to 141's, so the coordinator and the Rust
host are the same and only the Python side differs. Same phone, provider and game data as the baseline
entry above; Remove, then a fresh English patch, session `5b840ad0`. One run; copies in
`D:\scratch\timed-run\mi10tpro-rust-astc`.

- `build.log` starts with `ASTC encoder: native`.
- Output: the applied manifest (804 files with SHA-256) is byte-identical to the baseline run's, so
  on this game data the Rust encoder wrote the same bytes as the phone's `astc_encoder` wheel. Counts:
  414 text tables and 352 textures applied, one table skipped.

| Stage | Baseline (141, wheel) | 142, native |
|---|---:|---:|
| Worker connection, startup checks, language | 89 s | 72 s |
| Opening game data access, measuring space | 72 s | 63 s |
| Snapshot: unpack / live check / identity / checkpoint / estimate | 125.1 / 50.7 / 20.1 / 32.7 / 0.9 s | 83.4 / 13.6 / 29.5 / 1.6 / 4.2 s |
| **Build: `build_checkpoint`** | **205.1 s** | **162.9 s** |
| Finalization plan, access APK install until the first write | 71 s | 40 s |
| Writing 11 package files | 104 s | 49 s |
| Restoring the normal game APK | 255 s | 33 s |
| Pristine delta kept, final check | 59 s | 34 s |
| **Start to complete** | **1,088 s** | **589 s (9 min 49 s)** |

The build, the only stage the encoder change touches, took 42.2 s less (21%). Every other stage
runs the same code in both builds, so their differences (the normal APK reinstall alone 222 s) are
variation between runs on the phone, not this change. The total is therefore not a measure of the
encoder. After the run the game reached the English lobby (screenshots `lobby3.png` and
`lobby3-start.png` in `D:\scratch\timed-run`): the repo-drawn START GAME label rendered cleanly, and
the top bar and bottom-right names were English. The line under START GAME, 赛季冲刺，特权开启!,
stayed Chinese; it is not in the English catalog, so it is not from this change.
