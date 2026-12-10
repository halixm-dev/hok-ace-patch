"""Draft the S2 (data 2.0.1.2) Career atlas labels from the catalog's own Career art.

S2 re-packed the Career atlas (13C19E4E4486B31C): the rank names left it, and four Chinese headers sit
at new sprite names. Each draft is built from the catalog's Career renders, as MY SKINS and TOTAL PROFIT
were (tools/research/atlas_sprites.py): white glyphs shaped by alpha, plus the big header cut from the
catalog's TOTAL ACHIEVEMENT POINTS.

    .venv\\Scripts\\python.exe .scratch\\s2-artwork\\career_labels.py <out dir>
"""
from __future__ import annotations

import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tools" / "research")]
import atlas_sprites as a  # noqa: E402
from PIL import Image  # noqa: E402


def _faces() -> dict[str, list[list[int]]]:
    """atlas_sprites' glyphs plus the line-1 letters of ACHIEVEMENT the new words need (C, E, H, M, V)."""
    faces = a.glyphs()
    source = a.english_region("achievement_points")
    for name, cols in {"C": (14, 24), "H": (23, 35), "E": (40, 51), "V": (50, 61), "M": (70, 83)}.items():
        faces[name] = a._alpha(source, a.LINE1_TOP, a.BAND, *cols)
    return faces


def _centred(piece: Image.Image, size: tuple[int, int], top: int | None = None) -> Image.Image:
    out = Image.new("RGBA", size, (255, 255, 255, 0))
    x = (size[0] - piece.width) // 2
    y = (size[1] - piece.height) // 2 if top is None else top
    out.alpha_composite(piece, (x, y))
    return out


def big_header() -> Image.Image:
    """ACHIEVEMENT / POINTS for the 489x188 header, cut from TOTAL ACHIEVEMENT POINTS and scaled up."""
    source = a.english_region("total_achievement_points")  # 463x135, two lines
    alpha = source.getchannel("A")
    split = 68  # line 1 ink ends on row 67, line 2 starts on row 69 (measured)
    line1 = source.crop((0, 0, source.width, split))
    columns = [max(alpha.getpixel((x, y)) for y in range(split)) for x in range(source.width)]
    ink = [x for x in range(source.width) if columns[x] > 30]
    # The widest run of empty columns inside line 1 is the space after TOTAL.
    gap_start = max((x for x in range(ink[0], ink[-1]) if columns[x] <= 30 and columns[x - 1] > 30),
                    key=lambda x: next(y for y in range(x, source.width) if columns[y] > 30) - x)
    start = next(x for x in range(gap_start, source.width) if columns[x] > 30) - 2
    word = line1.crop((start, 0, source.width, split))
    word = word.crop(word.getchannel("A").getbbox())
    points = source.crop((0, split, source.width, source.height))
    points = points.crop(points.getchannel("A").getbbox())
    gap = 8
    stack = Image.new("RGBA", (max(word.width, points.width), word.height + gap + points.height), (0, 0, 0, 0))
    stack.alpha_composite(word, ((stack.width - word.width) // 2, 0))
    stack.alpha_composite(points, ((stack.width - points.width) // 2, word.height + gap))
    size = (489, 188)
    scale = min((size[0] - 16) / stack.width, (size[1] - 16) / stack.height)
    stack = stack.convert("RGBa").resize((round(stack.width * scale), round(stack.height * scale)),
                                         Image.LANCZOS).convert("RGBA")
    return _centred(stack, size)


def main() -> int:
    out = Path(sys.argv[1]) / a.CAREER / "labels"
    out.mkdir(parents=True, exist_ok=True)
    faces = _faces()
    drafts = {
        # 成就点数, 120x46: the catalog's own ACHIEVEMENT POINTS (116x46), centred.
        "Image_1527400645": _centred(a.english_region("achievement_points"), (120, 46), 0),
        # 上榜棋手, 116x45: TOP over MY CHESSPLAYERS' own second line.
        "Image_819182928": None,
        # 藏品数量, 117x45: TOTAL / COLLECTION, set like TOTAL PROFIT.
        "Image_60939393": a.render_label([("TOTAL", 1), ("COLLECTION", 21)], (117, 45), faces),
        # 成就点数, the 489x188 header.
        "Image_191298207": big_header(),
    }
    top = a.render_label([("TOP", 1)], (116, 45), faces)
    chess = a.english_region("my_chessplayers").crop((1, 22, 116, 45))
    top.alpha_composite(chess, (0, 22))
    drafts["Image_819182928"] = top
    for name, image in drafts.items():
        image.save(out / f"{name}.png")
        print(name, image.size)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
