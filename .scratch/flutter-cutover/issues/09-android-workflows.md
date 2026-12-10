# Connect the Android workflows

Status: ready-for-agent
Blocked by: 02, 04, 08

- [ ] Wire the provider picker (Shizuku, Root, wireless debugging with pairing), first setup, Translate, Switch, Remove, Re-download consent, emergency restore, log export and the update prompt to the Rust Android host.
- [ ] Drive the foreground-service notification from Rust progress. Wire Stop and Close to the durable run record, and resume eligible work after the app or the worker restarts.
- [ ] Smoke-test both languages from a release-mode Flutter APK on ARM64 with a disposable game. Verify that the Kotlin coordinator is outside the call path, the APK carries no Chaquopy and no Python starts. Exercise Activity recreation during a run and reattach to the existing job and its progress.
