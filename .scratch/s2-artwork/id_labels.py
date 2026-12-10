"""Draw the S2 lobby and room button labels in Indonesian, in the English art's own style.

The catalog's Indonesian renders say English (bar MULAI GAME, which is drawn in a darker outlined
style). Each Indonesian label here is set in Barlow Condensed Bold, at the English label's fill
height, and coloured from the English art itself: a pixel takes the English fill colour at the same
row and the same relative position across the word, and the English label's dark lower-right edge is
redrawn under it. The wording is the maintainer's (2026-12-10).

    .venv\\Scripts\\python.exe .scratch\\s2-artwork\\id_labels.py <out dir>

<out dir> gets the drafts laid out as resources/sprites/; copy them over after review.
"""
from __future__ import annotations

import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parents[2]
SPRITES = ROOT / "resources" / "sprites"
FONT = ROOT / "resources" / "fonts" / "BarlowCondensed-Bold.ttf"
READY = "E86DF43167CA2143"
SUPERSAMPLE = 4

# (texture, art name) -> Indonesian wording. Art name is the LABEL_TEXTURES name or the atlas sprite.
WORDING = {
    ("4E751D4211046310", "start_game"): "MULAI GAME",
    ("988BDA9FAB377FED", "start_game"): "MULAI GAME",
    ("E7F2AF428543D390", "start_match"): "MULAI MATCH",
    ("1729A03367A72F81", "cancel_match"): "BATALKAN MATCH",
    ("1B80ABF00287EAA2", "waiting_to_start"): "MENUNGGU MULAI",
    ("56547E55F6B36DE7", "waiting_for_players"): "MENUNGGU PEMAIN",
    ("90B9061A36D879C8", "start_training"): "MULAI LATIHAN",
    ("C596D1E6E63B9AF4", "battle_training"): "LATIHAN BATTLE",
    ("D9CF45B5BB4572C7", "ready_up"): "SIAP",
    ("0256CEBD40F4574F", "confirm_choice"): "KONFIRMASI",
    (READY, "Image_1015699062"): "LANJUTKAN GAME",
    (READY, "Image_1065242058"): "BATAL SIAP",
    (READY, "Image_1109572705"): "RANK TAK COCOK",
    (READY, "Image_627570639"): "MENCARI",
}
# SUPER WEEKEND (20CDDE5F32C8642D) reads the same in Indonesian, so it keeps the English art.


def _english(texture: str, name: str) -> Path:
    loose = SPRITES / texture / "labels" / "en" / f"{name}.png"
    return loose if loose.is_file() else SPRITES / texture / "labels" / f"{name}.png"


def _luma(c: tuple[int, ...]) -> float:
    return 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]


