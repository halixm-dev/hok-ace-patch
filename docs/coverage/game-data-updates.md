# Game data coverage by version

Historical coverage record. Counts, limitations, and pending checks describe the recorded versions. See the [coverage ledger](../translation-progress.md) for the latest recorded results.

## 2026-11-05: game data 1.9.0.1

The pristine `1.9.0.1` revision `0` layer and unchanged APK have **213 distinct missing strings in
640 catalog-table rows**, identical in English and Indonesian. Both languages now receive these
supplement entries: Black & White Central Plains blind boxes, Faction Highlights, Double Energy Storage
missions, and reworded card and skill effects. Two more missing descriptions in the allowed Official
recommendation lineup bin are supplied in `1.9.1.2`, for **215 new sources** total. The supplement log
rises from 2310 to 2525 strings. Creators' 27 nicknames stay as written.

Fresh offline builds succeed in both languages. Corrected read-back checks the actual effective bytes
of **498 readable catalogued tables** and the allowed lineup bin. The 213 newly missing catalog-table
strings and two lineup descriptions are translated. **One existing encoder-refused Chinese row remains
per language**; both rows already have catalog translations. One ambiguous catalogued asset is reported
separately. Uncatalogued tables, prefabs and server text are outside this result.

| Fresh offline result | English | Indonesian |
|---|---:|---:|
| Text tables applied (`count_translated`) | 391 | 391 |
| Textures applied | 398 | 398 |
| `text_skipped` / `graphics_skipped` | 0 / 0 | 0 / 0 |
| Prime-only encoder refusals (`append_skipped`) | 1 | 1 |
| Chinese rows remaining in readable catalog tables | 1 | 1 |
| Chinese descriptions remaining in the allowed lineup bin (excluding nicknames) | 0 | 0 |

The earlier zero-Chinese result re-translated the staged bytes; the first build counts also reused an
output folder. These corrected results use empty generated output folders and inspect saved bytes
directly. They do not claim a complete translation. No catalog table or config-bin permission was added.
Screen acceptance on 1.9.0.1 remains pending. See [the feature record](../features/data-1.9.0.1.md) and the
dated lab evidence.

## 2026-11-12: game data 1.10.0.1

The saved phone snapshot and cached APK census find 158 missing sources in 929 rows across 44
catalogued override tables, identical in English and Indonesian. Both languages now receive those
supplement entries. The supplement log rises from 2529 to 2687 strings.

| Package-1 offline result | English | Indonesian |
|---|---:|---:|
| Newly translated sources | 158 | 158 |
| New rows verified in actual staged bytes | 929 | 929 |
| New rows remaining Chinese | 0 | 0 |
| Override text tables staged (96 in place + 11 relocated) | 107 | 107 |
| Unknown rows in the override staging scan | 0 | 0 |

Initial census: 107 override + 391 prime-only readable catalogued tables. The allowed Official
recommendation lineups have no missing translations; the existing ambiguous table stays refused.
Staging checks use package `1` only, without the APK, and do not change the full-install or texture
counts above. No phone files were written; screen acceptance remains pending.
See [the feature record](../features/data-1.10.0.1.md) and the dated lab evidence.

## 2026-11-19: game data 1.11.0.1

The census of package `1` as the game re-downloaded it, with the cached APK, finds 203 missing sources
in 292 rows across 49 catalogued override tables, identical in English and Indonesian. Both languages
now receive those supplement entries. The supplement log rises from 2687 to 2890 strings.

| Package-1 offline result | English | Indonesian |
|---|---:|---:|
| Newly translated sources | 203 | 203 |
| New rows verified in actual staged bytes | 292 | 292 |
| New rows remaining Chinese | 0 | 0 |
| Override text tables staged (98 in place + 11 relocated) | 109 | 109 |
| Unknown rows in the override staging scan | 0 | 0 |

Census: 109 override + 389 prime-only readable catalogued tables; with the change, no catalogued string
stays Chinese. The allowed Official recommendation lineups have no missing translations; the existing
ambiguous table stays refused. Staging checks use package `1` only, without the APK, and do not change
the full-install or texture counts above.
See [the feature record](../features/data-1.11.0.1.md) and the dated lab evidence.

