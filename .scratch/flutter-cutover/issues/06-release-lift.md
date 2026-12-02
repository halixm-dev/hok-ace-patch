# Package and lift the Flutter release

Status: ready-for-agent
Blocked by: 05

- [ ] Produce the Windows and Android Flutter release artifacts from pinned build inputs. Verify the Android application ID and signing identity against the existing release.
- [ ] Switch the primary artifacts from PyInstaller and Chaquopy to Flutter after acceptance. Make the existing apps available alongside the first Flutter release and document how to fall back.
- [ ] Update contributor build commands, CI, README and the feature record. Run repository reference and staging-contract checks and capture the release smoke results.
