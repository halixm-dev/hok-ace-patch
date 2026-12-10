# Early mobile staging

Historical lab evidence. Dates and identifiers describe the recorded run. See the [lab index](../lab-notebook.md) for scope and other dates.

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
