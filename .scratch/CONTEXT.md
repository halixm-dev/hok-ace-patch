# Work in flight

## Inputs

- Start in `.scratch/<feature>/` for the affected ticket or spec. Read the [issue tracker](../docs/agents/issue-tracker.md), [triage labels](../docs/agents/triage-labels.md), and [domain docs](../docs/agents/domain.md) when the workflow calls for them.

## Process

1. Keep specs and issues under their feature directory. Use the issue's `Status:` line for its triage role.
2. Follow the owning code area's guide for implementation and verification.

## Outputs

- Keep open work with its ticket. Once it closes, record the result in the owning feature, coverage or evidence doc and remove the finished scratch.
- Do not keep check-result snapshots here once a data update closes. The docs cite the old `data-*` folders by commit, as `<commit>:<path>`; read one with `git show`.

| Closed work | Maintained record |
|---|---|
| Android ASTC port and timing | [Port notes](../rust/research/astcenc-port.md), [phone timing](../docs/features/patch-speed.md) |
| Graphics recovery | [Scoped Re-download](../docs/features/update-stuck-redownload.md) |
| S2 successor-table supplement and PC texture staging | [Coverage](../docs/coverage/game-data-updates.md), [PC edition](../docs/features/pc-edition.md) |
| Secret Skill title sizing | [Texture translation](../docs/features/texture-translation.md), [experiment evidence](../docs/evidence/2026-11-11-to-17.md) |
| Flutter cutover | [Flutter cutover](../docs/features/flutter-cutover.md) |
| Event start button | [Texture translation](../docs/features/texture-translation.md#a-standalone-label-the-catalog-lacks-the-event-start-button-2026-11-21), [evidence](../docs/evidence/2026-11-20-to-22.md#2026-11-21--event-start-button-the-super-weekend-label-found-and-drawn-from-repo-art--measurement) |
| PC BC7 mode 7 in Rust | [PC edition](../docs/features/pc-edition.md), [evidence](../docs/evidence/2026-11-26-to-30.md) |
| PC BC7 modes 6, 5 and 4 in Rust | [PC edition](../docs/features/pc-edition.md), [evidence](../docs/evidence/2026-11-26-to-30.md) |
| Android build tools update | Skipped by user (2026-12-20); toolchain stays on AGP 8.7.3, Gradle 8.9, Kotlin 2.0.0, Chaquopy 17.0.0 |
| Shell providers (Wireless debugging, Root) | [Android shell providers](../docs/features/android-shell-providers.md), [ADR 0007](../docs/adr/0007-on-a-rooted-phone-write-the-override-layer-directly.md); Shizuku kept for now (2026-12-20) |
| Chessplayer detail-panel LordAtlas labels | [Texture translation](../docs/features/texture-translation.md#the-chessplayer-detail-panels-lordatlas-labels-2026-12-20), [S2 evidence](../docs/evidence/2026-12-10-s2-apk.md#chessplayer-detail-panel-2026-12-10) |
| Retire legacy apps and Python pipeline | [Retire legacy apps](../docs/features/retire-legacy-apps.md) |
| Blank in-match HUD button captions | Not caused by the patch; see step 5 of [Diagnose untranslated text](../docs/runbooks/diagnose-untranslated.md) |
| Remaining Rust research checks | [Wave 9](../rust/MAP.md#wave-9-research-checks-adr-011) |

## Check

- Read the issue's acceptance criteria and verify them against the implementation and its check results.
