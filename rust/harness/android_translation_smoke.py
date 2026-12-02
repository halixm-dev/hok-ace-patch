"""Replay Android translation staging against Python on owned private sessions."""

from __future__ import annotations

import argparse
from contextlib import nullcontext
import json
import os
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory
from unittest.mock import Mock, patch
from zipfile import ZipFile, ZipInfo

from android_scratch_smoke import bridge, codec_backend, fixture, load_extension
from runtime_tap import _index

import pristine_delta as pd


def write(path: Path, data: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)


def contents(root: Path) -> dict[str, str]:
    return {path.relative_to(root).as_posix(): pd.sha256_file(path)
            for path in root.rglob("*") if path.is_file() and path.name != "metrics.json"}


def setup(session: Path, source: Path) -> dict:
    snapshot = session / "snapshot"
    shutil.copytree(source, snapshot / "packages")
    return {"files": {name: {"sha256": digest, "bytes": (snapshot / name).stat().st_size}
                      for name, digest in contents(snapshot).items()}}


def stage(root: Path, session: Path, apk: Path, keep: Path | None, manifest: dict, language: str) -> dict:
    text = bridge._stage_translation(root, session, apk, pd.sha256_file(apk), language, keep, manifest)
    summary = json.loads(text)
    assert text == json.dumps(summary)
    return summary


def output(session: Path) -> dict:
    keepers = ("out", "build-owner.json", "control.json", "build.log", "staged-hashes.json",
               bridge.SESSION_DELTA)
    return {name: contents(session / name) if (session / name).is_dir() else pd.sha256_file(session / name)
            for name in keepers if (session / name).exists()}


def capture(root: Path, pristine: Path, backend: str) -> tuple:
    attempts = root / "attempts"
    if attempts.exists():
        shutil.rmtree(attempts)
    apk = root / "normal.apk"
    keep = attempts / "keep"
    keep.mkdir(parents=True)
    first, switched, mixed, replaced, stale = (
        attempts / name for name in ("first", "switch", "mixed", "replaced", "stale"))
    open_call = Mock(side_effect=AssertionError("Rust translation called Python ownership"))
    guard_call = Mock(side_effect=AssertionError("Rust translation called Python update guard"))
    restore_call = Mock(side_effect=AssertionError("Rust translation called Python pristine rebuild"))
    overlay_call = Mock(side_effect=AssertionError("Rust translation called Python overlay"))
    finish_call = Mock(side_effect=AssertionError("Rust translation called Python finalization"))
    mixed_call = Mock(side_effect=AssertionError("Rust translation called Python mixed restore"))
    forbidden = patch.multiple(bridge, _own_legacy_build=open_call, _refuse_stuck_update=guard_call,
                               _restore_pristine=restore_call, _prepare_translation=overlay_call,
                               _finish_translation=finish_call,
                               _finish_mixed_restore=mixed_call) if backend == "native" else nullcontext()
    with forbidden, patch.dict(os.environ, {"HOK_SCRATCH": backend, "HOK_MIXED": backend,
                                         "HOK_PIPELINE": "python"}), patch.object(
        bridge, "_prepare",
    ), patch.object(bridge, "REQUIRED_CODECS", ()), patch.object(
        bridge.time, "strftime", return_value="2026-11-30T12:00:00",
    ):
        manifest = setup(first, pristine)
        summary_en = stage(root, first, apk, keep, manifest, "en")
        assert summary_en["pristine"]["mode"] == "first"
        assert contents(first / "snapshot") == {name: record["sha256"] for name, record in manifest["files"].items()}
        first_output = output(first)
        previous = attempts / "previous"
        for package in (first / "out").iterdir():
            if package.is_dir():
                shutil.copytree(package, previous / package.name)
        write(previous / "2/2.db", (pristine / "2/2.db").read_bytes() + b"former translated bytes")
        prior_delta = pd.make(pristine, previous, fingerprint=True)
        pd.write(prior_delta, keep / pd.DELTA_NAME)
        pd.record_staged_hashes(keep / pd.STAGED_HASHES_NAME, prior_delta.staged_hashes)
        write(keep / bridge.REDOWNLOAD_NAME, b'{"packages":["1"]}')
        kept = contents(keep)
        manifest = setup(switched, previous)
        assert not summary_en["pristine"]["restored"]
        summary_id = stage(root, switched, apk, keep, manifest, "id")
        assert summary_id["pristine"]["mode"] == "rebuilt", summary_id
        assert summary_id["pristine"]["restored"] == ["2/2.db"], summary_id
        assert summary_id["redownload_done"], summary_id
        assert (switched / "out/2/2.db").read_bytes() == (pristine / "2/2.db").read_bytes()
        assert contents(switched / "snapshot") == {name: record["sha256"] for name, record in manifest["files"].items()}
        assert contents(keep) == kept
        try:
            stage(root, switched, apk, keep, manifest, "id")
        except bridge.PatchError as error:
            assert str(error) == "Snapshot build requires a fresh session layout"
        else:
            raise AssertionError("Translation accepted an occupied session")
        write(previous / "2/2.db", (pristine / "2/2.db").read_bytes() + b"unrecognized update")
        pd.write(pd.make(pristine, attempts / "switch/snapshot/packages"), keep / pd.DELTA_NAME)
        manifest = setup(mixed, previous)
        with patch.object(bridge, "_build_scratch", side_effect=AssertionError("Mixed refusal reached staging")):
            try:
                stage(root, mixed, apk, keep, manifest, "id")
            except bridge.PatchError as error:
                assert str(error).startswith(bridge.UPDATE_MIXED), error
                refusal = str(error)
            else:
                raise AssertionError("Translation accepted an unprovable mixed package")
        manifest = setup(replaced, previous)
        (replaced / "snapshot/packages/2/2.db").unlink()
        (replaced / "snapshot/packages/2").rmdir()
        del manifest["files"]["packages/2/2.db"]
        accepted = stage(root, replaced, apk, keep, manifest, "id")
        assert accepted["pristine"]["replaced"] == ["2/2.db"], accepted
        manifest = setup(stale, pristine)
        refreshed = stale / "snapshot/packages/2/2.db"
        write(refreshed, refreshed.read_bytes() + b"unrelated new update")
        manifest["files"]["packages/2/2.db"] = {"sha256": pd.sha256_file(refreshed),
                                                   "bytes": refreshed.stat().st_size}
        stale_summary = stage(root, stale, apk, keep, manifest, "id")
        assert stale_summary["pristine"]["mode"] == "first", stale_summary
        assert stale_summary["pristine"]["stale"] == 1, stale_summary
        assert not (stale / "pristine").exists()
        return (json.dumps(summary_en), first_output, json.dumps(summary_id), output(switched), refusal,
                (json.dumps(accepted), output(replaced)), (json.dumps(stale_summary), output(stale)))


