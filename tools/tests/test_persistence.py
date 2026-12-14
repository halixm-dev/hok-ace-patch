"""Tests for shared durable atomic persistence, metadata verification, and FileTransport seam."""
from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "app"))
sys.path.insert(0, str(ROOT / "tools"))

import run_artifacts  # noqa: E402


class PersistenceTests(unittest.TestCase):
    def test_write_atomic_writes_bytes_and_uses_replace_file(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            target = Path(tmp) / "nested" / "data.bin"
            with patch("run_artifacts.replace_file", wraps=run_artifacts.replace_file) as replace_spy:
                run_artifacts.write_atomic(target, b"hello-world")
            self.assertEqual(target.read_bytes(), b"hello-world")
            self.assertEqual(replace_spy.call_count, 1)
            self.assertEqual(list(target.parent.glob("*.tmp")), [])

    def test_write_atomic_cleans_temp_on_replace_failure(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            target = Path(tmp) / "data.bin"
            with patch("run_artifacts.replace_file", side_effect=OSError("locked")):
                with self.assertRaises(OSError):
                    run_artifacts.write_atomic(target, b"payload")
            self.assertFalse(target.exists())
            self.assertEqual(list(target.parent.glob("*.tmp")), [])

    def test_publish_json_canonical_and_read_back(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            target = Path(tmp) / "record.json"
            record = {"b": 2, "a": "ok", "flag": True}
            run_artifacts.publish_json(target, record)
            self.assertEqual(run_artifacts.read_record(target), record)

    def test_publish_json_non_canonical_preserves_floats(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            target = Path(tmp) / "answer.json"
            payload = {"ok": {"seconds": 0.25, "state": "installed"}}
            run_artifacts.publish_json(target, payload, canonical=False, ensure_safe=False, verify=False, indent=1)
            self.assertEqual(json.loads(target.read_text(encoding="utf-8")), payload)

    def test_durable_copy_verifies_identity_and_replaces(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / "src.bin"
            dst = Path(tmp) / "sub" / "dst.bin"
            src.write_bytes(b"source-bytes")
            run_artifacts.durable_copy(src, dst)
            self.assertEqual(dst.read_bytes(), b"source-bytes")
            self.assertEqual(list(dst.parent.glob("*.tmp")), [])

    def test_durable_copy_rejects_sha256_mismatch(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / "src.bin"
            dst = Path(tmp) / "dst.bin"
            src.write_bytes(b"source-bytes")
            with self.assertRaises(run_artifacts.ArtifactError):
                run_artifacts.durable_copy(src, dst, expected_sha256="0" * 64)
            self.assertFalse(dst.exists())

    def test_settings_read_and_update_merges_atomically(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            settings = Path(tmp) / "settings.json"
            self.assertEqual(run_artifacts.read_settings(settings), {})
            run_artifacts.update_settings(settings, language="en")
            run_artifacts.update_settings(settings, pc_game="C:/Games/WXQ")
            self.assertEqual(run_artifacts.read_settings(settings), {"language": "en", "pc_game": "C:/Games/WXQ"})
            # Corrupt JSON falls back to empty dict cleanly
            settings.write_text("{not-json", encoding="utf-8")
            self.assertEqual(run_artifacts.read_settings(settings), {})


class DeviceTransactionSeamTests(unittest.TestCase):
    def test_verify_final_metadata_validates_delta_and_hashes(self) -> None:
        import device_transaction
        from patch_session import SessionError

        with tempfile.TemporaryDirectory() as tmp:
            keep = Path(tmp) / "pristine"
            keep.mkdir()
            (keep / "staged-hashes.json").write_bytes(b'{"schema":1,"sha256":[]}')
            (keep / "delta.bin").write_bytes(b"delta-bytes")
            record = {
                "remove_delta": False,
                "metadata": {
                    "new-hashes.json": run_artifacts.file_identity(keep / "staged-hashes.json"),
                    "pending-delta.bin": run_artifacts.file_identity(keep / "delta.bin"),
                },
            }
            device_transaction.verify_final_metadata(record, keep)

            (keep / "delta.pending.bin").write_bytes(b"stray")
            with self.assertRaises(SessionError):
                device_transaction.verify_final_metadata(record, keep)
            (keep / "delta.pending.bin").unlink()

            (keep / "delta.bin").write_bytes(b"wrong")
            with self.assertRaises(SessionError):
                device_transaction.verify_final_metadata(record, keep)

            record["remove_delta"] = True
            with self.assertRaises(SessionError):
                device_transaction.verify_final_metadata(record, keep)
            (keep / "delta.bin").unlink()
            device_transaction.verify_final_metadata(record, keep)

    def test_shell_transport_emits_no_test_marker_comments(self) -> None:
        import uuid
        import device_transaction

        commands: list[str] = []

        class RecordingAdb:
            serial = "phone-1"
            android_user = 0

            def shell(self, command: str, check: bool = True) -> str:
                commands.append(command)
                if "find" in command:
                    return "D packages\nF " + ("a" * 64) + " 3 packages/1/1.db\n"
                return ""

            def run(self, *args: str, check: bool = True) -> str:
                return ""

        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / "1.db"
            source.write_bytes(b"abc")
            identity = run_artifacts.file_identity(source)
            transport = device_transaction.ShellTransport(RecordingAdb())
            session = str(uuid.uuid4())
            transport.inventory(session)
            transport.write(session, "packages/1/1.db", source, None, identity)
            transport.remove(session, "packages/1/1.db", identity)
            transport.clear_temp(session, "packages/1/1.db")
            transport.directories(session, ["packages"])

        self.assertTrue(commands)
        for cmd in commands:
            self.assertNotIn("# hok-file-transaction", cmd)
            self.assertNotIn("# hok-file-upload", cmd)

    def test_patcher_uses_injected_file_transport(self) -> None:
        import patcher_core

        class FakeTransport:
            def inventory(self, session: str) -> dict:
                return {"files": {}, "directories": []}

            def write(self, session: str, name: str, source: Path, before: dict | None, after: dict) -> None:
                pass

            def remove(self, session: str, name: str, before: dict) -> None:
                pass

            def clear_temp(self, session: str, name: str) -> None:
                pass

            def directories(self, session: str, names: list[str]) -> None:
                pass

        class DummyUi:
            def log(self, message: str) -> None:
                pass

        injected = FakeTransport()
        with tempfile.TemporaryDirectory() as tmp:
            patcher = patcher_core.Patcher(DummyUi(), Path(tmp), transport=injected)
            self.assertIs(patcher._transport(), injected)


if __name__ == "__main__":
    unittest.main()
