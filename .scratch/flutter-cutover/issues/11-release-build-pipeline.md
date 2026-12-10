# Build and sign the Flutter release artifacts

Status: ready-for-agent
Blocked by: 03

Starts after the shell so packaging problems surface before acceptance.

- [ ] Build the Flutter Android release APK from pinned inputs (`--target-platform android-arm64`, no `--split-per-abi` versionCode offset, T5). Also build the Kotlin fallback. Sign both with `tools/ci/sign_android.ps1` (v3 with the lineage key). Verify application ID, certificate, and versionCode order from the actual artifacts: current Kotlin < Flutter < Kotlin fallback. Reserve a code above the fallback for the next Flutter update.
- [ ] On the signed APKs, check every `.so` and the APK for 16 KiB ELF and ZIP alignment (T14). Compare the Flutter merged manifest against ticket 03's contract.
- [ ] Package the Windows runner, Rust bridge, runtime DLLs (T12), ADB, required patch assets, and `hokace-cli.exe` (`--selftest`, `--smoketest`, `--pc-selftest`, `--pc-job`). Run CLI smoke and launch the packaged GUI through Rust bridge initialization from outside the repo with Python absent.
- [ ] Add both builds to CI beside the existing workflows, without replacing them.
