# Connect the PC edition workflows

Status: ready-for-agent
Blocked by: 03

The first end-to-end slice. It needs no phone, so it proves the bridge, progress streams, logs, Stop and Close, and the receipts before the device workflows.

- [ ] Wire game discovery (launcher records or a picked folder, never a drive scan), the process guard, Check, Install, Switch and Restore to the Rust PC job.
- [ ] Render progress, logs and errors from Rust. Show what an interrupted job left, and let a restarted app recover it through the engine's own pending-file recovery.
- [ ] Run the six-step Check, English Install, Indonesian Switch and Restore fixture from the Flutter app on disposable copies of packages 0 and 10. Match the reference reports, logs, state bytes and game hashes.
