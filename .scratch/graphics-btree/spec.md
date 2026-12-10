# Recover an unreachable graphics slot through scoped Re-download

The affected Redmi cannot be connected. Its exported log reports an unreachable slot during graphics
staging. Provide a recovery fallback without claiming the older patcher caused corruption.

| Requirement | Implementation |
|---|---|
| Measure package scope from this attempt | Typed `UnreachableSlot`, staged path and verified snapshot checks |
| Keep evidence across failed-build cleanup | Parent-session marker bound to engine, snapshot and kept records |
| Direct flow requested by the user | Inline Review Re-download → Delete and re-download → Open game → Downloads finished |
| Mixed data must not hide broken texture slots until a second review | Planner checks remaining packages' texture slots before returning a combined plan; recoverable suspects are rechecked in a disposable restored copy |
| Keep existing boundaries | Exact digest approval, live hash validation, rollback, normal APK restoration and readiness check |
| Original corruption diagnosis | Still unconfirmed without the Redmi's failing package bytes |

Evidence and verification live in `docs/lab-notebook.md` and `docs/features/update-stuck-redownload.md`.
