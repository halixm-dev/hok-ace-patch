# Catalog snapshot and counters

Historical coverage record. Counts, limitations, and pending checks describe the recorded versions. See the [coverage ledger](../translation-progress.md) for the latest recorded results.

## What the catalog holds

`resources/catalog/` is produced by the PC patcher pipeline; this repo consumes it, so a record is
corrected in this repo's code rather than in the catalog. The one exception is strings a game update
added that the upstream catalog has no entry for: `tools/research/apply_catalog_fixes.py` adds them from
`resources/catalog_fixes/catalog_additions.json`, and re-running it after an upstream re-import puts them back.
The same script rewrites entries upstream carries as garbled machine translation from
`resources/catalog_fixes/catalog_rewrites.json` (582 English, 885 Indonesian entries, 969 keys). It covers all
121 Diamond Frenzy talent texts and a review of the 1,544 card texts (hero, effect, equipment, tactics
and Chessplayer cards, and hero skills), plus keyword-link names (`╪Clash`, `╈Exit`, `╉Afterlife Totem`,
…), "Little Daji", "Guardian's Armor" and Faction for 阵营 wherever they appear. It changes wording
only, so no count below moves.

| what | count | where |
|---|---|---|
| text tables (`catalog.known`) | **499** | `catalog.json.gz` → `table_hashes` |
| texture edits (`catalog.graphics`) | **398** | 324 `.blocks` block patches + 74 `.assets` whole-image replacements |
| distinct Chinese → English strings (`catalog.unique`) | **40 103** | `catalog.json.gz` → `unique`: 39 011 upstream + 1 092 from `catalog_additions.json` |
| review renders | 44 | `previews/` |

The pipeline does not use `unique` exactly as shipped: `tools/terminology.py` gives each keyword one
name as the catalog loads (`docs/features/terminology-table.md`): the default *Steal* (`夺取`) and
*Prepare* (`整备`), replacing the community names Plunder and Readiness and the stray variants. On the
English catalog that rewrites 40 targets to Steal, 9 to Prepare and 1 to Deploy; on the Indonesian one 36, 7
and 1, and it also puts 107 Indonesian series labels in the Indonesian order ("Seri Prepare"). It changes words inside tables that are already counted, so no count below moves.

