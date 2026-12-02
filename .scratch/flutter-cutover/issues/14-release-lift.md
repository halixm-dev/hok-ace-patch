# Lift the Flutter release

Status: ready-for-agent
Blocked by: 13

- [ ] Make the Flutter artifacts the primary release in place of PyInstaller and Chaquopy. Offer the existing Android and Windows apps beside the first Flutter release, and document how to fall back.
- [ ] Update contributor build commands, CI, `README.md`, `AGENTS.md` and the feature record. Run `check_references.py` and `check_staging_contract.py`, and capture the release smoke results.
- [ ] Promote this spec to `docs/features/flutter-cutover.md` and delete this folder (`docs/agents/issue-tracker.md`).
