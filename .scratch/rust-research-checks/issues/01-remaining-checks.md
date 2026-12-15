# Carry forward the remaining Rust research checks

Status: ready-for-agent

- [x] Inventory the remaining checks by input and confirm the named generators in [Wave 9](../../../rust/MAP.md). BC7 PC capture and `time-build` and atlas label drafts have parity evidence.
- [ ] Group remaining ports by input data. Record Python/Rust parity per unit and document skipped fixtures. Keep one-off probes and shipped artwork outside this work.
- [ ] Preserve Python reference checks until each replacement passes. Surface any check the Flutter release needs to [flutter-cutover ticket 12](../../flutter-cutover/issues/12-offline-parity.md).

| Inputs | Remaining checks |
|---|---|
| Staged or mixed game layers | `check_changed_input_controls`, `check_update_redownload` |
| Refactored/new Python checks (since 2026-12-10) | `check_lua_edits`, `check_package_mutation`, `check_pb_text`, `check_pc_catalog`, `check_s2_lua` |
| Python-only architecture guard | `check_staging_passes` (import-cycle / pass-order guard; keep in Python) |

Ported to `rust/hokace/core/src/bin/` and tracked in [Wave 9](../../../rust/MAP.md#wave-9-research-checks-adr-011): `check_asset_restore`, `check_update_repatch`, `check_windows_checkpoints`, `check_windows_controls`, and `check_windows_recovery`.

`check_android_process_death` matched Python across ten fake-ADB scenarios. A physical-device run remains unverified.

`check_windows_file_transaction` covers 21 transaction cases on the shared fake device. The changed-only recovery snapshot is covered by a Rust unit test.

`check_windows_signing` matched all 18 offline scenarios, including the APK identities and full-file hashes.

The independent Rust repatch fixtures cover language switching, Remove, reinstall, newer-download delta replacement, legacy bootstrap, and pull boundaries. The Python reference passed all 15 cases.

`check_bridge_continuation` passed 27 offline scenarios in both implementations, with outputs or case variants compared in 15. The two exact file-open count checks remain in Python.

`check_graphics` matched all 111 checks on the November 25 dump, including both encoder counts and zero calls on each rerun. The extension-loading and fallback probes in `check_bc7_native` remain in Python.

`check_unreachable_redownload` matched all 15 synthetic plans and refusals.