Before the terminology table, `tools/catalog_supplement.py` (data in `resources/catalog_supplement/`) adds the strings the game introduced after the catalog
was built, into tables the catalog already covers, and only where `unique` has no entry of its own. Game
data **1.6.0.1** (2026-10-16) left **2073 rows / 1184 distinct strings** of package `1`'s catalog tables
Chinese, against 146 rows on the pristine 1.4.0.2 layer: an achievement-title system with numbered tiers
(167 base titles, translated from the catalog's own names plus a Roman numeral), four weekly leaderboards
ranked 1-100, King of Kings, the Line Puppy event, Ace Duel guessing, and reworded card texts. The
supplement supplies **2314** English / **2313** Indonesian strings (the Indonesian catalog already had one
of the 1.5.0.1 card fixes), every one passing `adaptive.validate_translation`; an offline build of the
pristine 1.6.0.1 dump with the APK then leaves **0** Chinese rows in the catalog's tables, in both
languages, with `text_skipped` empty. It adds rows to tables already counted, so no table count moves.

Game data **1.7.0.1** (2026-10-22) left **335 distinct strings** (1253 rows with the appended tables) of
package `1`'s catalog tables Chinese: card and talent rewordings, the new Super Hero mode and its strategy
tags, room settings and King of Kings matchmaking, the Lineup Recommendation rework, a starter pack, the
Yuhuan skin *Prismatic Scale* and music titles. 63 come from the catalog's own two-line talent texts, split
by `derived`; the other 272 are listed, in both languages, every one passing `adaptive.validate_translation`.
An offline build of the pristine 1.7.0.1 dump with the APK leaves **0** Chinese strings in the catalog's
tables in both languages (the census's 5 hits are CJK inside `{tokens}`), `unknown` 1229 → 0. A device
cycle passed on 2026-10-22 (English); it found Chinese outside the catalog tables: the Room Settings labels
(`77A17DCDAE26967F`, uncatalogued) and 1.7.0.1's new text in the official-lineup bin `F79FB1A213A9DA90`. The lineup text is supplied since (330 more entries; supplement log 1866 → 2196 strings). It adds rows to tables already counted, so no table count moves.

Game data **1.7.0.2** (2026-10-23) left **6 distinct strings** (6 rows, one table, `DD5B5EDFBB69FEED`) of
package `1`'s catalog tables Chinese: Lineup Recommendation hints and errors. They are listed in both
languages (supplement log 2196 → 2202 strings). An offline build of the pristine 1.7.0.2 dump with the APK
leaves **0** Chinese strings in the catalog's tables in both languages, `unknown` 6 → 0. Device acceptance is
pending. It adds rows to tables already counted, so no table count moves.

On 2026-10-17, Chano's live card exposed two missing numeric variants (30/60 damage, where the
catalog has 25/50). Both languages now receive these two supplement entries. A targeted check across
23 text-table copies in the saved override and prime layers translates all 55 occurrences of the
updated descriptions per language. This does not add tables or textures. Yao's English `upgraded`
keyword label now reads `Combine`; Indonesian already used `Combine`. These checks refine the
earlier zero-leftover claim above; current device acceptance remains pending. Evidence is in the
2026-10-17 Chano/Yao entry of `docs/lab-notebook.md`.

On 2026-10-18 the Seer Totem card (先知图腾) showed its *Initiate* skill in Chinese: the game now writes
"己方英雄" (allied heroes) where the catalog's two variants say 【大河流域】. The `{HPtuteng31080:2}` form is
in 11 package-`1` tables of the saved override layer (the `:4` form was not found), and both languages now
receive one supplement entry for it. It adds rows to tables already counted, so no count moves. The same
screen's `出装` (Build) button stays Chinese: it is a package-19 prefab label, which no pass rewrites.

The same day Meng Ya's skill (*Missile Support*) read Chinese: the game now fires 12 missiles, where the
catalog has the 6- and 8-missile forms. The 12-missile form is in 3 package-`1` tables of the override layer
and in none of the prime layer; both languages now receive one supplement entry for it. The card update
announcement (卡牌更新公告) stays Chinese. Its change notes (`初始法力值30→0`, `新增天赋`, ...) are in
neither data layer, and the only match for its title is a Lua comment beside `CLTSTS_NEWS`. That points to
text the server sends. Its 削弱/优化/调整/增强/新增 tags are a package-19 prefab (`073A9BC1840032F3`).

Also on 2026-10-18 the Tide Cycle talent card showed its description in Chinese. The game now opens it with
"战斗开始时" where the catalog has "开战时"; the rest of the sentence is unchanged. Both of the card's
variants (`临时等级100级` and `100级`) are in 11 package-`1` tables of the saved override layer. A sweep of
that layer for the same opening found one more reworded string: Arthur's Templar text now restores 生命值 (HP)
where the catalog's form restores 最大生命值 (Max HP). All three now receive supplement entries in both
languages, reusing the catalog's own English and Indonesian. They add rows to tables already counted, so no
count moves.

The Global Resonance talent card read Chinese for the same reason. The game now grants 星源装备 where the
catalog's form grants 火鹰装备 (Fire Hawk Equipment). The new form is in 10 package-`1` tables of the saved
override layer. Its supplement entry reuses the catalog's Fire Hawk sentence and names the set *Star Source*,
as four of the catalog's five 星源 items do (the fifth reads *Starcore*).

The Event > 万象头条 (Headlines) screen stays Chinese, and no pass can change that. The tab label `万象头条` is
only in the quiz bin `A3B34BE9879BE25B`, which was withdrawn from the allowlist (`extra_text.py`: no game
button, blank encyclopedia). The rest of the screen is in neither data layer: the `领官号福利` tab, the
weekly items (`本周热门棋手`, `强势英雄推荐`, `本周新鲜事儿` and their subtitles) and `向下翻页`. That was checked across
packages 0, 1, 3, 4, 14, 19 and 21 of the saved override layer and package 1 of the prime layer. The screen is the
Gamelet mini-program `weeklydigest4` (`files/Gamelet/program/archive/12539`, issue 04 of 2026.10.13),
whose code holds none of these strings, so the server sends them with each issue.

The Event > 智勇双王 (Twin Kings) screen stays Chinese for the same reasons. It is the gamelet `doubleking`
(`archive/9295`). Its body text (`王者万象棋|未完成`, `暂无段位`, the 最强王者 rule sentence, `双王未达成`) is in neither data layer.
The gamelet fetches it from Tencent's server function (`publicfaas.game.qq.com`, `pdr_appid=9295`), and its title
and badges are PNGs inside the gamelet. The tab label `智勇双王` is in no table a pass translates: the title table
`55EC8FF338904581` holds it as the achievement title (translated *Twin Kings*), and on this screen it matches only
four package-19 prefabs (`0BF1D76F6466CF9D`, `6E4722CF41EA9F3D`, `92287B2520A2B497`, `F8C63032EB91C360`), which no
pass rewrites.

Yao's old English description can now be corrected by rerunning with the updated patcher.
`catalog_updates` adds exact old-to-current mappings for 22 measured rows in 11 existing catalog
tables. This changes installed wording without clearing game data or adding asset coverage.
It also spaces the match's Card Stats lines ("Buy Biron", not "BuyBiron") in both languages: one row
of an already staged table, so no count moves.

On 2026-12-02 the lobby's line under START GAME, 赛季冲刺，特权开启！ (`SuperWeekendsPrivilegeActiveTip`,
package `1` table `DD5B5EDFBB69FEED` in game data 1.12.0.3), read Chinese: the catalog has nothing for
赛季冲刺. The supplement now carries it (*Season Sprint Perks Are Here!* / *Keuntungan Season Sprint
Tiba!*), the bare 赛季冲刺 (*Season Sprint*), and every other 赛季冲刺 string in the catalogued tables
of package `1`: two coloured titles, *Season Sprint Boost*, the two settlement perk lines and the rules
text (tables `DD5B5EDFBB69FEED`, `CEB1AA41B4D8A0F3`, `1586D98CC6E0B77E`), in both languages (supplement
log 2982 → 2990 strings). Translating those tables from the phone's pristine package `1` leaves no
赛季冲刺; only the rules heading 赛季冲刺活动规则 stays Chinese, in the uncatalogued table
`B5D856BFDF22400D`. It adds rows to tables already counted, so no count moves. Device
acceptance is pending.

`.blocks` and `.assets` are the two porting *kinds*, not text versus texture: every payload file in the
catalog directory is a texture, and all 398 of them are in `catalog.graphics`.

`catalog.json.gz` also carries the catalog's own history: `english_updates` (29 750 keys, each holding
the previous and the new official English), and `resources/catalog/english_sibling_audit.json` records
the merge behind it — 12 605 exact-key updates, 1 899 reviewed English-only updates, and no ambiguous key
or unreadable asset preserved.

Re-measure with no phone and no dump:

```bat
set PYTHONPATH=tools;resources\runtime
.venv\Scripts\python.exe -c "from pathlib import Path; from wxq_patch import adaptive; c = adaptive.load_catalog(Path('resources/catalog')); print(len(c.known), len(c.graphics), len(c.unique))"
```
