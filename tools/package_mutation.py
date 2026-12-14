"""Deep QtsVFS Package mutation module.

Owns QtsVFS index-record field offsets, active B-tree leaf scanning, chunk
encoding (including the LZ4 equal-size collision guard and Oodle stored
framing), chunk read-back, and verified Package mutations (Append and
Relocation) with atomic rollback of both index and shard files on failure.
"""
from __future__ import annotations

import hashlib
import struct
from pathlib import Path

from qts_relocate import (
    KEYS_PER_PAGE,
    LEAF_TYPE,
    LZ4_CODECS,
    PAGE,
    Shard,
    ZSTD_MAGIC,
    chunk_size_for,
    install_btree_slot_map,
)

# Index-record field offsets relative to an entry's start (`entry_offset`).
INDEX_KEY_OFFSET = 12
INDEX_DESCRIPTOR_OFFSET = 28
INDEX_DESCRIPTOR_SIZE = 32
INDEX_RAW_LENGTH_OFFSET = INDEX_DESCRIPTOR_OFFSET + 16  # 44: u32 uncompressed length in the 32-byte descriptor
INDEX_CHECK_TOKEN_SLICE = slice(52, 68)
INDEX_CHUNK_SIZE_AFTER_HEAD = 24  # u32 chunk size just before the file hash


def patch_index_record(
    buffer: bytearray,
    entry_offset: int,
    head_size: int,
    raw_length: int,
    chunk_size: int,
) -> None:
    """Update an index record's raw length and chunk size fields in place."""
    struct.pack_into("<I", buffer, entry_offset + INDEX_RAW_LENGTH_OFFSET, raw_length)
    struct.pack_into("<I", buffer, entry_offset + head_size + INDEX_CHUNK_SIZE_AFTER_HEAD, chunk_size)


def active_leaf_pages(data: bytes | bytearray, name: str = "shard") -> list[int]:
    """Return physical offsets of every active B-tree leaf page in <data>."""
    table = struct.unpack_from("<I", data, 0x30)[0]
    count = struct.unpack_from("<I", data, table + 4)[0]
    pages: list[int] = []
    for i in range(count):
        logical, active = struct.unpack_from("<II", data, table + 24 + i * 24)
        self_id, _, _, tail = struct.unpack_from("<4I", data, active + PAGE - 16)
        if tail >> 16 == LEAF_TYPE and self_id == logical:
            pages.append(active)
    if not pages:
        raise RuntimeError(f"{name}: no active B-tree leaf pages found")
    return pages


def read_active_leaf_offsets(path: Path) -> dict[int, set[int]]:
    """Read live slot offsets from <path>'s active B-tree leaf pages without loading payloads."""
    offsets: dict[int, set[int]] = {}
    leaves = 0
    with path.open("rb") as handle:
        handle.seek(0x30)
        table = struct.unpack("<I", handle.read(4))[0]
        handle.seek(table + 4)
        rows = struct.unpack("<I", handle.read(4))[0]
        for i in range(rows):
            handle.seek(table + 24 + i * 24)
            logical, active = struct.unpack("<II", handle.read(8))
            handle.seek(active)
            page = handle.read(PAGE)
            self_id, _, _, tail = struct.unpack_from("<4I", page, PAGE - 16)
            if tail >> 16 != LEAF_TYPE or self_id != logical:
                continue
            leaves += 1
            count = tail & 0xFFFF
            keys = struct.unpack_from(f"<{count}I", page)
            values = struct.unpack_from(f"<{count}I", page, KEYS_PER_PAGE * 4)
            for key, value in zip(keys, values):
                offsets.setdefault(key, set()).add(value)
    if not leaves:
        raise RuntimeError(f"{path.name}: no active B-tree leaf pages found")
    return offsets


def encode_chunk(piece: bytes, compression: int) -> bytes | None:
    """Encode <piece> in the framing <compression> expects, or None if unsupported.

    A chunk whose stored and uncompressed sizes match is read as uncompressed. When LZ4
    produces that exact size, encode a single final literal sequence so the payload stays
    valid LZ4 and its length differs from the decoded size.
    """
    import codec_backend

    if compression in LZ4_CODECS:
        payload = codec_backend.lz4_compress(piece)
        if len(payload) != len(piece):
            return payload
        literal_length = len(piece)
        header = bytes((min(literal_length, 15) << 4,))
        if literal_length >= 15:
            full_bytes, remainder = divmod(literal_length - 15, 255)
            header += b"\xff" * full_bytes + bytes((remainder,))
        return header + piece
    if compression == 4:
        return codec_backend.oodle_stored(piece, 0x0C)
    return None


