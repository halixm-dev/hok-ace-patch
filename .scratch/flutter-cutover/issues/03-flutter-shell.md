# Build the shared Flutter shell

Status: ready-for-agent
Blocked by: 01

- [ ] Create one Flutter app in `flutter/` that builds and launches on Windows and Android and shows a status screen from a bridge call.
- [ ] Generate theme tokens and the full localized key set from `resources/ui` for both platforms. Keep platform metadata for validation and check that both languages resolve Rust error keys. Bundle `resources/fonts`, check generated files for drift, and handle digit-leading and reserved keys (T13). Keep the language choice, large fonts and screen-reader labels working.
- [ ] Carry over `minSdk` 29, `targetSdk` 35, application ID `dev.halixm.hokacepatcher`, and the manifest contract, including `MainActivity`, `.ShortcutEntry`, provider authorities, `allowBackup="false"`, queries and permissions (T4, T5).
- [ ] Update `DESIGN.md` for the Flutter implementation. Extend `tools/research/check_ui_strings.py` to the Dart sources and run it.
