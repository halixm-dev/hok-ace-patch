---
feature: official-lineups
status: delivered
updated: 2026-12-10
branch: master
commits: 15834bb..93bbfcf
---

# Official Recommendation Lineups

## Report

**Verdict, 2026-10-21: cleared.** `F79FB1A213A9DA90` (`ResSeasonAILineupDataBin`), the bin behind
Lineup → Official recommendation, is on `extra_text.SAFE_ASSETS`, so every run now translates it in
English and Indonesian. That covers 118 of 118 distinct strings in 264 fields: the lineup names, the
【Lineup ideas】 text and the 芈月 tactic-card text. It is the first config bin on the allowlist since
2026-10-05, and the first rewritten with its checksum resealed.

| what landed | where |
|---|---|
| the three bins mapped, each named as a table | `tools/research/lineup_bins.py`; lab notebook, "The three lineup bins mapped" |
| the config-bin checksum (fields 1 and 4) and its reseal | `tools/config_bin.py`; `tools/research/config_bin_checksum.py` |
| 198 lineup strings, English and Indonesian | `resources/catalog_supplement/texts.json` (`catalog_supplement.TEXTS`), "Official lineups" sections |
| the share-code rewrite | `tools/lineup_codes.py` (`rewrite_bin`), called by `extra_text.rewrite_config` from both paths |
| the device verdict | `tools/extra_text.py`, `SAFE_ASSETS`, beside the hash |

### Game data 1.7.0.1: 29 more lineups, three more text fields

1.7.0.1 rewrote the bin: 57 rows instead of 28, most of them community lineups credited to their
creators. Three text fields appeared that no shipped code carried before, and the pass now writes them:
`TalentDesc` (12) and `EffectCardDesc` (13) inside a code, the advice on Talents and Effect Cards, and the
row field `Author` (19), drawn after the name on the card (`Three Kingdoms Deploy Build-官方推荐`). The
numbers 12 and 13 are by declared order, after the packed `TalentIDs` (10) and `EffectCardIDs` (11); the
text in them reads as Talent and Effect Card advice. `Author` is the 19th field `ResSeasonAILineupDataBin`
declares.

- **Translated:** 433 distinct strings in 581 fields, English and Indonesian. 330 are new in
  `catalog_supplement.TEXTS`, filed under the field they belong to (two new sections, `EffectCardDesc`
  and `TalentDesc`). 7 of them are 1.6.0.1 descriptions without the final `。` and reuse that entry's
  targets. `官方推荐` comes from the catalog (*Official recommendation*).
- **Left as written:** creators' nicknames, 27 distinct in 52 fields (`Provider` in a code, `Author` in a
  row: `抖音一茗`, `余烬`, `DY万象棋小洛`, …). A nickname is a name, not text. Inside a sentence the
  validator refuses Chinese, so a handle there is romanized (`抖音搜肝帝` → *search Gandi on Douyin*).
- **Not in this bin:** the `· 简单 ·` difficulty badge. `Difficulty` (12) is an integer, and no text asset
  of either layer holds `简单` as a label (the one `简单` text row, `LordChooseDiffy1` in
  `DD5B5EDFBB69FEED`, already reads *Easy*), so the badge is most likely art. The `常小娥` title above
  the list looks the same way.
- **Gate:** the bin stays on `SAFE_ASSETS`. The new fields go through the same rewrite and reseal, and
  `check_lineup_cycle.py` reads every field back on both layers in both languages (lab notebook,
  2026-10-22). **Device: pass, 2026-10-22, English** (Xiaomi M2007J3SG): names, descriptions, the author
  suffix and a lineup's detail read English, no popup, no repair. Indonesian was not walked. `小菟` reads
  *Little Rabbit* (Chang Xiao'e's rabbit), not the catalog's standalone *little dodder*.

### Game data 1.9.0.1: two missing descriptions

The allowed bin's 643 Chinese fields contain 462 distinct strings. After the catalog-table update,
two descriptions still had no translation: `开局拥有额外能量，秘技能复制其他棋手的秘技。` and
`阵容构筑简单，合成就能一直升级`. Both now have English and Indonesian supplement entries.
Creators' 27 distinct nicknames stay as written. The bin keeps the same allowlist gate and rewrite;
this adds no asset or text field. Verification and occurrence counts are in the 2026-11-05 lab entry.

### S2 (2.0.1.2): the remaining 135 strings

S2 rewrote the bin's guidance. After the catalog text was complete, 135 distinct strings in 193 fields
per language still had no translation, excluding creators' nicknames. The last section of
`texts.json` adds reviewed English and Indonesian for all of them: titles, positioning, equipment,
Talent and Effect Card advice, and strategy text. Names follow the catalog (`常小娥` → *Chang Xiao'e*,
`干将` → *Gan & Mo*, `回环` → *Time Loop*). Line breaks, `\r`, 【】 brackets, separators,
trailing spaces and every number in the source are preserved. At build time, the English glossary
replaces *Many Friends*, *Momentum Control* and *Supreme Decision* with *Friends Galore*,
*Harness Momentum* and *Ultimate Decree*. The Indonesian glossary makes the same change for
*Supreme Decision*.

