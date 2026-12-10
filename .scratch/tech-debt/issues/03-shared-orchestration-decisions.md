# 03: Share the orchestration decisions between the two patchers

Status: resolved (both moves merged: PR #26, PR #27)
Blocked by: none (automatic-continuation 01-19 merged in PR #18)

## Scope and files

`android/app/src/main/python/android_bridge.py` (1,926 lines) has its own checkpoint, restore and Re-download logic. On Windows the same work is spread across `app/patcher_core.py`, `app/device_transaction.py` and `app/windows_checkpoints.py`. The pristine-delta rule is enforced in four files. `resume_point` and `OwnedRun` on `feat/automatic-continuation` already pull some decisions into one place.

This needs a design decision before code, so it waits until ticket 19 settles the continuation behaviour.

## Steps

1. List each decision both patchers make: resume point, reuse of a receipt, pristine-delta rebuild or refusal, Remove's deletions, Re-download planning. Record where each one lives on each side.
2. Propose which pure decisions move to a shared module under `tools/`, imported by both (Android runs `tools/` through Chaquopy). Device I/O stays in each patcher. Record the choice as an ADR if it changes a boundary.
3. Move one decision per change, with its check (`check_bridge_continuation.py`, `check_windows_checkpoints.py`, `check_pristine_delta.py`).

## Acceptance

- [ ] The decision list and the proposal are reviewed by the user before any code moves.
- [ ] Each move keeps both patchers' outputs identical (`compare_continuation_controls.py`, `check_windows_remove.py`) and their offline checks green.
- [ ] AGENTS.md's rule that the two patchers never share one pristine delta still holds.

## Comments

- 2026-11-19: steps 1-2 written in [03-decisions.md](../03-decisions.md): two pure moves into `tools/pristine_delta.py` proposed (`layer_verdict`, `knowledge_identity`). Waiting for review before code.

## Comments

- 2026-11-19: the user approved both moves. Move 1, `pristine_delta.layer_verdict`, merged in PR #26.
  `check_asset_restore` gave the same 58 PASS as master, `check_update_repatch` had identical output and
  `check_windows_remove` the same counts. Move 2, `pristine_delta.knowledge_identity`, merged in PR #27,
  with byte-identical identities. Open: Windows gaining Android's two extra Remove refusals would be its own ticket.
