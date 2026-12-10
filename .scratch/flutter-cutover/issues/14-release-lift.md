# Lift the Flutter release

Status: ready-for-agent
Blocked by: 13

- [ ] Make Flutter the primary release. Include the legacy Windows download and the exact higher-versionCode Kotlin fallback APK from ticket 13. Label it as the Android recovery download and document installing it over Flutter without uninstalling. Verify the ordinary update link leads users to Flutter. Carry the versionCode floor forward so the next Flutter APK can install over the fallback.
- [ ] Update contributor build commands, CI, `README.md`, `AGENTS.md` and the feature record. Run `check_references.py` and `check_staging_contract.py`, and capture the release smoke results.
- [ ] Promote this spec to `docs/features/flutter-cutover.md` and delete this folder (`docs/agents/issue-tracker.md`).