def refused(root: Path, pristine: Path, backend: str, native) -> list:
    results = []
    for case in ("first", "replaced", "asset-restore"):
        session = root / f"refusal-{case}"
        if session.exists():
            shutil.rmtree(session)
        manifest = setup(session, pristine)
        keep = session / "keep"
        write(keep / bridge.RESTORE_REFUSED_NAME, b'{"packages": ["20"]}')
        restored = {"mode": "first" if case == "first" else "rebuilt",
                    "rebuilt": [], "pristine": [], "sha256": {}}
        if case != "first":
            restored["replaced"] = ["1/1.db"]
        if case == "asset-restore":
            restored["assets_restored"] = {"2": []}
        native_restore = patch.object(native, "mobile_restore_translation", return_value=(
            json.dumps(restored), None)) if backend == "native" else nullcontext()
        with native_restore, patch.dict(os.environ, {"HOK_SCRATCH": backend}), patch.object(
            bridge, "_restore_pristine", return_value=restored,
        ), patch.object(bridge, "_build_scratch", return_value="{}"):
            try:
                stage(root, session, root / "normal.apk", keep, manifest, "en")
            except bridge.PatchError as error:
                results.append((str(error), (keep / bridge.RESTORE_REFUSED_NAME).read_bytes()))
            else:
                raise AssertionError(f"Translation accepted bad text in {case}")
        assert not (session / bridge.SESSION_DELTA).exists()
    assert results[-1][1] == b'{"packages": ["1", "2", "20"]}'
    return results


