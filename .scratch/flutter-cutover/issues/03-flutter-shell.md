# Build the shared Flutter shell

Status: done (all checklist items verified; consumed by Ticket 12 offline parity)
Blocked by: 01

- [x] Create one Flutter app in `flutter/` that builds and launches on Windows and Android and shows a status screen from a bridge call.
- [x] Generate theme tokens and localized strings from `resources/ui`, bundle `resources/fonts`, and check that the generated files are current. Handle the digit-leading and reserved string keys (T13). Keep the language choice, large fonts and screen-reader labels working.
- [x] Keep the Android `minSdk` at 29 (T4), the application ID `dev.halixm.hokacepatcher`, the `MainActivity` component name and the provider authorities (T5).
- [x] Update `DESIGN.md` for the Flutter implementation. Extend `tools/research/check_ui_strings.py` to the Dart sources and run it.
