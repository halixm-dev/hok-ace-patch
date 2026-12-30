# Project documentation

## Inputs

- Working inputs are the change, the affected feature or decision, and any run evidence.
- Use the [glossary](../GLOSSARY.md) for terms. Use [PRODUCT.md](../PRODUCT.md) and [DESIGN.md](../DESIGN.md) for either patcher's interface or copy.

## Process

| Change | Open and update as applicable |
|---|---|
| A translation pass or shipped behavior | [Feature records](features/) (including [Flutter cutover](features/flutter-cutover.md) and [Retire legacy apps](features/retire-legacy-apps.md)) in the same change |
| A documented decision | [ADRs](adr/) |
| An operating procedure | [Runbooks](runbooks/) |
| A measurement or verdict | [Lab notebook](lab-notebook.md) for dated evidence |
| A translation count | [Coverage ledger](translation-progress.md) for versioned results |
| A reusable lesson or handoff | [Agent memory](agents/memory/CONTEXT.md) for where to save it; [two-agent handoff](agents/handoff.md) for shell tests run by another session |
| Issue tracker and domain conventions | [Issue tracker](agents/issue-tracker.md), [triage labels](agents/triage-labels.md), [domain docs](agents/domain.md) |
| A player-facing step or top-level command | [README.md](../README.md) in the same change |
| A developer command, check, or release step | [Build from source](runbooks/build-from-source.md), [Verify changes](runbooks/verify-changes.md), or [Release](runbooks/release.md) |

## Outputs

- Update the existing home for the affected fact. A run's summary outranks the coverage ledger. Describe the translation as partial and report texture counts as *applied*.

## Check

- After moving or renaming a doc, run `cargo run --locked --manifest-path rust/hokace/Cargo.toml -p hokace-core --bin research_checks -- check_references` and `check_staging_contract` from the root.
