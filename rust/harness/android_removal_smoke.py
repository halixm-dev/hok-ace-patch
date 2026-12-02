"""Compare Android removal staging with Python on private offline snapshots."""

from __future__ import annotations

import argparse
from contextlib import nullcontext
from dataclasses import replace
from importlib.machinery import ExtensionFileLoader
from importlib.util import module_from_spec, spec_from_loader
import json
import os
from pathlib import Path
import shutil
import struct
import sys
import tempfile
from unittest.mock import patch

from snapshot_tap import INFO, build_tar

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "android/app/src/main/python"), str(ROOT / "tools")]
sys.path.append(str(ROOT / "resources/runtime"))

import android_bridge as bridge  # noqa: E402
import codec_backend  # noqa: E402
import pristine_delta as pd  # noqa: E402
from mobile_snapshot import verify_snapshot  # noqa: E402


def put(path: Path, data: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)


def files_at(root: Path) -> dict:
    return {path.relative_to(root).as_posix(): pd.sha256_file(path)
            for path in root.rglob("*") if path.is_file()}

def watchdog(package: str) -> bytes:
    name = package.encode()
    body = bytearray(68)
    struct.pack_into("<II", body, 0, 8, 60 + len(name))
    struct.pack_into("<Q", body, 16, 0x1234)
    struct.pack_into("<I", body, 64, len(name))
    body.extend(name)
    return struct.pack("<IIIQ", 0, 0xFFFFFFFF, len(body), 0) + body


def run(directory: Path, name: str, backend: str, source: dict[str, bytes | Path],
        delta: pd.Delta | bytes | None, known: set[str], marker: list[str] | None,
        existing: str | None, *, mixed_backend: str | None = None) -> tuple:
    mixed_backend = mixed_backend or backend
    label = backend if mixed_backend == backend else "fallback"
    work = directory / label / name
    engine = work / "engine"
    put(engine / "engine.bin", b"offline producer fixture")
    session, keep = work / "session-测试", work / "keep"
    snapshot = session / "snapshot"
    entries = []
    for filename, data in source.items():
        entries.append((f"packages/{filename}", data.read_bytes() if isinstance(data, Path) else data))
    for package in sorted({name.split("/")[0] for name in source}):
        entries.append((f"packages/{package}/{package}.info", INFO))
    if name in {"watchdog-translated", "watchdog-unrelated"}:
        entries.append(("Watchdog/BrokenList.db", watchdog("1" if name == "watchdog-translated" else "10")))
    archive = work / "input.tar"
    put(archive, build_tar(entries))
    with patch.dict(os.environ, {"HOK_SNAPSHOT": "python"}):
        bridge.unpack_snapshot(str(engine), str(archive), str(snapshot), archive.stat().st_size * 2)
    keep.mkdir()
    if delta is not None:
        put(keep / pd.DELTA_NAME, delta if isinstance(delta, bytes) else pd.encode(delta))
    pd.record_staged_hashes(keep / pd.STAGED_HASHES_NAME, known)
    if marker is not None:
        put(keep / bridge.REDOWNLOAD_NAME, json.dumps({"packages": marker}).encode())
    if name == "mixed-text-refused":
        put(keep / bridge.RESTORE_REFUSED_NAME, b'{"packages":["10"]}')
    if existing:
        put(session / existing, b"existing")
    inputs = (verify_snapshot(snapshot), files_at(keep))
    bridge._forget_mixed_decisions()
    forbidden_guard = patch.object(
        bridge, "_refuse_stuck_update",
        side_effect=AssertionError("Rust removal called the Python update guard"),
    ) if backend == "native" else nullcontext()
    forbidden_restore = patch.object(
        bridge, "_restore_package",
        side_effect=AssertionError("Rust mixed-package decision called the Python asset restore"),
    ) if mixed_backend == "native" else nullcontext()
    forbidden_selection = patch.object(
        pd, "accept_replaced",
        side_effect=AssertionError("Rust mixed-package decision called the Python package selector"),
    ) if mixed_backend == "native" else nullcontext()
    forbidden_mixed = patch.object(
        bridge, "_finish_mixed_restore",
        side_effect=AssertionError("Rust removal called Python mixed restore"),
    ) if mixed_backend == "native" else nullcontext()
    with forbidden_guard, forbidden_restore, forbidden_selection, forbidden_mixed, patch.dict(
        os.environ, {"HOK_REMOVAL": backend, "HOK_MIXED": mixed_backend, "HOK_SNAPSHOT": "python"}
    ), patch.object(
        bridge.time, "strftime", return_value="2026-11-28T12:00:00",
    ):
        if name.startswith("mixed-"):
            manifest = inputs[0]
            refused = bridge._mixed_packages(session, keep, manifest, engine)
            assert bridge._mixed_packages(session, keep, manifest, engine) == refused
            assert not (session / bridge.RESTORE_TRIAL).exists()
            assert bool(refused) == (name in {"mixed-refused", "mixed-text-refused"}), refused
            bridge._forget_mixed_decisions()
        try:
            if name == "removal-checkpoint":
                apk = work / "pinned.apk"
                put(apk, b"verified APK fixture")
                with patch.dict(os.environ, {"HOK_BUILD_CHECKPOINT": backend}), patch.object(
                    bridge.time, "monotonic", return_value=1.0,
                ):
                    checkpoint = json.loads(bridge.build_checkpoint(
                        str(engine), str(session), "91e93575-6767-45f6-8144-80bfa64ece0f",
                        str(apk), pd.sha256_file(apk), "en", str(keep), remove=True))
                assert checkpoint["receipt"] is None and not checkpoint["reusable"]
                result = checkpoint["summary"]
                result_root = Path(checkpoint["result_root"])
                plan = json.loads(bridge.finalization_plan(str(engine), str(result_root), remove=True))
                assert plan["remove"] and plan["files"] == 0 and plan["staged_hashes"] == []
            else:
                result = json.loads(bridge.build_removal(str(engine), str(session), str(keep)))
        except (bridge.PatchError, pd.DeltaError) as error:
            result = (type(error).__name__, str(error), type(error.__cause__).__name__)
    assert (verify_snapshot(snapshot), files_at(keep)) == inputs, (backend, name)
    if name == "removal-checkpoint":
        return result, files_at(result_root), plan
    products = files_at(session)
    if "build-owner.json" in products and existing != "build-owner.json":
        owner = (session / "build-owner.json").read_bytes()
        expected = {"schema": 1, "session": str(session.resolve()), "kind": "bridge-build"}
        assert owner == json.dumps(expected).encode(), (backend, name, owner)
        del products["build-owner.json"]
        products["owns_build"] = True
    return result, products, (session / bridge.PRISTINE_COPY).exists()


