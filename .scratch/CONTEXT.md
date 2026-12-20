# Work in flight

## Inputs

- Start in `.scratch/<feature>/` for the affected ticket or spec. Read the [issue tracker](../docs/agents/issue-tracker.md), [triage labels](../docs/agents/triage-labels.md), and [domain docs](../docs/agents/domain.md) when the workflow calls for them.
- Open [design sources](design-sources/CONTEXT.md) for editable comps and original art or fonts.

## Process

1. Keep specs and issues under their feature directory. Use the issue's `Status:` line for its triage role.
2. Follow the owning code area's guide for implementation and verification.

## Outputs

- Keep open work with its ticket. Once it closes, record the result in the owning feature, coverage or evidence doc and remove the finished scratch.
- The versioned `data-*` folders hold snapshots of check results cited by the coverage and evidence docs.

| Closed work | Maintained record |
|---|---|
| Android ASTC port and timing | [Port notes](../rust/research/astcenc-port.md), [phone timing](../docs/features/patch-speed.md) |
| Graphics recovery | [Scoped Re-download](../docs/features/update-stuck-redownload.md) |
| S2 successor-table supplement and PC texture staging | [Coverage](../docs/coverage/game-data-updates.md), [PC edition](../docs/features/pc-edition.md) |
| Secret Skill title sizing | [Texture translation](../docs/features/texture-translation.md), [experiment evidence](../docs/evidence/2026-11-11-to-17.md) |
| Flutter cutover | [Flutter cutover](../docs/features/flutter-cutover.md) |
| Chessplayer detail-panel LordAtlas labels | [Texture translation](../docs/features/texture-translation.md#the-chessplayer-detail-panels-lordatlas-labels-2026-12-20), [S2 evidence](../docs/evidence/2026-12-10-s2-apk.md#chessplayer-detail-panel-2026-12-10) |

## Check

- Read the issue's acceptance criteria and verify them against the implementation and its check results.