def _measure(english: Image.Image) -> tuple[dict[int, list[tuple[int, tuple]]], tuple, tuple[int, int, int, int]]:
    """English fill pixels by row, its edge colour, and the fill's bounding box."""
    px = english.load()
    solid = [(x, y, px[x, y][:3]) for y in range(english.height) for x in range(english.width)
             if px[x, y][3] >= 240]
    mean = sum(_luma(c) for _x, _y, c in solid) / len(solid)
    edge = [c for _x, _y, c in solid if _luma(c) < mean * 0.62]
    fill = [(x, y, c) for x, y, c in solid if _luma(c) >= mean * 0.62]
    rows: dict[int, list[tuple[int, tuple]]] = {}
    for x, y, c in fill:
        rows.setdefault(y, []).append((x, c))
    shade = tuple(sum(c[i] for c in edge) // len(edge) for i in range(3)) if edge else (40, 48, 92)
    xs, ys = [x for x, _y, _c in fill], [y for _x, y, _c in fill]
    return rows, shade, (min(xs), min(ys), max(xs) + 1, max(ys) + 1)


def _mask(text: str, height: int, max_width: int) -> Image.Image:
    """<text>'s alpha, cap height <height>, squeezed horizontally to <max_width> if wider."""
    s = SUPERSAMPLE
    font = ImageFont.truetype(str(FONT), 100 * s)
    cap = font.getbbox("H")
    size = round(100 * s * height * s / (cap[3] - cap[1]))
    font = ImageFont.truetype(str(FONT), size)
    box = font.getbbox(text)
    canvas = Image.new("L", (box[2] - box[0] + 4 * s, box[3] - box[1] + 4 * s), 0)
    ImageDraw.Draw(canvas).text((2 * s - box[0], 2 * s - box[1]), text, font=font, fill=255)
    canvas = canvas.crop(canvas.getbbox())
    width = round(canvas.width / s)
    width = min(width, max_width)
    return canvas.resize((width, height), Image.LANCZOS)


def _field(english: Image.Image, floor: float) -> tuple[Image.Image, tuple[int, int, int, int]]:
    """The English fill's colour, smoothed and spread over its whole box, and the fill's box.

    Only bright interior pixels count (luma at least <floor>), so the dark edge and the antialiased
    rims never leak into the fill; a blur of colour times weight over the blur of weight fills the
    gaps between letters with the gradient around them.
    """
    px = english.load()
    weight = Image.new("L", english.size, 0)
    colour = Image.new("RGB", english.size, (0, 0, 0))
    wp, cp = weight.load(), colour.load()
    for y in range(english.height):
        for x in range(english.width):
            r, g, b, a = px[x, y]
            if a >= 250 and _luma((r, g, b)) >= floor:
                wp[x, y], cp[x, y] = 255, (r, g, b)
    box = weight.getbbox()
    radius = max(2, english.height // 24)
    w = weight.filter(ImageFilter.GaussianBlur(radius))
    c = colour.filter(ImageFilter.GaussianBlur(radius))
    out = Image.new("RGB", english.size)
    op, wl, cl = out.load(), w.load(), c.load()
    for y in range(english.height):
        for x in range(english.width):
            k = wl[x, y]
            op[x, y] = tuple(min(255, cl[x, y][i] * 255 // k) for i in range(3)) if k > 8 else (0, 0, 0)
    # Rows or columns the blur left empty take their nearest filled neighbour.
    for y in range(english.height):
        last = None
        for x in list(range(english.width)) + list(range(english.width - 1, -1, -1)):
            if wl[x, y] > 8:
                last = op[x, y]
            elif last is not None and op[x, y] == (0, 0, 0):
                op[x, y] = last
    return out, box


def draw(text: str, english: Image.Image) -> Image.Image:
    rows, shade, (x0, y0, x1, y1) = _measure(english)
    mean = sum(_luma(c) for row in rows.values() for _x, c in row) / sum(len(r) for r in rows.values())
    field, _box = _field(english, mean * 0.9)
    edge = max(1, round(english.height / 60))  # the English lower-right edge: 2 px at 120 tall
    mask = _mask(text, y1 - y0, english.width - 6 - edge)
    left = (english.width - mask.width - edge) // 2
    out = Image.new("RGBA", english.size, (0, 0, 0, 0))
    shadow = Image.new("RGBA", english.size, shade + (0,))
    sa = Image.new("L", english.size, 0)
    sa.paste(mask, (left + edge // 2, y0 + edge))
    shadow.putalpha(sa)
    out.alpha_composite(shadow)
    fill = Image.new("RGBA", english.size, (0, 0, 0, 0))
    fp, mp, fl = fill.load(), mask.load(), field.load()
    for j in range(mask.height):
        y = y0 + j
        for i in range(mask.width):
            a = mp[i, j]
            if a:
                sx = round(x0 + (x1 - 1 - x0) * i / max(1, mask.width - 1))
                fp[left + i, y] = fl[sx, y] + (a,)
    out.alpha_composite(fill)
    px = out.load()
    for x in range(out.width):  # the outermost ring stays clear, as on every shipped label
        px[x, 0] = px[x, out.height - 1] = (0, 0, 0, 0)
    for y in range(out.height):
        px[0, y] = px[out.width - 1, y] = (0, 0, 0, 0)
    return out


def main() -> int:
    out = Path(sys.argv[1])
    for (texture, name), text in WORDING.items():
        english = Image.open(_english(texture, name)).convert("RGBA")
        target = out / texture / "labels" / "id" / f"{name}.png"
        target.parent.mkdir(parents=True, exist_ok=True)
        draw(text, english).save(target)
        print(texture, name, text)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
