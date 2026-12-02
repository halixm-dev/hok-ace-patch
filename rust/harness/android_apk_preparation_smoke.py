"""Compare the Android bridge's Python and Rust APK preparation paths."""

from __future__ import annotations

import argparse
from contextlib import ExitStack
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
from tempfile import TemporaryDirectory
from unittest.mock import patch
from zipfile import ZIP_DEFLATED, ZIP_STORED, ZipFile

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import padding

from android_scratch_smoke import ROOT, bridge, codec_backend, load_extension
from apk_tap import KEY, apk_tools, listing, sha, write_zip
import axml_label
import axml_set_debuggable as axml

MANIFEST = "AndroidManifest.xml"
LABEL = "Honor of Kings: ACE"


class SignerFailed(Exception):
    pass


class Signer:
    def __init__(self, fail_at: str | None = None):
        self.key = serialization.load_der_private_key((KEY / "key.pk8").read_bytes(), password=None)
        self.cert = (KEY / "cert.der").read_bytes()
        self.calls: list[str] = []
        self.fail_at = fail_at

    def record(self, action: str) -> None:
        self.calls.append(action)
        if self.fail_at == f"{action}-{self.calls.count(action)}":
            raise SignerFailed(f"Java signer failure at {self.fail_at}")

    def getCertificateDer(self) -> bytearray:
        self.record("certificate")
        return bytearray(self.cert)

    def getPublicKeyDer(self) -> bytearray:
        self.record("public_key")
        return bytearray(self.key.public_key().public_bytes(
            serialization.Encoding.DER, serialization.PublicFormat.SubjectPublicKeyInfo))

    def sign(self, data: bytes) -> bytearray:
        self.record("sign")
        return bytearray(self.key.sign(data, padding.PKCS1v15(), hashes.SHA256()))


def capture(
    root: Path, fixture: Path, case: str, backend: str, apksigner: Path | None,
) -> tuple:
    destination = root / backend / case
    target = destination / "signed.apk" if case.startswith("sign-only") else destination
    expected_error: type[Exception] | None = None
    if case in {"occupied", "sign-only-occupied"}:
        destination.mkdir(parents=True)
        (target if target != destination else destination / "keep").write_bytes(b"keep")
        expected_error = bridge.PatchError
    if case in {"access-input", "sign-only-missing-source"}:
        expected_error = bridge.PatchError
    if case == "no-manifest":
        expected_error = KeyError
    failures = {
        "certificate-fails": "certificate-1",
        "public-key-fails": "public_key-1",
        "normal-sign-fails": "sign-1",
        "access-sign-fails": "sign-2",
        "sign-only-fails-with-partial": "sign-1",
    }
    if case in failures:
        expected_error = SignerFailed
    if case == "sign-only-fails-with-partial":
        destination.mkdir(parents=True)
        target.with_suffix(".apk.partial").write_bytes(b"old interrupted output")
    signer = Signer(failures.get(case))
    original = sha(fixture) if fixture.exists() else None
    function = bridge.sign_with_java if target != destination else bridge.prepare_game_apks
    with ExitStack() as stack:
        stack.enter_context(patch.dict(os.environ, {"HOK_APK_PREPARATION": backend}))
        stack.enter_context(patch.object(bridge, "_prepare"))
        if os.name == "nt":
            stack.enter_context(patch.object(bridge, "_sync_apk_directory"))
        if backend == "native":
            for module, names in (
                (apk_tools, ("rewrite_apk", "sign_v2", "signed_with")),
                (axml, ("is_debuggable", "patch")),
                (axml_label, ("set_label",)),
            ):
                for name in names:
                    stack.enter_context(patch.object(module, name, side_effect=AssertionError(name)))
        try:
            result = json.loads(function(str(ROOT / "resources"), str(fixture), str(target), signer))
        except Exception as error:
            assert type(error) is expected_error, (case, backend, error)
            result = (type(error).__name__, str(error))
    assert (sha(fixture) if fixture.exists() else None) == original
    files = sorted(file.name for file in destination.iterdir()) if destination.exists() else None
    if expected_error:
        assert isinstance(result, tuple), (case, backend, result)
        if case in {"occupied", "sign-only-occupied"}:
            assert files == (["signed.apk"] if case.startswith("sign-only") else ["keep"])
            assert (destination / files[0]).read_bytes() == b"keep"
        else:
            assert files == ([] if case == "sign-only-fails-with-partial" else None), (case, files)
        return result, files, signer.calls

    if case == "sign-only":
        assert files == ["signed.apk"]
        assert result == {"bytes": target.stat().st_size, "sha256": sha(target)}
        assert apk_tools.signed_with(target, signer.cert)
        return result, files, signer.calls

    assert files == ["access.apk", "normal.apk"]
    record = {"label_warning": result["label_warning"]}
    assert bool(record["label_warning"]) == (case == "label-warning")
    with ZipFile(fixture) as source:
        original_manifest = source.read(MANIFEST)
    expected_normal = original_manifest if case == "label-warning" else axml_label.set_label(
        original_manifest, LABEL)
    for role, manifest in (("normal", expected_normal), ("access", axml.patch(expected_normal, True))):
        apk = destination / f"{role}.apk"
        assert result[role] == {"bytes": apk.stat().st_size, "sha256": sha(apk)}
        assert apk_tools.signed_with(apk, signer.cert)
        if apksigner:
            subprocess.run([str(apksigner), "verify", "--min-sdk-version", "24", str(apk)],
                           check=True, capture_output=True)
        with ZipFile(apk) as archive:
            assert archive.read(MANIFEST) == manifest
            assert axml.is_debuggable(manifest) == (role == "access")
        record[role] = listing(apk)
        if case != "stable-normal" or role != "normal":
            assert record[role]["aligned"], (role, apk)
    if case == "stable-normal":
        assert sha(destination / "normal.apk") == original
        assert signer.calls == ["certificate", "public_key", "sign"]
    return record, files, signer.calls


