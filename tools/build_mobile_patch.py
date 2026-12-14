"""Stage an adaptive mobile translation patch for one package from a catalog."""
from __future__ import annotations

import argparse
import json
import pathlib
import shutil
import sys

from package_mutation import synthetic_metadata_builder


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--runtime", type=pathlib.Path, required=True)
    parser.add_argument("--game", type=pathlib.Path, required=True)
    parser.add_argument("--catalog", type=pathlib.Path, required=True)
    parser.add_argument("--work", type=pathlib.Path, required=True)
    parser.add_argument("--output", type=pathlib.Path, required=True)
    parser.add_argument("--fit-only", action="store_true")
    args = parser.parse_args()

    sys.path.insert(0, str(args.runtime.resolve()))
    from wxq_patch import adaptive
    from wxq_patch.unity_package_installer import capacity_report, stage_unity_package

    args.work.mkdir(parents=True, exist_ok=True)
    plans, fingerprints, counts, skipped = adaptive.scan(
        args.game, args.catalog, args.work / "scan", materialize=True
    )
    if len(plans) != 1:
        raise RuntimeError(f"expected one changed package, found {len(plans)}")
    package, replacements, _per_asset = plans[0]

    fit_summary = None
    if args.fit_only:
        fit_summary = capacity_report(package.package_dir, replacements)
        allowed = {
            item["hash"]
            for item in fit_summary["assets"]
            if item["status"] != "blocked"
        }
        fit_replacements = args.work / "fit-replacements" / package.package_id
        if fit_replacements.exists():
            shutil.rmtree(fit_replacements)
        fit_replacements.mkdir(parents=True)
        for path in replacements.glob("*.assets"):
            if path.stem.upper() in allowed:
                shutil.copy2(path, fit_replacements / path.name)
        replacements = fit_replacements

    source_hashes = {
        path.name: fingerprints[str(path.relative_to(args.game))]
        for path in [package.index_path, *package.shard_paths]
    }

    def builder(game_dir, assets, build_root):
        return synthetic_metadata_builder(package, game_dir, assets, build_root)

    report = stage_unity_package(
        args.game,
        replacements,
        args.output,
        source_package_dir=package.package_dir,
        metadata_builder=builder,
        verify_all_unrelated=False,
        global_donations=not args.fit_only,
        source_hashes=source_hashes,
    )
    summary = {
        "counts": dict(counts),
        "skipped_count": len(skipped),
        "package_id": package.package_id,
        "source_package": str(package.package_dir),
        "fit_only": args.fit_only,
        "fit_summary": fit_summary,
        "stage_report": report,
    }
    (args.output / "mobile_patch_summary.json").write_text(
        json.dumps(summary, indent=2), encoding="utf-8"
    )
    print(json.dumps({"counts": summary["counts"], "stage": report}, indent=2))


if __name__ == "__main__":
    main()
