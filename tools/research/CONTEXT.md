# Research and offline checks

## Inputs

- Use the affected production area, the relevant materials in [fixtures](../../rust/hokace/core/fixtures/), and the [lab notebook](../../docs/lab-notebook.md) before rerunning an experiment.

## Process

1. Run the probe or check named by the owning area. Use the [diagnosis runbook](../../docs/runbooks/diagnose-untranslated.md) for untranslated assets and the [crash runbook](../../docs/runbooks/read-a-crash.md) for crashes.
2. Keep research outside shipped code. CI reads repository checks and Android unit tests read `rust/hokace/core/fixtures/run_artifacts`.

## Outputs

- Research scripts produce check results and experiment artifacts. Record new measurements and verdicts in the lab notebook.

## Check

- Read the script result and verify the relevant invariants in the owning folder guide. For documentation changes, see [docs](../../docs/CONTEXT.md).
