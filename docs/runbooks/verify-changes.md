# Verify changes

There is no general test suite. Pick the check that matches your change. Run the commands from the
repository root after [setting up from source](build-from-source.md).

| Change | Check | Needs |
|---|---|---|
| Rust workspace unit and integration tests | `cargo test --locked --manifest-path rust/hokace/Cargo.toml` | Repository only |
| Flutter/Rust bridge bindings | `.\tools\ci\check_bridge_codegen.ps1` | Repository only (pinned `flutter_rust_bridge_codegen`) |
| Generated Flutter theme, strings, and branding | `cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-devtools --bin flutter_ui -- --check` | Repository only |
| Flutter UI and view models | `flutter analyze --no-fatal-infos` and `flutter test` (in `flutter/`) | Repository only |
| Flutter Windows CLI unit tests and smoke | `cargo test --manifest-path rust/hokace/Cargo.toml -p hokace-cli` and `hokace-cli.exe --smoketest <out-dir>` | Repository only |
| Flutter Windows offline selftests | `hokace-cli.exe --selftest <game-dir> <out-dir>` or `--pc-selftest <game-copy> <out-dir>` | Game dump or PC game copy |
| Documentation or paths | `cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin research_checks -- check_references` | Repository only |
| User-facing strings | `cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin research_checks -- check_ui_strings` | Repository only |
| Staging contract | `cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin research_checks -- check_staging_contract` | Repository only |
| Run artifact identities and tracked paths | `cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin research_checks -- check_run_artifacts` | Repository only; also fails if a tracked file under `flutter/`, `rust/` or `resources/` has a non-ASCII name |
| Protobuf text, Lua edits, package mutation, PC catalog | `research_checks` subcommands: `check_pb_text`, `check_lua_edits`, `check_package_mutation`, `check_pc_catalog` | Repository only |
| Texture processing | `cargo run --release --locked --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin check_graphics` | Shipped assets; add `-- --game <game-dir>` to check a dump |
| Indonesian texture edits | `cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin make_language_payloads -- --check` | Shipped assets |
| Sprite label art | `cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin atlas_sprites -- labels --check` | Shipped assets |
| Pristine delta | `cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin check_pristine_delta` | Repository only; add `-- --game <pristine-dump> --apk <apk> --work <dir>` for the round trip and language switches |
| Append pass | `cargo run --release --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin check_append -- --game <game-dir> --apk <apk> [--package <id>]` | Game dump and APK |
| Shard B-tree splits | `cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin check_btree_split` | Repository only; add `-- --game <game-dir>` to check every shard of a layer |
| Windows checkpoints, controls, transactions, recovery, signing | `check_windows_checkpoints`, `check_windows_controls`, `check_windows_file_transaction`, `check_windows_recovery`, `check_windows_signing` (pass `--self-check`) | Repository only |
| Remove on real data (Windows) | `cargo run --release --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin check_windows_remove -- --pristine <builtin-dir> --staged <build-output> --work <dir>` | A pristine layer and a build of it; about 5x the touched packages free |
| Baseline/change output controls | `cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin compare_continuation_controls -- self-check` | Repository only (`capture` / `compare` for staged fixtures) |
| Changed engine or game against saved work | `cargo run --release --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin check_changed_input_controls -- --game-a <older> --game-b <newer> --work <dir> [--engine-assets <dir>] [--apk <path>]` | Two pristine dumps with their APKs; about 40 GB free under `--work` |
| Re-download over a real update | `cargo run --release --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin check_update_redownload -- --cycle <cycle> --work <dir>` | Capture set on the same drive as `<dir>` |
| S2 Lua hooks | `cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-luacheck --bin check_s2_lua -- <pkg10-dir>` | Pristine package 10 of the newest measured build. The test suite already checks the stored hooks against their sources; `-- --write-extra-text` stores changed ones |
| PC edition workflow | `cargo run --release --manifest-path rust/hokace/Cargo.toml -p hokace-qtsvfs --example check_pc_install -- --game <game-copy> --work <dir>` | A copy of the PC edition's folder, never the installed game; about 8 GB free under `--work` |
| Log relay | `node --test tools/log_relay/worker.test.mjs` | Repository only |
| Line endings | `cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-devtools --bin check_line_endings` | Repository only |
| Flutter UI screenshots | `.\tools\capture_ui_screenshots.ps1` | Repository only; writes `flutter/build/ui_screenshots/index.html` |
| Anything you must see on the phone's screen | [Device cycle](device-cycle.md) | Phone and matching game data |
| Anything you must see in the PC edition | [PC cycle](pc-cycle.md) | The PC edition and its launcher |

Run both documentation checks (`check_references` and `check_staging_contract`) after moving or renaming a doc. Offline checks verify file processing; only a device or PC cycle verifies what the game displays. [`.github/workflows/checks.yml`](../../.github/workflows/checks.yml) runs every repository-only check above on each push and pull request. For Rust workspace tools, see [Build from source](build-from-source.md#rust-tools-and-checks).

## Stage a translation offline

Use a dumped game directory and its matching APK. Keep the work and output folders outside the repo:

```bat
cargo run --release --manifest-path rust/hokace/Cargo.toml -p hokace-cli -- ^
    --build-patch --game <game-dir> --catalog resources\catalog ^
    --work <work-dir> --output <out-dir> --apk <path>\installed.apk
```

For Indonesian, use `--catalog resources\catalog_id`. Read `device_patch_summary.json` for applied
counts and skipped assets. The package builder is needed only when `REBUILD_PACKAGES` names a
package; the normal append path does not use it.

## Check the packaged runtime

Run the bundled `hokace-cli.exe` extracted by `hok-ace-patch-windows-x64.exe` (or from the portable zip):

```bat
"%LOCALAPPDATA%\HOK ACE Language Patcher\app\hokace-cli.exe" --selftest <game-dir> <out-dir>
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

`check_pc_install` runs the whole sequence on the copy in both language orders: install, Check,
install again, switch, Check, restore. It writes into the copy and `<work-dir>` and needs about 8 GB
free there. It fails when:

- a restore leaves any package file changed;
- a repeat install changes anything;
- a switch skips the receipts;
- `replacements\` is not empty when the engine starts;
- `LocalFileList.json` or a listed file's size changes.

```bat
cargo run --release --manifest-path rust/hokace/Cargo.toml -p hokace-qtsvfs --example check_pc_install -- --game <game-copy> --work <work-dir>
```

The window runs each PC job through the Rust core (`hokace-cli.exe --pc-job <action> <game> <work> <answer.json> <language>`), where `<action>` is `install`, `status` (Check) or `restore`. The job answers through `<answer.json>` and logs to `<answer.json>.log`. For a PC cycle of a config bin, add `--cycle-asset <hash>` after those five arguments; `--pc-selftest` takes `--cycle-asset <hash>` after `<out-dir>` too. The hash must name one of `CANDIDATE_ASSETS` in `rust/hokace/core/data/extra_text.json` (see the [PC cycle](pc-cycle.md)).
