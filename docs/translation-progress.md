# Translation coverage

The translation is partial in English and Indonesian. Coverage is measured per game version, edition, and language. Use the run's own summary for its counts and report textures as **applied**. A live screen check establishes what players see.

## Recent recorded checks

| Run | Recorded result |
|---|---|
| Mobile game data 2.3.0.1, English and Indonesian, 2026-12-31 | The package 1 census found 409 missing sources in 1,459 rows per language and 0 missing allowed Official recommendation lineups. The supplement covers all 409 and ten more in two newly admitted tables. Three of the 22 S2 Lua hooks were updated. Screen checks were pending. [Version record](coverage/game-data-updates.md#2026-12-31-game-data-2301) |
| Mobile game data 2.1.0.2, English, 2026-12-20 | Card-pack covers config bin `9E45602F1857539D` re-enabled on `SAFE_ASSETS`. The Starting Lineup screen passed on Flutter APK `2.1.4.7` (`2010407`) on Redmi Note 9 Pro `ebad528e` (`written_files: 4`, `package 1: 2 extra assets translated`, live `1_0.db` SHA-256 `415fde7f…d5ab5`): Diamond Frenzy > Starting Lineup draws **Defy Fate Card Pack** and English hero labels; cover-art images and `卡包`/`英雄` captions stay Chinese. A full Diamond Frenzy match was not watched. [Card-pack covers record](features/card-pack-covers-cycle.md) |
| Mobile game data 2.1.0.2, English and Indonesian, 2026-12-19 | The package 1 census of the pre-patch snapshot found 0 missing sources in 0 rows per language in the 645 catalogued tables read and 0 missing allowed Official recommendation lineups; no supplement entry or table admission was needed. A package 1 offline build read back no Chinese in the 645 catalogued tables or the allowed lineup bin. One ambiguous asset stayed refused. Screen checks were pending. [Version record](coverage/game-data-updates.md#2026-12-19-game-data-2102) |
| Mobile game data 2.1.0.1, English and Indonesian, 2026-12-17 | The package 1 census of the pre-patch snapshot found 190 missing sources in 1,069 rows per language. After the supplement and one newly admitted table, the staged bytes hold no Chinese in the 645 catalogued tables read. One ambiguous asset stayed refused. Screen checks were pending. [Version record](coverage/game-data-updates.md#2026-12-17-game-data-2101) |
| Mobile game data 2.0.2.4, English and Indonesian, 2026-12-15 | The package 1 census of the pristine dump found 1 missing source in 1 row per language. After the supplement, zero missing translations remained in the 644 catalogued tables read. One ambiguous asset stayed refused. Screen checks were pending. [Version record](coverage/game-data-updates.md#2026-12-15-game-data-2024) |
| Mobile game data 2.0.1.3, English and Indonesian, 2026-12-11 | The package 1 census of the pristine dump found 2 missing sources in 19 rows per language. After the supplement, zero missing translations remained in the catalogued tables read. Thirteen ambiguous assets stayed refused. Screen checks were pending. [Version record](coverage/game-data-updates.md#2026-12-11-game-data-2013) |
| Mobile game data 2.0.1.2, English and Indonesian, 2026-12-10 | The S2 override successor census is covered by 3,119 supplement entries across 51,122 rows. [Version record](coverage/game-data-updates.md#2026-12-10-game-data-2012) |
| Mobile game data 1.12.0.1, English and Indonesian, 2026-11-25 | Package 1 offline read-back found 94 newly translated rows across 22 tables in each language. Zero missing translations in the readable catalogued tables tested. One ambiguous asset remained refused. Lobby verification for this run was pending. [Version record](coverage/game-data-updates.md#2026-11-25-game-data-11201) |
| Mobile English live patch, 2026-12-02 | 414 text tables and 352 textures applied, with one table skipped. The lobby opened and the START GAME label rendered in English. One line underneath remained Chinese. [Phone run](evidence/2026-12-01-to-02.md#2026-12-02--mi-10t-pro-with-the-rust-astc-encoder) |
| PC game data 1.12.0.3, English, 2026-11-30 | Live install and Restore passed. The user checked the lobby, card, Career, and match screens. This entry reports no coverage totals. [PC run](evidence/2026-11-26-to-30.md#2026-11-30--rust-pc-live-cycle-english-passed) |
| PC game data 1.11.0.2, English and Indonesian, 2026-11-20/21 | The engine reported 359 textures applied and 248,321 strings translated per language. Both languages reached the lobby. [PC count breakdown](coverage/coverage-by-asset.md#the-pc-edition) |

## Coverage references

| Find | Read |
|---|---|
| Older game data checks, from 1.9.0.1 to 1.12.0.1 | [Version records](coverage/game-data-updates.md) |
| Catalog contents and counters | [Catalog snapshot](coverage/catalog-snapshot.md) |
| Mobile staging, textures, and where the text comes from | [Layer census](coverage/mobile-layer-census.md) |
| Extra assets, withdrawals, Indonesian, PC, or known gaps | [Asset-by-asset record](coverage/coverage-by-asset.md) |
| Early mobile counts and changes | [Mobile baselines](coverage/mobile-baselines.md) |

## Update coverage

When a run changes what is known, record the game version, edition, language, counts, skips, and evidence link. Distinguish catalog entries, bytes applied, and screens visited. Keep historical counts with the run they describe. Link new measurements from this ledger and update the owning [feature record](features/) if behavior changes. Use the [untranslated-string runbook](runbooks/diagnose-untranslated.md) to investigate a gap.
