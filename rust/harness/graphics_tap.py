"""Record ``tools/mobile_graphics`` for the Rust port (rust/MAP.md, wave 4).

Cases, each a line of ``<dir>/calls.jsonl`` (``{"fn", "args", "result"}``):

- ``layout``: ``astc_layout``, ``offset_layouts`` and ``label_rows`` over generated sizes;
- ``catalog_graphics``: the hashes each catalog's merged map carries, in order;
- ``texture``: every catalog edit, atlas label and label texture of each ``--layer``'s packages,
  as ``device_extensions.port_graphics`` calls it (``english_raw``, ``label_atlas``,
  ``label_texture``, with the device's sprite table and the Secret Technique title relayout), for
  each ``--catalog``; then the same call over its own output, which must keep it;
- ``bc7``: ``port_atlas`` and ``label_atlas`` with ``codec="bc7"`` on a BC7 copy of each regioned
  atlas (written under ``<work>/bc7``), and ``label_texture`` with ``codec="rgba32"``;
- ``align``: ``align_rows`` and ``splice_label`` on shifted and recut copies of whole-image edits.

A texture's bytes are read by ``qts_relocate.read_raw``; a result is its SHA-256 and length, None,
or the error. The ASTC encoder runs in one process in this order, so the replay must too.

    set HOK_CODECS=python & set HOK_ASTC_ENCODER=python
    .venv\\Scripts\\python.exe rust\\harness\\graphics_tap.py <dir> --work <scratch> --layer <game> ...
        --catalog resources\\catalog --catalog resources\\catalog_id
    cargo run --release -p hokace-core --example graphics_replay -- <dir>

Migration tooling, run by hand: the exe, the APK and ``tools/`` never import it.
"""
from __future__ import annotations

import argparse
import hashlib
import math
import os
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "tools"))
sys.path.insert(0, str(HERE))
sys.path.append(str(ROOT / "resources" / "runtime"))
os.environ.setdefault("HOK_CODECS", "python")
os.environ.setdefault("HOK_ASTC_ENCODER", "python")

import card_titles  # noqa: E402
import codec_backend  # noqa: E402
import mobile_graphics as mg  # noqa: E402
from engine_hooks import install_btree_slot_map  # noqa: E402
from qts_relocate import read_raw  # noqa: E402
from relocate_tap import Recorder, _run  # noqa: E402
from sprite_table import REGION_SPRITE_ASSETS, sprite_rects  # noqa: E402
from wxq_patch import adaptive, qtsvfs  # noqa: E402

BUILTIN = Path("WXQ_Data") / "Package" / "builtin"


def digest(value):
    if value is None:
        return None
    return {"sha256": hashlib.sha256(value).hexdigest(), "len": len(value)}


def _layouts(rec: Recorder) -> None:
    for width, height in ((32, 32), (568, 70), (372, 102), (1024, 1024), (1, 1), (13, 7), (404, 564), (0, 4)):
        for bx, by in mg.ASTC_FOOTPRINTS:
            size = math.ceil(width / bx) * math.ceil(height / by) * 16 if width and height else 0
            for raw_size in {size, size + 16, max(0, size - 16 * max(1, math.ceil(width / bx))), size * 2}:
                rec.write("layout", {"raw_size": raw_size, "width": width, "height": height},
                          {"astc": _run(lambda: mg.astc_layout(raw_size, width, height)),
                           "offset": _run(lambda: [list(x) for x in mg.offset_layouts(raw_size, width, height)])})
    for box in ([0, 0, 10, 10], [0, 5, 10, 5], [0, 20, 10, 80], [0, -5, 10, 300], [], None, [1, 2, 3, 4]):
        for height in (70, 100):
            graphic = {"label_box": box}
            rec.write("label_rows", {"graphic": graphic, "height": height},
                      _run(lambda: mg.label_rows(graphic, height)))


def _sprites(package, slots, texture: int, width: int, height: int, catalog_dir: Path):
    """``port_graphics.device_sprites``: the table, after the title relayout where it applies."""
    sprite_asset = REGION_SPRITE_ASSETS.get(texture)
    if sprite_asset is None or sprite_asset not in package.entries:
        return None, None

    def read(asset: int):
        return read_raw(package, slots, asset) if asset in package.entries else None

    table = read(sprite_asset)
    layout = card_titles.load_layout(catalog_dir) if texture == card_titles.TITLE_ATLAS else None
    relaid = None
    if layout is not None and table:
        jobs = card_titles.relayout(read, layout)
        if jobs is not None:
            relaid = sprite_asset in jobs
            table = jobs.get(sprite_asset, table)
    return (sprite_rects(table, width, height) if table else None), relaid


