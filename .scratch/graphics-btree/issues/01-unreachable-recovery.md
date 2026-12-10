# Unreachable-slot fallback and direct recovery flow

Status: resolved
Implementation: complete
Verification: 15 offline fallback/pre-review checks and 26 earlier emulator UI/private-store checks pass; affected Redmi unavailable

The needs-info status applies to the original corruption diagnosis, not to an unfinished code change.

## Ranked fallback hypotheses tested

| Rank | Hypothesis and prediction | Result |
|---|---|---|
| 1 | The generic staging exception bypasses scoped recovery; the real checkpoint seam should reproduce the exact error and offer no plan before the fix | Red: exact RuntimeError escaped; green: typed failure offers package 15 only |
| 2 | Failed-attempt cleanup loses the reason; a parent-session record should survive reset and permit planning | Checked through real reset and planner |
| 3 | Reusing a refusal after inputs change could delete the wrong package; changed snapshot, engine or delta records must invalidate it | Checked; stale records offer nothing |
| 4 | Matching error text could wrongly grant scope; generic lookalike errors, malformed records and absent packages must offer nothing | Checked; no plan |

## Verification

`check_unreachable_redownload.py` covers the checkpoint failure, cleanup, plan scope and
stale evidence. The source snapshot stays unchanged and no deletion record is written by discovery.
The healthy real package replay passes. Neither test reproduces the old updater's corruption history.

The expanded 15-case suite also covers discovery before staging, combining multiple broken texture
packages with mixed packages, live-slot exclusion, real file-delta reconstruction, skipping already
selected packages, and refusing both kinds of incomplete inspection. The healthy real layer's 290
packages pass a read-only scan of the 402 targets from both catalogs without false deletion candidates.

## Comments

2026-11-12: User requested direct deletion from the review card, followed by opening the game and returning
to continue. Removed the extra deletion and download-confirmation dialogs; the explicit deletion button
approves only the run id and digest displayed on the card. Leaving or returning alone grants nothing.

2026-11-12 follow-up: user asked to check mixed data and B-tree failures before the same review.
Red: the minimal real planner test returned only mixed package 19 and omitted broken package 15.
Ranked predictions were (1) inspection before review finds both, (2) restoration before selecting a
suspect avoids unnecessary deletion, (3) collecting all failures avoids first-error-only discovery.
All three pass. No unknown mixed/tree-inspection result is silently dropped into a partial plan.

- 2026-11-19: the user reports the unreachable-slot case solved on the latest patch (1.11.1.1). Closed on that report; the original corruption diagnosis was not re-measured.
