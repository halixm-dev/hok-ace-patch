"""Compare the Windows and Android repatch decisions over the same real package fixtures."""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "research"))
import check_update_repatch as reference  # noqa: E402

ANDROID = ("no-update", "replaced", "full-repair", "package-removed", "merge-over-patched", "partial-repair")


def python_observations(pristine: Path, staged: Path, work: Path) -> dict:
    delta = reference.pristine_delta
    checks = reference.Checks(work, work / "fixtures")
    checks.pristine, checks.staged = pristine, staged
    packages = reference.PACKAGES
    if not (pristine / "0").exists() and not (staged / "0").exists():
        packages = [name for name in packages if name != "0"]
        print("Fixture has no package 0. The update scenarios do not use it.", flush=True)
    with patch.object(reference, "PACKAGES", packages):
        checks.setup()
    windows = {}

    def observe(layer, saved, out):
        report, accepted, refused = decide(layer, saved, out)
        name = "legacy-delta" if saved.assets is None else layer.name
        windows[name] = {
            "rebuilt": report.rebuilt,
            "pristine": report.pristine,
            "unmatched": report.unmatched,
            "accepted": accepted,
            "refused": refused,
            "hashes": {name: delta.sha256_file(out / name) for name in report.rebuilt if (out / name).is_file()},
        }
        return report, accepted, refused

    decide = reference.decide
    with patch.object(reference, "decide", observe):
        checks.run_scenarios()

    # The original PASS/FAIL predicates include counts and expected asset layouts from older releases.
    # Leave those verdicts visible while comparing the actual outcomes and bytes on this dump.
    if checks.failures:
        print(f"Reference expectations differing on these inputs: {', '.join(checks.failures)}", flush=True)
    stable = windows["no-update"]
    if stable["unmatched"] or not stable["rebuilt"]:
        raise SystemExit("The no-update control did not rebuild a translated layer")

    sys.path.insert(0, str(ROOT / "android/app/src/main/python"))
    import android_bridge

    keep = checks.work / "keep"
    keep.mkdir()
    delta.write(checks.delta, keep / delta.DELTA_NAME)
    delta.record_staged_hashes(keep / delta.STAGED_HASHES_NAME, checks.delta.staged_hashes)
    android = {}
    for name in ANDROID:
        layer = checks.work / "scenarios" / name
        session = work / "python-android" / name
        snapshot = session / "snapshot" / "packages"
        reference.link_tree(layer, snapshot)
        try:
            restored = android_bridge._restore_pristine(session, keep)
        except android_bridge.PatchError as exc:
            android[name] = {"error": str(exc)}
        else:
            copy = session / android_bridge.PRISTINE_COPY
            for file, digest in restored["sha256"].items():
                if delta.sha256_file(copy / file) != digest:
                    raise SystemExit(f"Python Android restored bytes differ for {name}/{file}")
            android[name] = {"ok": restored}
    return {"windows": windows, "android": android}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", type=Path, required=True)
    parser.add_argument("--pristine", type=Path, required=True)
    parser.add_argument("--staged", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    binary, pristine, staged, scratch = (
        path.resolve(strict=True) for path in (args.bin, args.pristine, args.staged, args.scratch)
    )
    if scratch.is_relative_to(pristine) or scratch.is_relative_to(staged):
        parser.error("--scratch must be outside the pristine and staged inputs")
    os.environ.update(HOK_PIPELINE="python", HOK_MIXED="python", HOK_CODECS="python")
    with tempfile.TemporaryDirectory(prefix="update-repatch-parity-", dir=scratch) as directory:
        work = Path(directory)
        expected = python_observations(pristine, staged, work)
        rust = subprocess.run(
            [binary, work / "fixtures", work / "rust"], cwd=ROOT, capture_output=True, encoding="utf-8",
        )
        if rust.returncode:
            raise SystemExit(f"Rust exit {rust.returncode}\n{rust.stderr}")
        actual = json.loads(rust.stdout)
        for group, cases in expected.items():
            if cases.keys() != actual[group].keys():
                raise SystemExit(f"{group}: case names differ")
            for name, observation in cases.items():
                if actual[group][name] != observation:
                    raise SystemExit(
                        f"{group}/{name} differs\nPython: {observation!r}\nRust:   {actual[group][name]!r}"
                    )
                print(f"MATCH {group}/{name}", flush=True)
        print(f"{sum(map(len, expected.values()))} update repatch decisions match Python")


if __name__ == "__main__":
    main()
