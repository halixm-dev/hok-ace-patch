"""Replay Re-download planning with real private package indexes and shard trees."""
from __future__ import annotations

import argparse
from collections.abc import Callable
from contextlib import nullcontext
import gzip
import json
import os
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory
from unittest.mock import Mock, patch

from android_removal_smoke import watchdog
from android_scratch_smoke import bridge, codec_backend, fixture, load_extension
from runtime_tap import _index, _shard
import pristine_delta as pd
from run_artifacts import file_identity, identity_key, tree_manifest

ASSET = 0x1234
KEY = 0x12345678


def package(layer: Path, name: str, live, payload: bytes = b"texture") -> None:
    target = layer / name
    target.mkdir(parents=True, exist_ok=True)
    (target / f"{name}.db").write_bytes(_index([(ASSET, 1, 307200, len(payload))]))
    (target / f"{name}_0.db").write_bytes(_shard([(ASSET, 0, payload, len(payload), KEY)], live=live))


def run(root: Path, engine: Path, case: str, backend: str,
        invoke: Callable[..., str] | None = None, device_fixture: Path | None = None) -> tuple:
    session, keep = root / "session", root / "keep"
    for folder in (session, keep):
        if folder.exists():
            shutil.rmtree(folder)
    keep.mkdir()
    snapshot = session / "snapshot"
    layer = snapshot / "packages"
    package(layer, "1", "all")
    (layer / "1/1.info").write_text('{"version":"redownload-fixture"}', encoding="utf-8")
    if case in {"broken", "combined", "restore", "inspection-error"}:
        package(layer, "2", "short" if case == "inspection-error" else [])
    if case == "broken":
        package(layer, "10", [])
    if case in {"marker", "stale-marker", "combined", "mixed"}:
        package(layer, "19", "all", b"updated")
    watch = snapshot / "Watchdog"
    watch.mkdir()
    (watch / "BrokenList.db").write_bytes(watchdog("19") if case == "combined" else b"")
    files = tree_manifest(snapshot)
    manifest = {"schema": 1, "bytes": sum(item["size"] for item in files.values()), "directories": [],
                "game_info": {"version": "redownload-fixture"},
                "files": {name: {"sha256": item["sha256"], "bytes": item["size"]}
                          for name, item in files.items()}}
    (snapshot / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")

    if case == "restore":
        pristine, staged = root / "pristine", root / "staged"
        package(pristine, "2", "all")
        package(staged, "2", [])
        pd.write(pd.make(pristine, staged), keep / pd.DELTA_NAME)
    if case in {"combined", "mixed"}:
        pristine, staged = root / "mixed-pristine", root / "mixed-staged"
        package(pristine, "19", "all", b"before")
        package(staged, "19", "all", b"translated")
        pd.write(pd.make(pristine, staged), keep / pd.DELTA_NAME)
        pd.record_staged_hashes(keep / pd.STAGED_HASHES_NAME, [files["packages/1/1.db"]["sha256"]])
    if case in {"marker", "stale-marker"}:
        evidence = bridge._mixed_evidence(engine, session, keep, manifest)
        (session / bridge.PACKAGE_REFUSED_NAME).write_text(json.dumps({
            "schema": 1, "evidence": identity_key(evidence) if case == "marker" else "0" * 64,
            "packages": {"19": "measured failure"},
        }), encoding="utf-8")
    if case == "damaged-delta":
        (keep / pd.DELTA_NAME).write_bytes(b"invalid")

    target = session / "redownload-plans" / "review"
    if case == "foreign":
        target = root / "foreign"
    if case == "occupied":
        target.mkdir(parents=True)
    before = tree_manifest(snapshot), tree_manifest(keep)
    blocked = patch.multiple(bridge, **{
        name: Mock(side_effect=AssertionError(f"Rust Re-download called {name}"))
        for name in ("_plan_redownload", "_inspect_graphics_packages", "_mixed_packages",
                     "_stuck_packages", "_unreachable_packages", "_delta_identity",
                     "_graphics_candidates", "_decide_mixed", "_read_delta")
    }) if backend == "native" else nullcontext()
    with patch.dict(os.environ, {"HOK_REDOWNLOAD": backend, "HOK_MIXED": "python"}), blocked:
        try:
            result = json.loads(
                invoke("redownloadPlan", engine, session, keep, target) if invoke is not None
                else bridge.redownload_plan(*map(str, (engine, session, keep, target))))
            evidence = (invoke("redownloadEvidence", keep) if invoke is not None
                        else bridge.redownload_evidence(str(engine), str(keep)))
            assert {"delta": result["delta"], "records": result["records"]} == json.loads(evidence)
            if case == "broken" and invoke is None:
                summary = json.loads(bridge.plan_redownload(*map(str, (engine, session, keep))))
                assert list(summary["packages"]) == ["2", "10"]
                assert (session / "staged-hashes.json").read_bytes() == (target / "staged-hashes.json").read_bytes()
                assert tree_manifest(session / "out") == tree_manifest(target / "out")
        except (bridge.PatchError, FileExistsError, RuntimeError) as error:
            kind = type(error).__name__
            if invoke is not None and type(error) is RuntimeError:
                # JNI reports the exact refusal text through IllegalStateException.
                kind = "FileExistsError" if case == "occupied" else "PatchError"
            result = (kind, str(error))
    assert before == (tree_manifest(snapshot), tree_manifest(keep))
    assert not list(session.glob("redownload-inspection-*"))
    output = tree_manifest(target) if target.exists() else {}
    marker = None
    if isinstance(result, dict):
        if device_fixture is not None:
            shutil.copytree(engine, device_fixture / "engine")
            shutil.copytree(snapshot, device_fixture / "session/snapshot")
            shutil.copytree(keep, device_fixture / "keep")
            (device_fixture / "expected-plan.json").write_text(json.dumps(result), encoding="utf-8")
        text_refusal = keep / bridge.RESTORE_REFUSED_NAME
        text_refusal.write_text('{"packages":["19"]}', encoding="utf-8")
        block = patch.object(bridge, "_delta_identity", side_effect=AssertionError("Python evidence called")) \
            if backend == "native" else nullcontext()
        with patch.dict(os.environ, {"HOK_REDOWNLOAD": backend}), block:
            record = json.loads(
                invoke("keepRedownload", session, keep, target) if invoke is not None
                else bridge.keep_redownload(*map(str, (engine, session, keep, target))))
            kept = keep / bridge.REDOWNLOAD_NAME
            assert not text_refusal.exists()
            assert record == {"packages": len(result["packages"]), "record": file_identity(kept)}
            marker = kept.read_bytes()
            if device_fixture is not None:
                (device_fixture / "expected-record.json").write_text(json.dumps(record), encoding="utf-8")
    return result, output, marker


def check_replay(extension: Path, invoke: Callable[..., str] | None = None,
                 device_fixture: Path | None = None) -> None:
    native = load_extension(extension)
    with TemporaryDirectory(prefix="hc-redownload-") as directory, patch.object(
        codec_backend, "native_module", return_value=native,
    ), patch.object(bridge, "_prepare"):
        root = Path(directory)
        engine = root / "engine"
        fixture(engine)
        shutil.rmtree(engine / "game")
        # Only the Indonesian catalog contributes this texture.
        path = engine / "catalog_id/catalog.json.gz"
        catalog = json.loads(gzip.decompress(path.read_bytes()))
        catalog["graphics"] = [{"hash": f"{ASSET:016X}", "payload": "fixture.bin"}]
        path.write_bytes(gzip.compress(json.dumps(catalog).encode()))
        cases = {
            "healthy": bridge.NOTHING_TO_REDOWNLOAD, "broken": ["2", "10"],
            "restore": bridge.NOTHING_TO_REDOWNLOAD, "marker": ["19"],
            "stale-marker": bridge.NOTHING_TO_REDOWNLOAD, "combined": ["19", "2"], "mixed": ["19"],
            "inspection-error": "inspection could not finish package 2",
            "foreign": "belongs in its own session folder", "occupied": FileExistsError,
            "damaged-delta": "record of the untranslated game files is damaged",
        }
        for case, expected in cases.items():
            want = run(root, engine, case, "python",
                       device_fixture=device_fixture if case == "combined" else None)
            have = run(root, engine, case, "native", invoke)
            assert want == have, (case, want, have)
            if isinstance(expected, list):
                assert isinstance(have[0], dict) and list(have[0]["packages"]) == expected, (case, have)
            elif expected is FileExistsError:
                assert have[0][0] == expected.__name__ and not have[1], (case, have)
            else:
                assert expected.lower() in have[0][1].lower() and not have[1], (case, have)
        host = "JNI" if invoke is not None else "PyO3"
        print(f"{len(cases)}/{len(cases)} Android {host} Re-download plans matched Python")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("extension", type=Path)
    check_replay(parser.parse_args().extension)