def read_asset_bytes(package, slots, file_hash: int) -> bytes | None:
    """Read <file_hash>'s uncompressed bytes across its chunk slots, or None if unreadable."""
    import codec_backend

    entry = package.entries[file_hash]
    chunks = slots.get(file_hash)
    if not chunks:
        return None
    raw = bytearray()
    for chunk_id in sorted(chunks):
        slot = chunks[chunk_id]
        with open(slot.shard_path, "rb") as handle:
            handle.seek(slot.payload_offset)
            payload = handle.read(slot.compressed_size)
        try:
            if slot.compressed_size == slot.uncompressed_size:
                raw += payload
            elif payload[:4] == ZSTD_MAGIC:
                raw += codec_backend.zstd_decompress(payload, slot.uncompressed_size)
            elif entry.compression in LZ4_CODECS:
                raw += codec_backend.lz4_decompress(payload, slot.uncompressed_size)
            elif entry.compression == 4:
                raw += codec_backend.oodle_decompress(payload, slot.uncompressed_size)
            else:
                return None
        except Exception:  # noqa: BLE001 - unknown framing: leave the asset alone
            return None
    return bytes(raw)


def _encode_chunks(
    raw: bytes,
    compression: int,
    chunk_size: int | None,
    expected_count: int,
) -> list[tuple[int, bytes, bytes]] | None:
    """Encode <raw> into <expected_count> chunks of <chunk_size>, or None if unencodable."""
    if chunk_size is None or not expected_count:
        return None
    encoded: list[tuple[int, bytes, bytes]] = []
    for chunk_id, start in enumerate(range(0, len(raw), chunk_size)):
        piece = raw[start:start + chunk_size]
        payload = encode_chunk(piece, compression)
        if payload is None:
            return None
        encoded.append((chunk_id, piece, payload))
    if len(encoded) != expected_count:
        return None
    return encoded


class PackageMutator:
    """Coordinated in-place mutation of a single-shard QtsVFS Package with verified commit."""

    def __init__(self, package_dir: Path) -> None:
        from wxq_patch.qtsvfs import QtsPackage

        install_btree_slot_map()
        self.package_dir = Path(package_dir)
        self.package = QtsPackage(self.package_dir)
        if len(self.package.shard_paths) != 1:
            raise RuntimeError(
                f"package {self.package.package_id}: expected 1 shard, got {len(self.package.shard_paths)}"
            )
        self.slots = self.package.build_slot_map()
        self.index = Shard(self.package.index_path)
        self.shard = Shard(self.package.shard_paths[0])
        self._expected: dict[int, bytes] = {}
        self._dirty = False

    def relocate_asset(
        self,
        file_hash: int,
        raw: bytes,
        *,
        chunk_size: int | None = None,
        templates: dict | None = None,
    ) -> bool:
        """Re-encode <raw> and relocate <file_hash>'s chunks in place (appending extra templates if given)."""
        entry = self.package.entries[file_hash]
        original_slots = self.slots.get(file_hash, {})
        if not original_slots:
            return False
        target_slots = templates if templates is not None else original_slots
        resolved_chunk_size = (
            chunk_size
            if chunk_size is not None
            else chunk_size_for(len(raw), entry.chunk_size, len(target_slots))
        )
        encoded = _encode_chunks(raw, entry.compression, resolved_chunk_size, len(target_slots))
        if encoded is None or resolved_chunk_size is None:
            return False
        for chunk_id, piece, payload in encoded:
            if chunk_id in original_slots:
                self.shard.relocate(original_slots[chunk_id], payload, len(piece))
            else:
                self.shard.append_slot(target_slots[chunk_id], payload, len(piece))
        patch_index_record(
            self.index.data,
            entry.entry_offset,
            entry.head_size,
            len(raw),
            resolved_chunk_size,
        )
        self._expected[file_hash] = raw
        self._dirty = True
        return True

    def append_asset(
        self,
        entry,
        slots: dict,
        raw: bytes,
        source_index: bytes,
        *,
        chunk_size: int | None = None,
    ) -> bool:
        """Encode <raw> and append <entry>'s record and chunk slots into this package."""
        resolved_chunk_size = (
            chunk_size
            if chunk_size is not None
            else chunk_size_for(len(raw), entry.chunk_size, len(slots))
        )
        encoded = _encode_chunks(raw, entry.compression, resolved_chunk_size, len(slots))
        if encoded is None or resolved_chunk_size is None:
            return False
        for chunk_id, piece, payload in encoded:
            self.shard.append_slot(slots[chunk_id], payload, len(piece))
        record = bytearray(source_index[entry.entry_offset:entry.entry_offset + entry.entry_size])
        patch_index_record(record, 0, entry.head_size, len(raw), resolved_chunk_size)
        self.index.append_record(bytes(record), struct.unpack_from("<I", record, INDEX_KEY_OFFSET)[0])
        self._expected[entry.file_hash] = raw
        self._dirty = True
        return True

    def restore_asset(
        self,
        file_hash: int,
        stored_chunks: tuple[tuple[int, bytes], ...] | list[tuple[int, bytes]],
        pristine_record: bytes,
        head_size: int,
    ) -> None:
        """Relocate <file_hash>'s pristine stored chunks and record fields back into place."""
        name = f"{file_hash:016X}"
        entry = self.package.entries[file_hash]
        start = entry.entry_offset
        if (entry.entry_size, entry.head_size) != (len(pristine_record), head_size):
            raise ValueError(f"{name}: its index record changed shape")
        if (
            self.index.data[start + INDEX_CHECK_TOKEN_SLICE.start:start + INDEX_CHECK_TOKEN_SLICE.stop]
            != pristine_record[INDEX_CHECK_TOKEN_SLICE]
        ):
            raise ValueError(f"{name}: the update changed its check token")
        chunks = self.slots.get(file_hash, {})
        if len(chunks) != len(stored_chunks):
            raise ValueError(f"{name}: {len(chunks)} chunks, {len(stored_chunks)} originally")
        for (_, slot), (raw_size, payload) in zip(sorted(chunks.items()), stored_chunks):
            self.shard.relocate(slot, payload, raw_size)
        raw_length = struct.unpack_from("<I", pristine_record, INDEX_RAW_LENGTH_OFFSET)[0]
        chunk_size = struct.unpack_from("<I", pristine_record, head_size + INDEX_CHUNK_SIZE_AFTER_HEAD)[0]
        patch_index_record(self.index.data, start, entry.head_size, raw_length, chunk_size)
        self._dirty = True

    def commit(self, *, extra_expected: dict[int, bytes] | None = None) -> list[int]:
        """Persist mutations, verify full Package read-back, and roll back both files on failure."""
        from wxq_patch.qtsvfs import QtsPackage

        expected = dict(self._expected)
        if extra_expected:
            expected.update(extra_expected)
        if not self._dirty and not expected:
            return []
        before = {
            self.shard.path: self.shard.path.read_bytes(),
            self.index.path: self.index.path.read_bytes(),
        }
        try:
            self.shard.save()
            self.index.save()
            install_btree_slot_map()
            staged = QtsPackage(self.package_dir)
            staged_slots = staged.build_slot_map()
            read_active_leaf_offsets(staged.shard_paths[0])
            for file_hash, raw in expected.items():
                if read_asset_bytes(staged, staged_slots, file_hash) != raw:
                    raise RuntimeError(
                        f"package {self.package.package_id}: read-back differs for {file_hash:016X}"
                    )
        except BaseException:
            for path, data in before.items():
                path.write_bytes(data)
            raise
        self._dirty = False
        return list(expected)


