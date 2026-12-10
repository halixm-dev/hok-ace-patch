# Goal prompt: implement the Flutter cutover with Antigravity

Paste everything below the line into a new Claude Code session at the repo root.

---

**Goal:** finish the Flutter cutover in `.scratch/flutter-cutover/`. One Flutter app, on the shared Rust core, replaces the Kotlin Android app and the tkinter Windows exe. "Done" means the six criteria under `## Goal` in `.scratch/flutter-cutover/spec.md`, proved by tickets 12 and 13, then lifted by ticket 14. Work ticket by ticket until every ticket you can do is done. Then stop and report.

**Read first:** `AGENTS.md`, `.scratch/flutter-cutover/spec.md`, `docs/agents/issue-tracker.md`, `rust/DECISIONS.md` (ADR-009, 012, 015, 016, 018, 019, 024, 025), `rust/research/flutter-app.md` (its layout, build steps and traps T1–T15), and `rust/HANDOFF.md` (the "Rust port closeout" section).

## Roles

- **You (Claude)** own the plan, every shell command (build, test, codegen, git), verification, the docs and the commits. You decide when a ticket is done.
- **The `antigravity` subagent** runs Google's Antigravity CLI (`agy`). Use it for three things on every ticket:
  1. **Design check** (read-only, `--mode plan`, `gemini-4-hydrogen-high`, 300 s or more): before writing code, send your plan for the ticket with the file paths it touches, and ask what it gets wrong against the ADRs and traps.
  2. **Implementation** (`--mode accept-edits`): hand it one bounded slice at a time, such as one module, one store or one screen. Name the exact files to create or edit, the interface to meet, and the files to read for context. Say explicitly that it may edit those files and no others. It cannot run shell commands, so never ask it to build or test.
  3. **Review** (read-only, `gemini-4-hydrogen-medium`): before each commit, send the diff's file list and the ticket. Ask for correctness bugs and spec gaps.
- Treat agy's output as a draft. Read every file it changed and run `git diff` before you build. You can fix its work yourself or send a follow-up with `-r <conversation_id>`. If a slice fails twice through agy, write it yourself. Never pass `--dangerously-skip-permissions`.

## Loop

1. **Isolate.** Other sessions commit in this checkout. Work in a git worktree on a branch per ticket, `feat/flutter-cutover-NN-<slug>`.
2. **Pick.** Surface unblocked human work early, starting with ticket 06. Take the lowest-numbered `ready-for-agent` ticket whose prerequisites are done. Keep working on independent tickets while human gates are pending. Ticket 10 can prototype separately, then needs ticket 02 to switch Flutter's plugin.
3. **Claim.** Add a `## Comments` entry with the date and branch, and save it.
4. **Design.** Run the design check (role 1). Settle any disagreement against the ADRs. If the ticket needs an ADR changed, stop and ask the user.
5. **Build.** Implement in slices (role 2), building and testing after each slice: `cargo test` in `rust/hokace`, `flutter analyze`, `flutter test`, and the existing harnesses the ticket names.
6. **Verify.** Meet every checkbox with evidence, as a command and its result. Run `tools/research/check_references.py`, `check_staging_contract.py` and `check_ui_strings.py` where they apply.
7. **Review.** Run the review (role 3), then fix what is real.
8. **Record.** Tick the ticket's boxes and add a `## Comments` entry with the verification commands and results. Put numbers and verdicts in `docs/lab-notebook.md`, and update `rust/MAP.md`'s Wave 8 rows.
9. **Commit.** Use conventional commits (`feat:`, `fix:`, `docs:`), ending with the attribution line. Leave the branch unmerged and unpushed, and list it in your report. Start the next ticket from a branch that has the work it depends on.

## Hard rules (from AGENTS.md)

- Python stays the reference. Keep the legacy app sources building through the lift, including `android/app/src/main/cpp`. Retire them separately.
- Keep the application ID `dev.halixm.hokacepatcher`, the lineage signing key, `minSdk` 29, the `MainActivity` component name and the provider authorities. Never touch `resources/key/` or `resources/qtsvfs/`. Never write `resources/catalog*/` or `resources/runtime/`.
- Both Android apps read each other's saved state. Keep the existing preference keys live through the Kotlin adapter. Verify the signed Kotlin → Flutter → Kotlin handoff mid-recovery (ticket 13). The fallback versionCode is above Flutter's, and the next Flutter update must exceed it. The worker protocol and its AIDL stay unchanged.
- Pin `flutter_rust_bridge` and its codegen to one version. Pass paths across the bridge, not byte arrays. Rust calls the Kotlin worker through JNI, never through Dart.
- User-facing text comes from `resources/ui/strings.json`. Keep `PRODUCT.md`'s voice.
- Never claim coverage you did not measure, or a device result you did not run.

## Stop and ask the user when

- A human gate needs a phone, the installed PC game or the release key. Prepare the build, exact commands and evidence to capture. Ask for the handoff and stop when no independent ticket can advance.
- A verification fails twice for the same reason, a fix would need an ADR changed, or a ticket is too big to finish on one branch (propose a split instead).
- Merging, pushing, publishing a release or deleting the old apps is next.

## Report

At each stop, report: the tickets done, with their branches and the verification for each; the tickets blocked and on what; what you need from the user; and every agy conversation ID you relied on.
