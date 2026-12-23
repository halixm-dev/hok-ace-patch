# Early mobile counts and fixes

Historical coverage record. Counts, limitations, and pending checks describe the recorded versions. See the [coverage ledger](../translation-progress.md) for the latest recorded results.

Catalog counts in this historical snapshot were verified on 2026-10-01 at `cf1055e`. Early layer counts used game data 1.4.0.1 or 1.4.0.2 as stated.

## How progress is counted

Coverage is **the staged text tables, the catalog's textures, one hard-coded Lua label**
(`extra_text.SCRIPT_LABELS`), **twenty-two Lua edits** (`extra_text.SCRIPT_EDITS`) **and two config bins** on the mobile edition
(`extra_text.SAFE_ASSETS`: `F79FB1A213A9DA90`, the Official recommendation lineups, since 2026-10-21, and
`9E924AAB5066EE19`, the Super Weekend room perks, since 2026-11-21) —
nothing else. There is no percentage: the build's own totals for tables, textures and config bins are not
published, so progress is the counts a run prints, and the gap is what the sections below name.

A run reports four numbers through the app's `translate` step, all read from
`device_patch_summary.json`:

| reported | accessor | holds |
|---|---|---|
| text tables | `count_translated` | catalog tables the run applied |
| images | `count_translated` | catalog textures the run applied, plus each repo-labelled atlas (`LABEL_ATLASES`) and repo-drawn label texture (`LABEL_TEXTURES`) the catalog lacks |
| text tables left in Chinese | `count_untranslated_text` | translated, then not applied — `text_skipped`, `append_skipped` |
| images left in Chinese | `count_untranslated_graphics` | found, then not translated or not added — `graphics_skipped`, `append_skipped` |

The earlier rebuild run (`prime-only-append.md`, `run-t4`) printed **392 text tables and 395 images
across 6 packages**, with `text_skipped`, `graphics_skipped` and `append_skipped` all empty. That is the
run `README.md` means by "a run applies all 395". A patch of that shape was put on the phone on
2026-10-02, where the game launched under it and read English; a 1.4.0.1-staged build pushed onto that same
phone stalled it at 0% and was repaired away by the game, which is why the layer's version is now a
pre-flight check (`docs/runbooks/device-cycle.md`).

`REBUILD_PACKAGES` is now empty, so no package is laid out again and `QtsVFS.dll` has no caller in a
normal run, the text pass is gated to the catalog's tables, and the append needs only the pulled APK,
not the builder (all three in `prime-only-append.md`), so a run given the APK and no DLL stages
byte-identical packages. The latest full run, staged from the fresh 1.4.0.2 snapshot and
device-verified on 2026-10-03, reports **391 text tables and 395 images across the same 6 packages** — one
table short of that rebuild, because the append's encoder cannot store `3A70308AAF6F18F8`, which
`append_skipped` counts as staying Chinese.

The first successful full Android/Shizuku run on 2026-10-05, using the Xiaomi Android 12's live **1.4.0.2** data, confirms the same counts:

| Android live result | Count |
|---|---:|
| Text tables applied | 391 |
| Textures applied | 395 |
| Text tables skipped | 1 |
| Textures skipped | 0 |
| Distinct patched packages | 6 |

The skip is one of package `1`'s 298 prime-only tables refused by the append encoder; `text_skipped` and `graphics_skipped` are empty, and `append_skipped` carries one text asset. The completed journal verifies the applied payload and restored normal APK, with no dirty packages or pending mutation. No candidate assets were enabled. This confirms existing coverage through the Android pipeline; it does not add catalog coverage or complete the watched-screen checklist. Session and summary evidence: `artifacts/android-live-patch-success-20261005.json`, recorded in `android-shizuku-patcher.md`.

### 2026-10-05: three device bugs fixed, counts moved

The Indonesian device report (`docs/lab-notebook.md`, 2026-10-05) moved every count. Staged from the phone's own
1.4.0.2 layer with its APK, device-verified on the Xiaomi:

| result | English | Indonesian |
|---|---:|---:|
| Text tables applied (`count_translated`) | 388 | 388 |
| Textures applied | **398** | **398** |
| Text tables left in Chinese | 1 | 1 |
| Textures left in Chinese | 0 | 0 |

- **+3 textures:** the three catalog edits no layer carries under their own hash are reached through their
  cards' device revisions (`mobile_graphics.DEVICE_REVISIONS`), which fixed the Armed Power band.
- **−4 text assets:** the `extra_text` allowlist was emptied. The rule pages hid the Announcement header,
  and the nicknames / display-text table / compliments caused the post-match QTS-failure popup.
- **+1 text asset:** the Effect Card filter's hard-coded `通用` (`SCRIPT_LABELS`, package `10`'s Lua),
  appended from the APK, so the count is 79 in place + 11 relocated + 297 appended in package `1` + 1
  appended in package `10`.

### 2026-10-10: an in-game update left 1 092 strings Chinese, now in the catalog

The phone (Xiaomi M2007J3SG, data still reporting **1.5.0.1**) took an in-game update that rewrote card and
skill texts and added the tiered achievements, the weekly leaderboard titles, the Line Puppy Sky Screen
Prayer, King-rank Diamond rewards, Ace Duel support dividends and the King of Kings sub-account rules. A scan
of the pulled layer's catalog tables (`Catalog.lookup` misses with Chinese in the source) found **1 673
records, 1 092 distinct strings, in 60 tables**, all in package `1` and none in the APK's prime-only tables;
the 2026-10-03 snapshot had 129. They are added to both catalogs by
`tools/research/apply_catalog_fixes.py` from `resources/catalog_fixes/catalog_additions.json`: 300 leaderboard titles,
540 tiered names (`<name> I`…`X`, the base name being the catalog's) and 21 `<name>上大分` titles (the
catalog's `<name>这波上大分`) generated by rule, the other 231 translated one by one, every entry accepted by
`validate_translation`. Offline runs over that layer with its
APK, English and Indonesian:

| result | English | Indonesian |
|---|---:|---:|
| records translated (`counts.translated`) | 1 673 | 1 673 |
| records the catalog could not translate (`counts.unknown`) | 0 (was 1 673) | 40 |
| `text_skipped` / `graphics_skipped` | empty | empty |
| `append_skipped` | `3A70308AAF6F18F8` | empty |

The Indonesian 40 are English rows a previous English patch left on that phone (three distinct
`Fleeting` card texts), which no Chinese layer carries. The layer was already patched, so the run's
table and texture totals measure only what that phone still lacked and are not comparable with the counts
above. **Device-verified 2026-10-10:** pushed by the patcher (session `20261010-115042`, 60 tables, 194
images), and the user reports the updated screens read English.