## 2026-11-25. Game data 1.12.0.1

The re-downloaded phone data reports 1.12.0.1 revision 0. The census reads 111 catalogued
override tables and 389 prime-only tables from the cached APK. The supplement adds 68 sources
for the Hall of Glory, Quick Match, Surprise Gacha, Super Weekend, Starry Brocade gifting,
and cross-game status.

| Package `1` offline check | English | Indonesian |
|---|---:|---:|
| New sources translated | 68 | 68 |
| New rows verified in staged bytes | 94 | 94 |
| Tables with verified new rows | 22 | 22 |
| Missing translations in readable catalogued tables | 0 | 0 |

All nine tables that failed to parse in the mixed package now parse and reveal no additional
missing translations. The existing ambiguous asset `4B15FC0D7596513F` remains refused.
The allowed Official recommendation lineups have no missing translations. Lobby verification
with the new translations remains pending.

## 2026-12-10. Game data 2.0.1.2

The S2 override-table successor census drove 39 translation batches. The supplement covers all
3,119 distinct sources across 51,122 rows in English and Indonesian. A comparison against the final
census found every source and matched every batch's translation pair. Four translations preserve
Chinese inside engine placeholder names. Unmatched prime-layer tables and live screen coverage
are separate checks. [Table findings](../evidence/2026-12-10-s2-apk.md#s2-text-tables-successors-of-the-catalog-tables)

## 2026-12-11. Game data 2.0.1.3

The census reads the pristine 2.0.1.3 revision 0 dump from the Redmi Note 9 Pro with its APK:
522 catalogued override tables and 110 prime-only tables in package `1`. Against the catalogs
and supplement as of 2.1.2.2, it found **2 missing sources in 19 rows**, identical in English and
Indonesian. The supplement now adds both: the Super Weekend rules with a new fourth perk (the
first ranked win each day grants 20 rank points instead of 10), and the relic card that turns a
The First Lands hero into a Shapeshifting Artifact, now noting only those heroes can equip it.

| Package `1` census | English | Indonesian |
|---|---:|---:|
| Missing sources before | 2 (19 rows) | 2 (19 rows) |
| Missing sources after the supplement | 0 | 0 |
| Allowed Official recommendation lineups missing | 0 | 0 |

Thirteen ambiguous override assets stay refused, including `4B15FC0D7596513F`. The census checks
catalogued tables only. Screen checks of the two new strings are pending.

## 2026-12-15. Game data 2.0.2.4

The census reads the pristine 2.0.2.4 revision 0 dump from the Redmi Note 9 Pro with its APK:
62 catalogued override tables and 582 prime-only tables in package `1`. Against the catalogs and
supplement as of 2.1.3.2, it found **1 missing source in 1 row**, identical in English and
Indonesian: the daily 18:00-24:00 opening-hours note (`每日18-24点开启。`) in table
`29A119D4E019B806`. The supplement now adds it in both languages.

| Package `1` census | English | Indonesian |
|---|---:|---:|
| Missing sources before | 1 (1 row) | 1 (1 row) |
| Missing sources after the supplement | 0 | 0 |
| Allowed Official recommendation lineups missing | 0 | 0 |

One ambiguous override asset (`4B15FC0D7596513F`) stays refused. The census checks catalogued
tables only. Screen checks of the new string are pending.

## 2026-12-17. Game data 2.1.0.1

The in-game label is `V 2.1.1`. The census reads package `1` of 2.1.0.1 revision 0 from the Android
patcher's snapshot on the Redmi Note 9 Pro, saved after the game's update and before that run wrote
anything, with the phone's APK: 98 catalogued override tables and 546 prime-only tables. Against the
catalogs and supplement as of 2.1.4.1, it found **190 missing sources in 1,069 rows**, identical in
English and Indonesian: Ultimate Decree timing and its pending labels, Capsule Carnival rules,
Nao Nao's Party achievements, team win messages, Champion Support, random predictions, and reworded
card and skill effects. The supplement now adds all 190 in both languages.

The update also adds one two-row text table, `6CDFBF8FB6396D7D`, that neither the catalog nor
game data 2.0.2.4 holds. `catalog_updates.DATA_2_1_0_1_TEXT_TABLES` admits it; both of its strings already had
translations.

| Package `1` check | English | Indonesian |
|---|---:|---:|
| Missing sources before | 190 (1,069 rows) | 190 (1,069 rows) |
| Missing sources after the supplement | 0 | 0 |
| Chinese rows left in the staged bytes (645 tables) | 0 | 0 |
| Allowed Official recommendation lineups missing | 0 | 0 |

Offline builds of packages `1`, `10`, `15`, `19`, `20`, `21` and `1050016095` completed in both
languages with no text, graphics or append refusals. Nine catalog textures stay skipped, the same as
on S2 data: the lobby atlas `C9F49510F2F67402` and eight in package `1050016095`. The snapshot's
package `19` already held this patcher's artwork, so its texture count says nothing about coverage. One
ambiguous override asset (`4B15FC0D7596513F`) stays refused. Screen checks of the new strings are
pending.

## 2026-12-19. Game data 2.1.0.2

The in-game label is `V 2.1.2`. The census reads package `1` of 2.1.0.2 revision 0 from the Android
patcher's pre-patch session snapshot on the Redmi Note 9 Pro with the phone's APK: 101 catalogued
override tables and 544 prime-only tables. Against the catalogs and supplement as of 2.1.4.4, it found
**0 missing sources in 0 rows** in English and Indonesian, and 0 missing allowed Official
recommendation lineups.

Compared with 2.1.0.1, package `1`'s override layer went from 374 to 377 entries (three added, three
changed, none removed). Two added localization tables, `5560E5A826433EFA` (154 rows) and
`5E561806A0FFC574` (14 rows), were already in the prime layer and catalog and resolve with no missing
sources; the third added asset, `D24F118E0973247C` (185,011 bytes), is an uncatalogued config bin with
no CJK text. Among the changed assets, the version metadata `0A3F6BAF53C9CA9D` bumped `2.1.0.1` to
`2.1.0.2`; the uncatalogued config bin `D9BCDC35A18163C7` (refused as a localization table) removed two
`待分类` entries and added no CJK text; and catalogued text table `EBB4B2DDCD3E736F` went from 442 to
423 rows (19 removed, 34 changed to `经典皮肤` or `白模测试`, 0 added), with every changed row already
resolving in both languages. No `resources/catalog_supplement/texts.json` entry and no
`tools/catalog_updates.py` admission were needed.

