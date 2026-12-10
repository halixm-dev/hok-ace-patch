"""Draft the S2 (data 2.0.1.2) start-button and ready-screen labels from the catalog's own renders.

S2 redrew the lobby and room button labels as 445x120 standalone textures (they were 372x102) and moved
four of them into the ready atlas at new sprite names. This scales each catalog render (or the repo's
approved cream art) by 120/102 into the new box, centred, with premultiplied alpha. WAITING FOR PLAYERS
is re-shaded row by row to the S2 label's grey, as the event art was re-shaded to its cream.

    .venv\\Scripts\\python.exe .scratch\\s2-artwork\\make_labels.py <S2 package 19 dir> <out dir>

<out dir> gets src/ (catalog renders) and the drafts laid out as resources/sprites/; copy them over after
review.
"""
from __future__ import annotations

import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tools"), str(ROOT / "app")]
sys.path.append(str(ROOT / "resources" / "runtime"))
from engine_hooks import install  # noqa: E402

install()
import mobile_graphics as mg  # noqa: E402
from PIL import Image  # noqa: E402
from qts_relocate import read_raw  # noqa: E402
from wxq_patch import adaptive  # noqa: E402
from wxq_patch.qtsvfs import QtsPackage  # noqa: E402

SPRITES = ROOT / "resources" / "sprites"
READY = 0xE86DF43167CA2143
NEW = (445, 120)

# S2 standalone texture -> (art name, source, re-shade to the S2 label's own colours)
LOOSE = {
    "4E751D4211046310": ("start_game", "Start_Game", False),       # 开始游戏
    "988BDA9FAB377FED": ("start_game", "cream", False),            # 开始游戏, warm event skin
    "E7F2AF428543D390": ("start_match", "Start_Match", False),     # 开始匹配
    "1729A03367A72F81": ("cancel_match", "Cancel_Match", False),   # 取消匹配
    "1B80ABF00287EAA2": ("waiting_to_start", "Waiting_to_Start", False),  # 等待开始
    "20CDDE5F32C8642D": ("super_weekend", "super_weekend", False),  # 超级周末
    "56547E55F6B36DE7": ("waiting_for_players", "E86D-Image_1220889440", True),  # 等待玩家, grey
    "90B9061A36D879C8": ("start_training", "Start_Training", False),  # 开始训练
    "C596D1E6E63B9AF4": ("battle_training", "Battle_Training", False),  # 对战特训
    "D9CF45B5BB4572C7": ("ready_up", "Ready_Up", False),           # 点击准备
    "0256CEBD40F4574F": ("confirm_choice", "E86D-Image_1585869273", False),  # 确认选择
}
# S2 ready-atlas sprite -> source (drawn at the sprite's own box)
ATLAS = {
    "Image_1015699062": "Continue_Game",   # 继续游戏 445x120
    "Image_1065242058": "E86D-Image_1489283173",  # 取消准备 CANCEL READY 445x120
    "Image_1109572705": "Rank_Mismatch",   # 段位不符 445x120, grey
    "Image_627570639": "Matching",         # 正在匹配 372x102
}


