# Release

How CI builds the patchers, how to cut a release, and how patch versions are numbered.

## Automated builds and releases

| Trigger | Result |
|---|---|
| Push to `master`, pull request, or **Actions → Android APK → Run workflow** | Full-codec development APK and check reports in the run's artifacts |
| Push to `master`, pull request, or **Actions → Windows exe → Run workflow** | Windows exe build and smoke test |
| Push a tag matching `VERSION`, such as `android-v1.6.1.1` | One draft GitHub release with the signed Android APK, smoke-tested Windows exe, codec source companion and SHA-256 checksums |
| Publish an `android-v` release draft | Discord post with the release title, link and notes, sent to the `DISCORD_WEBHOOK_URL` repository secret ([workflow](../../.github/workflows/discord-release.yml)); skipped with a warning when the secret is unset. To resend the post for a published release, run `gh workflow run discord-release.yml -f tag=android-v<version>` |

- CI runs Android unit tests, lint, native ELF alignment, APK ZIP alignment and signer verification.
- A separate `checks` job runs every repository-only check in [Verify changes](verify-changes.md) on
  each push and pull request. A tagged release waits for those checks and both platform builds.
- `SHA256SUMS` covers the APK, exe and codec source companion. Native alignment and runtime
  dependency reports stay in the run's artifacts.
- Artifacts expire after 14 days; draft release attachments stay.
- A draft's notes start from `tools/ci/release_notes.sh`: a player-facing changelog seeded with the
  `feat:` and `fix:` subjects since the previous `android-v` tag. Rewrite it for players before
  publishing.

Review every release draft before publishing: device acceptance and the redistribution checks in
[Android dependency notices](../../android/native/THIRD_PARTY.md) are still open. Read
[signing and security](../../SECURITY.md) before switching from a development APK.

## Patch versions

The root `VERSION` file sets the version of both the Windows and Android patchers.

A patch version is the **in-game version label** (`Major.Minor.DataVersion`, shown in the game UI
as e.g. `V 2.0.4`), plus a patch release number that starts at `1`:

| In-game version | `1.info` data version | Patch version |
|---|---|---|
| `V 2.0.4` | `2.0.2.4` | `2.0.4.X` |

Note that `packages/1/1.info` and `NewVersionInfo.json` carry a 4-part data version
(`Major.Minor.Revision.DataVersion`, such as `2.0.2.4`) that includes the internal
`Revision_Number`; the patch version follows the 3-part in-game label (`2.0.4`), not the 4-part
`1.info` string.

> **Transition floor (`2.1.3.2`):** Because earlier releases used `2.1.x.y` (up to `2.1.3.2`) and
> the Android in-app updater compares version numbers strictly (`AppUpdateChecker.compareVersions`),
> versions must stay strictly increasing above `2.1.3.2` so existing installs still see updates.
> While the in-game label is `V 2.0.x`, keep the second segment at `1` (`2.1.<DataVersion>.<X>`,
> e.g. `2.1.4.1` for `V 2.0.4`) until the in-game label catches up (`V 2.1.5+`, `V 2.2.x`, or
> `V 3.0.x`).
>
> The label reached `V 2.1.1` (data `2.1.0.1`) below that floor: `2.1.1.1` would sort under the
> released `2.1.4.1`. While the label is `V 2.1.1` to `V 2.1.4`, increase only `X` from `2.1.4.1`
> (`2.1.4.2` is the first patch for `V 2.1.1`).

Increase `X` with each patch release, and reset it to `1` when the in-game version changes:

| Change | Example version |
|---|---|
| First patch for in-game `V 2.0.4` | `2.0.4.1` |
| Next patch for the same game version | `2.0.4.2` |
| First patch after a game update to `V 2.0.5` | `2.0.5.1` |

Edit `VERSION` before building a release, and use the matching Android tag, such as
`android-v2.0.4.1`. The version only labels the game version the patch targets; the patcher does
not check it against the phone's data version.

Android's numeric `versionCode` is separate and must increase across releases, including when the
patch release number resets. CI uses its increasing workflow run number; local builds can set
`-PpatchVersionCode=<number>`.
