"""Offline tests for ``tools/package_mutation.py``.

    .venv\\Scripts\\python.exe tools\\research\\check_package_mutation.py

Exercises index-record field updates, active B-tree leaf scans, LZ4 equal-size
collision encoding, Oodle stored framing, Append and Relocation mutations, full
Package read-back verification, and atomic rollback on mismatch or error.
"""
from __future__ import annotations

import shutil
import struct
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
sys.path.insert(0, str(ROOT / "tools" / "research"))
sys.path.append(str(ROOT / "resources" / "runtime"))

from check_btree_split import DATA, one_leaf_shard  # noqa: E402
from codec_backend import lz4_compress, lz4_decompress, oodle_decompress  # noqa: E402
import package_mutation as pm  # noqa: E402
from qts_relocate import Shard  # noqa: E402
from wxq_patch.qtsvfs import QtsPackage  # noqa: E402


class IndexRecordOffsetsTests(unittest.TestCase):
    def test_patch_index_record_updates_raw_length_and_chunk_size(self) -> None:
        head_size = 44
        entry_offset = 16
        record = bytearray(b"\xaa" * (entry_offset + head_size + 36))

        pm.patch_index_record(
            record,
            entry_offset=entry_offset,
            head_size=head_size,
            raw_length=0x12345678,
            chunk_size=0x00010000,
        )

        self.assertEqual(
            struct.unpack_from("<I", record, entry_offset + pm.INDEX_RAW_LENGTH_OFFSET)[0],
            0x12345678,
        )
        self.assertEqual(
            struct.unpack_from("<I", record, entry_offset + head_size + pm.INDEX_CHUNK_SIZE_AFTER_HEAD)[0],
            0x00010000,
        )
        # Neighboring bytes must remain untouched.
        self.assertEqual(record[:entry_offset + pm.INDEX_RAW_LENGTH_OFFSET],
                         b"\xaa" * (entry_offset + pm.INDEX_RAW_LENGTH_OFFSET))


class ActiveBtreeLeafScanTests(unittest.TestCase):
    def setUp(self) -> None:
        self.folder = Path(tempfile.mkdtemp(prefix="pm-btree-"))
        self.addCleanup(shutil.rmtree, self.folder, ignore_errors=True)

    def test_read_active_leaf_offsets_returns_live_keys_and_ignores_spare_pages(self) -> None:
        shard_path = self.folder / "1_0.db"
        one_leaf_shard(shard_path, [0x11111111, 0x22222222])
        # Corrupt the spare page (0x2000) to prove active scanning reads 0x1000 only.
        raw = bytearray(shard_path.read_bytes())
        struct.pack_into("<I", raw, 0x2000 + 0x1000 - 4, 0)
        shard_path.write_bytes(bytes(raw))

        offsets = pm.read_active_leaf_offsets(shard_path)
        self.assertEqual(offsets, {0x11111111: {DATA}, 0x22222222: {DATA}})
        self.assertEqual(pm.active_leaf_pages(raw, shard_path.name), [0x1000])

    def test_read_active_leaf_offsets_raises_when_no_active_leaves_exist(self) -> None:
        shard_path = self.folder / "empty_0.db"
        one_leaf_shard(shard_path, [0x11111111])
        raw = bytearray(shard_path.read_bytes())
        # Zero the active leaf's tail type so no active leaf matches.
        struct.pack_into("<I", raw, 0x1000 + 0x1000 - 4, 0)
        shard_path.write_bytes(bytes(raw))

        with self.assertRaises(RuntimeError):
            pm.read_active_leaf_offsets(shard_path)


