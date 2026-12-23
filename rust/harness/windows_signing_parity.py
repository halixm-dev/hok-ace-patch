"""Run the original Windows signing tests and compare their observations with Rust."""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/research"))
import check_windows_signing as reference


def fixtures(directory: Path) -> None:
    tools = reference.patcher_core.apk_tools
    bundle = reference.patcher_core.BUNDLE
    local = reference.signed_fixture(directory)
    official = reference.signed_fixture(directory, official=True)
    local.rename(directory / "local.apk")
    official.rename(directory / "official.apk")
    manifest = reference.patcher_core.apk_manifest(directory / "local.apk")
    named = reference.apk_preparation.set_label(manifest, reference.patcher_core.APP_NAME)
    # A valid manifest with no label resource ID lets Rust exercise the real rename refusal.
    label_id = struct.pack("<I", 0x01010001)
    assert manifest.count(label_id) == 1
    no_label = manifest.replace(label_id, struct.pack("<I", 0x01010000))
    key = (bundle / "key/key.pk8").read_bytes()
    cert = (bundle / "key/cert.der").read_bytes()
    unsigned = directory / "rewrite.unsigned"
    tools.rewrite_apk(directory / "local.apk", unsigned, {"AndroidManifest.xml": named})
    tools.sign_v2(unsigned, directory / "named.apk", key, cert)
    # Start from a different signer, then re-sign this manifest with a disposable second key.
    # The existing fixture generator's official key is ephemeral, so use a separate generated pair.
    from cryptography import x509
    from cryptography.hazmat.primitives import hashes, serialization
    from cryptography.hazmat.primitives.asymmetric import rsa
    from datetime import datetime, timezone

    private = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    name = x509.Name([x509.NameAttribute(x509.NameOID.COMMON_NAME, "Offline no-label fixture")])
    cert = (x509.CertificateBuilder().subject_name(name).issuer_name(name).public_key(private.public_key())
            .serial_number(1).not_valid_before(datetime(2025, 1, 1, tzinfo=timezone.utc))
            .not_valid_after(datetime(2030, 1, 1, tzinfo=timezone.utc)).sign(private, hashes.SHA256()))
    tools.rewrite_apk(directory / "official.apk", unsigned, {"AndroidManifest.xml": no_label})
    tools.sign_v2(unsigned, directory / "no-label.apk",
                  private.private_bytes(serialization.Encoding.DER, serialization.PrivateFormat.PKCS8,
                                        serialization.NoEncryption()),
                  cert.public_bytes(serialization.Encoding.DER))


def python_observations(work: Path, inputs: Path) -> dict:
    observations = {}

    class SigningParity(reference.SigningReuse):
        def setUp(self) -> None:
            self.rewrites = 0
            tools = reference.patcher_core.apk_tools
            real_sign = tools.sign_v2

            def sign(source, target, *args, **kwargs):
                result = real_sign(source, target, *args, **kwargs)
                if target.stem in {"normal", "access"}:
                    self.rewrites += 1
                return result

            signer = patch.object(tools, "sign_v2", side_effect=sign)
            signer.start()
            self.addCleanup(signer.stop)
            super().setUp()

        def source(self, *, official: bool = False, named: bool = False) -> None:
            name = "official" if official else "named" if named else "local"
            if self._testMethodName == "test_rename_failure_still_converts_official_once":
                name = "no-label"
            self.adb.installed = (inputs / f"{name}.apk").read_bytes()

        def tearDown(self) -> None:
            journal = self.patcher.apk_journal
            record = journal.record if journal else {}
            observations[self._testMethodName] = {
                "installs": self.adb.install_attempts,
                "uninstalls": self.adb.uninstall_attempts,
                "rewrites": self.rewrites,
                "apks": record.get("apks", {}),
                "setup_phase": (record.get("setup") or {}).get("phase"),
                "installed": self.adb.installed_identity(),
            }

    suite = unittest.defaultTestLoader.loadTestsFromTestCase(SigningParity)
    # Keep the original fixture's fake device and assertions. Only the input APK bytes are shared.
    with patch.dict(os.environ, {"HOK_APK": "python"}), patch.object(tempfile, "tempdir", str(work)), \
            patch.object(reference, "signed_fixture", return_value=inputs / "official.apk"):
        result = unittest.TextTestRunner(stream=sys.stderr, verbosity=2).run(suite)
    if not result.wasSuccessful():
        raise SystemExit("Python signing reference failed")
    for case, reason in result.skipped:
        observations[case._testMethodName]["skip"] = True
        print(f"Python skip: {case._testMethodName}: {reason}", flush=True)
    return observations


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    build = ROOT / "build"
    build.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="windows-signing-parity-", dir=build) as temporary:
        work = Path(temporary).resolve()
        inputs = work / "fixtures"
        inputs.mkdir()
        with patch.dict(os.environ, {"HOK_APK": "python"}):
            fixtures(inputs)
        expected = python_observations(work, inputs)
        producer = ROOT / "rust/hokace/core/fixtures/run_artifacts/vectors.json"
        output = subprocess.run([str(args.binary.resolve()), str(work), str(inputs),
                                 str(reference.patcher_core.BUNDLE), str(producer)],
                                capture_output=True, text=True, timeout=360)
        print(output.stderr, end="", file=sys.stderr)
        output.check_returncode()
        actual = json.loads(output.stdout)
        if actual.keys() != expected.keys():
            raise SystemExit(f"Scenario names differ: {actual.keys() ^ expected.keys()}")
        for name, observed in actual.items():
            if "skip" in observed and "skip" in expected[name]:
                print(f"SKIP {name}: Windows host denied symlink creation in both runners")
                continue
            if observed != expected[name]:
                raise SystemExit(f"{name} differs\nPython: {expected[name]}\nRust:   {observed}")
            print(f"PASS {name}")
        print(f"Windows signing: {sum('skip' not in row for row in actual.values())}/{len(actual)} "
              "observations matched (APK identities include full-file hashes)")


if __name__ == "__main__":
    main()
