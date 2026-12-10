# 01: Move the catalog supplement's strings out of code

Status: resolved

## Scope and files

`tools/catalog_supplement.py` is 5,426 lines, almost all of it the `TEXTS` and `LEADERBOARDS` tables. It grows with every game data update (17 changes since October), so data churn reads as code churn. Separately, `tools/research/catalog_additions.json` (applied by `tools/research/apply_catalog_fixes.py`) also adds new strings, so two mechanisms do one job.

Do this with the next game data update, when the supplement is being edited anyway.

## Steps

1. Move `TEXTS` and `LEADERBOARDS` into data files under `resources/` (for example one `resources/catalog_supplement/<data-version>.json` per update, `{zh: [en, id]}`), keeping each update's strings together. Keep the generators in Python: `entries`, `derived`, `TIERED_TITLES`, `TIERS`, `RANKS`, `chinese_number`, `check`, `apply`.
2. Load the files in `catalog_supplement.entries`. Make sure both patchers carry them: the frozen exe (an `--add-data` entry in `app/build_exe.py`, then `--smoketest`) and the Android engine assets (`android/app/build.gradle.kts` copies `tools/` into `engine/tools`; a `resources/` file needs its own `from(...)` rule).
3. Decide, and write down in `docs/features/terminology-table.md` or the supplement docstring, when a new string goes to the supplement and when to `catalog_additions.json`. Merge the two if they turn out to be the same job.
4. Keep the three rules in the docstring: the catalog wins, placeholders are kept exactly, tiers and ranks are generated.

## Acceptance

- [x] `catalog_supplement.entries(unique, code)` returns the same pairs as before, for `en` and `id` (compare the dicts before and after the move).
- [x] EN and ID builds of the current pristine layer are byte-identical before and after (`compare_continuation_controls.py capture` / `compare`).
- [x] `--smoketest` passes on the frozen exe; the Android unit tests and a full-codec build pass.
- [x] AGENTS.md's "Update strings" rule still holds (`adaptive.validate_translation`).

## Comments

- 2026-11-19: done in PR #20 (merge 349696a). One file per data version became one `texts.json` of `{note, texts}` sections, one per group, so each update's strings stay together without 55 files. Decision: a data update's strings go to the supplement; `catalog_additions.json` is corrected only, never extended, so they were not merged (merging would change the shipped catalog bytes). Evidence: lab notebook, 2026-11-19. Not run: a phone patch with this build.
