"""Deep QtsVFS Package mutation module.

Owns QtsVFS index-record field offsets, active B-tree leaf scanning, chunk
encoding (including the LZ4 equal-size collision guard and Oodle stored
framing), chunk read-back, and verified Package mutations (Append and
Relocation) with atomic rollback of both index and shard files on failure.
"""
from __future__ import annotations

import hashlib
import math
import struct
from pathlib import Path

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


PAGE = 0x1000
KEYS_PER_PAGE = 510
LEAF_TYPE = 3
FILE_GROWTH = 0x4000
# Bound comparison memory and keep scattered metadata edits from rewriting payloads.
WRITE_BLOCK = 64 * 1024
# A chunk size is a whole number of these; write_assets rounds a re-cut chunk size up to one.
CHUNK_ALIGN = 0x1000
# Entry compression ids that hold LZ4 block data. 1 is what the packages this patch has always read
# use; 9 is the same LZ4 block data behind a 12-byte-longer entry descriptor, written by whatever
# updater produced the newer override packages (packages 19, 20 and 21 carry it). Measured on those
# three: every sampled chunk of both ids decodes to exactly its declared size, while codec 4 (Oodle)
# refuses LZ4 outright. Treating 9 as unknown left 1285 of package 21's entries unreadable.
LZ4_CODECS = (1, 9)
# A chunk whose payload opens with this is a Zstandard frame, whatever its entry declares: the framing
# is per chunk, and one asset can mix them (7CCE483D88B236CF is an LZ4 chunk followed by a zstd one).
# Twelve assets of package 21 are framed this way, and codec 4 is the id they are *not* stored under
# as often as not, so the payload, not the entry, is what says how to read it.
ZSTD_MAGIC = b"\x28\xb5\x2f\xfd"


class TreeFull(RuntimeError):
    """A B-tree leaf holds KEYS_PER_PAGE keys, and the tree is in a shape this code does not split."""


class UnreachableSlot(RuntimeError):
    """A relocation's old slot is not live; callers may offer package Re-download."""

    def __init__(self, path: Path, key: int, slot_offset: int) -> None:
        self.path = path
        self.key = key
        self.slot_offset = slot_offset
        super().__init__(f"{path.name}: slot {slot_offset:#x} (key {key:08X}) not in the B-tree")


def _red_black(count: int) -> tuple[int, list[tuple[int, int, int]]]:
    """(root, [(parent | black << 31, left, right)]) of a red-black tree of rows 0..count-1, inserted in order.

    The textbook insert (fix-up by recolouring and rotation); the rows arrive in increasing key order,
    so each new one starts as the rightmost leaf. NIL is 0xffffffff, which also reads as black.
    """
    nil = 0xFFFFFFFF
    parent, left, right, black = [nil] * count, [nil] * count, [nil] * count, [False] * count
    root = nil

    def rotate(x: int, down: list[int], up: list[int]) -> None:
        # rotate(x, right, left) is a left rotation; the mirror swaps the two lists.
        nonlocal root
        y = down[x]
        down[x] = up[y]
        if up[y] != nil:
            parent[up[y]] = x
        parent[y] = parent[x]
        if parent[x] == nil:
            root = y
        elif x == left[parent[x]]:
            left[parent[x]] = y
        else:
            right[parent[x]] = y
        up[y] = x
        parent[x] = y

    for z in range(count):
        y, x = nil, root
        while x != nil:
            y, x = x, right[x]
        parent[z] = y
        if y == nil:
            root = z
        else:
            right[y] = z
        while parent[z] != nil and not black[parent[z]]:
            p = parent[z]
            g = parent[p]
            near, far = (left, right) if p == left[g] else (right, left)
            uncle = far[g]
            if uncle != nil and not black[uncle]:
                black[p] = black[uncle] = True
                black[g] = False
                z = g
                continue
            if z == far[p]:
                z = p
                rotate(z, far, near)
                p = parent[z]
                g = parent[p]
            black[p] = True
            black[g] = False
            rotate(g, near, far)
        black[root] = True
    return root, [((parent[i] | (0x80000000 if black[i] else 0)) & nil, left[i], right[i])
                  for i in range(count)]


