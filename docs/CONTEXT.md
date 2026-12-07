# Project documentation

## Inputs

- Working inputs are the change, the affected feature or decision, and any run evidence.
- Use the [glossary](../GLOSSARY.md) for terms. Use [PRODUCT.md](../PRODUCT.md) and [DESIGN.md](../DESIGN.md) for either patcher's interface or copy.

## Process

| Change | Open and update as applicable |
|---|---|
| A translation pass or shipped behavior | [Feature records](features/) in the same change |
| A documented decision | [ADRs](adr/) |
| An operating procedure | [Runbooks](runbooks/) |
| A measurement or verdict | [Lab notebook](lab-notebook.md) for dated evidence |
| A translation count | [Coverage ledger](translation-progress.md) for versioned results |
| A reusable lesson or handoff | [Agent memory](agents/memory/CONTEXT.md) for where to save it |
| A user command or layout | [README.md](../README.md) in the same change |

## Outputs

- Update the existing home for the affected fact. A run's summary outranks the coverage ledger. Describe the translation as partial and report texture counts as *applied*.

## Check

- After moving or renaming a doc, run `tools/research/check_references.py` and `tools/research/check_staging_contract.py` from the root.