class ChunkEncodingTests(unittest.TestCase):
    def test_lz4_equal_size_collision_encodes_distinct_size_and_round_trips(self) -> None:
        for zeroes, tail in ((5, 8), (6, 15)):
            with self.subTest(zeroes=zeroes, tail=tail):
                piece = bytes(zeroes) + bytes(range(1, tail + 1))
                self.assertEqual(len(lz4_compress(piece)), len(piece))
                payload = pm.encode_chunk(piece, compression=1)
                self.assertIsNotNone(payload)
                self.assertNotEqual(len(payload), len(piece))
                self.assertEqual(lz4_decompress(payload, len(piece)), piece)

    def test_oodle_stored_framing_round_trips(self) -> None:
        piece = b"Hello Oodle stored framing!" * 10
        payload = pm.encode_chunk(piece, compression=4)
        self.assertIsNotNone(payload)
        self.assertTrue(payload.startswith(b"\xcc\x0c"))
        self.assertEqual(oodle_decompress(payload, len(piece)), piece)

    def test_unsupported_compression_returns_none(self) -> None:
        self.assertIsNone(pm.encode_chunk(b"abc", compression=99))


def _build_synthetic_package(
    package_dir: Path,
    package_id: str,
    assets: list[tuple[int, int, int, bytes]],
) -> None:
    """Create a real single-shard QtsPackage at <package_dir>.

    Each item in <assets> is (file_hash, hash1, compression, raw_bytes).
    """
    package_dir.mkdir(parents=True, exist_ok=True)
    index_path = package_dir / f"{package_id}.db"
    shard_path = package_dir / f"{package_id}_0.db"
    one_leaf_shard(index_path, [])
    one_leaf_shard(shard_path, [])
    index = Shard(index_path)
    shard = Shard(shard_path)
    head_size = 60
    entry_size = 28 + head_size + 8
    for file_hash, hash1, compression, raw in assets:
        payload = pm.encode_chunk(raw, compression)
        assert payload is not None
        trailer = (32 + len(payload) + 3) & ~3
        slot_buf = bytearray(trailer + 16)
        struct.pack_into("<IiIQIII", slot_buf, 0, 0, -1, trailer + 16, hash1, 16, len(payload) + 4, len(raw))
        slot_buf[32:32 + len(payload)] = payload
        struct.pack_into("<QII", slot_buf, trailer, file_hash, 0, 0)
        shard.append_record(bytes(slot_buf), hash1 & 0xFFFFFFFF)

        rec = bytearray(entry_size)
        struct.pack_into("<IiIQ", rec, 0, 0, -1, entry_size, hash1)
        struct.pack_into("<I", rec, 24, head_size)
        struct.pack_into("<H", rec, 28 + head_size - 8, compression)
        struct.pack_into("<Q", rec, 28 + head_size, file_hash)
        pm.patch_index_record(rec, entry_offset=0, head_size=head_size, raw_length=len(raw), chunk_size=len(raw))
        index.append_record(bytes(rec), struct.unpack_from("<I", rec, pm.INDEX_KEY_OFFSET)[0])
    shard.save()
    index.save()


