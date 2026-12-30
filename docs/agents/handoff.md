# Two-Agent Handoff Protocol

This file defines the durable handoff contract between two collaborating agents or sessions in this workspace so shell testing and code edits stay coordinated without forgetting the workflow.

## Roles & File Ownership
- **Planning / Patching Agent (this chat):** Reads repo docs and handoff files, designs or applies targeted patches, writes exact test commands into the handoff file, and summarizes results returned from the runner agent back to the user. Avoids touching another active agent's uncommitted files.
- **Testing / Runner Agent (shell agent):** Reads the active handoff file first, runs the requested shell/test/lint commands (using `--manifest-path rust/hokace/Cargo.toml` when running Cargo from repo root), records exact commands, pass/fail counts, stdout/stderr excerpts, and environment caveats into the handoff file, and brings those results back to the main chat.

## Durable Handoff Loop
1. **Request test / shell run:** When a shell command or test needs to be executed, update the active handoff file with:
   - **Goal & Scope:** What is being tested and which files are in/out of bounds.
   - **Exact Commands:** Copy-pasteable shell commands (`cargo --manifest-path rust/hokace/Cargo.toml`).
   - **Expected Signals:** What success looks like and any known caveats (e.g., CRLF files, `--manifest-path`, parallel worktrees/sessions).
2. **Runner agent executes & logs:** The second agent reads the handoff file, runs the commands, and appends/updates a **Test Results** section in the handoff file with timestamp, exit status, key output, and any failures.
3. **Report back in main chat:** Surface the logged test results clearly in the main chat and decide the next edit or follow-up step from there.
4. **Clear when done:** When the task is finished and no further runner work is queued, reset this file to the base template (this header + an empty `Current Handoff Queue` / `Test Results` / `Next Session Prompts` skeleton with no stale commands, results, or task notes).

## Global Runner Handoff Prompt (Permanent — No Placeholders Needed)
Use this exact prompt on any shell/runner agent without filling in placeholders; it reads `docs/agents/handoff.md` for the active branch, queue, boundaries, and results section.

```text
Read `docs/agents/handoff.md` first and execute the commands under `Pending Runner Commands` for the active branch listed there. Respect all file-ownership boundaries in `docs/agents/handoff.md` (never touch another session's uncommitted files). Log exact commands, exit codes, pass/fail counts, key output, and any skipped fixtures under `## Test Results` in `docs/agents/handoff.md`, then report back here.
```

## Current Handoff Queue
- **Active Branch:** none
- **Last commit:** none
- **Pending Runner Commands:** none.
- **Status:** Idle.
- **Out-of-Bounds Files (Do Not Touch) for Runner Agent:** Never edit source files. Only execute the commands queued here, log exact commands/exit codes/counts/skipped fixtures under `## Test Results` in `docs/agents/handoff.md`, and stage/commit only the exact paths listed in the active queue. Never stage `.mcp-trash/` or `.gemlatch/`. Stage `docs/agents/handoff.md` only when the protocol itself changes, not for queue or result updates.

### Verified build / device commands (use these verbatim next time)
- **No shell on Gemini Web:** never put build or `adb` shell steps in a Gemini task; `shell_exec` pops an Allow card (exit 4). Dispatch `recon`/`safe_patch`-only tasks to Gemini (`gemlatch.exe delegate ... --web-model Helium`, or `powershell -NoProfile -ExecutionPolicy Bypass -File D:\Projects\gemlatch\gemlatch-v0.6.7-windows-x86_64\examples\dispatch-delegate.ps1 ... -WebModel Helium`); run local acceptance and device commands on the host/runner.
- **APK build (takes the version from `VERSION`; to override it, pass `-VersionName` / `-VersionCode`, NOT `-BuildName/-BuildNumber`):**
  ```powershell
  $env:GRADLE_USER_HOME='D:\tmp\gradle-home'; $env:TEMP='D:\tmp\gradle-temp'; $env:TMP='D:\tmp\gradle-temp'
  if (-not $env:ANDROID_HOME) { $env:ANDROID_HOME="$env:LOCALAPPDATA\Android\Sdk" }
  cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-devtools --bin flutter_ui
  pwsh -NoProfile -ExecutionPolicy Bypass -File tools\ci\build_flutter_android.ps1
  ```
  Result is `artifacts\hok-ace-patch.apk` + `artifacts\SHA256SUMS`; verify with `Get-FileHash`.
- **Install:** `& "$env:LOCALAPPDATA\Android\Sdk\platform-tools\adb.exe" -s ebad528e install -r flutter\build\app\outputs\flutter-apk\app-release.apk`, then confirm `dumpsys package dev.halixm.hokacepatcher` shows the new versionName/versionCode.
- **Patcher 2.1.4.x UI has NO Remove-patch action** in Recovery (only Reinstall saved game app / Check restored game app). Translate directly: a fresh run must show `written_files > 0` and package-1 mtime changes; a run with `written_files: 0` is a reuse and proves nothing.
- **Environment notes:** C: is nearly full; use `GRADLE_USER_HOME=D:\tmp\gradle-home`, `TEMP`/`TMP=D:\tmp\gradle-temp`. Phone `ebad528e` (Redmi Note 9 Pro, Android 15) is rooted (`adb shell 'su -c ...'`); game data 2.1.0.2; patcher installed 2.1.4.7 (2010407). Game rotation=1, `screencap -p` is 2400x1080; `input tap` uses landscape coords for the game and portrait coords for the patcher. Game nav coords: Lineup (2304,810), Encyclopedia (2174,72), Diamond Frenzy (1476,52), Starting Lineup (1756,176); announcements X (2140,74); lobby promo X (2052,194). Patcher data `/data/data/dev.halixm.hokacepatcher/files/` (`worker-state.json`, `runs/`, `sessions/<id>/resource-metrics.json`, `sessions/<id>/build-attempts/*/scratch/build.log`, `result/out/1/{1.db,1_0.db}`); game files `/data/data/com.tencent.tmgp.osgame/files/QtsVFSCache/packages/1/`. Check `build.log` for `package 1: N extra assets translated` and absence of `sealed config bin not translated`.
- **Line endings (local):** `core.autocrlf=true` here, so most working-copy files are CRLF while some are LF. Do not mass-normalize. Fix mixed files by matching their committed style; the local `.git/hooks/pre-commit` runs `check_line_endings` (`hokace-devtools`) on staged paths and rejects mixed endings. Reference: `pwsh -File` is blocked by PowerShell execution policy in this session - use `powershell -NoProfile -ExecutionPolicy Bypass -File` or `gemlatch.exe` directly; heredocs (`<<`) are not valid in pwsh (use here-strings); the `edit` tool can introduce LF lines into CRLF files - check `git ls-files --eol <path>` for `w/mixed`.

### Commit splitting / cleanup checklist
1. Before editing, save `git status --short > .gemlatch/status-before.json` so the final split can be done by path list.
2. Stage one concern at a time; run `git diff --cached --stat` and check it contains no unrelated path before committing. Do not stage queue or result updates in `docs/agents/handoff.md`, `.mcp-trash/`, `.gemlatch/`, or pre-existing dirty generated Flutter files.
3. When a device or session task is done, remove its temporary files from the phone (`/data/local/tmp/`, `/sdcard/`) and from `.gemlatch/`. Leave files other sessions made.
4. Run the cleanup as an explicit handoff step before declaring done; do not leave it as "still owed".

## Test Results

None.

## Next Session Prompts

None.
