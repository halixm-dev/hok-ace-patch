# Connect the PC edition workflows

Status: ready-for-agent
Blocked by: 03

The first end-to-end slice. It needs no phone, so it proves the bridge, progress streams, logs and receipts before the device workflows.

- [ ] Wire game discovery (launcher records or a picked folder, never a drive scan), the process guard, Check, Install, Switch and Restore to the Rust PC job.
- [ ] Render progress, logs and errors from the Rust child. Test reopening the GUI after it exits during a mutation. Refuse another writer while the child owns the installation lock. If the child also exited mid-commit, recover through the engine's pending-file recovery.
- [ ] Run the six-step Check, English Install, Indonesian Switch and Restore fixture from the Flutter app on disposable copies of packages 0 and 10. Match the reference reports, logs, state bytes and game hashes.
