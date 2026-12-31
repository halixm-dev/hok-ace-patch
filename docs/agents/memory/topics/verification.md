# Verification lessons

## Report the last checkpoint actually observed

For phone and PC patch changes, tie a pass to the edition, the versions required by its runbook, and the observed checkpoint. Offline checks establish what the files contain. Verify how a screen looks or behaves by reaching it in the game on that edition. When only offline evidence is available, report the screen verdict as pending.

See the [device cycle](../../../runbooks/device-cycle.md#steps), [PC cycle](../../../runbooks/pc-cycle.md#steps), and [verification event](../01-capture/events/2026-12-07-verification-evidence.md). Unverified screen and recovery checks stay tracked in [Management Training & Dividend](../01-capture/events/2026-12-07-management-training-dividend.md), [Secret Technique font preview](../01-capture/events/2026-12-07-secret-technique-font-preview.md), [disconnected re-download restore](../01-capture/events/2026-12-19-restore-interrupted-patch-no-op.md), and [S2 Encyclopedia tabs](../01-capture/events/2026-12-20-s2-encyclopedia-tabs-and-card-pack-covers.md).

## Check the installed build and fresh output before debugging an unchanged screen

Before debugging the translation pipeline when an on-device screen still looks unchanged, confirm that the installed patcher build includes the change and that the run wrote fresh package files (`written_files > 0` in `resource-metrics.json`, updated package mtimes) rather than reusing pre-change cached output or a no-op re-translate.

See the [card-pack covers cycle](../../../features/card-pack-covers-cycle.md#report) and [2026-12-20 S2 covers event](../01-capture/events/2026-12-20-s2-encyclopedia-tabs-and-card-pack-covers.md).

## Census the saved bytes

When checking a translation count, stage into empty output and read the effective assets directly. A check that translates again can hide remaining Chinese, and reused output can inflate the counts. The 1.9.0.1 rerun exposed one encoder-refused row per language.

See the [corrected 1.9.0.1 evidence](../../../coverage/game-data-updates.md#2026-11-05-game-data-1901) and [2026-12-10 isolated-python event](../01-capture/events/2026-12-10-isolated-python-read-raw.md).

## Compare S2 pristine read-backs against the downloaded layer, not `prime/1`

For S2 pristine read-backs, compare staged package `1` against a snapshot of the downloaded layer from the same game data version, not a census work folder's `prime/1`. `artifacts/s2-translation/text-snapshot` is that snapshot for `2.0.1.2` only. In that version the downloaded layer holds 100 rows in the official lineup bin whereas the S2 APK's package `1` copy holds 97.

See the [2026-12-10 isolated-python event](../01-capture/events/2026-12-10-isolated-python-read-raw.md) and [S2 official lineup text](../../../evidence/2026-12-10-s2-apk.md#s2-official-lineup-text).

## Do not take a dump after Remove translation as pristine on a test phone

Remove translation restores what the pristine delta recorded. If files were staged by hand before that delta was made, the delta holds the translated bytes as the original. Before you call a dump pristine, decode a few textures the patcher edits (the S2 room buttons in package `19` show it at a glance) as well as counting text.

See the [2.3.0.1 record](../../../coverage/game-data-updates.md#2026-12-31-game-data-2301).
