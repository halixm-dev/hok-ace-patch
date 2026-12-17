# Expose the core to Dart through flutter_rust_bridge

Status: done (all checklist items verified; consumed by Ticket 12 offline parity)

The core already runs every shipped workflow through standalone entry points (`hokace_core::patcher_core::run_process`, `pc_edition::job::run`, the Android JNI host). Progress before this ticket is recorded in the [handoff](../../../rust/HANDOFF.md#cutover-ticket-01-progress).

- [x] Add the bridge crate (`crate-type = ["staticlib", "cdylib", "rlib"]`, `src/api/*.rs` as the only Dart-facing API). Pin `flutter_rust_bridge` and its codegen to one version (`2.13.0`, trap T1), and add `tools/ci/check_bridge_codegen.ps1` for reproducible codegen verification (ready to wire into CI in Ticket 11).
- [x] Expose typed inputs, results and errors for the PC edition, the Windows phone workflow and the Android host. Progress and logs are streams (`JobEvent`). Stop and Close go to the durable run record, as `OwnedControl` does today. Pass paths, not byte arrays (T15).
- [x] Document the API's Stop and Close semantics and its error mapping to the `resources/ui/strings.json` keys (`rust/hokace/bridge/README.md`).
- [x] Prove the Windows entry points run with no Python started or imported. The PC job no longer needs the Python child dispatch or the job response envelope. `flutter/packages/hokace_bridge/test/bridge_test.dart` exercises each entry point on desktop fixtures.
