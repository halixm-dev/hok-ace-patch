# Flutter cutover with Codex and ask-gemini

## Codex goal prompt

Paste everything below the first divider into a Codex chat at the repo root.

---

Finish the Flutter cutover in `.scratch/flutter-cutover/`. One Flutter app on the shared Rust core replaces the Kotlin Android app and the tkinter Windows exe. Use all six acceptance criteria under `## Goal` in `.scratch/flutter-cutover/spec.md`. Ticket 12 proves offline parity, ticket 13 proves live acceptance, and ticket 14 lifts Flutter to the primary release. Work through every ticket you can complete, then report the remaining gates.

Read `AGENTS.md`, the spec, `docs/agents/issue-tracker.md`, `rust/DECISIONS.md` (ADR-009, 012, 015, 016, 018, 019, 024, 025), `rust/research/flutter-app.md` (layout, build steps and traps T1–T15), and the “Rust port closeout” in `rust/HANDOFF.md`.

Codex owns planning, implementation, codegen, builds, tests, docs, verification and commits. Use `$ask-gemini` for two read-only checks on each implementation ticket. Use the templates below and follow the skill's rules for validating results, retrying failures and recording conversation IDs. Check every finding against the repo before acting on it.

1. **Pick and isolate.** Take the lowest-numbered open `ready-for-agent` ticket whose `Blocked by:` tickets are verified done. Create a separate Codex worktree on `feat/flutter-cutover-NN-<slug>` based on the branches containing its dependencies. Independent tickets may run in separate worktrees if their edits do not overlap. Record the date and branch under `## Comments` and claim the ticket using the issue-tracker conventions.
2. **Check the design.** Before editing, send Gemini the ticket, plan, exact paths, relevant ADRs and traps. Use Hydrogen High in plan mode with at least 300 seconds. Resolve findings against the spec and ADRs.
3. **Build in slices.** Implement each bounded slice and run the relevant checks after it. Before closing the ticket, run the applicable `cargo test` in `rust/hokace`, `flutter analyze`, `flutter test` and ticket-specific harnesses. Run `tools/research/check_references.py`, `check_staging_contract.py` and `check_ui_strings.py` where required.
4. **Verify and review.** Map each checkbox to a command and its observed result. Before each commit, send Gemini the ticket, exact changed paths and the relevant diff. Use Hydrogen Medium in plan mode. Fix confirmed bugs and gaps, then rerun the affected checks.
5. **Record and commit.** Tick only verified boxes, resolve the ticket per the tracker, append commands and results under `## Comments`, record measured results in `docs/lab-notebook.md`, and update Wave 8 in `rust/MAP.md`. Use a conventional commit. Use an attribution trailer only if its exact text is supplied or documented. Leave branches unmerged and unpushed.

### Constraints

- Keep Python as the reference and verification harness. Keep the old apps building, including Kotlin's C++ pairing. Ship the legacy Windows download and the exact same-signed Kotlin fallback that passed ticket 13. The fallback versionCode must exceed Flutter's, and the next Flutter update must exceed the fallback's. Get explicit authorization before deleting the old apps or publishing a release.
- Preserve application ID `dev.halixm.hokacepatcher`, the lineage signing identity, `minSdk` 29, `MainActivity` and provider authorities. Check 16 KiB alignment on release builds. Leave `resources/key/` and `resources/qtsvfs/` untouched and do not write to `resources/catalog*/` or `resources/runtime/`.
- Verify that Kotlin and Flutter can read each other's saved records and latest provider settings. Keep the existing Android preference keys, worker protocol and AIDL. Prove the signed handoff in both directions after apply and before verification.
- Pin `flutter_rust_bridge` and codegen to one version. Pass paths across the bridge. Route Rust-to-worker calls through JNI so they work without a live Dart isolate.
- Generate theme and strings from `resources/ui/`, ship the fonts in `resources/fonts/` and follow `PRODUCT.md` for copy. Report coverage and live results only when measured.

### When to stop

- Surface unblocked human work early, starting with ticket 06. For a gate needing a phone, installed PC game or release key, prepare the build where possible, the exact commands and the evidence to capture. Continue independent ready work. Stop when no more authorized work can advance.
- Ask for a decision before changing an ADR. If a verification still fails twice for the same reason, report the command, error and attempted fix. If a ticket needs more than one branch, propose a split before proceeding on that ticket.
- Stop before merging, pushing, publishing or deleting the old apps. For ticket 14, distinguish preparing the release changes from shipping them.

At each stop, report completed tickets with branch names and verification results, blocked tickets with their missing inputs, and the agy conversation IDs you relied on. If user action is needed, give numbered steps in priority order and spell out the reply options for each decision.

---

## ask-gemini prompt templates

Fill in the brackets from the ticket worktree. Use one question per call. Pass the relevant diff as prompt text when reviewing, including new files where needed. Keep credentials, signing keys and local device data out of the prompts and path lists.

### Design check

Use `gemini-4-hydrogen-high` with `--mode plan` and `--print-timeout 300s` or longer.

```text
Read only these repo files: [exact paths to the ticket, spec, relevant ADRs,
Flutter research and implementation context]. Do not run shell commands or edit files.

Ticket: [number and title]
Plan: [steps, interfaces and planned checks]
Files Codex would change: [exact paths]
Relevant decisions and traps: [ADR numbers and trap IDs]

What correctness risks or acceptance gaps does this plan have against the ticket,
ADRs and traps? For each finding, give the file or requirement, the failure
scenario and the smallest change that fixes it. If you find none, say so.
```

### Pre-commit review

Use `gemini-4-hydrogen-medium` with `--mode plan` and the skill's default timeout.

```text
Read only these repo files: [exact paths to the ticket, changed files and
necessary context]. Do not run shell commands or edit files.

Ticket: [number and title]
Changed paths: [exact paths]
Diff: [relevant patch, including new file contents where needed]
Verification: [commands and observed results]

What correctness bugs or unmet ticket requirements would block this commit?
For each finding, give its severity, path and line or symbol, the failure
scenario and the smallest fix. If you find none, say so.
```