def update_guards(root: Path, pristine: Path, backend: str) -> list:
    results = []
    for case in ("unfinished", "waiting", "damaged", "no-record"):
        session = root / f"guard-{case}"
        if session.exists():
            shutil.rmtree(session)
        manifest = setup(session, pristine)
        keep = session / "keep"
        keep.mkdir()
        if case == "unfinished":
            (session / "snapshot/packages/99").mkdir()
        elif case == "waiting":
            write(keep / bridge.REDOWNLOAD_NAME, b'{"packages": ["99"]}')
        elif case == "damaged":
            write(keep / pd.DELTA_NAME, b"invalid delta")
        else:
            pd.record_staged_hashes(keep / pd.STAGED_HASHES_NAME, [pd.sha256_file(pristine / "2/2.db")])
        with patch.dict(os.environ, {"HOK_SCRATCH": backend}), patch.object(
            bridge, "_build_scratch", side_effect=AssertionError(f"{case} reached the build"),
        ):
            try:
                stage(root, session, root / "normal.apk", keep, manifest, "en")
            except bridge.PatchError as error:
                cause = error.__cause__
                results.append((str(error), (type(cause).__name__, str(cause)) if cause else None))
            else:
                raise AssertionError(f"Translation accepted {case}")
        assert not (session / "game").exists()
    return results


def asset_restore(root: Path, real_pristine: Path) -> None:
    from delta_tap import build_synthetic
    from qts_relocate import install_btree_slot_map

    install_btree_slot_map()
    layers = build_synthetic(root / "asset-layers", real_pristine)
    write(layers["pristine"] / "1/1.db", b"pristine index")
    for side in ("staged", "layer"):
        write(layers[side] / "1/1.db", b"translated index")
    delta = pd.make(layers["pristine"], layers["staged"], fingerprint=True)
    keep = root / "asset-keep"
    keep.mkdir()
    pd.write(delta, keep / pd.DELTA_NAME)
    pd.record_staged_hashes(keep / pd.STAGED_HASHES_NAME, delta.staged_hashes)
    saved = contents(keep)

    def scratch(_root, session, _language, **_):
        (session / "out").mkdir()
        write(session / "staged-hashes.json", b"{}")
        return json.dumps({"counts": {"tables": 1}, "packages": [
            {"mode": "full", "stage_report": {"replacement_count": 1}}]})

    results = []
    session = root / "asset-run"
    for scratch_backend, mixed_backend in (("python", "python"), ("native", "native"), ("native", "python")):
        if session.exists():
            shutil.rmtree(session)
        bridge._forget_mixed_decisions()
        manifest = setup(session, layers["layer"])
        forbidden = patch.object(
            bridge, "_finish_mixed_restore",
            side_effect=AssertionError("Rust asset restore called Python mixed restore"),
        ) if mixed_backend == "native" else nullcontext()
        with forbidden, patch.dict(os.environ, {"HOK_SCRATCH": scratch_backend, "HOK_MIXED": mixed_backend}), patch.object(
            bridge, "_build_scratch", side_effect=scratch,
        ), patch.object(bridge.time, "strftime", return_value="2026-11-30T12:00:00"):
            summary = stage(root, session, root / "normal.apk", keep, manifest, "id")
        assert summary["pristine"]["assets_restored"] == ["10"], summary
        assert "10/10_0.db" in summary["pristine"]["restored"], summary
        assert contents(keep) == saved
        assert contents(session / "snapshot") == {name: item["sha256"] for name, item in manifest["files"].items()}
        results.append((json.dumps(summary), output(session)))
    assert results[0] == results[1] == results[2], results


def main(extension: Path, real_pristine: Path | None) -> None:
    native = load_extension(extension)
    with TemporaryDirectory(prefix="hokace-translation-") as temp, patch.object(
        codec_backend, "native_module", return_value=native,
    ):
        root = Path(temp)
        pristine = fixture(root)
        write(pristine / "2/2.db", _index([]))
        with ZipFile(root / "normal.apk", "w") as archive:
            archive.writestr(ZipInfo("marker"), "private offline APK fixture")
        expected = capture(root, pristine, "python")
        actual = capture(root, pristine, "native")
        for name, want, have in zip(("English summary", "English output", "switch summary", "switch output",
                                    "mixed refusal", "accepted replacement", "stale delta"),
                                    expected, actual, strict=True):
            assert want == have, (name, want, have)
        assert refused(root, pristine, "python", native) == refused(root, pristine, "native", native)
        assert update_guards(root, pristine, "python") == update_guards(root, pristine, "native")
        if real_pristine is not None:
            asset_restore(root, real_pristine)
        count = 13 + (real_pristine is not None)
        print(f"{count}/{count} Android translation cases matched Python")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("extension", type=Path)
    parser.add_argument("--real-pristine", type=Path, help="read-only pristine builtin layer with package 10")
    args = parser.parse_args()
    main(args.extension, args.real_pristine)
