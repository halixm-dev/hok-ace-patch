# Verify changes

There is no general test suite. Pick the check that matches your change. Run the commands from the
repository root after [setting up from source](build-from-source.md).

| Change | Check | Needs |
|---|---|---|
| Flutter/Rust bridge bindings | `.\tools\ci\check_bridge_codegen.ps1` | Repository only (pinned `flutter_rust_bridge_codegen`) |
| Generated Flutter theme, strings, and branding | `.venv\Scripts\python.exe rust\generators\flutter_ui.py --check` | Repository only |
| Flutter UI and view models | `flutter analyze --no-fatal-infos` and `flutter test` (in `flutter/`) | Repository only |
| Flutter Windows CLI unit tests and smoke | `cargo test --manifest-path rust\hokace\Cargo.toml -p hokace-cli` and `hokace-cli.exe --smoketest <out-dir>` | Repository only |
| Flutter Windows offline selftests | `hokace-cli.exe --selftest <game-dir> <out-dir>` or `--pc-selftest <game-copy> <out-dir>` | Game dump or PC game copy |
| Legacy Windows GUI or device workflow | `run.bat` | A phone for device operations |
| Documentation or paths | `.venv\Scripts\python.exe tools\research\check_references.py` | Repository only |
| User-facing strings (either patcher) | `.venv\Scripts\python.exe tools\research\check_ui_strings.py` | Repository only |
| Staging contract | `.venv\Scripts\python.exe tools\research\check_staging_contract.py` | Repository only |
| Texture processing | `.venv\Scripts\python.exe tools\research\check_graphics.py` | Shipped assets; add `--game <game-dir>` to check a dump |
| Indonesian texture edits | `.venv\Scripts\python.exe tools\research\make_language_payloads.py --check` | Shipped assets |
| Pristine delta | `.venv\Scripts\python.exe tools\research\check_pristine_delta.py` | Repository only; add `--game <pristine game-dir> --apk <apk> --work <dir>` for the round trip and language switches |
| Append pass | `.venv\Scripts\python.exe tools\research\check_append.py` | Repository only; add `--game <game-dir> --apk <apk> [--package <id>]` to append to a real package twice |
| Shard B-tree splits | `.venv\Scripts\python.exe tools\research\check_btree_split.py` | Repository only; add `--game <game-dir>` to check every shard of a layer |
| Repatch without a clear (Windows) | `.venv\Scripts\python.exe tools\research\check_windows_repatch.py` | Repository only |
| Run artifact identities | `.venv\Scripts\python.exe tools\research\check_run_artifacts.py` | Repository only; also fails if a tracked file under `app/`, `tools/` or `resources/` has a non-ASCII name |
| Remove on real data (Windows) | `.venv\Scripts\python.exe tools\research\check_windows_remove.py --pristine <builtin-dir> --staged <build-output> --work <dir>` | A pristine layer and a build of it; about 5x the touched packages free |
| Windows interruption fixtures | `.venv\Scripts\python.exe tools\research\check_windows_recovery.py` | Synthetic private files only; expected failures track known recovery gaps |
| Baseline/change output controls | `.venv\Scripts\python.exe tools\research\compare_continuation_controls.py --help` | Capture external staging hashes, normalized summary and pristine delta; compare reports made with matching inputs |
| Changed engine or game against saved work | `.venv\Scripts\python.exe tools\research\check_changed_input_controls.py --help` | Two pristine dumps with their APKs; about 40 GB free under `--work` |
| Re-download over a real update | `.venv\Scripts\python.exe tools\research\check_update_redownload.py --cycle <cycle> --work <dir>` | An `update_cycle.py` capture set (`after-push`, `after-patch`, `after-update`, `after-finish`) on the same drive as `<dir>` |
| Control-capture normalization | `.venv\Scripts\python.exe tools\research\check_continuation_controls.py` | Repository only |
| PC edition workflow | `.venv\Scripts\python.exe tools\research\check_pc_install.py --game <game-copy> --work <dir>` | A copy of the PC edition's folder, never the installed game; about 8 GB free under `--work` |
| Flutter UI screenshots | `.\tools\capture_ui_screenshots.ps1` | Repository only; writes `flutter/build/ui_screenshots/index.html` |
| Anything you must see on the phone's screen | [Device cycle](device-cycle.md) | Phone and matching game data |
| Anything you must see in the PC edition | [PC cycle](pc-cycle.md) | The PC edition and its launcher |

Run both documentation checks after moving or renaming a doc. Offline checks verify file
processing; only a device cycle verifies what the game displays. The `checks` job in
[Android CI](../../.github/workflows/android.yml) runs every repository-only check above on each push
and pull request. For Rust tools and parity harnesses, see
[Build from source](build-from-source.md#rust-work).

## Stage a translation offline

Use a dumped game directory and its matching APK. Keep the work and output folders outside the repo:

```bat
.venv\Scripts\python.exe tools\build_device_patch.py --runtime resources\runtime --game <game-dir> ^
    --catalog resources\catalog --work <work-dir> --output <out-dir> ^
    --apk <path>\installed.apk
```

For Indonesian, use `--catalog resources\catalog_id`. Read `device_patch_summary.json` for applied
counts and skipped assets. The package builder is needed only when `REBUILD_PACKAGES` names a
package; the normal append path does not use it.

## Check the packaged runtime

Primary Flutter Windows release (the bundled `hokace-cli.exe` extracted by `hok-ace-patch-windows-x64.exe`, or from the portable zip):

```bat
"%LOCALAPPDATA%\HOK ACE Language Patcher\app\hokace-cli.exe" --selftest <game-dir> <out-dir>
```

Legacy PyInstaller Windows fallback:

```bat
"dist\HOK ACE Language Patcher.exe" --selftest <game-dir> <out-dir>
```

Add `id` after `<out-dir>` for Indonesian. Check `<out-dir>\selftest.json` for `"ok": true` and the
adjacent `<out-dir>.log` for failures. This check runs without an APK, so it does not exercise
prime-only append.

## Check the PC edition offline

Always work on a **copy** of the PC edition's folder, never the installed game, with the game and
its launcher closed.

`--pc-selftest` builds both languages' per-install catalogs and has the engine stage and verify them
without writing to the copy. It writes `<out-dir>\pc_selftest.json` and `<out-dir>.log`:

```bat
"%LOCALAPPDATA%\HOK ACE Language Patcher\app\hokace-cli.exe" --pc-selftest <game-copy> <out-dir>
```

Legacy PyInstaller Windows fallback:

```bat
"dist\HOK ACE Language Patcher.exe" --pc-selftest <game-copy> <out-dir>
```

`check_pc_install.py` runs the whole sequence on the copy in both language orders: install, Check,
install again, switch, Check, restore. It writes into the copy and `<work-dir>` and needs about 8 GB
free there. It fails when:

- a restore leaves any package file changed;
- a repeat install changes anything;
- a switch skips the receipts;
- `replacements\` is not empty when the engine starts;
- `LocalFileList.json` or a listed file's size changes.

```bat
.venv\Scripts\python.exe tools\research\check_pc_install.py --game <game-copy> --work <work-dir>
```

The window runs each PC job as a child process:
`--pc-job <action> <game> <work> <answer.json> <language>`, where `<action>` is `install`, `status`
(Check) or `restore`. The job answers through `<answer.json>` and logs to `<answer.json>.log`. For a
PC cycle of a config bin, run from source and add `--cycle-asset <hash>` after those five arguments;
`--pc-selftest` takes the same two words after `<out-dir>`. The hash must name one of
`extra_text.CANDIDATE_ASSETS` (see the [PC cycle](pc-cycle.md)).
