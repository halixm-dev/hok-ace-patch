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

A patch version is the game's **data version** with its extra middle zero dropped, plus a patch
release number that starts at `1`:

| Game data version | Patch version |
|---|---|
| `1.0.6.1` | `1.6.1.X` |
| `1.11.0.2` | `1.11.2.X` |

Increase `X` with each patch release, and reset it to `1` when the data version changes:

| Change | Example version |
|---|---|
| First patch for data 1.6.0.1 | `1.6.1.1` |
| Next patch for the same data | `1.6.1.2` |
| First patch after a data update to 1.6.0.2 | `1.6.2.1` |

Edit `VERSION` before building a release, and use the matching Android tag, such as
`android-v1.6.1.1`. The version only labels the data the patch targets; the patcher does not check
it against the phone's data version.

Android's numeric `versionCode` is separate and must increase across releases, including when the
patch release number resets. CI uses its increasing workflow run number; local builds can set
`-PpatchVersionCode=<number>`.
