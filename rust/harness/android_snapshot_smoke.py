"""Compare snapshot and summary operations through the Android bridge."""

from __future__ import annotations

from importlib.machinery import ExtensionFileLoader
from importlib.util import module_from_spec, spec_from_loader
import json
import os
from pathlib import Path
import sys
import tempfile
from threading import Thread
from unittest.mock import patch

from snapshot_tap import INFO, build_tar


def main(extension: Path) -> None:
    root = Path(__file__).resolve().parents[2]
    sys.path.insert(0, str(root / "android/app/src/main/python"))
    import android_bridge
    import codec_backend

    loader = ExtensionFileLoader("hok_codecs", str(extension.resolve()))
    spec = spec_from_loader(loader.name, loader)
    native = module_from_spec(spec)
    loader.exec_module(native)
    with tempfile.TemporaryDirectory() as temporary, patch.object(android_bridge, "_prepare"), patch.object(
        codec_backend, "native_module", return_value=native
    ):
        directory = Path(temporary)
        archive = directory / "input.tar"
        archive.write_bytes(build_tar([("packages/1/1.info", INFO), ("packages/1/1.db", b"contents")]))
        manifests = []
        failures = []
        streamed = []
        budget_errors = []
        for backend in ("python", "native"):
            with patch.dict("os.environ", {"HOK_SNAPSHOT": backend}):
                destination = directory / backend
                manifest = json.loads(android_bridge.unpack_snapshot(str(root), str(archive), str(destination), 65536))
                assert json.loads(android_bridge.verify_retained_snapshot(str(root), str(destination))) == manifest
                manifests.append(manifest)
                (destination / "packages/1/1.db").write_bytes(b"tampered")
                try:
                    android_bridge.verify_retained_snapshot(str(root), str(destination))
                except ValueError as error:
                    failures.append(str(error))
                else:
                    raise AssertionError(f"{backend} accepted modified bytes")
                reader, writer = os.pipe()

                def send() -> None:
                    with os.fdopen(writer, "wb") as pipe:
                        pipe.write(archive.read_bytes())

                sender = Thread(target=send)
                sender.start()
                try:
                    streamed.append(json.loads(android_bridge.unpack_snapshot_stream(
                        str(root), reader, str(directory / f"{backend}-pipe"), 65536,
                    )))
                finally:
                    sender.join()
                try:
                    os.fstat(reader)
                except OSError:
                    pass
                else:
                    raise AssertionError(f"{backend} left the descriptor open")
                oversized = directory / f"{backend}-oversized"
                descriptor = os.open(archive, os.O_RDONLY | getattr(os, "O_BINARY", 0))
                try:
                    android_bridge.unpack_snapshot_stream(str(root), descriptor, str(oversized), 4096)
                except ValueError as error:
                    budget_errors.append(str(error))
                else:
                    raise AssertionError(f"{backend} accepted a stream larger than the budget")
                assert not oversized.exists()
        assert manifests[0] == manifests[1]
        assert failures[0] == failures[1], failures
        assert streamed[0] == streamed[1], streamed
        assert budget_errors[0] == budget_errors[1], budget_errors
        packages = directory / "packages"
        for name in ("10", "2", "3", "builtin"):
            (packages / name).mkdir(parents=True)
        (packages / "3/3.db").touch()
        (packages / "1").touch()
        unfinished_errors = []
        for backend in ("python", "native"):
            with patch.dict("os.environ", {"HOK_SNAPSHOT": backend}):
                try:
                    android_bridge._refuse_unfinished_download(packages)
                except android_bridge.PatchError as error:
                    unfinished_errors.append(str(error))
                else:
                    raise AssertionError(f"{backend} accepted an unfinished download")
        assert unfinished_errors[0] == unfinished_errors[1]
        assert "package 2, 10." in unfinished_errors[0]
        for name in ("2", "10"):
            (packages / name / f"{name}.db").touch()
        with patch.dict("os.environ", {"HOK_SNAPSHOT": "native"}):
            android_bridge._refuse_unfinished_download(packages)
        summary = {
            "packages": [
                {"mode": "full", "stage_report": {"replacement_count": 4}},
                {"mode": "added-from-apk", "textures": 1, "stage_report": {"replacement_count": 3}},
                {"mode": "graphics", "stage_report": {"replacement_count": 2}},
            ],
            "text_skipped": [{"dropped_count": 1}],
            "graphics_skipped": [{"skipped_count": 2}],
            "append_skipped": [{"assets": 5, "textures": 2}],
        }
        counts = []
        for backend in ("python", "native"):
            with patch.dict("os.environ", {"HOK_SUMMARY": backend}):
                counts.append(json.loads(android_bridge.result_counts(str(root), json.dumps(summary))))
                try:
                    android_bridge.result_counts(str(root), '{"packages":[{}]}')
                except KeyError as error:
                    assert error.args == ("stage_report",)
                else:
                    raise AssertionError(f"{backend} accepted a missing stage report")
        assert counts[0] == counts[1] == {
            "text_tables": 6, "applied_textures": 3, "skipped_tables": 4, "skipped_textures": 4,
        }
        import pristine_delta

        keep = directory / "keep"
        keep.mkdir()
        pristine = directory / "pristine"
        staged = directory / "staged"
        for layer, content in ((pristine, b"original"), (staged, b"translated")):
            (layer / "1").mkdir(parents=True)
            (layer / "1/1.db").write_bytes(content)
        valid_delta = pristine_delta.make(pristine, staged)
        delta_errors = []
        for backend in ("python", "native"):
            with patch.dict("os.environ", {"HOK_STORAGE": backend}):
                delta = keep / pristine_delta.DELTA_NAME
                delta.unlink(missing_ok=True)
                assert android_bridge.removal_bytes(str(root), str(keep)) == 0
                pristine_delta.write(valid_delta, delta)
                assert android_bridge.removal_bytes(str(root), str(keep)) == len(b"original")
                delta.write_bytes(b"broken")
                try:
                    android_bridge.removal_bytes(str(root), str(keep))
                except android_bridge.PatchError as error:
                    delta_errors.append(str(error))
                else:
                    raise AssertionError(f"{backend} accepted a damaged pristine delta")
        assert delta_errors[0] == delta_errors[1], delta_errors
    print("Android snapshot file and pipe extraction, retained verification and descriptor ownership match Python")
    print("Android result counts and the missing-stage-report error match Python")
    print("Android pristine-copy estimates preserve missing and damaged delta behavior")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
