# hokace-bridge (`flutter_rust_bridge` v2)

Dart-facing FFI boundary over `hokace-core` ([ADR-015](../../DECISIONS.md#adr-015-flutter-calls-rust-through-flutter_rust_bridge-v2)).
`hokace-core` stays free of `flutter_rust_bridge` so the existing Python wheels and standalone binaries keep building from the same core.

## Pinned versions (Trap T1)

Keep the Rust crate, Dart package, and codegen CLI pinned to the exact same version (`2.13.0`):

- Rust crate (`rust/hokace/bridge/Cargo.toml`): `flutter_rust_bridge = "=2.13.0"`
- Dart package (`flutter/packages/hokace_bridge/pubspec.yaml`): `flutter_rust_bridge: 2.13.0`
- Codegen CLI: `flutter_rust_bridge_codegen 2.13.0`

## Regenerating & CI verification

From `flutter/packages/hokace_bridge/`:

```pwsh
flutter_rust_bridge_codegen generate
```

To verify pinned versions and confirm generated files (`rust/hokace/bridge/src/frb_generated.rs` and `flutter/packages/hokace_bridge/lib/src/rust/`) are up to date in CI:

```pwsh
pwsh -File tools/ci/check_bridge_codegen.ps1
```

## Paths-only rule (Trap T15)

All bridge calls pass filesystem paths, identifiers, and small JSON strings—never large byte arrays (`Vec<u8>`).

## Android JNI (`android_jni.rs`, `android_worker.rs`, `android_flow.rs`)

`android_worker::AndroidDevice` implements the core's `AndroidWorker`, `PackageMetadataProvider` and `AndroidSystem` by calling static methods of Kotlin's `RustWorkerBridge` through `android_jni::invoke`. These modules build only for Android.

- **Worker entry point:** `RustWorkerBridge.runWorker(request, provider)` runs one action through `android_worker::run` and returns the record saved in `worker-state.json`. It blocks, runs one action at a time, and needs no Dart isolate. `request` is `WorkerAction::to_json` with its `flow`.
- **Flow entry point:** `RustWorkerBridge.flow(command)` dispatches one JSON command (`status`, `choose`, `start`, `remove`, `recover`, `stop`, `advance`, `resume_storage_wait`, `confirm_first_setup`, `confirm_setup_update`, `opened_game_for_setup`, `launch`, `end`, `reset`) through `android_flow::handle` and returns the tagged `FlowStep` or status JSON. A `start` step's `request` object is ready to pass verbatim to `runWorker`.
- **Signals:** Stop, a lost worker and the foreground timeout set flags that the running action polls through `take_signal`. They are dropped when a run ends, so a Stop sent just before `runWorker` still counts.
- **Streams:** `hokace_core::android_host::worker_stream::receive` hands Kotlin the write end of a pipe. Files cross as descriptors, which Kotlin duplicates.
- **Failures:** `RustWorkerBridge.describeFailure` names the kind, which becomes a `WorkerError`.
- **Adding a call:** Rust finds methods by name at run time. `RustBridgeContractTest` compares the two sides, so run `:hokace_android:testDebugUnitTest` from `flutter/packages/hokace_android/example/android` after a change.

## Stop and Close semantics (Windows phone USB)

`windows_run_phone_workflow(job_id, request, sink)` registers a `JobControl` entry in the process-wide `CONTROL_REGISTRY` keyed by `job_id` and removes it on return (including on error or panic):

- **Pre-claim queuing:** Calling `windows_request_stop(job_id)` or `windows_request_close(job_id)` before `OwnedRun` is claimed sets atomic `stop` / `close` flags on `JobControl`. As soon as `BridgeWorkflowHost::register_control` claims the run, it attaches `OwnedControl` and persists the queued flags to `sessions/run-intent.json`.
- **Active run:** Once `OwnedControl` is attached, `windows_request_stop` / `windows_request_close` immediately call `OwnedControl::apply(true, false)` or `OwnedControl::apply(false, true)`, writing durably to `sessions/run-intent.json`.
- **Boundary enforcement:** At each ADB boundary (`boundary`) and host checkpoint (`PreparationHost::progress`, `BuildHost::control_boundary`, `BuildHost::progress`), `stop` returns `error_cancelled` and `close` returns `error_close_preserved`, matching `patcher_core` and `check_windows_controls.rs`.
- **Return value:** `windows_request_stop` / `windows_request_close` return `true` if `job_id` is currently active in `CONTROL_REGISTRY`, or `false` if no active job matches.

## Error mapping to `resources/ui/strings.json`

`BridgeError` carries `{ code, keys, values, detail }`:

- `keys`: ordered list of `resources/ui/strings.json` keys for Dart `l10n.lookup(key, values)` (empty when an engine/codec refusal has only `code` + `detail`).
- `values`: list of `{ key, value }` placeholder pairs (e.g. `processes`, `folder`, `detail`).

| Rust source | `BridgeError.code` | `strings.json` keys | Placeholders |
|---|---|---|---|
| `PyErrorDetail::PatchKey { key, values }` | `Refusal::code()` | `[key]` | entries from `values` |
| `pc_edition::job::Error::User { keys, values }` | `keys[0]` (or `pc_engine_failed`) | `keys` | entries from `values` |
| `Refusal::GameRunning` | `game_running` | `["pc_close_game"]` | `processes` |
| `Refusal::NoRestoreBackup` | `no_restore_backup` | `["pc_no_receipt", "pc_repair_advice"]` | — |
| `Refusal::FileInUse` | `file_in_use` | `["pc_file_in_use"]` | — |
| `Refusal::DiskFull` | `disk_full` | `["pc_disk_full"]` | — |
| `Refusal::SessionState { key, .. }` | `session_state` | `[key]` | — |
| `Refusal::MissingCatalog` | `missing_catalog` | `[]` | — |
| `Refusal::CodecFailure` | `codec_failure` | `[]` | — |
| `Refusal::DamagedDelta` | `damaged_delta` | `[]` | — |
| `Refusal::NothingToRedownload` | `nothing_to_redownload` | `[]` | — |
| `Refusal::InvalidInput` | `invalid_input` | `[]` | — |
| `Refusal::Engine` | `engine` | `[]` | — |
