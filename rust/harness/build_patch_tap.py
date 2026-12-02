"""Record ``tools/build_device_patch`` for the Rust port (rust/MAP.md, wave 4).

Cases, each a line of ``<dir>/calls.jsonl`` (``{"fn", "args", "result"}``), run in this order in one
process (the ASTC encoder's first block sets a process-wide quirk):

- ``confirm_retry_proofs`` over generated observations (agreeing, conflicting, refused);
- ``build_patch`` per ``--catalog`` and ``--layer`` with the APK, measured, under a producer key
  with no proofs; then on the first catalog and layer with a confirmed proof that drops two of
  package 1's planned tables before the first attempt, with one naming a table the plan lacks, with
  no valid producer key, fit-only, and with every extra-text candidate; and on the last catalog and
  layer without the APK;
- ``metadata``: every ``synthetic_metadata_builder`` call the stager made, with its result.

A run records its summary (or error), log, ``staging_metrics`` without its timings and the SHA-256
of every output file. ``<work>/bp-work`` keeps only its prime extracts between runs.

    set HOK_CODECS=python
    set HOK_ASTC_ENCODER=python
    .venv\\Scripts\\python.exe rust\\harness\\build_patch_tap.py <dir> --work <scratch> --apk <normal.apk> ^
        --layer <game> ... --catalog resources\\catalog --catalog resources\\catalog_id
    cargo run --release -p hokace-core --example build_patch_replay -- <dir>

Migration tooling, run by hand: the exe, the APK and ``tools/`` never import it.
"""
from __future__ import annotations

import argparse
import os
import shutil
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "tools"))
sys.path.insert(0, str(HERE))
sys.path.append(str(ROOT / "resources" / "runtime"))
os.environ.setdefault("HOK_CODECS", "python")
os.environ.setdefault("HOK_ASTC_ENCODER", "python")

import build_device_patch as bdp  # noqa: E402
import build_mobile_patch  # noqa: E402
import extra_text  # noqa: E402
from extensions_tap import tree  # noqa: E402
from relocate_tap import Recorder, _run  # noqa: E402

PRODUCER = "ab" * 32
KEEP = ("prime", "prime-index")


def strip_timings(value):
    if isinstance(value, dict):
        return {k: strip_timings(v) for k, v in value.items() if not k.endswith("seconds")}
    if isinstance(value, list):
        return [strip_timings(v) for v in value]
    return value


def reset(work: Path, output: Path) -> None:
    shutil.rmtree(output, ignore_errors=True)
    if work.exists():
        for child in work.iterdir():
            if child.name not in KEEP:
                shutil.rmtree(child, ignore_errors=True) if child.is_dir() else child.unlink()


def confirm_cases() -> list[list[dict]]:
    base = {"schema": 1, "package_id": "1", "loop": "full", "key": "k1", "outcome": "staged",
            "prerouted": False, "dropped": ["00000000000000AA"],
            "attributions": [{"hash": "00000000000000AA", "method": "traceback"}]}
    other = dict(base, dropped=["00000000000000BB"])
    return [
        [],
        [base],
        [base, dict(base)],
        [base, other],
        [base, dict(base, key="k2"), dict(base, loop="fit-only"), dict(base, package_id="10")],
        [dict(base, schema=2), dict(base, outcome="empty"), dict(base, prerouted=["x"]), "junk", base],
        [dict(base, schema=True), dict(base, schema=1.0)],
    ]


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("out", type=Path)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--apk", type=Path, required=True)
    parser.add_argument("--layer", type=Path, action="append", default=[])
    parser.add_argument("--catalog", type=Path, action="append", default=[])
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    rec = Recorder(args.out)
    for observations in confirm_cases():
        rec.call("confirm_retry_proofs", {"observations": observations},
                 lambda: bdp.confirm_retry_proofs(observations))

    metadata_calls = []
    original = build_mobile_patch.synthetic_metadata_builder

    def recording(source_package, game_dir, assets, build_root):
        result = original(source_package, game_dir, assets, build_root)
        metadata_calls.append({
            "args": {"package": str(source_package.package_dir),
                     "assets": [[f"{int(a['file_hash']):016X}", len(a["raw"]), len(a["fit"]["chunks"])]
                                for a in assets]},
            "result": {f"{h:016X}": {"descriptor": r["descriptor"].hex(), "chunks": r["official_chunks"]}
                       for h, r in result.items()}})
        return result

    bdp.synthetic_metadata_builder = recording
    work = args.work / "bp-work"
    output = args.work / "bp-out"
    candidates = sorted(extra_text.CANDIDATE_ASSETS)

    def build(case: str, catalog: Path, layer: Path, **options) -> dict:
        reset(work, output)
        logs: list[str] = []
        metrics: dict = {}
        options.setdefault("apk", args.apk)
        result = _run(lambda: bdp.build_patch(layer, catalog, work, output, staging_metrics=metrics,
                                              log=logs.append, **options))
        recorded = {"case": case, "game": str(layer), "catalog": str(catalog), "work": str(work),
                    "output": str(output), "apk": str(options["apk"]) if options["apk"] else None,
                    "fit_only_mode": options.get("fit_only_mode", False),
                    "cycle_assets": [f"{h:016X}" for h in sorted(options.get("cycle_assets", ()))],
                    "retry_proofs": options.get("retry_proofs")}
        rec.write("build_patch", recorded, {"result": result, "log": logs, "metrics": strip_timings(metrics),
                                             "files": tree(output)})
        print(f"build_patch {case} {catalog.name} {layer.name}", flush=True)
        return metrics

    first = None
    for catalog in args.catalog:
        for layer in args.layer:
            metrics = build("baseline", catalog, layer, retry_proofs={"producer_key": PRODUCER, "proofs": []})
            if first is None:
                planned = sorted(p.stem.upper() for p in (work / "safe-replacements" / "1").glob("*.assets"))
                first = (metrics, planned or ["0000000000000000"])
    catalog, layer = args.catalog[0], args.layer[0]
    first_metrics, planned = first
    package = next(p for p in first_metrics["packages"] if p["package_id"] == "1")
    key = package["loops"][0]["key"]
    proof = {"schema": 1, "package_id": "1", "loop": "full", "key": key, "outcome": "staged",
             "prerouted": False, "confirmations": 2, "attributions": []}
    build("preroute", catalog, layer, retry_proofs={"producer_key": PRODUCER,
                                                    "proofs": [dict(proof, dropped=planned[:2])]})
    build("proof-lacks-table", catalog, layer, retry_proofs={"producer_key": PRODUCER,
                                                             "proofs": [dict(proof, dropped=["FFFFFFFFFFFFFFFF"])]})
    build("bad-producer", catalog, layer, retry_proofs={"producer_key": "nope"})
    build("fit-only", catalog, layer, fit_only_mode=True)
    build("cycle", catalog, layer, cycle_assets=frozenset(candidates))
    build("no-apk", args.catalog[-1], args.layer[-1], apk=None)
    for call in metadata_calls:
        rec.write("metadata", call["args"], {"ok": call["result"]})
    reset(work, output)
    print(f"{rec.count} calls recorded in {args.out / 'calls.jsonl'}")


if __name__ == "__main__":
    main()