def synthetic_metadata_builder(source_package, game_dir, assets, build_root):
    """Return QtsVFS lookup keys for an offline Android package rebuild.

    Existing chunk keys are structural lookup keys and must stay unchanged.
    Newly allocated chunks only need unique keys in the package position index;
    derive them deterministically from the asset identity and chunk number.
    """
    slot_map = source_package.build_slot_map()
    used = {slot.hash1 for chunks in slot_map.values() for slot in chunks.values()}
    reports = {}
    for asset in assets:
        file_hash = int(asset["file_hash"])
        fit = asset["fit"]
        entry = source_package.entries[file_hash]
        with source_package.index_path.open("rb") as stream:
            stream.seek(entry.entry_offset + INDEX_DESCRIPTOR_OFFSET)
            descriptor = bytearray(stream.read(INDEX_DESCRIPTOR_SIZE))
        if len(descriptor) != INDEX_DESCRIPTOR_SIZE:
            raise RuntimeError(f"truncated descriptor for {file_hash:016X}")
        # Preserve the opaque integrity token produced by QtsVFS and update the
        # explicit raw-length field required for extraction.
        struct.pack_into("<I", descriptor, INDEX_RAW_LENGTH_OFFSET - INDEX_DESCRIPTOR_OFFSET, len(asset["raw"]))
        original = slot_map[file_hash]
        chunks = []
        for chunk_id in range(len(fit["chunks"])):
            if chunk_id in original:
                hash1 = original[chunk_id].hash1
                flags = original[chunk_id].header_flags
            else:
                nonce = 0
                while True:
                    material = f"hok-ace-mobile:{file_hash:016X}:{chunk_id}:{nonce}".encode()
                    hash1 = int.from_bytes(hashlib.sha256(material).digest()[:8], "little")
                    if hash1 and hash1 not in used:
                        break
                    nonce += 1
                used.add(hash1)
                flags = 16
            chunks.append({"id": chunk_id, "hash1": f"{hash1:016X}", "header_flags": flags})
        reports[file_hash] = {
            "descriptor": bytes(descriptor),
            "official_chunks": chunks,
        }
    return reports
