# Build and sign the Flutter release artifacts

Status: ready-for-agent
Blocked by: 03

Starts after the shell so packaging problems surface before acceptance.

- [ ] Build the Android release APK from pinned inputs (`--target-platform android-arm64`, no `--split-per-abi` versionCode offset, T5). Sign it with `tools/ci/sign_android.ps1` (v3 with the lineage key) and verify the application ID and certificate against the current release.
- [ ] Check every `.so` and the APK for 16 KiB alignment and ZIP alignment (T14).
- [ ] Build the Windows release folder with the VC++ runtime DLLs (T12) and the CLI (`--selftest`, `--smoketest`, `--pc-selftest`). Run `--smoketest` on it.
- [ ] Add both builds to CI beside the existing workflows, without replacing them.
