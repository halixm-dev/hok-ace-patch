# Mobile prime and override census

Historical coverage record. Counts, limitations, and pending checks describe the recorded versions. See the [coverage ledger](../translation-progress.md) for the latest recorded results.

## What reaches the phone

The game reads **override** (downloaded) first and falls back to **prime** (inside the APK), and every
pass here writes into override. An asset that exists only in prime is therefore unreachable by an
in-place edit, which is what the **append** pass closes: it adds records to the override copy without
changing the container's shape, so it needs the APK and nothing else. `rebuild_package` reaches the same
content by laying the package out whole, which nothing asks for today (`REBUILD_PACKAGES` is empty) and
which only Tencent's builder can do. `prime_probe.py` censuses both layers; a search for a missing asset
has to run over both.

### Textures — 398 of 398 applied

| where the edit exists | count | applied by |
|---|---|---|
| override layer only | 322 | texture pass, in place |
| both layers | 1 | whichever pass owns its package — once |
| prime only — package `1050016095` | 71 | append — `qts_insert.add_assets` |
| prime only — package `21` | 1 | append — `qts_insert.add_assets` |
| neither layer under its own hash — package `15`, through `DEVICE_REVISIONS` | 3 | texture pass, in place: `197CC5393D16E3CB`, `884E0B4581F47CF7`, `89C771ECFCDC7FBE` |
| **applied** | **398** | |

The one appended edit is `7B4CC5DF48336D2D`, the wide Central Plains panel the Card Info view draws. Its
package `21` stays out of `REBUILD_PACKAGES` on purpose: a rebuild applies it too and the game mounts it,
but on the phone the Factionless hero Yixing then draws as the game's grey placeholder. Append adds one
record to `21`'s override copy and leaves the container's shape alone.

One of those 398 is recovered rather than ported: `C9E29F61B9E73713` (Three Kingdoms) is 592x816 in the
catalog and 592x824 on the device, so the pass aligns the two images and copies only the label across
(`splice_label`). It counts as applied, but as a correctness fix: which screen draws it is not
established, so it is not evidence of anything visible.

"Applied" also never said *where*. The Career atlas `13C19E4E4486B31C` counted as one applied texture
from the day its edit shipped while 9 of its 13 English labels landed on other sprites: the catalog drew
the patch on the PC atlas layout and the port wrote it at the PC offsets (`我的棋手` stayed Chinese on the
Career screen). Since 2026-10-10 a regioned atlas is placed by the device's own sprite table, the sprites
the old port overwrote are redrawn, and the count is unchanged: still one texture, now with its 13
labels at their own sprites plus the two this repo draws (*Translated outside the catalog*).
**Device-verified 2026-10-10 on the Career screen**: pushed alone (package `19`, one texture, session
`20261010-151438`), and the user reports the screen reads right. Other screens drawing the moved
sprites were not walked.

### Text — the staged tables plus what the append takes out of package `1`'s prime layer

Text applies four ways: staged in place (`full`, falling back to `fit-only`), relocated to the end of the
shard when a longer table has no room (`relocated-text`), rewritten outside the catalog by the `extra-text`
pass, and carried out of the APK by the append (`added-from-apk`, `qts_insert.add_assets`). The last two
are what the prime layer needs; two packages carry text there, and one carries a texture:

| package | prime entries | override entries | prime only | of those, catalog tables | translate |
|---|---|---|---|---|---|
| `1` | 2873 (45.9 MB) | 403 (29.3 MB) | 2492 | 408 | **298** offered, 297 applied — 51 095 records |
| `1050016095` | 608 (5.2 MB) | 2 (0.3 MB) | 606 | 0 | 0 — but 71 catalog textures |

On this data a run reports **387 text tables for package `1`**, one of which stays Chinese: 79 assets
staged in place, 11 relocated and 297 appended out of the APK (until 2026-10-05 it was 391, with 4 more
rewritten by the `extra-text` pass); package `10`'s appended Lua label makes the run's total 388. The
chessplayer names, skills, talents and secret skills are in that 297 — the screens that draw them read
prime, so no override-only path could reach them. Package `1050016095`'s 71 prime-only textures go the
same way and are counted as images.

The refused table is `3A70308AAF6F18F8`, a 60-byte table whose LZ4 block lands exactly on its own length,
which this format cannot tell apart from a *stored* chunk; it is named in the log and counted in
`append_skipped`. The pass stages **the catalog's tables and nothing else**: `adaptive.scan` recognizes a
localization table by shape and can resolve one the catalog has no record for, and two such tables in
package `1` — `3914DBBFECD1E54D` and `63922EF4D4C86526` — were being staged by it while the rebuild path
it replaced never would have. `build_device_patch._drop_uncatalogued_tables` drops them, so a normal run
translates nothing outside the catalog; see *Knowingly left Chinese* for the two. The exception is a
mode's measured copy of catalog tables (`catalog_updates.MODE_TABLE_COPIES`): ACE Quick Match's card
tables `39E980368CABE4A4` and `FABFEBEB801B5CD9`, which left that mode's whole match Chinese until
2026-11-22 and are now listed as the catalog loads, their 16 mode-only strings from the supplement.

Relocation is why the stager no longer loses these: it used to drop 11 of package `1`'s 92 translated
override tables at the container, every one a chessplayer skill, talent or secret-skill table.

Re-measure:

```bat
.venv\Scripts\python.exe tools\research\prime_probe.py --apk "dist\HOK ACE Patcher Data\installed.apk" ^
    --game <dump> --packages 1 1050016095 21
.venv\Scripts\python.exe tools\research\check_graphics.py --game <dump> --table
```

`check_graphics.py` sees the override layer only; the APK's `assets/bin/Data/Package/builtin/` is
`prime_probe.py`'s half of the census.
