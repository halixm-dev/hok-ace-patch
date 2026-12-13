# Handoff: translate the S2 successor-table strings

Status: done — see `handoff-report.md` for the result, commits, verification and follow-ups.

You are translating Chinese game text into English and Indonesian for the HOK ACE Language Patcher. The work
is mechanical: read a JSON batch, write a JSON file of translations, run one merge command, fix what it
refuses, and move on to the next batch. Do not change any code.

## Background (read once)

Game data 2.0.1.2 ("S2: Gods and Demons") moved 43 text tables to new hashes. The patcher now admits them
(`catalog_updates.SEASON_TABLE_SUCCESSORS`, on branch `feat/s2-successor-tables`), and the catalog
translates 83% of their rows. The rest is **3,119 distinct Chinese strings (51,122 rows)** that neither
catalog has: S2 card effects, heroes, talents, equipment, tower floors, events. They stay Chinese on the
Card menu and elsewhere until they are added to the catalog supplement,
`resources/catalog_supplement/texts.json`, as one new section. See `docs/evidence/2026-12-10-s2-apk.md`,
"S2 text tables", for the measurement.

## Setup

1. Work on top of `feat/s2-successor-tables`. Your branch must contain `.scratch/s2-supplement/` and
   `tools/catalog_updates.py` with `SEASON_TABLE_SUCCESSORS`; if it does not, stop and ask.
2. Use the repo's Python 3.12: `.venv\Scripts\python.exe` (create it with `setup.bat` if missing). Run every
   command from the repo root in PowerShell. Set `$env:PYTHONIOENCODING = "utf-8"` first, or printing
   Chinese fails.
3. The two dumps the script reads must exist: `D:\scratch\s2-2.0.1.2\game\WXQ_Data\Package\builtin\1` and
   `D:\scratch\timed-run\game-1.12.0.3\packages\1`. Only `extract` and `remaining` need them; you can
   translate and merge without them.

## Files

| Path | What it is |
|---|---|
| `.scratch/s2-supplement/batches/batch-001.json` … `batch-039.json` | Your input: up to 80 strings each |
| `.scratch/s2-supplement/done/batch-NNN.json` | Your output, one per input batch (create `done/`) |
| `.scratch/s2-supplement/missing.json` | Every string still to translate, with row counts and tables |
| `.scratch/s2-supplement/s2_supplement.py` | The toolkit: `extract`, `batches`, `merge`, `remaining` |

Each input item looks like:

```json
{"zh": "...Chinese source...",
 "previous": {"zh": "the 1.12 wording of this row", "en": "its catalog English", "id": "its catalog Indonesian"},
 "hints": {"整备": ["Prepare", "Prepare"], "阿科米亚核心": ["Arcomia Core", "Arcomia Core"]}}
```

`previous` (present for 881 strings) is the same row before S2. Often only a number or a clause changed:
copy the previous translation and change only what changed. `hints` are the catalog's own translations of
terms inside the string.

## The loop (one batch at a time)

1. Read `batches/batch-NNN.json`.
2. Write `done/batch-NNN.json` as one JSON object, `{"<zh exactly as given>": ["<English>", "<Indonesian>"]}`,
   with every item of the batch. UTF-8, valid JSON.
3. Merge it:

   ```powershell
   .venv\Scripts\python.exe .scratch\s2-supplement\s2_supplement.py merge .scratch\s2-supplement\done\batch-NNN.json
   ```

   It prints `merged N` and lists every `REFUSED` source with the reason, exiting with code 1 when any
   were refused. Fix those entries in your `done` file and run the same command again; re-merging a
   fixed file is safe and replaces your earlier entries.
4. Go on to the next batch. Every five batches, commit (see "Commits").

## Translation rules (the merge enforces the first four)

1. **Keep markup byte for byte.** Every `{...}` placeholder, `%s`, `%d`, `\n`, and tag (`<b>`, `</b>`,
   `<color=#ffffff>`, `<a href=11>`, `</a>`, `</color>`) must appear in the target exactly as in the
   source, the same number of times. Translate only the text between tags. Symbols inside links such as
   `╬`, `╥`, `╦` stay as they are.
2. **No Chinese in a target.** Translate every character, names included.
3. **Copy the source key exactly**, including full-width punctuation. A changed key is refused as
   "not in missing.json".
4. **Both languages, never empty.**
5. **Use the catalog's terms.** When `hints` or `previous` names a term, use exactly that wording, with the
   same capitalization: hero names (李元芳 = Fang, 狂铁 = Biron), keywords (整备 = Prepare,
   夺取 = Steal, 开团 = Initiate), factions (河洛 = Central Plains, 建木 = The First Lands). Do not
   invent a new name for something a hint already names.
6. **Style:** short, game-UI English. Capitalize game terms as the catalog does (Level, Hero, Effect Card,
   Round, Chessplayer, Energy). Numbers as digits. Use the `previous` English as the style model.
7. **Indonesian:** the catalog keeps English game terms (Hero, Level, Round, Damage, Shield) inside
   Indonesian sentences and puts the head noun first (Kartu Efek, Hero Totem). Copy that from `previous.id`
   and `hints`.
8. When a source is only a name or a short label, translate it as a name or label, not as a sentence.

## When to stop and ask

- `merge` refuses an entry for a reason other than the four above.
- `missing.json` or the batches are missing, or `extract` fails.
- You find the same Chinese term translated two different ways in `hints` across batches: pick the
  catalog's (the `hints` value) and note it in your report.

## Done when

1. All 39 batches are merged with nothing refused.
2. `remaining` reports 0 (or only strings you list in your report with the reason):

   ```powershell
   .venv\Scripts\python.exe .scratch\s2-supplement\s2_supplement.py remaining
   ```

3. The supplement still loads in both languages (this raises if any placeholder broke):

   ```powershell
   .venv\Scripts\python.exe -c "import sys; sys.path[:0]=['tools','app']; sys.path.append('resources/runtime'); from engine_hooks import install; install(); from wxq_patch import adaptive; from pathlib import Path; [print(f, adaptive.load_catalog(Path('resources', f)).supplemented) for f in ('catalog','catalog_id')]"
   ```

4. Your report lists: batches done, strings merged, anything left out and why, and any term conflicts.

## Commits

Commit only `resources/catalog_supplement/texts.json` and your `done/` files, with conventional messages
such as `feat: add S2 successor-table strings, batches 1-5`, ending with the attribution line your
environment gives. Do not push, open a PR, edit code, or touch the catalog files
(`resources/catalog*/catalog.json.gz`).

## Not your job

Device testing, the two tables with no predecessor (`44D25A051A81C0B7`, `EC965FAABDD109D8`), images, and
the PC edition. The owning session updates `tools/catalog_supplement.py`'s docstring, the coverage record,
and the evidence entry after your report.
