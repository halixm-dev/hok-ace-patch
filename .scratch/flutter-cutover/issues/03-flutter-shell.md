# Build the shared Flutter shell

Status: ready-for-agent
Blocked by: 01

- [ ] Create one Flutter app in `flutter/` that builds and launches on Windows and Android and shows a status screen from a bridge call.
- [ ] Generate theme tokens and localized strings from `resources/ui`, bundle `resources/fonts`, and check that the generated files are current. Handle the digit-leading and reserved string keys (T13). Keep the language choice, large fonts and screen-reader labels working.
- [ ] Keep the Android `minSdk` at 29 (T4), the application ID `dev.halixm.hokacepatcher`, the `MainActivity` component name and the provider authorities (T5).
- [ ] Update `DESIGN.md` for the Flutter implementation. Extend `tools/research/check_ui_strings.py` to the Dart sources and run it.
