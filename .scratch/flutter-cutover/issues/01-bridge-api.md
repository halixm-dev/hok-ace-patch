# Expose the core to Dart through flutter_rust_bridge

Status: ready-for-agent

The core already runs every shipped workflow through standalone entry points (`hokace_core::patcher_core::run_process`, `pc_edition::job::run`, the Android JNI host). Progress before this ticket is recorded in the [handoff](../../../rust/HANDOFF.md#cutover-ticket-01-progress).

- [ ] Add the bridge crate (`crate-type = ["staticlib", "cdylib"]`, `src/api/*.rs` as the only Dart-facing API). Pin `flutter_rust_bridge` and its codegen to one version (trap T1), and make code generation reproducible and checked in CI.
- [ ] Expose typed inputs, results and errors for the PC edition, the Windows phone workflow and the Android host. Progress and logs are streams. Stop and Close go to the durable run record, as `OwnedControl` does today. Pass paths, not byte arrays (T15).
- [ ] Document the API's Stop and Close semantics and its error mapping to the `resources/ui/strings.json` keys.
- [ ] Prove the Windows entry points run with no Python started or imported. The PC job no longer needs the Python child dispatch or the job response envelope. A Dart test harness calls each entry point on the existing desktop fixtures.
