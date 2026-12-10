# Windows patcher

## Inputs

- Working inputs are the selected edition, language, work folder, and either the USB-connected phone or the local PC game folder.
- Start in [hok_patcher.py](hok_patcher.py) for the GUI, [patcher_core.py](patcher_core.py) for USB, [pc_edition.py](pc_edition.py) for PC, or [build_exe.py](build_exe.py) for the freeze.
- For mobile install rules, read [Android](../android/CONTEXT.md#mobile-install-rules). For staging and catalogs, read [tools](../tools/CONTEXT.md). For native codec changes, read [crates](../crates/CONTEXT.md).

## Process

1. Route GUI actions through `patcher_core` or `pc_edition`. The USB path drives the seven device steps and calls `build_patch`. The PC path stages the catalog with `pc_catalog` and invokes `wxq_patch.adaptive.run` in a `--pc-job` child.
2. Find USB concerns in `adb_device.py`, `pristine_layer.py`, `apk_preparation.py`, `game_data_pull.py`, or `translation_payload.py`. The last four are mixed into `Patcher`. `apk_tools.py` handles APK rewriting and v2 signing. `ui_strings.py` provides the strings and `PatchError`, which `patcher_core` re-exports.
3. In `patcher_core.py`, insert `tools/` for source runs and append `resources/runtime/` so the project stdlib wins. In `patcher_core`, pass keys from `resources/ui/strings.json` to `PatchError`.

## Outputs

- The USB job installs the mobile translation. The PC job writes game files and owns its undo receipts. Keep working data (~8 GB) in the user-chosen folder. `build/`, `dist/`, and `.venv/` are disposable.
- The Windows build outputs `dist/HOK ACE Language Patcher.exe`.

## Check

- Run `setup.bat`, `run.bat`, or `build.bat` from the root as needed. See the [Windows commands](../docs/runbooks/build-from-source.md) and [Windows CI](../.github/workflows/windows.yml).
- For USB, use the [device cycle](../docs/runbooks/device-cycle.md) or the frozen `--selftest <game-dir> <out-dir>` against a dump. For PC, run `--pc-selftest <game-copy> <out-dir>` to stage both languages without editing the copy. Use `tools/research/check_pc_install.py --game <copy> --work <dir>` for install, switch, and restore, and follow the [PC cycle](../docs/runbooks/pc-cycle.md) for live checks.
- For packaging, run the frozen `--smoketest <out-dir>` without a dump. For user-facing string changes, run `tools/research/check_ui_strings.py`.

## PC edition rules

- **Receipts** live in `<work>\pc\receipts\<game-id>\` (`engine_hooks` moves the engine's `receipt_root` there), owned by this patcher alone, never in the engine's default folder (the upstream PC patcher's `%LOCALAPPDATA%`). They are the PC edition's only undo record; nothing is imported from the fork or the upstream patcher. A language switch restores from the receipts, then installs, in one job. ([language-switch](../docs/features/language-switch.md))
- **Allowlist per edition**: a config bin a device cycle cleared stays untranslated on the PC edition until a PC cycle clears it there; the PC catalog carries none today (`extra_text.PC_SAFE_ASSETS` is empty), both mobile bins included. ([pc-cycle](../docs/runbooks/pc-cycle.md))
- **Launcher list**: never write `LocalFileList.json` and keep every file it lists at its listed size, so the window title stays 王者万象棋. ([ADR 0011](../docs/adr/0011-keep-every-file-the-pc-launcher-lists-at-its-listed-size.md))
- **Process guard**: every PC job refuses while `wxq*.exe` or `王者万象棋.exe` runs, listed through `CreateToolhelp32Snapshot`.
- **Replacements**: empty `<work>\replacements\` before each Install and Check; the engine never empties it, and a leftover file stops the next install.
- **Hooks**: every hook into the runtime goes through `engine_hooks.install`, and the PC-only ones (`scan`, `receipt_root`) only in a PC job.
- **Per-install catalog** (`pc_catalog`): the language's catalog plus the regioned atlases ported at the PC edition's own sprite table (a refused atlas is dropped from the copy), the re-hashed re-drawn payloads and the Lua entries; no append, no card-dictionary chunk gain. Its stage folder keeps the language's catalog folder name, because `languages.for_catalog` reads the language from it. ([pc-edition](../docs/features/pc-edition.md))
- **Jobs** run in the `--pc-job` child, with no Stop safely or automatic continuation: the engine's commit recovers its own pending files on its next run. The game is found from the launcher's records or a picked folder, never by a drive scan.

## Freeze rules

- **Runtime bytecode**: `resources/runtime/` is binary. A stdlib import it needs at freeze time goes in `HIDDEN_IMPORTS` in `app/build_exe.py`.
- **Codec modules**: `app/build_exe.py` keeps `--collect-all` for `astc_encoder`, `ooz`, `texture2ddecoder` and `pypinyin` as margin. On PyInstaller 6.22 the `astc_encoder` and `pypinyin` flags are measured unneeded, the other two unmeasured; an emptied `HIDDEN_IMPORTS` is what fails. Check any freeze change with `--smoketest`. ([freeze measurement](../docs/evidence/2026-11-11-to-17.md#2026-11-17--what-the-frozen-exe-needs-from-appbuild_exepy-hidden_imports-yes-two-codec-collections-no))
