# 2026-12-31: a "force closed" log with no crash in it

- **Report:** "the app forced close", with a log from patcher 2.2.2.2 on Android 12 (MIUI). The player did not say
  which app.
- **What the log proves:** the patcher did not crash between 2026-12-17 and the export. All 16 exits Android kept are
  installs, cleared data, a swipe from recents, or Android removing the app in the background. The only exits at
  importance 100 are installs of an update. The trace holds no action after 2026-12-19.
- **What it suggests:** the phone restarted in the 75 minutes before the export. The last exit was `empty for 2089s`, and a
  frame drawn 74 minutes later carries a clock of only 1,441 seconds. Both use Android's awake-time clock in the Android 12
  source (`OomAdjuster`), so it can only drop at a restart; the phone's own MIUI build was not checked.
- **What it cannot show:** anything about the game. Android tells an app only about its own exits.
- **Unverified:** the cause. The game's own exit record (`dumpsys activity exit-info com.tencent.tmgp.osgame`) and the
  answer to "which app, and did the phone restart?" settle it.
- **`dumpsys activity exit-info` changes with Android:** 12 prints one field on a line, 15 several. Read it by field.
- **Next time:** use [Read a crash](../../../../runbooks/read-a-crash.md) before looking for a patcher bug.