def _textures(rec: Recorder, layer: Path, catalog_dir: Path) -> list:
    catalog = adaptive.load_catalog(catalog_dir)
    graphics = mg.catalog_graphics(catalog.graphics)
    rec.write("catalog_graphics", {"catalog": str(catalog_dir)},
              {"ok": [f"{h:016X}" for h in graphics]})
    atlases = []
    for folder in sorted((layer / BUILTIN).iterdir(), key=lambda p: p.name):
        try:
            package = qtsvfs.QtsPackage(folder)
        except Exception:  # noqa: BLE001 - not a package
            continue
        wanted = [h for h in package.entries if h in graphics or h in mg.LABEL_ATLASES or h in mg.LABEL_TEXTURES]
        if not wanted:
            continue
        slots = package.build_slot_map()
        for file_hash in wanted:
            raw = read_raw(package, slots, file_hash)
            graphic = graphics.get(file_hash)
            sprites = relaid = None
            if graphic is None and file_hash in mg.LABEL_TEXTURES:
                kind = "label_texture"
                call = lambda raw: mg.label_texture(raw, f"{file_hash:016X}", catalog_dir)  # noqa: E731
            elif graphic is None:
                kind = "label_atlas"
                sprites, relaid = _sprites(package, slots, file_hash, *mg.LABEL_ATLASES[file_hash], catalog_dir)
                call = lambda raw: (mg.label_atlas(raw, f"{file_hash:016X}", catalog_dir, sprites)  # noqa: E731
                                    if sprites else None)
            else:
                kind = "english_raw"
                texture = int(graphic["hash"], 16)
                if texture in REGION_SPRITE_ASSETS:
                    sprites, relaid = _sprites(package, slots, texture, int(graphic["width"]), int(graphic["height"]),
                                               catalog_dir)
                call = lambda raw: mg.english_raw(raw, graphic, catalog_dir, sprites)  # noqa: E731
            if not raw:
                continue
            first = _run(lambda: digest(call(raw)))
            args = {"package": str(folder), "hash": f"{file_hash:016X}", "kind": kind, "catalog": str(catalog_dir),
                    "graphic": graphic, "sprites": None if sprites is None else {k: list(v) for k, v in sprites.items()},
                    "relaid": relaid, "input": digest(raw)}
            rec.write("texture", args, first)
            if graphic is not None and int(graphic["hash"], 16) in REGION_SPRITE_ASSETS and sprites:
                atlases.append((graphic, sprites, raw, catalog_dir))
            if kind == "label_atlas" and sprites:
                atlases.append((file_hash, sprites, raw, catalog_dir))
    return atlases


def _again(rec: Recorder, layer: Path, catalog_dir: Path) -> None:
    """Each call over its own output: a re-run must keep the bytes (or re-encode the same way)."""
    catalog = adaptive.load_catalog(catalog_dir)
    graphics = mg.catalog_graphics(catalog.graphics)
    for folder in sorted((layer / BUILTIN).iterdir(), key=lambda p: p.name):
        try:
            package = qtsvfs.QtsPackage(folder)
        except Exception:  # noqa: BLE001
            continue
        wanted = [h for h in package.entries if h in graphics or h in mg.LABEL_ATLASES or h in mg.LABEL_TEXTURES]
        if not wanted:
            continue
        slots = package.build_slot_map()
        for file_hash in wanted:
            graphic = graphics.get(file_hash)
            if graphic is not None and int(graphic["hash"], 16) not in REGION_SPRITE_ASSETS \
                    and not graphic["payload"].endswith(".assets"):
                continue
            raw = read_raw(package, slots, file_hash)
            if not raw:
                continue
            sprites = None
            if graphic is None and file_hash in mg.LABEL_TEXTURES:
                call = lambda raw: mg.label_texture(raw, f"{file_hash:016X}", catalog_dir)  # noqa: E731
            elif graphic is None:
                sprites, _ = _sprites(package, slots, file_hash, *mg.LABEL_ATLASES[file_hash], catalog_dir)
                call = lambda raw: (mg.label_atlas(raw, f"{file_hash:016X}", catalog_dir, sprites)  # noqa: E731
                                    if sprites else None)
            else:
                texture = int(graphic["hash"], 16)
                if texture in REGION_SPRITE_ASSETS:
                    sprites, _ = _sprites(package, slots, texture, int(graphic["width"]), int(graphic["height"]),
                                          catalog_dir)
                call = lambda raw: mg.english_raw(raw, graphic, catalog_dir, sprites)  # noqa: E731
            try:
                once = call(raw)
            except Exception:  # noqa: BLE001 - the first call's error is in the texture record
                continue
            if once is None:
                continue
            rec.write("again", {"package": str(folder), "hash": f"{file_hash:016X}", "catalog": str(catalog_dir),
                                "graphic": graphic,
                                "sprites": None if sprites is None else {k: list(v) for k, v in sprites.items()},
                                "input": digest(raw)},
                      {"once": digest(once), "twice": _run(lambda: digest(call(once)))})


