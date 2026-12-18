# Pass the live gates

Status: ready-for-human
Blocked by: 12

- [ ] Run the PC cycle (`docs/runbooks/pc-cycle.md`) on the Flutter Windows build: launcher start, window title and the translated screens. (Install, launcher start/file acceptance, Check `Installed: English`, user-confirmed English in-game screen walk, and Remove translation passed on 2026-12-18; post-Remove launcher re-acceptance without a repair prompt remains pending.)
- [x] Run the device cycle (`docs/runbooks/device-cycle.md`) on the Flutter APK: Translate, Switch, Remove, interruption and recovery, for each shipped provider. Verify the normal APK is back in place after the temporary-access flows. (Root and Wireless passed Translate, Switch, Remove and Stop-safely recovery on v313; Shizuku passed the same four runs on v311 and continued a saved run on v313; normal game APK hash `ca34e875...` unchanged; see `docs/evidence/2026-12-18-flutter-live-acceptance.md`.)
- [x] Install the Flutter APK over the current Kotlin app on a phone stopped at one ticket 06 boundary. Confirm the run continues and the Shizuku permission survives. (Kotlin 308 stopped at `STAGED`, run `fb082cc6...`; Flutter v313 auto-continued the same run and used Shizuku uid 2000 without a new prompt, restored the normal APK; engine identity changed so the staged output was rebuilt from the verified snapshot.)
- [ ] Record the versioned verdicts and rollback evidence in the lab notebook. Release waits for every gate to pass.
