"""Backwards-compatibility facade for QtsVFS shard and B-tree helpers in ``package_mutation``."""
from __future__ import annotations

from package_mutation import (
    BTREE_FALLBACKS,
    CHUNK_ALIGN,
    FILE_GROWTH,
    KEYS_PER_PAGE,
    LEAF_TYPE,
    LZ4_CODECS,
    PAGE,
    WRITE_BLOCK,
    ZSTD_MAGIC,
    Shard,
    TreeFull,
    UnreachableSlot,
    _red_black,
    btree_offsets,
    chunk_size_for,
    read_active_leaf_offsets as _read_btree_offsets,
    read_asset_bytes,
    resolve_btree_slot_map,
    unreachable_slots,
)


def read_raw(package, slots, file_hash: int) -> bytes | None:
    """The asset's uncompressed bytes, or None when there are none to read."""
    return read_asset_bytes(package, slots, file_hash)