| Package `1` check | English | Indonesian |
|---|---:|---:|
| Missing sources before | 0 (0 rows) | 0 (0 rows) |
| Chinese rows left in staged bytes (645 tables) | 0 | 0 |
| Allowed Official recommendation lineups missing | 0 | 0 |

Offline builds of package `1` on the pristine layer with the cached APK completed in both languages:
13 tables relocated, 435 translated assets added from the APK, and no text, graphics or append skips.
Read-back of the staged bytes found no Chinese in the 645 catalogued tables or the allowed lineup bin.
One ambiguous override asset (`4B15FC0D7596513F`) stayed refused, and the census covers catalogued
tables only. Offline builds of the other packages and live screen checks on 2.1.0.2 are pending.

## 2026-12-24. Game data 2.2.0.1

The in-game label is `V 2.2.1` (patch version `2.2.1.1`). The census reads package `1` of 2.2.0.1
revision 0 from the Redmi Note 9 Pro dump with its APK: 110 catalogued override tables and 535
prime-only tables (645 total; 0 new uncatalogued localization tables in package `1`; ambiguous asset
`4B15FC0D7596513F` remains refused). Before the supplement update, it found **194 missing catalog
sources (1,006 rows)** and **11 missing allowed Official recommendation lineup strings** (the new
`常小娥韩信` Han Xin lineup), for **205 distinct sources** total, identical in English and
Indonesian.

After adding Batches 72 and 73 to `resources/catalog_supplement/texts.json`, there are 0 missing
catalog sources, 0 missing allowed Official recommendation lineup strings, and 0 Chinese rows
remaining in the 645 catalogued tables in both English and Indonesian.

