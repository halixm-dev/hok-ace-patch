# Research and offline checks

Most offline checks and game-update inspection tools now live as `hokace-core` Rust binaries under `rust/hokace/core/src/bin/` (see [Verify changes](../../docs/runbooks/verify-changes.md) and [Rust MAP](../../rust/MAP.md#wave-9-research-checks-adr-011)). `tools/research/` keeps only:

- [`check_s2_lua.py`](check_s2_lua.py) — decoupled Lupa Lua 5.4 hook compilation and VM mock runner reading `rust/hokace/core/data/extra_text.json`.
- [`career_atlas/`](career_atlas/) — Career-atlas authoring brief and standalone asset validator (`validate_assets.py`).

## Inputs

- Use the affected production area, the relevant materials in [fixtures](../../rust/hokace/core/fixtures/), and the [lab notebook](../../docs/lab-notebook.md) before rerunning an experiment.

## Process

1. Run the Rust binary or remaining script named by the owning area. Use the [diagnosis runbook](../../docs/runbooks/diagnose-untranslated.md) for untranslated assets and the [crash runbook](../../docs/runbooks/read-a-crash.md) for crashes.
2. Keep research outside shipped code. CI runs Rust checks via [`.github/workflows/checks.yml`](../../.github/workflows/checks.yml) and tests read `rust/hokace/core/fixtures/`.

## Outputs

- Checks produce pass/fail reports and experiment artifacts. Record new measurements and verdicts in the lab notebook.

## Check

- Read the check result and verify the relevant invariants in the owning folder guide. For documentation changes, see [docs](../../docs/CONTEXT.md).
