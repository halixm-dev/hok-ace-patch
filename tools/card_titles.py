"""Backwards-compatibility facade for Secret Technique title relayout in ``mobile_graphics`` (ADR 0009)."""
from __future__ import annotations

from mobile_graphics import (
    PIXELS_PER_UNIT,
    RECT_TRANSFORM_CLASS,
    SPRITE_CLASS,
    TITLE_LAYOUT_FILE as LAYOUT_FILE,
    _SerializedReader as _Reader,
    _guarded_relayout as _guarded,
    _move_title_box as _move_box,
    _move_title_index as _move_index,
    _move_title_sprites as _move_sprites,
    load_title_layout as load_layout,
    rect_size_at,
    relayout_titles as relayout,
    serialized_objects as objects,
    sprite_fields,
)
from sprite_table import TITLE_ATLAS

__all__ = [
    "LAYOUT_FILE",
    "PIXELS_PER_UNIT",
    "RECT_TRANSFORM_CLASS",
    "SPRITE_CLASS",
    "TITLE_ATLAS",
    "load_layout",
    "objects",
    "rect_size_at",
    "relayout",
    "sprite_fields",
]
