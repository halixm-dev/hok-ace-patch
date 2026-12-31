# Tooling and sandbox lessons

## Run Flutter CLI commands outside the Windows sandbox

On Windows, `flutter` commands (`pub get`, `analyze`, `test`, `build`) can stall silently with empty output inside the sandbox because Flutter locks and reads/writes SDK and Pub caches outside the workspace. Pass `--no-version-check`, set `NotificationTimeoutSeconds`, and run `flutter` commands with `BypassSandbox: true`.

See the [2026-12-16 Flutter sandbox event](../01-capture/events/2026-12-16-flutter-windows-sandbox.md).

## Read QtsVFS payloads with the Rust tools

The Python QtsVFS pipeline is retired. To check staged text, run `census_catalog` with `--overlay <staged-dir>` ([full command](../../../runbooks/diagnose-untranslated.md)). It writes a report of the text that is still Chinese, not the staged bytes. Code that needs the bytes calls `qts_relocate::read_raw`. Inspect single assets with `browse_assets`, `render_texture`, or `extra_text_candidates` (all `hokace-core` binaries). The old Python reader hid an import failure as an unreadable asset, so treat an "unreadable" result as a tool problem until a second tool agrees.

See the [2026-12-10 isolated-python event](../01-capture/events/2026-12-10-isolated-python-read-raw.md).

## Keep git writes and `%TEMP%` hardlink checks in the coordinator

In multi-agent runs using `git worktree` under `.worktrees/`, subagents cannot commit or merge inside the sandbox because worktree git metadata lives under the main repo's `.git/worktrees/` outside the writable root (`Permission denied` on `.lock` files). Leave worktree edits uncommitted for the coordinator to commit with one unsandboxed git command, and run `research_checks check_staging_contract` plus `cargo test` after every merge to catch cross-ticket import cycles or deleted helpers. Likewise, `research_checks check_run_artifacts` fails inside the sandbox on `os.link` in `%TEMP%` (`WinError 5`); rerun outside the sandbox before blaming the code.

See the [2026-12-14 worktree sandbox event](../01-capture/events/2026-12-14-worktree-agents-sandbox.md) and [Architecture deepening](../../../features/architecture-deepening.md#journey).