# Expose the core to Dart through flutter_rust_bridge

Status: ready-for-agent

The core already runs every shipped workflow through standalone entry points (`hokace_core::patcher_core::run_process`, `pc_edition::job::run`, the Android JNI host). Progress before this ticket is recorded in the [handoff](../../../rust/HANDOFF.md#cutover-ticket-01-progress).

- [ ] Add the bridge crate (`crate-type = ["staticlib", "cdylib"]`, `src/api/*.rs` as the only Dart-facing API). Pin `flutter_rust_bridge` and its codegen to one version (trap T1), and make code generation reproducible and checked in CI.
- [ ] Expose typed inputs, results and errors for the PC edition, the Windows phone workflow and the Android host. Progress and logs are streams. Stop and Close go to the durable run record, as `OwnedControl` does today. Pass paths, not byte arrays (T15).
- [ ] Expose active job identity, current state, and subscription by job ID. Test that a dropped Dart subscription leaves the job running and that a fresh subscriber receives current state and subsequent progress.
- [ ] Document Stop and Close, and map typed errors to `resources/ui/strings.json`. Test a typed failure and a Rust panic at the bridge boundary so neither leaves the UI waiting indefinitely.
- [ ] Define the Android worker interface shared by tickets 02 and 08 so the JNI adapter and fake worker can be built in parallel.
- [ ] Prove the Windows entry points run without importing or starting Python. Keep PC execution in the Rust `hokace-cli --pc-job` child. A Dart test harness calls each entry point on the existing desktop fixtures.
