# Ticket 03: decision list and proposal

Status: for the user's review. No code moves until it is approved (ticket 03, Acceptance).
Read on master `440048c`, 2026-11-19. Automatic-continuation tickets 01–19 are merged (PR #18), so the ticket's blocker is gone.

## 1. The decisions each patcher makes, and where

| Decision | Windows (`app/`) | Android (`android_bridge.py`, Kotlin) | Same rule? |
|---|---|---|---|
| **Resume point** after an interrupted run | `patch_session.resume_point` (Python, pure) | `AutomaticRoute` + `RunStore` (Kotlin) | Similar intent, different state models and languages |
| **Pristine layer verdict**: first install, rebuilt, stale delta read as first, or refuse | `Patcher.restore_pristine` + `check_first_delta` | `_restore_pristine` | Same core rule, written twice (below) |
| Which files hold this patcher's translation | `pristine_delta.files_at` (shared) | `files_at` / `mobile_snapshot.package_files_at` | Already shared |
| Files an update replaced: accept, restore or refuse | `accept_replaced`, restorable **refused** | `accept_replaced`, restorable **restored** (ADR 0008), decision cached per snapshot | Deliberately different |
| First delta for a phone patched before deltas | `bootstrap_delta` | none | Windows only |
| Fallback to a pending delta | `delta.pending.bin` fallback | none (no pending stage) | Windows only |
| **Remove's refusals** | `write_back_pristine`: no record → refuse | `build_removal`: no record, created files, already untranslated → refuse | Android refuses two more cases |
| **Pristine knowledge identity** (what a checkpoint's delta identity covers) | `windows_checkpoints.active_delta_identity`: 5 names incl. `delta.pending.bin` | `_delta_identity`: 4 names | Same idea, different name lists |
| **Checkpoint reuse** | `windows_checkpoints.reuse_completed` | `checkpoint_identity`, `copy_completed_checkpoint` | Identity keys and receipts already shared (`run_artifacts`) |
| **Keep the delta** after a verified install | promote pending through the push transaction | `keep_delta`: empty delta deletes, else write | Different transaction models |
| **Re-download planning**, stuck update, unfinished download, unreachable slot | none | `_plan_redownload`, `_refuse_stuck_update`, `_refuse_unfinished_download`, `_unreachable_packages` | Android only |

The pristine-delta rule (each patcher keeps its own delta) is enforced by each side's own keep folder and `info.patcher`, not by shared code.

### The duplicated core, side by side

Both `restore_pristine` and `_restore_pristine` decide, in this order:

1. No delta: files at a staged hash → refuse ("already translated, cannot rebuild"); none → first install.
2. Rebuild incomplete and no file holds the translation → the delta is stale: first install (text signal decides).
3. Rebuild incomplete otherwise → `accept_replaced`; any refused package → refuse ("files changed" / `UPDATE_MIXED`).
4. A translated file the rebuild did not cover → refuse ("uncovered").
5. Otherwise → rebuilt.

Each side then maps the verdict to its own message (strings keys on Windows, bridge constants on Android) and its own I/O.

## 2. Proposal

Move only pure decisions, into `tools/pristine_delta.py` (both patchers already import it; Android runs it through Chaquopy). Device I/O, messages, the asset restore and the decision cache stay where they are. No boundary changes, so no ADR.

1. **`pristine_delta.layer_verdict`** (first move). Input: delta present, the rebuild report, the translated files, the packages refused after `accept_replaced` (each side passes its own: Windows restorable+refused, Android refused after restore). Output: `FIRST`, `STALE`, `REBUILT`, or a refusal kind (`TRANSLATED_NO_RECORD`, `CHANGED`, `UNCOVERED`) with the names. Both `restore_pristine` and `_restore_pristine` call it and keep their own messages. Checks: `check_pristine_delta.py` (new cases for each verdict), `check_bridge_continuation.py`, `check_windows_checkpoints.py`, `compare_continuation_controls.py` before/after, `check_windows_remove.py`.
2. **`pristine_delta.knowledge_identity(keep, names)`** (second move): the lstat/link guard and file identities both sides compute; each side keeps its own name list, so Windows still covers `delta.pending.bin`.

### Left where it is, and why

- **Resume point**: Python on Windows, Kotlin on Android; sharing would put a Chaquopy call into routing. Not worth it.
- **Re-download and its refusals**: Android only; they move only if Windows gains Re-download.
- **Remove's two extra Android refusals**: moving them into shared code would change Windows behaviour. Separate decision if wanted.
- **Keep the delta**: the two transaction models differ (pending promote vs. `keep_delta`).
- **Checkpoint reuse**: what can be shared already is (`run_artifacts`).

### Effect on ticket 02

The moves touch `patcher_core.py` and `android_bridge.py`, not `PatchCoordinator.kt`, so splitting `PatchCoordinator.kt` need not wait for this. `patcher_core.py` should be split after move 1.

## Open questions for the review

1. Approve move 1 (`layer_verdict`) and move 2 (`knowledge_identity`)?
2. Should Windows gain Android's two extra Remove refusals (created files, already untranslated)? That is a behaviour change, so it would be its own ticket.
