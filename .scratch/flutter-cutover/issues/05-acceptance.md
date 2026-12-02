# Verify Flutter parity and live rollback

Status: ready-for-human
Blocked by: 04

- [ ] Compare both language app-case results and payload hashes. Run writable PC install, repeat install, switch and restore on a disposable copy. Record toolchain, game versions and failures.
- [ ] Run the live PC launcher and screen check, and the physical phone Translate, Switch, Remove and interruption/recovery checks for the shipped paths. Verify the normal APK is back in place after temporary-access flows.
- [ ] Verify an in-place Android upgrade from the current app with the existing signing identity and retained state. Check release APK ELF and ZIP alignment.
- [ ] Record the versioned verdicts and rollback evidence in the lab notebook. Release waits for all applicable gates to pass.
