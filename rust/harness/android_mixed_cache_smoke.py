"""Compare Python and Rust mixed-package decision reuse on a private Android snapshot."""

from __future__ import annotations

import argparse
from contextlib import nullcontext
import json
import os
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory
from unittest.mock import patch

from android_scratch_smoke import bridge, codec_backend, load_extension
import pristine_delta as pd


def put(path: Path, data: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)


def exercise(root: Path, backend: str) -> list:
    path = root / "cache-fixture"
    if path.exists():
        shutil.rmtree(path)
    pristine, staged, session, keep, engine = (
        path / name for name in ("original", "staged", "session", "keep", "engine"))
    for package in ("1", "2"):
        put(pristine / package / f"{package}.db", b"original " + package.encode())
        put(staged / package / f"{package}.db", b"translated " + package.encode())
    packages = session / "snapshot/packages"
    shutil.copytree(staged, packages)
    put(packages / "2/2.db", b"changed by the game update")
    delta = pd.make(pristine, staged)
    keep.mkdir()
    delta_path = keep / pd.DELTA_NAME
    pd.write(delta, delta_path)
    pd.record_staged_hashes(keep / pd.STAGED_HASHES_NAME, delta.staged_hashes)
    put(engine / "tools/engine.py", b"game catalog implementation")

    manifest = {"files": {f"packages/{file.relative_to(packages).as_posix()}":
                          {"sha256": pd.sha256_file(file), "bytes": file.stat().st_size}
                          for file in sorted(packages.rglob("*.db"))}}
    stats = bridge.MIXED_DECISION_STATS
    results = []

    def observe(label, call, **expect):
        before = dict(stats)
        try:
            result = call()
        except bridge.PatchError as error:
            result = str(error)
        changes = {key: stats[key] - value for key, value in before.items() if key != "decide_seconds"}
        assert all(changes[key] == value for key, value in expect.items()), (label, changes)
        assert not (session / bridge.RESTORE_TRIAL).exists()
        results.append((label, result, changes))
        return result

    def plan(folder=session, selected_engine=engine, snapshot=manifest):
        return bridge._mixed_packages(folder, keep, snapshot, selected_engine)

    def stage():
        shutil.rmtree(session / bridge.PRISTINE_COPY, ignore_errors=True)
        if backend == "native":
            native = codec_backend.native_module()
            restored, _ = native.mobile_restore_translation(
                session, keep, json.dumps(manifest), (engine, None),
            )
            return json.loads(restored)
        return bridge._restore_pristine(session, keep, manifest, engine=engine)

    with patch.dict(os.environ, {"HOK_MIXED": backend}):
        bridge._forget_mixed_decisions()
        evidence = bridge._mixed_evidence(engine, session, keep, manifest)
        assert evidence and evidence["records"]["restore-refused.json"] is None
        results.append(("evidence", json.dumps(evidence, sort_keys=True)))
        forbidden = (patch.multiple(bridge, _kept_decision=reject_python, _record_decision=reject_python,
                                    _engine_files=reject_python, _decide_mixed=reject_python,
                                    _finish_mixed_restore=reject_python)
                     if backend == "native" else nullcontext())
        with forbidden:
            initial = observe("first plan", plan, computed=1, recorded=1, reused=0)
            assert list(initial) == ["2"], initial
            assert observe("same plan", plan, computed=0, reused=1) == initial
            refusal = observe("build reuses plan refusal", stage, computed=0, reused=1)
            assert refusal.startswith(bridge.UPDATE_MIXED), refusal
            put(engine / "tools/__pycache__/module.pyc", b"ignored")
            observe("bytecode ignored", plan, computed=0, reused=1)
            for changed in (delta_path, keep / pd.STAGED_HASHES_NAME, keep / bridge.RESTORE_REFUSED_NAME,
                            keep / bridge.REDOWNLOAD_NAME, engine / "tools/engine.py"):
                if changed == delta_path:
                    pd.write(pd.make(pristine, staged, info={"probe": True}), delta_path)
                else:
                    old = changed.read_bytes() if changed.exists() else b'{"packages": []}'
                    put(changed, old + b"\n")
                observe(changed.name, plan, computed=1, invalidated=1, reused=0, recorded=1)
            altered = json.loads(json.dumps(manifest))
            altered["files"]["packages/1/1.db"]["bytes"] += 1
            observe("manifest changed", lambda: plan(snapshot=altered), computed=1, invalidated=1)
            observe("manifest returned", plan, computed=1, invalidated=1)
            observe("engine unspecified", lambda: plan(selected_engine=None), computed=1, unproven=1)
            linked = engine / "linked"
            linked.symlink_to(engine / "tools", target_is_directory=True)
            observe("engine has a link", plan, computed=1, unproven=1, reused=0)
            if os.name == "nt":
                linked.rmdir()
            else:
                linked.unlink()
            for number in range(4):
                other = path / f"other-{number}"
                shutil.copytree(packages, other / "snapshot/packages")
                observe(f"other snapshot {number}", lambda: plan(folder=other), computed=1, recorded=1)
            observe("first snapshot evicted", plan, computed=1, reused=0)
            bridge._forget_mixed_decisions()
            observe("worker restarted", plan, computed=1, reused=0)
            (packages / "2/2.db").unlink()
            (packages / "2").rmdir()
            del manifest["files"]["packages/2/2.db"]
            assert observe("accepted plan", plan, computed=1, invalidated=1, recorded=1) == {}
            assert observe("reused accepted plan", plan, computed=0, reused=1) == {}
            restored = observe("build recreates successful restore", stage, computed=1, reused=0, recorded=1)
            assert restored["replaced"] == ["2/2.db"], restored
    return results


def reject_python(*args, **kwargs):
    raise AssertionError("Native mixed decisions called the Python implementation")


def main(extension: Path) -> None:
    native = load_extension(extension)
    with TemporaryDirectory(prefix="hmix-") as directory, patch.object(
        codec_backend, "native_module", return_value=native,
    ):
        expected = exercise(Path(directory), "python")
        actual = exercise(Path(directory), "native")
        for want, have in zip(expected, actual, strict=True):
            assert want == have, (want, have)
        print(f"{len(expected)}/{len(expected)} Android mixed-cache cases matched Python")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("extension", type=Path)
    main(parser.parse_args().extension)
