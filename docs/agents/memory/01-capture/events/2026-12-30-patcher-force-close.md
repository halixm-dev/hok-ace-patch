# 2026-12-30: patcher closes in the middle of a patch after 2.1.4.2

- **Report:** users say 2.1.4.2 is the last stable version. It is also the last Kotlin and Python app.
- **Found by reading, not reproduced:** no phone was connected and no affected user's log was available.
  - Each step is its own foreground service. The Kotlin app started the next one only while its screen was
    visible; the Flutter app started it from the background too, which Android 12 and later refuse. The
    refusal reaches Dart as an error, not a crash, but it leaves an unprotected background app that Android
    may close.
  - `onDestroy` cleared the busy flags under a running Rust action and sent it no signal.
  - The saved log had lost the exit reasons and memory readings, so no user log could show the cause.
- **Unverified:** that the refused start is what users saw. An exit list from an affected phone settles it:
  `LOW_MEMORY` at importance 400 fits, `CRASH_NATIVE` or importance 100 and 125 does not.
- **Ruled out on the PC:** the Rust engine using more memory. An English build of data 2.1.0.1 peaked at
  1,322 MB working set in Rust and 1,334 MB in the 2.1.4.2 Python engine. Measure the child process, not the
  `.venv` launcher stub, when repeating it. Neither figure includes Flutter or the phone-only stages.