class Shard:
    def __init__(self, path: Path):
        self.path = path
        with path.open("rb") as handle:
            self.data = bytearray(handle.seek(0, 2))
            handle.seek(0)
            with memoryview(self.data) as buffer:
                position = 0
                while position < len(buffer):
                    count = handle.readinto(buffer[position:])
                    if not count:
                        raise RuntimeError(f"{path.name}: shard shrank while reading")
                    position += count
            if handle.read(1):
                raise RuntimeError(f"{path.name}: shard grew while reading")
        self.data_end = self._u32(0x08)
        self.leaves = self._active_leaf_pages()
        self.relocated = 0

    def _u32(self, offset: int) -> int:
        return struct.unpack_from("<I", self.data, offset)[0]

    def _active_leaf_pages(self) -> list[int]:
        return active_leaf_pages(self.data, self.path.name)

    def _repoint(self, key: int, old_offset: int, new_offset: int) -> None:
        hits = 0
        for page in self.leaves:
            count = self._u32(page + PAGE - 4) & 0xFFFF
            keys = struct.unpack_from(f"<{count}I", self.data, page)
            for i, value in enumerate(keys):
                value_at = page + (KEYS_PER_PAGE + i) * 4
                if value == key and self._u32(value_at) == old_offset:
                    struct.pack_into("<I", self.data, value_at, new_offset)
                    hits += 1
        if hits == 0:
            raise UnreachableSlot(self.path, key, old_offset)

    def _slot_bytes(self, offset: int, slot, payload: bytes, raw_size: int,
                    reserved: int | None = None) -> bytes:
        """One slot record, ready to write at <offset>."""
        trailer = (32 + len(payload) + 3) & ~3
        buffer = bytearray(trailer + 16)
        struct.pack_into("<IiIQIII", buffer, 0, offset, -1, trailer + 16, slot.hash1,
                         slot.header_flags, len(payload) + 4, raw_size)
        buffer[32:32 + len(payload)] = payload
        struct.pack_into("<QII", buffer, trailer, slot.file_hash,
                         slot.reserved if reserved is None else reserved, slot.chunk_id)
        return bytes(buffer)

    def relocate(self, slot, payload: bytes, raw_size: int, reserved: int | None = None) -> int:
        """Append a new slot for <slot>'s chunk holding <payload>; return its offset."""
        offset = (self.data_end + 3) & ~3
        buffer = self._slot_bytes(offset, slot, payload, raw_size, reserved)
        end = offset + len(buffer)
        if len(self.data) < end:
            self.data.extend(b"\0" * (end - len(self.data)))
        self.data[offset:end] = buffer
        self._repoint(slot.hash1 & 0xFFFFFFFF, slot.slot_offset, offset)
        self.data_end = end
        self.relocated += 1
        return offset

    def append_slot(self, slot, payload: bytes, raw_size: int, reserved: int | None = None) -> int:
        """Append a slot for a chunk this shard does not hold yet, keyed as the game keys it.

        <slot> comes from a package that already carries the asset, so it supplies the hash1 the game
        derives beside the file hash, reserved word and chunk id its trailer needs. Unlike
        ``relocate``'s key, this one is new to the shard, so it is inserted rather than repointed.
        """
        return self.append_record(self._slot_bytes(0, slot, payload, raw_size, reserved),
                                  slot.hash1 & 0xFFFFFFFF)

    def _active_page(self, logical: int) -> int:
        """Physical page the page table at +0x30 currently maps <logical> to."""
        table = self._u32(0x30)
        for i in range(self._u32(table + 4)):
            row_logical, active = struct.unpack_from("<II", self.data, table + 24 + i * 24)
            if row_logical == logical:
                return active
        raise RuntimeError(f"{self.path.name}: page {logical:#x} not in the page table")

    def _table(self) -> tuple[int, int]:
        """(the active page table's offset, its rows in use)."""
        table = self._u32(0x30)
        return table, self._u32(table + 4)

    def _write_page(self, offset: int, keys, values, self_id: int, next_id: int, kind: int) -> None:
        """One whole B-tree page: keys, values, then the tail."""
        page = bytearray(PAGE)
        struct.pack_into(f"<{len(keys)}I", page, 0, *keys)
        struct.pack_into(f"<{len(values)}I", page, KEYS_PER_PAGE * 4, *values)
        struct.pack_into("<4I", page, PAGE - 16, self_id, 0xFFFFFFFF, next_id,
                         (kind << 16) | len(keys))
        self.data[offset:offset + PAGE] = page

    def _write_table(self, rows: list[tuple[int, int, int]]) -> None:
        """Write the active page table's rows ``(logical, active, spare)`` and their red-black words.

        The table is a red-black tree over its rows, ordered by logical id: a row's last three words are
        its parent (bit 31 set when the row is black), left and right row index, NIL being 0xffffffff,
        and header word 3 is the root's row index. Rows are kept in logical order, which is also the
        order the pages were allocated in, so the words are the tree that inserting the rows one by one
        in that order builds (``_red_black``). Measured on every page table of the 1.6.0.1 and 1.7.0.1
        layers, 814 of them with 1 to 82 rows: every word equals it. Header words 0, 4 and 5 (the
        capacity, 5 and the capacity again) are kept.
        """
        table, _ = self._table()
        if 24 + len(rows) * 24 > self._u32(0x34):
            raise TreeFull(f"{self.path.name}: the page table has no room for {len(rows)} rows")
        rows = sorted(rows)
        root, links = _red_black(len(rows))
        for i, (row, link) in enumerate(zip(rows, links)):
            struct.pack_into("<6I", self.data, table + 24 + i * 24, *row, *link)
        struct.pack_into("<3I", self.data, table + 4, len(rows), len(rows), root)

    def _rows(self) -> list[tuple[int, int, int]]:
        table, count = self._table()
        return [struct.unpack_from("<3I", self.data, table + 24 + i * 24) for i in range(count)]

    def _allocate_pages(self, count: int) -> int:
        """Take <count> logical pages (a physical pair each) from `+0x18`; return the first id.

        New pages come from the region the format reserves between the pages in use and the page table,
        so no byte of the file moves. Tencent's trees advance `+0x18` by one pair per page and set it to
        0xffffffff once the region is used up; what it holds when exactly one pair is left is not
        measured, so an allocation that would leave less than a whole pair free is refused.
        """
        first = self._u32(0x18)
        limit = min(self._u32(0x30), self._u32(0x38))
        following = first + 2 * PAGE * count
        if first == 0xFFFFFFFF or following + 2 * PAGE > limit:
            raise TreeFull(f"{self.path.name}: no room for {count} more B-tree page(s) before the "
                           f"page table (next free {first:#x}, table at {limit:#x})")
        for logical, *physical in self._rows():
            if any(first <= page < following for page in (logical, *physical)):
                raise TreeFull(f"{self.path.name}: page {logical:#x} already sits in the free region")
        struct.pack_into("<I", self.data, 0x18, following)
        return first

    def split_root_leaf(self) -> None:
        """Grow a tree whose root is also its only leaf into two leaves and an internal root.

        The keys are halved: the lower half stays in the root's own logical page, the upper half takes
        the next free logical page, and the one after that becomes the internal root -- the shape
        Tencent's builder produces for the same tree. Both new pages come from `_allocate_pages`.

        Both copies of every logical page are written identically. Which copy the table calls active is
        unobservable either way, and it is set to match a builder-made tree of this shape. The table
        rows reproduce two independent Tencent-built trees of the same three-row shape (package 1's
        index and package 4's) byte for byte. Raises TreeFull for a root that is already internal or a
        table with more than the one row.
        """
        root_logical = self._u32(0x10)
        root = self._active_page(root_logical)
        tail = struct.unpack_from("<4I", self.data, root + PAGE - 16)
        _, rows = self._table()
        if tail[3] >> 16 != LEAF_TYPE or rows != 1:
            raise TreeFull(f"{self.path.name}: only a single-leaf tree can be split "
                           f"(root type {tail[3] >> 16}, {rows} table rows)")

        count = tail[3] & 0xFFFF
        keys = struct.unpack_from(f"<{count}I", self.data, root)
        values = struct.unpack_from(f"<{count}I", self.data, root + KEYS_PER_PAGE * 4)
        half = count // 2
        leaf_logical = self._allocate_pages(2)
        root_page = leaf_logical + 2 * PAGE

        for offset in (root_logical, root_logical + PAGE):
            self._write_page(offset, keys[:half], values[:half], root_logical, leaf_logical, LEAF_TYPE)
        for offset in (leaf_logical, leaf_logical + PAGE):
            self._write_page(offset, keys[half:], values[half:], leaf_logical, 0xFFFFFFFF, LEAF_TYPE)
        for offset in (root_page, root_page + PAGE):
            self._write_page(offset, (0, keys[half]), (root_logical, leaf_logical), root_page,
                             0xFFFFFFFF, 2)
        self._write_table([(root_logical, root_logical + PAGE, root_logical),
                           (leaf_logical, leaf_logical + PAGE, leaf_logical),
                           (root_page, root_page, root_page + PAGE)])
        struct.pack_into("<II", self.data, 0x10, root_page, self._u32(0x14))
        self.leaves = self._active_leaf_pages()

    def split_leaf(self, leaf_logical: int) -> None:
        """Split a full leaf whose parent is the internal root, growing the tree by one leaf.

        Every multi-leaf tree in Tencent's packages (50 of them, 2 to 81 leaves) is one internal root
        over leaves, which is the shape this keeps. The lower half of the keys stays in <leaf_logical>,
        the upper half takes a new logical page from `_allocate_pages`, chained between the leaf and its
        old successor -- as Tencent's trees show, where a later page sits between two earlier ones in key
        order (package 13's `0x7000` between `0x1000` and `0x3000`). The root gains the new page's
        lowest key as its bound, and the table gains its row. A root that is itself full, which would
        need a second internal level no package has, is refused.

        Device verdict 2026-10-22, pass: package 1 on data 1.7.0.1, split from two leaves to three,
        loads, and its appended Chessplayer Card text reads English (lab notebook).
        """
        root_logical = self._u32(0x10)
        root = self._active_page(root_logical)
        root_tail = self._u32(root + PAGE - 4)
        root_count = root_tail & 0xFFFF
        if root_tail >> 16 != 2:
            raise TreeFull(f"{self.path.name}: the root is not an internal page")
        if root_count >= KEYS_PER_PAGE:
            raise TreeFull(f"{self.path.name}: the internal root is full; a second level is not measured")
        bounds = struct.unpack_from(f"<{root_count}I", self.data, root)
        children = struct.unpack_from(f"<{root_count}I", self.data, root + KEYS_PER_PAGE * 4)
        if leaf_logical not in children:
            raise TreeFull(f"{self.path.name}: leaf {leaf_logical:#x} is not a child of the root")
        for child in children:
            if self._u32(self._active_page(child) + PAGE - 4) >> 16 != LEAF_TYPE:
                raise TreeFull(f"{self.path.name}: the root has a non-leaf child; deeper trees are not measured")

        leaf = self._active_page(leaf_logical)
        self_id, _, next_id, tail = struct.unpack_from("<4I", self.data, leaf + PAGE - 16)
        count = tail & 0xFFFF
        keys = struct.unpack_from(f"<{count}I", self.data, leaf)
        values = struct.unpack_from(f"<{count}I", self.data, leaf + KEYS_PER_PAGE * 4)
        half = count // 2
        new_logical = self._allocate_pages(1)

        for offset in (leaf_logical, leaf_logical + PAGE):
            self._write_page(offset, keys[:half], values[:half], leaf_logical, new_logical, LEAF_TYPE)
        for offset in (new_logical, new_logical + PAGE):
            self._write_page(offset, keys[half:], values[half:], new_logical, next_id, LEAF_TYPE)
        at = children.index(leaf_logical) + 1
        bounds = bounds[:at] + (keys[half],) + bounds[at:]
        children = children[:at] + (new_logical,) + children[at:]
        for offset in (root_logical, root_logical + PAGE):
            self._write_page(offset, bounds, children, root_logical, 0xFFFFFFFF, 2)
        self._write_table(self._rows() + [(new_logical, new_logical + PAGE, new_logical)])
        self.leaves = self._active_leaf_pages()

    def insert_key(self, key: int, value: int) -> None:
        """Add <key> -> <value> to the leaf the B-tree search reaches.

        The root page is at +0x10. Internal pages are type 2 and hold each child's lowest key, so the
        child to follow is the last one whose lowest key is not above <key>. A leaf that is already
        full is split -- by `split_root_leaf` when it is also the root, by `split_leaf` when its parent
        is the root -- and the insert retried; any deeper shape is reported.
        """
        while True:
            logical = self._u32(0x10)
            page = self._active_page(logical)
            depth = 0
            while True:
                tail = self._u32(page + PAGE - 4)
                count = tail & 0xFFFF
                keys = struct.unpack_from(f"<{count}I", self.data, page)
                if tail >> 16 == LEAF_TYPE:
                    break
                child = max((i for i, low in enumerate(keys) if low <= key), default=0)
                logical = self._u32(page + (KEYS_PER_PAGE + child) * 4)
                page = self._active_page(logical)
                depth += 1
            if count < KEYS_PER_PAGE:
                break
            if depth == 0:
                self.split_root_leaf()
            elif depth == 1:
                self.split_leaf(logical)
            else:
                raise TreeFull(f"{self.path.name}: a full leaf {depth} levels down is not measured")
        values = struct.unpack_from(f"<{count}I", self.data, page + KEYS_PER_PAGE * 4)
        at = next((i for i, existing in enumerate(keys) if existing > key), count)
        keys = keys[:at] + (key,) + keys[at:]
        values = values[:at] + (value,) + values[at:]
        struct.pack_into(f"<{count + 1}I", self.data, page, *keys)
        struct.pack_into(f"<{count + 1}I", self.data, page + KEYS_PER_PAGE * 4, *values)
        struct.pack_into("<I", self.data, page + PAGE - 4, (tail & 0xFFFF0000) | (count + 1))
        self.leaves = self._active_leaf_pages()

    def append_record(self, record: bytes, key: int) -> int:
        """Append a self-describing record (+0 self offset, +8 size) and index it under <key>."""
        offset = (self.data_end + 3) & ~3
        buffer = bytearray(record)
        struct.pack_into("<I", buffer, 0, offset)
        end = offset + len(buffer)
        if len(self.data) < end:
            self.data.extend(b"\0" * (end - len(self.data)))
        self.data[offset:end] = buffer
        self.data_end = end
        self.insert_key(key, offset)
        return offset

    def save(self) -> None:
        size = max(self._u32(0x0C), (self.data_end + FILE_GROWTH - 1) // FILE_GROWTH * FILE_GROWTH)
        if len(self.data) < size:
            self.data.extend(b"\0" * (size - len(self.data)))
        struct.pack_into("<II", self.data, 0x08, self.data_end, size)
        try:
            handle = self.path.open("r+b")
        except FileNotFoundError:
            handle = self.path.open("w+b")
        with handle, memoryview(self.data) as buffer:
            for start in range(0, size, WRITE_BLOCK):
                end = min(start + WRITE_BLOCK, size)
                previous = handle.read(end - start)
                # bytearray equality uses a fast byte comparison; the temporary
                # slice is bounded to WRITE_BLOCK, never the whole shard.
                if self.data[start:end] != previous:
                    handle.seek(start)
                    with buffer[start:end] as block:
                        if handle.write(block) != len(block):
                            raise OSError(f"{self.path.name}: short shard write at {start:#x}")
            if handle.seek(0, 2) != size:
                handle.truncate(size)


def chunk_size_for(length: int, chunk_size: int, chunk_count: int) -> int | None:
    """Chunk size that splits <length> bytes into exactly <chunk_count> chunks.

    Keeping the count is what lets rewritten bytes land on chunks the package already has: a chunk
    index that does not exist yet would need a lookup key only the game derives. ``write_assets`` and
    ``qts_insert.add_assets`` both re-cut against this for that reason.
    """
    if math.ceil(length / chunk_size) == chunk_count:
        return chunk_size
    for candidate in (
        (math.ceil(length / chunk_count) + CHUNK_ALIGN - 1) // CHUNK_ALIGN * CHUNK_ALIGN,
        math.ceil(length / chunk_count),
    ):
        if candidate and math.ceil(length / candidate) == chunk_count:
            return candidate
    return None


def btree_offsets(shard: Shard) -> dict[int, set[int]]:
    offsets: dict[int, set[int]] = {}
    for page in shard.leaves:
        count = shard._u32(page + PAGE - 4) & 0xFFFF
        for i, key in enumerate(struct.unpack_from(f"<{count}I", shard.data, page)):
            offsets.setdefault(key, set()).add(shard._u32(page + (KEYS_PER_PAGE + i) * 4))
    return offsets


_read_btree_offsets = read_active_leaf_offsets


def unreachable_slots(package, wanted: set[int]) -> list[UnreachableSlot]:
    """Read-only check of texture slots the writer would repoint; collect every absent key/offset.

    Use the corrected QtsPackage slot map and each slot's own shard. Read only current B-tree
    metadata, never construct a writable Shard or save a package. Superseded slots with a live
    replacement are resolved by install_btree_slot_map before this comparison.
    """
    if not wanted.intersection(package.entries):
        return []
    slots = package.build_slot_map()
    trees: dict[Path, dict[int, set[int]]] = {}
    failures = []
    for asset in sorted(wanted.intersection(package.entries)):
        for slot in slots.get(asset, {}).values():
            path = Path(slot.shard_path)
            if path not in trees:
                trees[path] = read_active_leaf_offsets(path)
            key = slot.hash1 & 0xFFFFFFFF
            if slot.slot_offset not in trees[path].get(key, ()):
                failures.append(UnreachableSlot(path, key, slot.slot_offset))
    return failures





# Shards whose B-tree would not read, by path, with the reason: their slot map came from the stock
# scanner, which is right on a pristine shard but can be stale after a relocation. `build_patch`
# clears this before a run and logs each entry after it.
BTREE_FALLBACKS: dict[str, str] = {}


def resolve_btree_slot_map(package, slot_map: dict, *, live_slot_replacements=None) -> dict:
    """Resolve stale stock slot-map entries against the shard B-tree, like the game does.

    The stock scanner walks slot headers and can return a superseded copy of a relocated chunk,
    which would make a patcher re-run read the old Chinese data. A shard whose B-tree will not read
    keeps the stock map and is recorded in ``BTREE_FALLBACKS``.
    """
    from wxq_patch import qtsvfs

    if len(package.shard_paths) != 1:
        return slot_map
    path = package.shard_paths[0]
    if live_slot_replacements is not None:
        stock = [(fh, cid, slot.slot_offset, slot.hash1 & 0xFFFFFFFF)
                 for fh, chunks in slot_map.items() for cid, slot in chunks.items()]
        try:
            replacements = live_slot_replacements(path, stock)
        except (OSError, ValueError):
            pass  # Resolve ties and preserve B-tree diagnostics through the reference path.
        else:
            for row in replacements:
                slot_map[row[0]][row[1]] = qtsvfs.ChunkSlot(path, *row)
            return slot_map
    try:
        live = read_active_leaf_offsets(path)
    except Exception as error:  # noqa: BLE001 - keep the stock map, but say so (BTREE_FALLBACKS)
        BTREE_FALLBACKS[str(path)] = str(error) or type(error).__name__
        return slot_map
    stale = [(fh, cid) for fh, chunks in slot_map.items() for cid, slot in chunks.items()
             if slot.slot_offset not in live.get(slot.hash1 & 0xFFFFFFFF, ())]
    if stale:
        by_offset = {slot.slot_offset: slot for slot in qtsvfs.iter_chunk_slots(path)}
        for fh, cid in stale:
            old = slot_map[fh][cid]
            for offset in live.get(old.hash1 & 0xFFFFFFFF, ()):
                candidate = by_offset.get(offset)
                if candidate and candidate.file_hash == fh and candidate.chunk_id == cid:
                    slot_map[fh][cid] = candidate
                    break
    return slot_map


class PackageMutator:
    """Coordinated in-place mutation of a single-shard QtsVFS Package with verified commit."""

    def __init__(self, package_dir: Path) -> None:
        from wxq_patch.qtsvfs import QtsPackage

        import codec_backend

        self.package_dir = Path(package_dir)
        self.package = QtsPackage(self.package_dir)
        if len(self.package.shard_paths) != 1:
            raise RuntimeError(
                f"package {self.package.package_id}: expected 1 shard, got {len(self.package.shard_paths)}"
            )
        live = getattr(codec_backend.native_module(), "qts_live_replacements", None)
        self.slots = resolve_btree_slot_map(
            self.package, self.package.build_slot_map(), live_slot_replacements=live
        )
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
            import codec_backend

            staged = QtsPackage(self.package_dir)
            live = getattr(codec_backend.native_module(), "qts_live_replacements", None)
            staged_slots = resolve_btree_slot_map(
                staged, staged.build_slot_map(), live_slot_replacements=live
            )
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
