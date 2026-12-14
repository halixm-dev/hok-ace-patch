# 2026-12-14 · Parallel worktree agents cannot commit from the sandbox

**What happened:** During the architecture-deepening run, every implementer working in
`.worktrees/arch-NN` could edit and test but failed `git add`, `git commit` and `git merge` with
`Permission denied` on `.git/worktrees/arch-NN/index.lock` (or `ORIG_HEAD.lock`). The worktree's git
metadata lives under the main repo's `.git/`, outside the sandbox's writable scope. Creating a branch
in the main checkout (`refs/heads/...lock`) also needed an unsandboxed command.

**Scope:** Any multi-agent run that gives subagents their own `git worktree`. Have each agent leave
its changes uncommitted and report the files; the coordinator commits and merges with one
unsandboxed git command per ticket.

**Also seen:**
- `tools/research/check_run_artifacts.py` fails in the sandbox on `os.link` in `%TEMP%`
  (`WinError 5`). That failure says nothing about the code; rerun outside the sandbox.
- Separately green tickets broke each other on merge three times (two import cycles and one deleted
  Rust helper). Run `check_staging_passes.py` (it fails on any `tools/*.py` import cycle) and
  `cargo test` after every merge, not only per ticket.

**Source:** [Architecture deepening](../../../../features/architecture-deepening.md#journey).