class PackageMutatorTests(unittest.TestCase):
    def setUp(self) -> None:
        self.folder = Path(tempfile.mkdtemp(prefix="pm-pkg-"))
        self.addCleanup(shutil.rmtree, self.folder, ignore_errors=True)

    def test_relocate_asset_handles_lz4_collision_and_verifies_read_back(self) -> None:
        pkg_dir = self.folder / "1"
        file_hash = 0xAABBCCDDEEFF0011
        hash1 = 0x1122334455667788
        initial = b"initial lz4 content " * 4
        collision = bytes(5) + bytes(range(1, 9))
        self.assertEqual(len(lz4_compress(collision)), len(collision))

        _build_synthetic_package(pkg_dir, "1", [(file_hash, hash1, 1, initial)])

        mutator = pm.PackageMutator(pkg_dir)
        self.assertTrue(mutator.relocate_asset(file_hash, collision))
        verified = mutator.commit()
        self.assertEqual(verified, [file_hash])

        reopened = QtsPackage(pkg_dir)
        slots = pm.resolve_btree_slot_map(reopened, reopened.build_slot_map())
        self.assertEqual(pm.read_asset_bytes(reopened, slots, file_hash), collision)
        self.assertEqual(reopened.entries[file_hash].chunk_size, len(initial))
        raw_len = struct.unpack_from(
            "<I",
            reopened.index_path.read_bytes(),
            reopened.entries[file_hash].entry_offset + pm.INDEX_RAW_LENGTH_OFFSET,
        )[0]
        self.assertEqual(raw_len, len(collision))

    def test_append_asset_handles_lz4_collision_and_verifies_full_package(self) -> None:
        target_dir = self.folder / "target" / "1"
        source_dir = self.folder / "source" / "1"
        existing_hash = 0x1000000000000001
        existing_raw = b"existing asset payload " * 3
        prime_hash = 0x2000000000000002
        prime_orig = b"prime original bytes " * 2
        collision = bytes(6) + bytes(range(1, 16))
        self.assertEqual(len(lz4_compress(collision)), len(collision))

        _build_synthetic_package(target_dir, "1", [(existing_hash, 0x11112222, 1, existing_raw)])
        _build_synthetic_package(source_dir, "1", [(prime_hash, 0x33334444, 1, prime_orig)])

        source = QtsPackage(source_dir)
        source_slots = source.build_slot_map()
        source_index = source.index_path.read_bytes()

        mutator = pm.PackageMutator(target_dir)
        self.assertTrue(
            mutator.append_asset(source.entries[prime_hash], source_slots[prime_hash], collision, source_index)
        )
        verified = mutator.commit(extra_expected={existing_hash: existing_raw})
        self.assertEqual(set(verified), {prime_hash, existing_hash})

        reopened = QtsPackage(target_dir)
        reopened_slots = reopened.build_slot_map()
        self.assertEqual(pm.read_asset_bytes(reopened, reopened_slots, existing_hash), existing_raw)
        self.assertEqual(pm.read_asset_bytes(reopened, reopened_slots, prime_hash), collision)

    def test_commit_rolls_back_both_files_on_read_back_mismatch(self) -> None:
        pkg_dir = self.folder / "rollback_mismatch" / "1"
        file_hash = 0xAABBCCDDEEFF0011
        initial = b"original asset data " * 4
        updated = b"updated asset data " * 4
        _build_synthetic_package(pkg_dir, "1", [(file_hash, 0x11223344, 1, initial)])

        index_before = (pkg_dir / "1.db").read_bytes()
        shard_before = (pkg_dir / "1_0.db").read_bytes()

        mutator = pm.PackageMutator(pkg_dir)
        self.assertTrue(mutator.relocate_asset(file_hash, updated))
        with self.assertRaises(RuntimeError):
            mutator.commit(extra_expected={file_hash: b"wrong expected bytes"})

        self.assertEqual((pkg_dir / "1.db").read_bytes(), index_before)
        self.assertEqual((pkg_dir / "1_0.db").read_bytes(), shard_before)

    def test_commit_rolls_back_both_files_on_index_save_error(self) -> None:
        pkg_dir = self.folder / "rollback_save_err" / "1"
        file_hash = 0xAABBCCDDEEFF0022
        initial = b"original oodle data " * 4
        updated = b"updated oodle data " * 4
        _build_synthetic_package(pkg_dir, "1", [(file_hash, 0x55667788, 4, initial)])

        index_before = (pkg_dir / "1.db").read_bytes()
        shard_before = (pkg_dir / "1_0.db").read_bytes()

        mutator = pm.PackageMutator(pkg_dir)
        self.assertTrue(mutator.relocate_asset(file_hash, updated))

        def fail_save() -> None:
            raise OSError("simulated disk full during index save")

        mutator.index.save = fail_save  # type: ignore[method-assign]
        with self.assertRaises(OSError):
            mutator.commit()

        self.assertEqual((pkg_dir / "1.db").read_bytes(), index_before)
        self.assertEqual((pkg_dir / "1_0.db").read_bytes(), shard_before)

    def test_restore_asset_reverts_stored_chunks_and_record_fields_and_rejects_bad_token(self) -> None:
        import hashlib
        import pristine_delta as pd
        from asset_fingerprints import asset_bodies, package_assets

        pkg_dir = self.folder / "restore" / "1"
        file_hash = 0xAABBCCDDEEFF0033
        name = f"{file_hash:016X}"
        pristine_raw = b"pristine payload bytes " * 4
        staged_raw = b"staged translated bytes " * 5
        _build_synthetic_package(pkg_dir, "1", [(file_hash, 0x11223344, 1, pristine_raw)])

        pristine_sha = hashlib.sha256(pristine_raw).hexdigest()
        pristine_record, head_size, pristine_chunks = asset_bodies(pkg_dir, {name})[name]
        recorded = {name: [pristine_sha, hashlib.sha256(staged_raw).hexdigest()]}
        bodies = {name: pd.AssetBody(pristine_record, head_size, tuple(pristine_chunks))}

        # Simulate staging in place.
        mutator = pm.PackageMutator(pkg_dir)
        self.assertTrue(mutator.relocate_asset(file_hash, staged_raw))
        mutator.commit()
        self.assertEqual(package_assets(pkg_dir, {name})[name], recorded[name][1])

        # Restore back to pristine through pristine_delta.restore_assets.
        restored = pd.restore_assets(pkg_dir, recorded, bodies)
        self.assertEqual(restored, [name])
        self.assertEqual(package_assets(pkg_dir, {name})[name], pristine_sha)
        self.assertEqual(asset_bodies(pkg_dir, {name})[name][2], pristine_chunks)

        # Corrupt the check token in the staged index and confirm DeltaError + rollback.
        mutator2 = pm.PackageMutator(pkg_dir)
        self.assertTrue(mutator2.relocate_asset(file_hash, staged_raw))
        mutator2.commit()
        idx_path = pkg_dir / "1.db"
        idx_bytes = bytearray(idx_path.read_bytes())
        entry = QtsPackage(pkg_dir).entries[file_hash]
        idx_bytes[entry.entry_offset + pm.INDEX_CHECK_TOKEN_SLICE.start] ^= 0xFF
        idx_path.write_bytes(bytes(idx_bytes))
        with self.assertRaises(pd.DeltaError):
            pd.restore_assets(pkg_dir, recorded, bodies)

    def test_device_extensions_write_assets_handles_lz4_collision_and_rolls_back(self) -> None:
        from unittest.mock import patch
        import device_extensions as de

        pkg_dir = self.folder / "relocate" / "1"
        file_hash = 0xAABBCCDDEEFF0044
        initial = b"initial lz4 content " * 4
        collision = bytes(5) + bytes(range(1, 9))
        self.assertEqual(len(lz4_compress(collision)), len(collision))
        _build_synthetic_package(pkg_dir, "1", [(file_hash, 0x11223344, 1, initial)])

        written, refused = de.write_assets(pkg_dir, {file_hash: collision})
        self.assertEqual(written, [f"{file_hash:016X}"])
        self.assertEqual(refused, [])
        reopened = QtsPackage(pkg_dir)
        slots = pm.resolve_btree_slot_map(reopened, reopened.build_slot_map())
        self.assertEqual(pm.read_asset_bytes(reopened, slots, file_hash), collision)

        # Rollback on commit failure.
        index_before = (pkg_dir / "1.db").read_bytes()
        shard_before = (pkg_dir / "1_0.db").read_bytes()
        with patch.object(pm.PackageMutator, "commit", side_effect=OSError("simulated failure")):
            with self.assertRaises(OSError):
                de.write_assets(pkg_dir, {file_hash: b"another payload " * 3})
        self.assertEqual((pkg_dir / "1.db").read_bytes(), index_before)
        self.assertEqual((pkg_dir / "1_0.db").read_bytes(), shard_before)

    def test_qts_insert_add_assets_routes_through_mutator_and_rolls_back(self) -> None:
        from unittest.mock import patch
        import qts_insert

        target_dir = self.folder / "insert_target" / "1"
        source_dir = self.folder / "insert_source" / "1"
        existing_hash = 0x1000000000000001
        existing_raw = b"existing payload " * 3
        prime_hash = 0x2000000000000002
        prime_orig = b"prime payload " * 3
        collision = bytes(6) + bytes(range(1, 16))
        _build_synthetic_package(target_dir, "1", [(existing_hash, 0x11112222, 1, existing_raw)])
        _build_synthetic_package(source_dir, "1", [(prime_hash, 0x33334444, 1, prime_orig)])

        source = QtsPackage(source_dir)
        source_slots = source.build_slot_map()
        logs: list[str] = []
        written = qts_insert.add_assets(
            "1",
            target_dir,
            [{"file_hash": prime_hash, "raw": collision}],
            source,
            logs.append,
            source_slots=source_slots,
        )
        self.assertEqual(written, [f"{prime_hash:016X}"])
        reopened = QtsPackage(target_dir)
        reopened_slots = reopened.build_slot_map()
        self.assertEqual(pm.read_asset_bytes(reopened, reopened_slots, existing_hash), existing_raw)
        self.assertEqual(pm.read_asset_bytes(reopened, reopened_slots, prime_hash), collision)

        index_before = (target_dir / "1.db").read_bytes()
        shard_before = (target_dir / "1_0.db").read_bytes()
        with patch.object(pm.PackageMutator, "commit", side_effect=RuntimeError("simulated commit failure")):
            with self.assertRaisesRegex(RuntimeError, "simulated commit failure"):
                qts_insert.add_assets(
                    "1",
                    target_dir,
                    [{"file_hash": prime_hash, "raw": prime_orig}],
                    source,
                    logs.append,
                    source_slots=source_slots,
                )
        self.assertEqual((target_dir / "1.db").read_bytes(), index_before)
        self.assertEqual((target_dir / "1_0.db").read_bytes(), shard_before)

    def test_qts_builder_scans_active_leaves_only(self) -> None:
        import qts_builder

        index_path = self.folder / "builder_idx.db"
        one_leaf_shard(index_path, [0x11111111, 0x22222222])
        raw = bytearray(index_path.read_bytes())
        # Corrupt spare page 0x2000 to verify active_leaf_pages ignores it.
        struct.pack_into("<I", raw, 0x2000 + 0x1000 - 4, 0)
        self.assertEqual(qts_builder.index_records(raw), [DATA, DATA])

    def test_synthetic_metadata_builder_preserves_existing_keys_and_updates_raw_length(self) -> None:
        pkg_dir = self.folder / "synth_meta" / "1"
        file_hash = 0xAABBCCDDEEFF0055
        hash1 = 0x123456789ABCDEF0
        initial = b"initial bytes " * 4
        updated = b"updated bytes " * 8
        _build_synthetic_package(pkg_dir, "1", [(file_hash, hash1, 1, initial)])

        pkg = QtsPackage(pkg_dir)
        reports = pm.synthetic_metadata_builder(
            pkg,
            self.folder,
            [{"file_hash": file_hash, "raw": updated, "fit": {"chunks": [0, 1]}}],
            self.folder,
        )
        self.assertIn(file_hash, reports)
        descriptor = reports[file_hash]["descriptor"]
        self.assertEqual(len(descriptor), 32)
        self.assertEqual(
            struct.unpack_from("<I", descriptor, pm.INDEX_RAW_LENGTH_OFFSET - pm.INDEX_DESCRIPTOR_OFFSET)[0],
            len(updated),
        )
        chunks = reports[file_hash]["official_chunks"]
        self.assertEqual(len(chunks), 2)
        self.assertEqual(chunks[0], {"id": 0, "hash1": f"{hash1:016X}", "header_flags": 16})
        self.assertEqual(chunks[1]["id"], 1)
        self.assertEqual(chunks[1]["header_flags"], 16)
        self.assertNotEqual(chunks[1]["hash1"], f"{hash1:016X}")


if __name__ == "__main__":
    unittest.main()
