# 2026-12-31: a log could not say whether the game had closed

- **Report, still open:** a player says "the app forced close". The log first read for it was the wrong one, from
  another phone. Nothing below says anything about that player. Their own log has not been read yet.
- **What the wrong log showed about our logs:** it came from patcher 2.2.2.2 on Android 12 (MIUI). It held Android's
  exits for the patcher only, no phone start time, and a logcat that was nine tenths `jni` trace lines. A player whose
  game crashed would have sent the same thing.
- **Reading a restart from an old log:** the last exit was `empty for 2089s`, and a frame drawn 74 minutes later carried
  a clock of only 1,441 seconds. Both use Android's awake-time clock in the Android 12 source (`OomAdjuster`), so it
  can only drop at a restart. The phone's own MIUI build was not checked.
- **`dumpsys activity exit-info` changes with Android:** 12 prints one field on a line, 15 several. Read it by field.
- **Next time:** check that the log is the player's (phone model, patcher version, export time) before reading it, then
  use [Read a crash](../../../../runbooks/read-a-crash.md).
