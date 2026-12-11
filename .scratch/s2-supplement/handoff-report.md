# Handoff report: S2 successor-table translations

Status: **complete**
Branch: `feat/s2-successor-tables` (local only; not pushed, no PR)

## Result

| Item | Value |
|---|---|
| Input batches translated | 39 / 39 |
| Distinct strings merged | 3,119 |
| Source rows covered | 51,122 |
| Catalog supplement section | last section of `resources/catalog_supplement/texts.json`, now 3,119 entries |
| `remaining` | `0 distinct strings, 0 rows still untranslated` |
| Load check (`catalog`, `catalog_id`) | both `10594` supplemented, no exception |

## Commits

```
889926a feat: add S2 successor-table strings, batches 1-5
367588a feat: add S2 successor-table strings, batches 6-10
9069a3e feat: add S2 successor-table strings, batches 11-15
ad809a5 feat: add S2 successor-table strings, batches 16-20
7906de7 feat: add S2 successor-table strings, batches 21-25
3dbe02d feat: add S2 successor-table strings, batches 26-30
6978f04 feat: add S2 successor-table strings, batches 31-35
d184358 feat: add S2 successor-table strings, batches 36-39
```

Every commit contains only `resources/catalog_supplement/texts.json` and the corresponding
`done/batch-NNN.json` files, with `Co-authored-by: opencode <noreply@opencode.ai>`.

## Verification

```powershell
$env:PYTHONIOENCODING = "utf-8"
.venv\Scripts\python.exe .scratch\s2-supplement\s2_supplement.py remaining
# 0 distinct strings, 0 rows still untranslated

.venv\Scripts\python.exe -c "import sys; sys.path[:0]=['tools','app']; sys.path.append('resources/runtime'); from engine_hooks import install; install(); from wxq_patch import adaptive; from pathlib import Path; [print(f, adaptive.load_catalog(Path('resources', f)).supplemented) for f in ('catalog','catalog_id')]"
# catalog 10594
# catalog_id 10594
```

Additional read-only audit: no Chinese in targets outside 4 engine variable names; no doubled
words/spaces; 227 entries where EN and ID are identical are name/label-only strings (e.g.
`Guan Yu`, `Flash`, `Ancient Coins`, `Damage Addition`).

## Omissions

None. Every key in every batch was merged; no entry was left untranslated or refused at the end.

## Term conflicts and decisions

- **扭蛋**: catalog itself uses both *Gacha* and *Capsule*. Followed its split: 群星/集魂/存钱 →
  Gacha, 极速/混沌 → Capsule; special cards → `Golden Gacha`.
- **开团**: kept **Initiate** for section consistency even where batch hints said `╪ Engage`.
- **薄日掌火 / 擎天司雨**: catalog has multiple variants (*Sunfire/Skyfall Rain*,
  *Scorching Sun/Sky-Clearing Rain*, *Sunfire Blade/Rainbringer*). Batch 036 item 31 follows its
  `previous` wording: **Scorching Sun / Raining Skies**.
- **强·大河援兵**: used hint wording **Strong: Riverlands Reinforcements** where the hint existed,
  instead of the earlier "Enhanced Riverlands Reinforcements".
- **最近**: hint glossed it `Recent` (wrong); rendered semantically as **nearest / terdekat**.

## Caveats

Four entries keep Chinese **inside `{...}` template-variable names** copied byte-for-byte from the
source, e.g. `{开奖回合:4/7/10回合中的某一}` and `{推演超OSH:20}`. These are engine identifiers, not
translatable text; changing them would break the placeholder match.

## Follow-ups for the owning session

1. Update `tools/catalog_supplement.py` module docstring for the new section.
2. Update the coverage record for the S2 successor tables.
3. Update `docs/evidence/2026-12-10-s2-apk.md` ("S2 text tables" measurement → translated).
4. Device test the Card menu and other S2 screens (explicitly out of scope here).

## Working tree note

`.scratch/s2-supplement/` (batches, parts, scripts, this report) is untracked scratch and was not
committed. Several other files were already modified in the working tree before this task
(`docs/evidence/2026-12-10-s2-apk.md`, `docs/features/extra-text-cycles.md`,
`docs/features/latin-line-breaks.md`, `tools/build_device_patch.py`, `tools/catalog_updates.py`,
`tools/engine_hooks.py`, `tools/extra_text.py`) and were left untouched.
