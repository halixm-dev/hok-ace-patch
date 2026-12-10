# Pass the live gates

Status: ready-for-human
Blocked by: 12

- [ ] Run the PC cycle (`docs/runbooks/pc-cycle.md`) on the Flutter Windows build: launcher start, window title and the translated screens.
- [ ] Run Windows USB Install → Close during an active run → Resume after reopening → Remove on a real phone. Verify the game starts and the normal APK and pristine bytes are restored.
- [ ] Run the device cycle (`docs/runbooks/device-cycle.md`) on the Flutter APK: Translate, Switch, Remove, interruption and recovery, for each shipped provider. Verify the normal APK is back in place after the temporary-access flows.
- [ ] Interrupt the current signed Kotlin app after apply and before verification. Install the signed Flutter APK over it without uninstalling. Verify the saved run continues, Shizuku permission survives, and the normal game APK is restored.
- [ ] Interrupt a Flutter-started run at the same boundary. Install the exact signed, higher-versionCode Kotlin fallback over Flutter without uninstalling. Verify it finds the latest provider and worker-starter settings, retains Shizuku permission, resumes the run, and can Remove using the retained pristine delta. Verify the normal APK and restored game-file hashes.
- [ ] Record artifact hashes, versionCodes, device and game versions, and both recovery verdicts in the lab notebook. Release waits for every gate to pass.