def _bc7(rec: Recorder, work: Path, atlases: list) -> None:
    folder = work / "bc7"
    folder.mkdir(parents=True, exist_ok=True)
    # Any BC7 bytes serve as the PC atlas; the native encoder is only faster at making them.
    native = codec_backend._load_native()
    if native is not None:
        def encoder(block: bytes) -> bytes:
            return native.encode_bc7(block)[0]
    else:
        from bc7_mode6 import encode_block

        def encoder(block: bytes) -> bytes:
            return encode_block([tuple(block[i:i + 4]) for i in range(0, 64, 4)])
    for index, (graphic, sprites, raw, catalog_dir) in enumerate(atlases):
        if isinstance(graphic, int):
            width, height = mg.LABEL_ATLASES[graphic]
            name = f"{graphic:016X}"
        else:
            width, height, _fmt = mg._dimensions(graphic)
            name = graphic["hash"]
        rgba = codec_backend.decode_astc(raw, width, height, 4, 4)
        blocks = bytearray()
        for by in range(height // 4):
            for bx in range(width // 4):
                block = bytearray()
                for row in range(4):
                    at = ((by * 4 + row) * width + bx * 4) * 4
                    block += rgba[at:at + 16]
                blocks += encoder(bytes(block))
        path = folder / f"{index}-{name}.bc7"
        path.write_bytes(bytes(blocks))
        if isinstance(graphic, int):
            call = lambda data: mg.label_atlas(data, name, catalog_dir, sprites, codec="bc7")  # noqa: E731
        else:
            call = lambda data: mg.port_atlas(data, graphic, catalog_dir, sprites, codec="bc7")  # noqa: E731
        first = _run(lambda: digest(call(bytes(blocks))))
        rec.write("bc7", {"path": str(path), "hash": name, "catalog": str(catalog_dir),
                          "graphic": None if isinstance(graphic, int) else graphic,
                          "sprites": {k: list(v) for k, v in sprites.items()}}, first)
    for catalog_dir in {item[3] for item in atlases}:
        for texture, (width, height, _name) in mg.LABEL_TEXTURES.items():
            for size in (width * height * 4, width * height * 4 - 4):
                data = bytes(size)
                rec.write("rgba32", {"hash": f"{texture:016X}", "catalog": str(catalog_dir), "size": size},
                          _run(lambda: digest(mg.label_texture(data, f"{texture:016X}", catalog_dir, codec="rgba32"))))
            rec.write("rgba32", {"hash": f"{texture:016X}", "catalog": str(catalog_dir), "size": 16, "codec": "bc7"},
                      _run(lambda: digest(mg.label_texture(bytes(16), f"{texture:016X}", catalog_dir, codec="bc7"))))


def _align(rec: Recorder, work: Path, layer: Path, catalog_dir: Path) -> None:
    """``splice_label`` on whole-image edits whose device copy is shifted or recut by a block row."""
    catalog = adaptive.load_catalog(catalog_dir)
    folder = work / "align"
    folder.mkdir(parents=True, exist_ok=True)
    count = 0
    for graphic in catalog.graphics.values():
        if not graphic.get("label_box") or not graphic["payload"].endswith(".assets") or count >= 12:
            continue
        width, height, fmt = mg._dimensions(graphic)
        if not width or fmt not in mg.PC_FORMATS:
            continue
        try:
            rgba = mg.decode_pc(mg.payload_path(catalog_dir, graphic["payload"]).read_bytes(), width, height, fmt)
        except Exception:  # noqa: BLE001
            continue
        if len(rgba) != width * height * 4:
            continue
        count += 1
        stride = width * 4
        for shift in (0, 3, -2, 8):
            for extra in (4, -4, 8):
                device_height = height + extra
                image = bytearray(device_height * stride)
                for y in range(device_height):
                    source = min(max(y - shift, 0), height - 1)
                    image[y * stride:(y + 1) * stride] = rgba[source * stride:(source + 1) * stride]
                for bx, by in ((4, 4), (6, 6)):
                    tall = math.ceil(device_height / by) * by
                    padded = bytes(image) + bytes((tall - device_height) * stride)
                    encoded = mg.encode_astc(padded, width, tall, bx, by)
                    path = folder / f"{graphic['hash']}-{shift}-{extra}-{bx}.astc"
                    path.write_bytes(encoded)
                    rec.write("splice", {"path": str(path), "graphic": graphic, "catalog": str(catalog_dir),
                                         "width": width, "height": height, "fmt": fmt},
                              _run(lambda: digest(mg.splice_label(encoded, graphic, catalog_dir, width, height, fmt))))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("out", type=Path)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--layer", type=Path, action="append", required=True)
    parser.add_argument("--catalog", type=Path, action="append", required=True)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    args.work.mkdir(parents=True, exist_ok=True)
    # As `build_patch` does before it scans: a re-run reads the live chunks.
    install_btree_slot_map()
    rec = Recorder(args.out)
    _layouts(rec)
    atlases = []
    for catalog_dir in args.catalog:
        for layer in args.layer:
            atlases += _textures(rec, layer, catalog_dir)
            print(f"{layer} {catalog_dir.name}: {rec.count} calls", flush=True)
    for catalog_dir in args.catalog:
        _again(rec, args.layer[0], catalog_dir)
    _bc7(rec, args.work, atlases[:6])
    _align(rec, args.work, args.layer[0], args.catalog[0])
    print(f"{rec.count} calls recorded in {args.out / 'calls.jsonl'}")


if __name__ == "__main__":
    main()
