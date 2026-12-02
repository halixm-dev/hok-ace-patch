# Connect the Windows and Android workflows

Status: ready-for-agent
Blocked by: 01, 02, 03

- [ ] Wire PC discovery, Check, Install, Switch and Restore. Wire Android device selection, Translate, Remove and recovery through the existing platform providers. Cover the Windows-to-Android USB workflow.
- [ ] Render progress, logs and errors from Rust. Wire Stop and Close to durable intent handling and confirm a restarted app can resume eligible work using its receipts.
- [ ] Smoke-test both languages under the Flutter entry points. Verify that the app launches without Python, Chaquopy or PyInstaller at runtime.
