# Tech debt left from the 2026-11-17 audit

Status: in flight. Source: the `/engineering:tech-debt` audit of 2026-11-17, scored (Impact + Risk) × (6 − Effort).

## Problem

The audit ranked ten items. These are done on `feat/automatic-continuation`:

- #1, offline checks in CI (`402740c`, later checks added with their changes)
- #2, the Windows exe in CI (`0fa48a8`)
- #3, pipeline tests (`check_append`, plus the existing `check_btree_split` and `check_pristine_delta`)
- #5, the `tools/research/` rule (`61d36a5`)
- #6, `except Exception` sites narrowed or commented (`61d36a5`)

Four remain, one ticket each:

| Ticket | Audit item | Score | When |
|---|---|---|---|
| [01](issues/01-catalog-supplement-to-data.md) | #4 `catalog_supplement.py` is data inside code | 20 | at the next game data update |
| [02](issues/02-split-large-android-files.md) | #7 large files that change often | 18 | whenever a ticket touches `MainActivity.kt` |
| [03](issues/03-shared-orchestration-decisions.md) | #8 desktop and Android orchestration duplicated | 16 | after automatic-continuation ticket 19 |
| [04](issues/04-android-toolchain-update.md) | #9 Android build tools from 2024 | 15 | in a dedicated device cycle |

## Implementation Decisions

- Each ticket is a behaviour-neutral change: staged bytes, summaries and deltas stay identical, checked with
  `tools/research/compare_continuation_controls.py` (or the Android unit tests for Kotlin-only moves).
- None of them changes a rule in `AGENTS.md`; a ticket that finds it must, stops and asks.

## Out of Scope

- Audit #10 (archive `.scratch/data-*`): withdrawn. Those folders are evidence the lab notebook and feature
  records cite, not finished work.
- Python 3.12 and `resources/runtime/`: fixed by the runtime bytecode, not debt.
