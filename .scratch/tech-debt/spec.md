# Tech debt left from the 2026-11-17 audit

Status: in flight. Source: the `/engineering:tech-debt` audit of 2026-11-17, scored (Impact + Risk) × (6 − Effort).

## Problem

The audit ranked ten items. These are done on `feat/automatic-continuation`:

- #1, offline checks in CI (`402740c`, later checks added with their changes)
- #2, the Windows exe in CI (`0fa48a8`)
- #3, pipeline tests (`check_append`, plus the existing `check_btree_split` and `check_pristine_delta`)
- #5, the `tools/research/` rule (`61d36a5`)
- #6, `except Exception` sites narrowed or commented (`61d36a5`)

## Remaining work

[04. Update the Android build tools](issues/04-android-toolchain-update.md) (score 15).
Use a dedicated device cycle to check the toolchain update.

## Closed work

| Ticket | Result |
|---|---|
| 01. Catalog supplement data | PR #20 moved the strings into grouped sections in `resources/catalog_supplement/texts.json`. |
| 02. Split large patcher files | The Android and Windows splits shipped. The Wireless debugging cycle covered force-stop during build, Remove and worker loss mid-apply. [Device evidence](../../docs/evidence/2026-11-18-to-19.md) |
| 03. Shared orchestration decisions | PRs #26 and #27 shared `pristine_delta.layer_verdict` and `pristine_delta.knowledge_identity`. [Parity evidence](../../docs/evidence/2026-11-18-to-19.md) |

The versioned data scratch folders still hold the evidence cited by the lab notebook and feature
records. The runtime requires Python 3.12.