A fresh staged census of each language found 0 missing lineup strings. The only Chinese left in the bin
is 31 distinct nicknames in 102 fields, unchanged. Read-back and counts are in the
[2026-12-10 S2 evidence](../evidence/2026-12-10-s2-apk.md#s2-official-lineup-text). Device: pending.

### Verification

- **Device cycle** (`docs/runbooks/device-cycle.md`), Xiaomi M2007J3SG, Android 12, data 1.6.0.1 r0,
  builds from session `20261017-224744` with its cached `installed.apk`. Order: English control, then
  English cycle (`--cycle-asset F79FB1A213A9DA90`), then the same pair in Indonesian. Each cycle differs
  from its control only in that asset. Each build was pushed with `push_translation`'s sequence (runbook
  step 5) and package `1` read back with `run-as … sha256sum` against the build. The user walked each run:
  Newbie and Advanced, a lineup's detail, *Use* loading it onto the board in a match, copy and import into
  My lineups, and a match to its end. The controls read Chinese. The cycles read English and Indonesian,
  and every screen and control behaved as on the control, with no QTS-failure popup. Package `1` read
  back equal to the build before and after play, and the QtsVFS scan found 0 broken files. Logcat held no
  `QTSFailureTips` or `errorCode:361` line. The game's `[DATABIN]` log goes to its compressed bqLog, not
  logcat, so the drawn tab is the checksum evidence: a failed check frees the bin and the tab would draw
  empty. The Announcement screen was not watched; this bin feeds only the lineup tab (`EmbattleData`).
  The backup was restored afterwards (745 of 745 files equal).
- **Offline, after the move:** a normal build in each language (no `--cycle-asset`) stages packages
  byte-identical to that language's cleared cycle build; the summary differs only in `cycle_assets`:

  ```bat
  .venv\Scripts\python.exe tools\build_device_patch.py --runtime resources\runtime --game <dump> ^
      --catalog resources\catalog --work <work> --output <out> --apk <apk>
  ```

  then each `<out>\<id>\*.db` compared with the cycle build's by SHA-256.
- **Offline, per bin:** `tools/research/check_lineup_cycle.py --game <dump> --prime <prime> [--control
  <out> --cycle <out> --language en|id]` reseals, decodes and reads back all three bins in both layers
  and both languages (lab notebook, "Lineup share-code pass built offline").

**What a user sees.** A lineup already in My lineups keeps the language it was added in. My lineups is
the server's copy (`CSQueryMyLineups`), so after a language switch a lineup has to be removed and added
again. Seen on the phone: a lineup added under the English cycle read English under the Indonesian one
until it was re-added.

**Still owed.** `6A2B886E5DCF22DC` (`ResRecommendLineup`, 94 strings) and `C0C56FEFDCA0EA5D`
(`ResHeroStrategyDataBin`, hero strategy videos) stay on `CANDIDATE_ASSETS`. Neither has a screen yet,
so neither has had a cycle. The longest name (*Central Plains Ancient Coin Build*, 33 characters) was
not checked against the card on a phone. `出击` reads *Strike* by guess, after `飞行器出击` (Drone Strike). The three
catalog-owned strings keep weak Indonesian, a `catalog_rewrites.json` follow-up.

**Journey log**

- Where the tab reads from: a local config bin, decoded on the phone from share codes (base64 of raw
  deflate of `OSProto.OneLineup`), not Ying Di. Community lineups are server text, out of reach. Lab
  notebook, "Lineup screen: the official lineups are local".
- Mapping the bins: 51 codes and 201 distinct strings across three tables. Raw deflate at
  zlib's default reproduces every stream. Keeping each code's field order reproduces the untouched bytes.
- The checksum: field 1 is MD5 of the rows and field 4 is the value the native loader
  folds and checks. Both recompute on all 1,493 package-`1` bins. Verdict: recomputable.
- Translations: 198 strings, both languages, through the catalog supplement, with
  keywords as the terminology table reads them.
- The pass: `--cycle-asset` rewrites a lineup bin in both paths through one
  `rewrite_config`, reseals it, and is idempotent; four builds for the cycle.
- The device cycle: cleared in both languages. A friend's report of a 5–6 MB lineup patch was
  checked against the measured 46–52 KB of lineup text. It matches a whole-game text patch, not the bins.

## [S1] Problem

Lineup → Official recommendation showed every lineup name and its strategy text in Chinese after a full
build. The text sits inside share codes in uncatalogued config bins of package `1`. `pb_text` cannot see
inside a code. Every config bin rewritten before was withdrawn, because the rewrite left a stored checksum
stale and the game dropped what the bin fed (ADR 0005).

## [S2] Design

1. **Map before changing.** Name each bin from the game's own registry and schema, measure `OneLineup`'s
   text fields, and prove a byte-exact round trip of protobuf, deflate and base64.
2. **Recompute the checksum.** Port the native loader's fold (field 4) and the rows' MD5 (field 1). Prove
   the port against every stored digest before a rewrite relies on it.
3. **Translate through the supplement.** The catalog files are not edited. Strings come from
   `catalog_supplement`, used only where the catalog has no entry. Keywords read as the terminology table
   reads them.
4. **Rewrite in place.** Decode each code, translate its text fields in its own field order, re-deflate,
   re-base64, translate the row text fields, rebuild the row and reseal. Anything that will not
   re-serialize identically is refused. A bin with nothing to translate keeps its bytes.
5. **Gate by a device cycle.** The bins queue on `CANDIDATE_ASSETS`. `--cycle-asset` turns one on for one
   run, and only a watched cycle moves a hash onto `SAFE_ASSETS` (ADR 0004).

## [S3] Out of Scope

- Community, master and player lineups: server text (`CSQueryPlayerLineupV2`, `CSQueryLineupDetail`).
  Writing files cannot change it. Fetching them from Ying Di would be a third party's private API with
  a user's account.
- Adding lineups the game does not ship.
- Resealing and re-cycling the withdrawn config bins: a lead this verdict opens, each its own cycle.