def _catalog_renders(out: Path) -> None:
    """Every 372x102 catalog label, and the ready atlas's three regions, as top-down PNGs."""
    for folder, code in (("catalog", "en"), ("catalog_id", "id")):
        cdir = ROOT / "resources" / folder
        graphics = mg.catalog_graphics(adaptive.load_catalog(cdir).graphics)
        for graphic in graphics.values():
            if (int(graphic.get("width", 0)), int(graphic.get("height", 0))) != (372, 102):
                continue
            payload = mg.payload_path(cdir, graphic["payload"]).read_bytes()
            buf, cursor = bytearray(372 * 102 * 4), 0
            for offset, length in graphic["patch_ranges"]:
                buf[offset:offset + length] = payload[cursor:cursor + length]
                cursor += length
            image = Image.frombytes("RGBA", (372, 102), bytes(buf)).transpose(Image.FLIP_TOP_BOTTOM)
            image.save(out / f"{code}-{graphic['label'].replace(' ', '_')}.png")
        graphic, side = graphics[READY], 1024
        payload = mg.payload_path(cdir, graphic["payload"]).read_bytes()
        english, cursor, blocks_x, stride = bytearray(side * side * 4), 0, side // 4, side * 4
        for offset, length in graphic["patch_ranges"]:
            first, count = offset // 16, length // 16
            strip = mg.decode_pc(payload[cursor:cursor + length], count * 4, 4, "bc7")
            cursor += length
            row0, col = (first // blocks_x) * 4, (first % blocks_x) * 4
            for row in range(4):
                start = (row0 + row) * stride + col * 4
                english[start:start + count * 16] = strip[row * count * 16:(row + 1) * count * 16]
        atlas = Image.frombytes("RGBA", (side, side), bytes(english)).transpose(Image.FLIP_TOP_BOTTOM)
        for region in graphic["regions"]:
            atlas.crop(tuple(region["box"])).save(out / f"{code}-E86D-{region['sprite']}.png")
    for code in ("en", "id"):
        Image.open(SPRITES / "A71C734D3EFAFBFF" / "labels" / code / "start_game.png").save(out / f"{code}-cream.png")
        Image.open(SPRITES / "C9F49510F2F67402" / "labels" / "Image_1495219937.png").save(
            out / f"{code}-super_weekend.png")


def _scaled(source: Image.Image, size: tuple[int, int]) -> Image.Image:
    """<source> scaled by height into <size>, centred, premultiplied so edges keep no dark fringe."""
    width, height = size
    if source.size == size:
        return source.copy()
    scaled_width = round(source.width * height / source.height)
    scaled = source.convert("RGBa").resize((scaled_width, height), Image.LANCZOS).convert("RGBA")
    out = Image.new("RGBA", size, (0, 0, 0, 0))
    out.alpha_composite(scaled, ((width - scaled_width) // 2, 0))
    return out


def _reshade(art: Image.Image, original: Image.Image) -> Image.Image:
    """<art> with each row's colour set to the mean of <original>'s solid pixels on that row (alpha kept)."""
    out = art.copy()
    px, src = out.load(), original.load()
    last = (128, 128, 128)
    means = []
    for y in range(original.height):
        solid = [src[x, y][:3] for x in range(original.width) if src[x, y][3] >= 200]
        if solid:
            last = tuple(sum(c[i] for c in solid) // len(solid) for i in range(3))
        means.append(last)
    for y in range(out.height):
        for x in range(out.width):
            alpha = px[x, y][3]
            if alpha:
                px[x, y] = means[y] + (alpha,)
    return out


def _clear_ring(image: Image.Image) -> Image.Image:
    """The outermost pixel ring made transparent, as every shipped label keeps it."""
    px = image.load()
    for x in range(image.width):
        for y in (0, image.height - 1):
            px[x, y] = (0, 0, 0, 0)
    for y in range(image.height):
        for x in (0, image.width - 1):
            px[x, y] = (0, 0, 0, 0)
    return image


def main() -> int:
    package_dir, out = Path(sys.argv[1]), Path(sys.argv[2])
    src = out / "src"
    src.mkdir(parents=True, exist_ok=True)
    _catalog_renders(src)
    package = QtsPackage(package_dir)
    slots = package.build_slot_map()
    for texture, (name, source, reshade) in LOOSE.items():
        for code in ("en", "id"):
            art = _scaled(Image.open(src / f"{code}-{source}.png").convert("RGBA"), NEW)
            if reshade:
                raw = read_raw(package, slots, int(texture, 16))
                original = Image.frombytes("RGBA", NEW, mg.decode_astc(raw, *NEW, 6, 6)).transpose(
                    Image.FLIP_TOP_BOTTOM)
                art = _reshade(art, original)
            target = out / texture / "labels" / code / f"{name}.png"
            target.parent.mkdir(parents=True, exist_ok=True)
            _clear_ring(art).save(target)
    sizes = {"Image_627570639": (372, 102)}
    for sprite, source in ATLAS.items():
        art = _scaled(Image.open(src / f"en-{source}.png").convert("RGBA"), sizes.get(sprite, NEW))
        target = out / f"{READY:016X}" / "labels" / f"{sprite}.png"
        target.parent.mkdir(parents=True, exist_ok=True)
        _clear_ring(art).save(target)
    print(f"drafts in {out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
