# Tooling and sandbox lessons

## Run Flutter CLI commands outside the Windows sandbox

On Windows, `flutter` commands (`pub get`, `analyze`, `test`, `build`) can stall silently with empty output inside the sandbox because Flutter locks and reads/writes SDK and Pub caches outside the workspace. Pass `--no-version-check`, set `NotificationTimeoutSeconds`, and run `flutter` commands with `BypassSandbox: true`.

See the [2026-12-16 Flutter sandbox event](../01-capture/events/2026-12-16-flutter-windows-sandbox.md).

## Run QtsVFS Python read-back scripts without `python -I`

For ad hoc scripts that read QtsVFS payloads through `codec_backend`, run `.venv\Scripts\python.exe` or `py -3.12` without `-I`. Under `-I` (isolated mode), `qts_relocate.read_raw` catches the `codec_backend` import failure and returns `None`, looking identical to an unreadable asset. Keep `-I` for scripts that inspect untrusted downloads.

See the [2026-12-10 isolated-python event](../01-capture/events/2026-12-10-isolated-python-read-raw.md).

## Keep git writes and `%TEMP%` hardlink checks in the coordinator

In multi-agent runs using `git worktree` under `.worktrees/`, subagents cannot commit or merge inside the sandbox because worktree git metadata lives under the main repo's `.git/worktrees/` outside the writable root (`Permission denied` on `.lock` files). Leave worktree edits uncommitted for the coordinator to commit with one unsandboxed git command, and run `check_staging_passes.py` plus `cargo test` after every merge to catch cross-ticket import cycles or deleted helpers. Likewise, `tools/research/check_run_artifacts.py` fails inside the sandbox on `os.link` in `%TEMP%` (`WinError 5`); rerun outside the sandbox before blaming the code.

See the [2026-12-14 worktree sandbox event](../01-capture/events/2026-12-14-worktree-agents-sandbox.md) and [Architecture deepening](../../../features/architecture-deepening.md#journey).