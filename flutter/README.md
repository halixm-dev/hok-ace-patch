# hokace_patcher

Shared Flutter UI shell for the HOK ACE Language Patcher (Windows PC, Windows USB, and Android).

## Common commands

Run these from `flutter/`:

```powershell
flutter run
flutter test
flutter analyze
```

## Generated font assets

Font files in `flutter/assets/fonts/*.ttf` are generated and gitignored. The source of truth is
`resources/fonts/`. Regenerate them from the repository root with:

```powershell
.venv\Scripts\python.exe rust\generators\flutter_ui.py
```

## UI screenshot gallery (opt-in)

Plain `flutter test` skips screenshot generation so routine test runs stay fast. To render every
desktop PC, USB, Android, and fallback shell state with bundled fonts into a browsable HTML gallery:

```powershell
.\tools\capture_ui_screenshots.ps1
```

Optional flags:

- `-OutDir <path>` to write output elsewhere (default: `flutter/build/ui_screenshots/`).
- `-Filter "<test name>"` to capture a subset via `flutter test --plain-name`.
- `-Open` to open `index.html` in your default browser after capture.

The script writes PNGs under `pc/`, `usb/`, `android/`, and `shell/` plus `manifest.json` and a
self-contained `index.html` at `flutter/build/ui_screenshots/index.html`.
