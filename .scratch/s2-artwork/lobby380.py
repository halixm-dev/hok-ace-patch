"""Draft the S2 (data 2.0.1.2) 380x120 button labels of UICommonRightBottom, in English and Indonesian.

The lobby's start button (UIPrefab/Libraries/CommonWidget/UICommonRightBottom) draws a second set of
standalone label textures, 380x120 ASTC 6x6, separate from the room's 445x120 set. The English art
here is this repo's 445x120 (or 372x102) art, cropped to its ink and fitted into 380x120. The
Indonesian art is drawn from that English art by id_labels.draw, with the maintainer's wording.

    .venv\\Scripts\\python.exe .scratch\\s2-artwork\\lobby380.py <out dir>
"""
from __future__ import annotations

import sys
from pathlib import Path

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent))
import id_labels  # noqa: E402

SPRITES = id_labels.SPRITES
READY = id_labels.READY
SIZE = (380, 120)

# 380x120 texture -> (art name, English source as (texture, name), Indonesian wording or None)
LOBBY = {
    "0D5816D5C8893667": ("start_game", ("4E751D4211046310", "start_game"), "MULAI GAME"),
    "23E4FDE27B9DCFF0": ("start_game", ("988BDA9FAB377FED", "start_game"), "MULAI GAME"),
    "DD01E765D992CE97": ("start_match", ("E7F2AF428543D390", "start_match"), "MULAI MATCH"),
    "7D5B53714F673C03": ("cancel_match", ("1729A03367A72F81", "cancel_match"), "BATALKAN MATCH"),
    "90CDCC9CD3CB160E": ("waiting_to_start", ("1B80ABF00287EAA2", "waiting_to_start"), "MENUNGGU MULAI"),
    "8415656372C8EA51": ("super_weekend", ("20CDDE5F32C8642D", "super_weekend"), None),
    "C2E3BF9ED1A0EC4C": ("waiting_for_players", ("56547E55F6B36DE7", "waiting_for_players"),
                         "MENUNGGU PEMAIN"),
    "774D6796B06C3444": ("start_training", ("90B9061A36D879C8", "start_training"), "MULAI LATIHAN"),
    "606D7D57EE71A525": ("battle_training", ("C596D1E6E63B9AF4", "battle_training"), "LATIHAN BATTLE"),
    "6436802F44F8FD1D": ("ready_up", ("D9CF45B5BB4572C7", "ready_up"), "SIAP"),
    "62F1DDD946B04CEB": ("confirm_choice", ("0256CEBD40F4574F", "confirm_choice"), "KONFIRMASI"),
    "B489EB914A8019A3": ("continue_game", (READY, "Image_1015699062"), "LANJUTKAN GAME"),
    "2AADE146401A9E14": ("cancel_ready", (READY, "Image_1065242058"), "BATAL SIAP"),
    "B7078959E7635A6B": ("rank_mismatch", (READY, "Image_1109572705"), "RANK TAK COCOK"),
    "D92BA85D36595AEF": ("matching", (READY, "Image_627570639"), "MENCARI"),
}


def fit(source: Image.Image, size: tuple[int, int] = SIZE, margin: int = 2) -> Image.Image:
    """<source>'s ink, scaled to fit <size> less <margin> on each side, centred, premultiplied."""
    ink = source.crop(source.getchannel("A").getbbox())
    width, height = size[0] - 2 * margin, size[1] - 2 * margin
    scale = min(width / ink.width, height / ink.height)
    scaled = ink.convert("RGBa").resize((round(ink.width * scale), round(ink.height * scale)),
                                        Image.LANCZOS).convert("RGBA")
    out = Image.new("RGBA", size, (0, 0, 0, 0))
    out.alpha_composite(scaled, ((size[0] - scaled.width) // 2, (size[1] - scaled.height) // 2))
    return out


def main() -> int:
    out = Path(sys.argv[1])
    for texture, (name, (src_texture, src_name), wording) in LOBBY.items():
        english = fit(Image.open(id_labels._english(src_texture, src_name)).convert("RGBA"))
        for code, art in (("en", english), ("id", id_labels.draw(wording, english) if wording else None)):
            if art is None:
                continue
            target = out / texture / "labels" / code / f"{name}.png"
            target.parent.mkdir(parents=True, exist_ok=True)
            art.save(target)
        print(texture, name, wording or "(English art)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