def main(extension: Path, real_pristine: Path | None) -> None:
    loader = ExtensionFileLoader("hok_codecs", str(extension.resolve()))
    spec = spec_from_loader(loader.name, loader)
    native = module_from_spec(spec)
    loader.exec_module(native)
    assert hasattr(native, "mobile_stage_removal"), "Build the debug extension with the removal export"
    assert hasattr(native, "mobile_decide_mixed"), "Build the debug extension with the mixed export"

    with tempfile.TemporaryDirectory() as temporary, patch.object(bridge, "_prepare"), patch.object(
        codec_backend, "native_module", return_value=native,
    ):
        directory = Path(temporary)
        pristine, staged = directory / "pristine", directory / "staged"
        original = {"1/1.db": b"one original", "2/2.db": b"two original"}
        translated = {"1/1.db": b"one translated", "2/2.db": b"two translated"}
        for filename in original:
            put(pristine / filename, original[filename])
            put(staged / filename, translated[filename])
        delta = pd.make(pristine, staged)
        invalid_rebuild = replace(delta, files=(replace(delta.files[0], ranges=((0, b"Z"),)), *delta.files[1:]))
        known = delta.staged_hashes
        created = "1/1_0.db"
        put(staged / created, b"new file")
        delta_created = pd.make(pristine, staged)
        foreign = {"3/3.db": b"extra translated"}
        put(directory / "foreign.db", next(iter(foreign.values())))
        unknown_hash = pd.sha256_file(directory / "foreign.db")
        partial = {**translated, "2/2.db": original["2/2.db"]}
        mixed = {**translated, "2/2.db": b"changed by update"}
        cases = [
            ("removal", translated, delta, known, None, None, "removed"),
            ("removal-checkpoint", translated, delta, known, None, None, "removed"),
            ("already-pristine-part", partial, delta, known, None, None, "removed"),
            ("redownload-complete", translated, delta, known, ["2"], None, "removed"),
            ("redownload-waiting", translated, delta, known, ["10"], None, bridge.UPDATE_WAITING),
            ("watchdog-translated", translated, delta, known, None, None, bridge.UPDATE_STUCK),
            ("watchdog-unrelated", translated, delta, known, None, None, "removed"),
            ("missing-delta", original, None, set(), None, None, "no record of a translation"),
            ("known-without-delta", translated, None, known, None, None, "already translated"),
            ("damaged-delta", translated, b"broken", known, None, None, "record of the untranslated"),
            ("damaged-rebuild", translated, invalid_rebuild, known, None, None, "pristine SHA-256"),
            ("stale-delta", {**original, "1/1.db": b"replacement"}, delta, known, None, None,
             "no record of a translation"),
            ("already-pristine", original, delta, known, None, None, "already untranslated"),
            ("uncovered", {**translated, **foreign}, delta, known | {unknown_hash}, None, None,
             "patcher has no record of"),
            ("created", {**translated, created: b"new file"}, delta_created, delta_created.staged_hashes,
             None, None, "file the patch created"),
            ("mixed-refused", mixed, delta, known, None, None, bridge.UPDATE_MIXED),
            ("mixed-removed-package", {"1/1.db": translated["1/1.db"]}, delta, known, None, None, "removed"),
            ("unfinished", {**translated, "5/5_0.db": b"shard"}, delta, known, None, None,
             bridge.DOWNLOAD_UNFINISHED),
            ("incomplete-attempt", translated, delta, known, None, "build-owner.json", "explicit reset"),
            ("unowned-product", translated, delta, known, None, "work/foreign", "without this attempt"),
            ("occupied-output", translated, delta, known, None, "out/foreign", "fresh session"),
        ]
        if real_pristine is not None:
            from delta_tap import build_synthetic
            from qts_relocate import install_btree_slot_map

            install_btree_slot_map()
            layers = build_synthetic(directory / "real", real_pristine)
            for side, data in (("pristine", b"original"), ("staged", b"translated")):
                put(layers[side] / "1/1.db", data)
            asset_delta = pd.make(layers["pristine"], layers["staged"], fingerprint=True)
            asset_inputs = {"1/1.db": b"translated", **{
                f"10/{file.name}": file for file in (layers["layer"] / "10").glob("10*.db")
            }}
            cases.append(("mixed-asset-restore", asset_inputs, asset_delta, asset_delta.staged_hashes,
                          None, None, "asset-restored"))
            cases.append(("mixed-text-refused", asset_inputs, asset_delta, asset_delta.staged_hashes,
                          None, None, "a build over it read translated text"))

        for name, source, saved, hashes, marker, existing, expect in cases:
            outcomes = [run(directory, name, backend, source, saved, hashes, marker, existing)
                        for backend in ("python", "native")]
            assert outcomes[0] == outcomes[1], (name, outcomes)
            summary = outcomes[0][0]
            if expect in ("removed", "asset-restored"):
                assert summary["pristine"]["mode"] == "removed", (name, summary)
                if expect == "asset-restored":
                    assert summary["pristine"]["assets_restored"] == ["10"], summary
                    fallback = run(directory, name, "native", source, saved, hashes,
                                   marker, existing, mixed_backend="python")
                    assert fallback == outcomes[0], (name, fallback, outcomes[0])
            else:
                assert expect in summary[1], (name, summary)
            if name == "stale-delta":
                assert not outcomes[0][2], outcomes[0]
            if name == "redownload-complete":
                assert summary["redownload_done"], summary
        print(f"{len(cases)}/{len(cases)} Android removal cases matched Python")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("extension", type=Path)
    parser.add_argument("--real-pristine", type=Path, help="read-only pristine builtin layer with package 10")
    args = parser.parse_args()
    main(args.extension, args.real_pristine)
