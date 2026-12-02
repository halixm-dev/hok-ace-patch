# Pass the live gates

Status: ready-for-human
Blocked by: 12

- [ ] Run the PC cycle (`docs/runbooks/pc-cycle.md`) on the Flutter Windows build: launcher start, window title and the translated screens.
- [ ] Run the device cycle (`docs/runbooks/device-cycle.md`) on the Flutter APK: Translate, Switch, Remove, interruption and recovery, for each shipped provider. Verify the normal APK is back in place after the temporary-access flows.
- [ ] Install the Flutter APK over the current Kotlin app on a phone stopped at one ticket 06 boundary. Confirm the run continues and the Shizuku permission survives.
- [ ] Record the versioned verdicts and rollback evidence in the lab notebook. Release waits for every gate to pass.