def main(extension: Path, source_apk: Path, apksigner: Path | None, device_fixture: Path | None) -> None:
    native = load_extension(extension)
    with TemporaryDirectory(prefix="hokace-apk-prep-") as temporary, patch.object(
        codec_backend, "native_module", return_value=native,
    ), patch.dict(os.environ, {"HOK_APK": "python"}):
        root = Path(temporary)
        with ZipFile(source_apk) as source:
            manifest = axml.patch(source.read(MANIFEST), False)
        renamed = axml_label.set_label(manifest, "Fixture before rename")
        normal = axml_label.set_label(manifest, LABEL)
        warning = normal.replace(struct.pack("<I", 0x01010001), struct.pack("<I", 0x0101FFFE), 1)
        assets = [("assets/a", b"unaltered stored contents", ZIP_STORED),
                  ("assets/b", b"unaltered deflate contents" * 40, ZIP_DEFLATED)]

        def fixture(name: str, xml: bytes) -> Path:
            return write_zip(root / f"{name}.apk", [(MANIFEST, xml, ZIP_STORED), *assets])

        source = fixture("rewrite", renamed)
        stable_input = fixture("stable-input", normal)
        stable = root / "stable.apk"
        apk_tools.sign_v2(stable_input, stable, (KEY / "key.pk8").read_bytes(),
                          (KEY / "cert.der").read_bytes())
        cases = {
            "rewrite": source,
            "stable-normal": stable,
            "label-warning": fixture("warning", warning),
            "occupied": source,
            "access-input": fixture("access", axml.patch(normal, True)),
            "no-manifest": write_zip(root / "no-manifest.apk", assets),
            "certificate-fails": source,
            "public-key-fails": source,
            "normal-sign-fails": source,
            "access-sign-fails": source,
            "sign-only": source,
            "sign-only-occupied": source,
            "sign-only-missing-source": root / "missing.apk",
            "sign-only-fails-with-partial": source,
        }
        for case, apk in cases.items():
            reference = capture(root, apk, case, "python", apksigner)
            actual = capture(root, apk, case, "native", apksigner)
            assert actual == reference, (case, reference, actual)
            print(f"{case} matched")
        print(f"{len(cases)} Android APK preparation cases matched")
        if device_fixture is not None:
            device_fixture.mkdir()
            shutil.copyfile(source, device_fixture / "source.apk")
            for role in ("normal", "access"):
                shutil.copyfile(root / "python" / "rewrite" / f"{role}.apk", device_fixture / f"{role}.apk")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("extension", type=Path)
    parser.add_argument("--apk", required=True, type=Path)
    parser.add_argument("--apksigner", type=Path)
    parser.add_argument("--device-fixture", type=Path, help="Export a private fixture for SigningProbeTest")
    args = parser.parse_args()
    main(args.extension, args.apk, args.apksigner, args.device_fixture)