| Package `1` check | English | Indonesian |
|---|---:|---:|
| Missing catalog sources before | 194 (1,006 rows) | 194 (1,006 rows) |
| Allowed Official recommendation lineups missing before | 11 | 11 |
| Missing sources after the supplement | 0 | 0 |
| Chinese rows left in staged bytes (645 tables) | 0 | 0 |
| Allowed Official recommendation lineups missing after | 0 | 0 |

In S2 Lua package `10`, 18 of 21 hooks are unchanged and 3 hooks (`314286AA90A60098` `CAREER`,
`3EF1BE086B77011A` `LORD_DETAIL`, `89729889DF8FCE3B` `PRIVILEGE`) were updated with 2.2.0.1 SHA-256
digests and splice offsets while retaining their prior `2.0.1.2..2.1.0.2` revisions under
`previous`. All 21/21 hooks pass Rust `check_s2_lua` and Lupa Lua 5.4 VM execution
(`tools/research/check_s2_lua.py`). Live screen checks on 2.2.0.1 remain pending.

## 2026-12-31. Game data 2.3.0.1

The in-game label is `V 2.3.1` (patch version `2.3.1.1`). The census reads package `1` of 2.3.0.1
revision 0 from the Redmi Note 9 Pro dump, taken after **Remove translation** and the in-game update,
with its unchanged APK: 144 override and 501 prime-only assets. It found **409 missing catalog sources
(1,459 rows)** and no missing Official recommendation lineup strings, identical in English and
Indonesian. Two new small tables, `90250C20C9810072` and `D43F839F717F836D` (shop tabs, 20 rows), are
admitted through `catalog_updates.DATA_2_3_0_1_TEXT_TABLES`; ten of their strings had no translation. Batch
75 of `resources/catalog_supplement/texts.json` supplies all 419.

| Package `1` check | English | Indonesian |
|---|---:|---:|
| Missing catalog sources before | 409 (1,459 rows) | 409 (1,459 rows) |
| Allowed Official recommendation lineups missing | 0 | 0 |
| Missing sources after the supplement | 0 | 0 |
| Chinese rows left in staged bytes | @EN@ | @ID@ |

In S2 Lua package `10`, 19 of 22 hooks are unchanged. Three were updated with 2.3.0.1 digests and keep
their earlier revisions under `previous`: `6CB505C6553141B4` (rank title), `AD58510AB6BA18D8` (Career rank
label, whose icon field is now `CareerRankIcon`) and `C08C09E32934B2D1` (Days, Match and Like cells). All
22 pass `check_s2_lua` on both 2.3.0.1 and 2.2.1.2.

Two textures changed with the update: the gold card `892B661D1BF8B6AF` and LordAtlas `8DDCE9D259B27700`,
which now has eight skin-feature labels ([texture translation](../features/texture-translation.md)). The
lobby atlas `C9F49510F2F67402` and eight textures in `1050016095` are still skipped, as before.

**This dump's package `19` is not pristine.** `UnreachableSlot` stopped the first offline build:
`19_0.db: slot 0x22e784 (key 1C0047E6) not in the B-tree`. The slot belongs to the S2 room button
`0256CEBD40F4574F`; `4E751D4211046310`, `1729A03367A72F81` and `90B9061A36D879C8` were in the same state.
The 2.2.1.2 dump, also taken after a removal, already held this patcher's English art in all 26 S2 buttons.
The phone still has `hokace-banner-20261211*` and `hokace-full-2013-watchdog` folders from hand-staged
tests of 2026-12-11 to 13, older than the kept pristine delta (2026-12-19), so the delta most likely
recorded the hand-staged art as the original. The update then dropped four of those buttons from the
index. It also dropped 25 slots in package `10` and 19 in `21` that the patcher never writes, so a dropped slot alone
is not damage. On a phone the patcher answers this with its automatic
[Re-download](../features/update-stuck-redownload.md). The offline builds here used a scratch copy with the
four dropped slots hidden, so those four buttons are untested on 2.3.0.1.

Live screen checks on 2.3.0.1 are pending.
