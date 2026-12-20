"""Port the catalog's English texture edits onto the Android ASTC textures.

The catalog payloads are PC-format data: BC7 (or raw RGBA32) blocks, sometimes a whole replacement
image and sometimes only the runs a Chinese label occupied. Android stores the same images as ASTC
inside Oodle-compressed chunks, so a payload can only be applied once the device texture has been
decompressed and its block footprint derived from the raw size.

Two payload families and five paths:

* a ``.blocks`` BC7 payload at the 4x4 footprint is ported block for block — BC7 and ASTC 4x4 both
  use 16-byte blocks on a 4x4 grid, so a PC byte range maps to the same byte range on the device;
* except a regioned atlas (``sprite_table.REGION_SPRITE_ASSETS``), whose mobile build may pack its
  sprites elsewhere: it is ported sprite by sprite at the device's own rects (``port_atlas``), and
  refused outright without them;
* a ``.blocks`` RGBA32 payload is pasted onto the decoded image and only the blocks it touches are
  re-encoded;
* a ``.assets`` payload replaces the whole image;
* a ``.assets`` payload whose device revision moved geometry is spliced: the two images are aligned,
  only the label's pixels are copied across, and only the blocks those pixels touch are re-encoded.

An atlas the catalog has no edit for at all (``LABEL_ATLASES``) carries only this repo's labels, drawn
at the device's sprite rects by ``label_atlas``. A standalone label the catalog has no edit for
(``LABEL_TEXTURES``) is replaced whole by this repo's art for the patch language, by ``label_texture``.

Both atlas functions also serve the PC edition (``codec="bc7"``, called by ``pc_catalog``): the same port
onto the installed game's BC7 atlas, re-encoding only the stale blocks with ``bc7_mode6`` and judging
them by ``BC7_MATCH_MEAN``. The default ``codec="astc"`` leaves the mobile path byte for byte as it was.

Nothing here raises for a texture it cannot handle: ``english_raw`` returns ``None`` and the caller
counts the texture as skipped. A silently skipped texture is far better than a failed patch run.
"""
from __future__ import annotations

import json
import math
import os
import struct
import sys
from dataclasses import dataclass, field
from functools import lru_cache
from pathlib import Path
from typing import Callable

import astc_encoder
import codec_backend

from block_scan import premultiplied_diff, stale_blocks
from languages import ENGLISH, for_catalog, payload_path
from sprite_table import LORD_ATLAS, REGION_SPRITE_ASSETS, SPRITE_ART, TITLE_ATLAS, sprite_rects

ASTC_FOOTPRINTS = [(4, 4), (5, 5), (6, 6), (8, 8), (10, 10), (12, 12)]
PC_FORMATS = ("bc7", "rgba32")
# The block formats a regioned atlas can be ported in: the mobile edition's and the PC edition's.
CODECS = ("astc", "bc7")
LOBBY_ATLAS = 0xC9F49510F2F67402


@dataclass
class AtlasTranslation:
    """Result of translating one regioned or label atlas."""

    result: bytes | None
    moved: dict[int, bytes] = field(default_factory=dict)
    dropped: bool = False

# Recovering a whole-image replacement whose device revision is a different size. A consumer build can
# re-cut the same art by a block row, which changes the raw size and makes `astc_layout` refuse it. The
# two images are still the same art though, so the label can be moved across once the alignment is
# measured. These bound the search and gate the result.
ALIGNMENT_SEARCH = 16      # px of vertical offset to try
ALIGNMENT_MAX_MEAN = 12.0  # mean per-pixel difference outside the label that still counts as same art
ALIGNMENT_MIN_GAIN = 0.75  # the winning offset must beat the median offset by this much to be believed
ALIGNMENT_STEP_X = 8       # sample every Nth pixel horizontally; the art differs in blocks, not pixels
ALIGNMENT_STEP_ROWS = 4    # and every Nth row vertically
# A label already carrying the English pixels measures ~3.5 once decoded; the Chinese one measures ~64.
# 12 sits well clear of both, so a re-run is recognised instead of being re-encoded.
LABEL_MATCH_MEAN = 12.0

# Six catalog entries carry no format/width/height, so their payloads could never be applied. All six
# are 159040-byte map banners of one family (no label_box, no capture_row, no footer_group), and
# 568 * 70 * 4 == 159040 exactly. The four with a review render decode to it at zero difference; the
# other two are inferred from the identical payload length and the same family, and are the only
# texture metadata here that is not pixel-verified.
# Keyed by graphic["hash"], which is the uppercase hex string the loaded catalog actually carries.
MISSING_METADATA: dict[str, tuple[str, int, int]] = {
    "04D47725DE379AD7": ("rgba32", 568, 70),
    "078D65B9906EAB4B": ("rgba32", 568, 70),
    "6A7F8C75A66ADE07": ("rgba32", 568, 70),
    "CAB4D44F77EE39BD": ("rgba32", 568, 70),
    "D2317B3C316126EE": ("rgba32", 568, 70),
    "EA2F803D955BE24F": ("rgba32", 568, 70),
}

# Catalog edits the mobile build carries under another asset hash. The three 404x564 effect-card band
# edits below exist in neither data layer under their own hash, yet package 15 holds exactly one
# uncatalogued card per edit whose band decodes to the band of a catalogued card sharing that edit's
# payload at a mean difference of 0.01-0.02 (the next-closest band in the census is 0.38, a blank band).
# A band edit is the same bytes for every card of its group, so the payload lands unchanged. Measured
# over all 1994 card textures of the 1.4.0.2 layer; `962747E1E5B73A93` is the Riverlands effect card
# Armed Power, whose band stayed Chinese.
DEVICE_REVISIONS: dict[int, int] = {
    0x962747E1E5B73A93: 0x884E0B4581F47CF7,  # Riverlands effect card (Armed Power)
    0xC71FEF8D6BE03BBF: 0x89C771ECFCDC7FBE,  # Sunset effect card
    0x29B6B1724CC28DE0: 0x197CC5393D16E3CB,  # Three Kingdoms effect card
    # S2 (2.0.1.2) card faction bands in Android package 15.
    # Central Plains
    0x02CB5850C1A091C2: 0x0C59E24233759210,
    0x0767A24BA42642B9: 0x0C59E24233759210,
    0x0FAF6D65EDF76117: 0x87E72EF93983B00B,
    0x1BE5FC8D48A5EEBF: 0xFFED55F7119BACC5,
    0x1D6D8BF224D6A6E0: 0xFFED55F7119BACC5,
    0x215D36EBE51E15D9: 0x0C59E24233759210,
    0x37F239DA33000E88: 0x20E162586CD0C14A,
    0x399D29534F1367A1: 0x03E46A7878720EAA,
    0x39EDBA9D27ADE52F: 0x0C59E24233759210,
    0x3CD743FC38D52A2E: 0x0C59E24233759210,
    0x3D6D492EC796BEBC: 0x963D929A8D0F5B48,
    0x47C69B2554781E57: 0x6DD34823A7E99791,
    0x4CCB1B61AE169613: 0xC22D875F8214ACAD,
    0x4EFA18EBE2247B59: 0x0C59E24233759210,
    0x512A67960E0B9D44: 0x231776AC8B92F8FE,
    0x56395F494B10D97B: 0xC76AD003588E69F1,
    0x57026F4C65A630DE: 0x70C0E3AB1A79BA19,
    0x5D636B8FF80205FD: 0x47530E679B681ED5,
    0x5D76D174565C3C26: 0x0C59E24233759210,
    0x65663B682484773A: 0x0C59E24233759210,
    0x7DFD2C8B96E36579: 0x0C59E24233759210,
    0x896B21B35D13E401: 0xFFED55F7119BACC5,
    0x920DB913234C2461: 0x0C59E24233759210,
    0x97EE767716B35F45: 0xFFED55F7119BACC5,
    0x985284E4E544A136: 0xD28DA0F9C3AAB70B,
    0x9C41A1091F23BEBB: 0x0C59E24233759210,
    0x9F34AF03A0A95571: 0x0C59E24233759210,
    0xA1A7F109B209BFBB: 0x0C59E24233759210,
    0xA89C7B1216696540: 0x4E2FD9802911F292,
    0xB0AA2572C03E2160: 0x0C59E24233759210,
    0xB5C24C217F8C1653: 0x70C0E3AB1A79BA19,
    0xB9966186077C8BD4: 0x0C59E24233759210,
    0xB9EEF245463473F7: 0xD42C6F7D88BDF18F,
    0xBDCD32899FC1523B: 0xFE3AEC8E31A8C7DC,
    0xBE199C7298097160: 0xFFED55F7119BACC5,
    0xBEB4F450C2BF6842: 0x4A40391F6A5DB8ED,
    0xCD9034753669C207: 0x20E162586CD0C14A,
    0xDD9E4EA99AC5F15B: 0x8F1DCE3726F6D585,
    0xE4C69A6FB28651DD: 0xDEE9624DCA61EAFF,
    0xEA0B68CA3F3D4198: 0x20E162586CD0C14A,
    0xF5512C6B66739159: 0xC60A27191D58D72B,
    # Mecha
    0xA6E559428D890910: 0x4881EA5249D51600,
    0xB6AE7DC368210431: 0x44FEED9A265AF448,
    # Riverlands
    0x2076C7B2C1EF0C20: 0x8FD564ACDDFEB97E,
    0x20EAB553559C90A1: 0x70FBEC7720E7F4C5,
    0x332B5DDE708D2F8C: 0x531EBFF49BEAEA26,
    0x437D1CFEDF1E28EC: 0x11FC277A923FAC68,
    0x56706A6A7D9E1F78: 0x13A1B8C3ADDC2DB1,
    0x7FB535793BFA588B: 0x9F300D17D32854E5,
    0x85CB2221C86F7153: 0xE77E8539B5E058CB,
    0x8D4DC6E9D3521D1B: 0x9F300D17D32854E5,
    0x99B8323D21B87CCF: 0xC99A8889E900C53B,
    0xA74B45BE060040AC: 0x884E0B4581F47CF7,
    0xACD13F866D8BDA54: 0x13A1B8C3ADDC2DB1,
    0xB5A9A5D56B3E0567: 0x7E41737C2B111FAE,
    0xC0F3E956C7521684: 0xA723CFDA30A30B88,
    0xD0B3D6B549CEE747: 0x9F300D17D32854E5,
    0xDB06B65ECCEE4E0C: 0x43FE5B7DE4601A0F,
    0xE027DD453BF64AF7: 0x884E0B4581F47CF7,
    0xE27133A86837727A: 0x8074D2D494A420C6,
    0xEEB3F41C22CA2B8E: 0xC6E72A3293DF8E20,
    0xF0F16445C164D1F7: 0x0ED1A92C8F03C37E,
    # Sunset
    0x0D29B7D9C1F054EB: 0x4053A00342448671,
    0x10AA1F70939576A2: 0x543F0503DE487A71,
    0x17392FB97F0E9FCB: 0xB02E8D8F8D39DDFD,
    0x1A23A3855A3B23B7: 0xB0AAC8D37AD93AA1,
    0x22321978FA409B2A: 0x512E7571E2E45C03,
    0x357E41555B8A80E7: 0xB7B2C15B27F11129,
    0x3885763013FFF0E2: 0xF25E12D7A2578B25,
    0x42331BA9529B855B: 0x89C771ECFCDC7FBE,
    0x548E542AB5D5D4B8: 0x38C9958182E37B33,
    0x62162A0DCF6AC13F: 0x158BF992FE885FC0,
    0xAD22E5BDFB6213CF: 0x89C771ECFCDC7FBE,
    0xCF15E55A5284D588: 0xF40D2DA2156DB830,
    0xD8E52348E29BAF5A: 0xF61FC299B0885EAB,
    0xDEF62958B314704A: 0xC3711786A4600DD4,
    0xEDD366EEED19417C: 0x6755D630BB6071E2,
    # The First Lands
    0x110A54270415C915: 0xC2DD24B95B71DACB,  # Daji
    0x2C8123D69630EF84: 0xE87496FE0CECBC6C,
    0x850B21E34C2637D1: 0xE87496FE0CECBC6C,
    0xA2DF7D73FE3AC141: 0xE87496FE0CECBC6C,
    0xB91CDC6734922455: 0xE87496FE0CECBC6C,
    0xC9AECCCCFF0FF05E: 0xE87496FE0CECBC6C,
    0xCB8C1854C3939CC6: 0xE87496FE0CECBC6C,
    0xD5B51BA1887233D3: 0xE87496FE0CECBC6C,
    0xDCF198E6119CFB74: 0xE87496FE0CECBC6C,
    # Three Kingdoms
    0x093309A3F1D23311: 0x7C9FA82F38C7AB9D,
    0x15BA7683C1137EF1: 0x3839A6647C07C336,
    0x1F9E5A22C0D02830: 0x441D3376907B7DE4,
    0x2019D41C4EFEC50E: 0x747A5F24462CA4F6,
    0x25BAAFCD8678067F: 0xC812F15572D660E7,
    0x2F049C150EB59BA7: 0x9DA14818A045518A,  # Lady Sun
    0x371725B1FA90A5C3: 0x086EFD93B4AE30E1,
    0x41D94F69B12D279B: 0xA63EF9B1F2CE7443,
    0x5118AD588D0C604A: 0xC963D995F163C527,
    0x6A50B92C24D2BFFE: 0x086EFD93B4AE30E1,
    0x7A735B84CC3B8496: 0x086EFD93B4AE30E1,
    0x95796FAB12754E99: 0x682C66546C26EB46,
    0x9DE74D3157B958C3: 0x086EFD93B4AE30E1,
    0xA7A28500F0E0CF92: 0x1977C0CFF09FB03D,
    0xC1C9A5EC2B42663E: 0xDEB0BA5CFDF3784E,
    0xD2AD3FBF622A8A0D: 0xBA21C94AF304AF98,
    0xD72A6B76BB8B90E4: 0x197CC5393D16E3CB,
    0xD822EE0EF49A6FDC: 0x80A6AC192E25492B,
    0xF5291101560CC4B3: 0x197CC5393D16E3CB,
    0xF68009427A418110: 0x96EB2DA2BDE0CA30,
    # Zhulu Plateau
    0x07083369C92A0A9B: 0x091E0F0F1720ACFD,
    0x17851988A3FCCA9A: 0x0907A5EA8E2D8378,
    0x45232AF65D147764: 0x729BBE12F1F32640,
    0x4E89240C00FA801E: 0x02780C41E5293373,
    0x5D2AEEB30A4A2081: 0x091E0F0F1720ACFD,
    0x5FC9E37D3EAA348F: 0xB1AEE43D40A3E84F,
    0x72838633DC3A3681: 0x58C88132E2237BA0,
    0x7B653DCF8D0CA83D: 0x750653437975F831,
    0x824969E501CF6D17: 0x87C651E910C7869B,
    0x97D44501DC75BAB3: 0xF6C83FEBFD9ABDD9,
    0x98CF5D3567F20BC7: 0x0907A5EA8E2D8378,
    0xB70CB3FAFB3CA368: 0x091E0F0F1720ACFD,
    0xC8755CDDAAC95D6F: 0xF779868EE4DD94DC,
    0xCDC6EA1703ED9265: 0x091E0F0F1720ACFD,
    0xE83F4F2097FA5372: 0x736A875FD4F41DAD,
    0xED40A77156B5C083: 0x9D736387745EC6F5,
    0xEDBA9493CDAD7761: 0x6C02F29A29A46CC8,
    0xEF68C92D898BC45F: 0x9E7F6AF9D3B74C8B,
    0xF1022AB5067487C7: 0x2732A6BB2B640B89,
    0xF7A109938348D261: 0x02780C41E5293373,
}

# A regioned atlas (``sprite_table.REGION_SPRITE_ASSETS``) is ported sprite by sprite at the device's own
# rects. This repo's art for it lives in resources/<SPRITE_ART>/<HASH>/, beside the catalogs: labels/
# holds renders for sprites the catalog never translated, restore/ the pristine crops of the sprites the
# old offset-for-offset port overwrote. Both are top-down RGBA PNGs at the sprite's own size, made by
# tools/research/atlas_sprites.py. A label is labels/<language code>/<sprite>.png for the patch language,
# else the English one, else the shared labels/<sprite>.png, which every language draws: the Career atlas's
# rank names and the Secret Technique card titles stay English in Indonesian too.
# Wording of each label render, by atlas then sprite. Free translations where the catalog has none,
# recorded here the way extra_text.OFFICIAL_FIXES records its own. The Career renders are hand-polished,
# and device-verified 2026-10-10 on the Career screen (Xiaomi M2007J3SG, Android 12, game data 1.5.0.1).
ATLAS_LABELS: dict[str, dict[str, str]] = {
    "13C19E4E4486B31C": {
        "Image_410780920": "MY SKINS",      # 我的皮肤, the Career switch's skin state; no catalog entry
        "Image_920603129": "TOTAL PROFIT",  # 总盈利; the catalog's text table says "Total profit"
        # S2 (data 2.0.1.2) re-packed this atlas: the rank names left it and these headers took new names.
        # Built from the catalog's own Career art (.scratch/s2-artwork/career_labels.py).
        "Image_1527400645": "ACHIEVEMENT POINTS",  # 成就点数, the catalog's own render
        "Image_819182928": "TOP CHESSPLAYERS",     # 上榜棋手; no catalog entry
        "Image_60939393": "TOTAL COLLECTION",      # 藏品数量; no catalog entry
        "Image_191298207": "ACHIEVEMENT POINTS",   # 成就点数, the 489x188 header, cut from the catalog's
                                                   # TOTAL ACHIEVEMENT POINTS and scaled
    },
    # LordSkillCardAtlas: the Secret Technique cards' baked titles, in capitals: the English catalog's
    # name for the card, or the user's own name for it (2026-11-11), which terminology.CARD_NAMES also
    # gives the card's text. Font renders (Barlow Condensed Bold, black with a grey edge like the
    # Chinese art; the six bevelled ones also carry its gold top highlight), sized to fill the box.
    "0B4DA7A85D27E87A": {
        "Image_608660137": "SYMPHONY OF TIDES",               # 潮汐的交响
        "Image_1014755469": "ETERNAL TIME LOOP",              # 永恒时之回环
        "Image_619949291": "SUPER GACHA MACHINE",             # 超级扭蛋机
        "Image_336894947": "HARNESS MOMENTUM",                # 驭势
        "Image_1654187633": "ULTIMATE TREASURE IS HERE",      # 终极宝藏正是在下
        "Image_15320793": "PARANORMAL DETECTION MOD",         # 灵异探测大改装
        "Image_1758425074": "MAGICAL DEERIE: RESONANCE",      # 神奇小鹿·共鸣
        "Image_963511269": "MYRIAD MIRRORS",                  # 万镜
        "Image_1771257742": "MAGICAL DEERIE: HEAVY ARMOR",    # 神奇小鹿·重装
        "Image_292161172": "MAGICAL DEERIE: DEVOTION",        # 神奇小鹿·奉献
        "Image_51264393": "MAGICAL DEERIE: TWIN",             # 神奇小鹿·双生
        "Image_640166584": "MAGICAL DEERIE: TAUNT",           # 神奇小鹿·嘲讽
        "Image_1172291315": "DEEP FREEZE",                    # 深度冻结
        "Image_1145440144": "GRACEFUL STEPS: AFTERGLOW",      # 翩跹舞步·余韵
        "Image_347002481": "GRACEFUL STEPS: CHARGE",          # 翩跹舞步·蓄势
        "Image_35289587": "GRACEFUL STEPS: EVOLUTION",        # 翩跹舞步·进化
        "Image_294352053": "WEAPON MODIFICATION",             # 武器改造
        "Image_556948639": "GRACEFUL STEPS: REBIRTH",         # 翩跹舞步·新生
        "Image_578928937": "GRACEFUL STEPS: FLOW",            # 翩跹舞步·流动
        "Image_227256137": "BUNNY'S BLESSING",                # 小菟送福
        "Image_1183072799": "PUFFERFISH BACKPACK",            # 河豚书包
        "Image_123291907": "CONSTRUCT UPGRADE",               # 构筑升级
        "Image_1895375504": "DREAM ILLUSION",                 # 如梦似幻
        "Image_1416583751": "MAKE IT MY WAY",                 # 为我所用
        "Image_1003624714": "MOMENT OF SANCTIFICATION",       # 封神一瞬
        # S2 (data 2.0.1.2) dropped 灵感爆发 (Image_1621483037, INSPIRATION BURST) and put this title in
        # its slot; the catalog's name for the card.
        "Image_1554394989": "TAOTIE APOCALYPSE",              # 饕餮灭世
        "Image_1012260797": "FATE'S FAVOR",                   # 命运馈赠
        "Image_13884294": "HEART'S GRAVITY",                  # 心之引力
        "Image_2140060307": "ULTIMATE DECREE",                # 至高决策
        "Image_68423477": "FRIENDS GALORE",                   # 朋友多多
        "Image_753932360": "TIME LOOP",                       # 时之回环
        "Image_115131202": "JING HONG DIAO",                  # 惊鸿调
    },
    # The lobby atlas (UIResources/Lobby): the Super Weekend states of the start button's label
    # (UILobbyClass textStatus, SetSimilarSpriteByIndex 2 and 3), which the catalog's two regions on this
    # atlas do not cover. The event's steady label is the warm 开始游戏 twin of LABEL_TEXTURES' A71C (the
    # same art, mean difference about 5 levels), so it draws that approved art per language (en START
    # GAME, id MULAI GAME); 超级周末 flashes in on login, Super Weekend in both catalogs. Measured on the
    # Redmi, game data 1.11.0.2, 2026-11-21.
    "C9F49510F2F67402": {
        "Image_2023783232": "START GAME",     # 开始游戏 (UILobbyClassTextStatus.StartPlayTwo); id: MULAI GAME
        "Image_1495219937": "SUPER WEEKEND",  # 超级周末 (UILobbyClassTextStatus.SuperWeekends)
    },
    # The ready atlas (CANCEL READY / WAITING FOR PLAYERS): 1.11.0.2 put the same 超级周末 sprite where
    # CONFIRM CHOICE was (608,106)-(980,208), so the old offset port's damage lies under it. Drawing the
    # lobby's SUPER WEEKEND over its whole box gives clean and damaged input the same result.
    # S2 (data 2.0.1.2) re-packed this atlas and moved four room labels into it at new names and sizes
    # (UIRoomRightBottom's textStatus). Each draws the catalog's own render of the label, scaled by height
    # into the S2 box (.scratch/s2-artwork/make_labels.py); RANK MISMATCH stays grey like its Chinese.
    "E86DF43167CA2143": {
        "Image_1495219937": "SUPER WEEKEND",  # 超级周末, the same art as the lobby atlas's (mean diff 8)
        "Image_1015699062": "CONTINUE GAME",  # 继续游戏, 445x120
        "Image_1065242058": "CANCEL READY",   # 取消准备, 445x120
        "Image_1109572705": "RANK MISMATCH",  # 段位不符, 445x120, grey
        "Image_627570639": "MATCHING",        # 正在匹配, 372x102
    },
    # LordAtlas (UIResources/Lord/Atlas/LordAtlas): the chessplayer detail panel's UILordSkinEffectItem
    # draws its feature banners as baked 162x36 sprites, not Text. English wording is title-cased from
    # the catalog's feature terms; the id comments give the Indonesian wording (art files are per
    # language under labels/<code>/).
    "8DDCE9D259B27700": {
        "Image_1310516559": "Exclusive Idle Animation",        # 专属待机动作; id: Animasi Diam Eksklusif
        "Image_1883375307": "Exclusive Teleport Effect",       # 专属传送特效; id: Efek Teleportasi Eksklusif
        "Image_1974095627": "Exclusive Attack Effect",         # 专属攻击特效; id: Efek Serangan Eksklusif
        "Image_2136035583": "Exclusive Elimination Effect",    # 专属淘汰特效; id: Efek Eliminasi Eksklusif
        "Image_281667103": "Exclusive Pre-Battle Performance", # 专属备战演出; id: Penampilan Pra-Pertempuran Eksklusif
    },
}
# Labels whose colour is not their atlas's usual one (atlas_sprites labels --check): grey on the cream
# ready atlas, and the Career header that keeps the catalog's own blue shading instead of plain white.
GREY_LABELS = {"Image_1109572705"}
SHADED_LABELS = {"Image_191298207"}
LABEL_PASSES = 4  # redraws label_atlas allows before it returns what it has
LABEL_ATLASES: dict[int, tuple[int, int]] = {
    TITLE_ATLAS: (1024, 1024),  # UIResources/CardComponent/LordSkillCard/Atlas/LordSkillCardAtlas
    LORD_ATLAS: (1024, 1024),   # UIResources/Lord/Atlas/LordAtlas, baked skin-feature labels
}
# A standalone label texture the catalog has no edit for: the whole image is this repo's art
# (``label_texture``). Unlike the atlas labels it is drawn per language: the art is
# resources/<SPRITE_ART>/<HASH>/labels/<language code>/<name>.png, top-down RGBA at the texture's own
# size, and a language with no art of its own draws the English one. Hash -> (width, height, name).
# Keep in sync with LABEL_TEXTURES in rust/hokace/core/src/mobile_graphics.rs.
LABEL_TEXTURES: dict[int, tuple[int, int, str]] = {
    # 开始游戏 on the Super Weekend skin of the lobby's start button (package 19, UIResources/GameCenter;
    # phone data 1.10.1.2 on, PC 1.11.0.2). A warm-tinted twin of the catalog's START GAME
    # `863114A42F12EF76`, not a revision of it (57 % of alpha values equal), so not a DEVICE_REVISIONS
    # alias. Art: the catalog's START GAME / MULAI GAME re-shaded row by row to the event label's colours,
    # approved by the user 2026-11-21 (docs/features/texture-translation.md, event start button).
    0xA71C734D3EFAFBFF: (372, 102, "start_game"),
    # S2 (data 2.0.1.2) redrew the lobby and room button labels at 445x120 (ASTC 6x6, UIResources/
    # GameCenter, package 19) under new hashes, so the catalog's ten 372x102 edits no longer exist on the
    # phone. Each draws the catalog's own render of the same label scaled by height into the new size
    # (.scratch/s2-artwork/make_labels.py); only START GAME has Indonesian art of its own (MULAI GAME).
    0x4E751D4211046310: (445, 120, "start_game"),           # 开始游戏
    0x988BDA9FAB377FED: (445, 120, "start_game"),           # 开始游戏, the warm event skin (A71C's art)
    0xE7F2AF428543D390: (445, 120, "start_match"),          # 开始匹配
    0x1729A03367A72F81: (445, 120, "cancel_match"),         # 取消匹配
    0x1B80ABF00287EAA2: (445, 120, "waiting_to_start"),     # 等待开始
    0x20CDDE5F32C8642D: (445, 120, "super_weekend"),        # 超级周末
    0x56547E55F6B36DE7: (445, 120, "waiting_for_players"),  # 等待玩家, re-shaded to its grey
    0x90B9061A36D879C8: (445, 120, "start_training"),       # 开始训练
    0xC596D1E6E63B9AF4: (445, 120, "battle_training"),      # 对战特训
    0xD9CF45B5BB4572C7: (445, 120, "ready_up"),             # 点击准备
    0x0256CEBD40F4574F: (445, 120, "confirm_choice"),       # 确认选择
    # S2's lobby start button (UICommonRightBottom) draws its own 380x120 set of the same labels.
    0x0D5816D5C8893667: (380, 120, "start_game"),           # 开始游戏
    0x23E4FDE27B9DCFF0: (380, 120, "start_game"),           # 开始游戏, warm event skin
    0xDD01E765D992CE97: (380, 120, "start_match"),          # 开始匹配
    0x7D5B53714F673C03: (380, 120, "cancel_match"),         # 取消匹配
    0x90CDCC9CD3CB160E: (380, 120, "waiting_to_start"),     # 等待开始
    0x8415656372C8EA51: (380, 120, "super_weekend"),        # 超级周末
    0xC2E3BF9ED1A0EC4C: (380, 120, "waiting_for_players"),  # 等待玩家, grey
    0x774D6796B06C3444: (380, 120, "start_training"),       # 开始训练
    0x606D7D57EE71A525: (380, 120, "battle_training"),      # 对战特训
    0x6436802F44F8FD1D: (380, 120, "ready_up"),             # 点击准备
    0x62F1DDD946B04CEB: (380, 120, "confirm_choice"),       # 确认选择
    0xB489EB914A8019A3: (380, 120, "continue_game"),        # 继续游戏
    0x2AADE146401A9E14: (380, 120, "cancel_ready"),         # 取消准备
    0xB7078959E7635A6B: (380, 120, "rank_mismatch"),        # 段位不符, grey
    0xD92BA85D36595AEF: (380, 120, "matching"),             # 正在匹配
}
# A ``label_texture`` texture whose decoded pixels are within this many levels per channel of the art's
# own encode is already drawn (another process's encode of the same art measured at most 1).
LABEL_TEXTURE_KEEP = 2
# A block whose decoded pixels already show the target within this mean premultiplied difference is left
# alone: that keeps an untouched pristine block's own bytes and spares a re-run re-encoding a lossy decode
# of itself. Measured on the Career atlas, the first run leaves 4350 (today's layout) to 7091 (10-03) of
# ~9800 candidate blocks to re-encode, with no gap in the distribution at the threshold; about 1500 blocks
# stay above it after encoding (ASTC cannot get closer than a mean of 25 to some glyph edges) and are
# re-encoded on every run, which is byte-identical only because the encoder is deterministic for the same
# input on the same platform.
BLOCK_MATCH_MEAN = 6.0
# The same measure for a BC7 block (`codec="bc7"`, the PC edition). BC7 holds anti-aliased label edges
# over transparency less closely: on the Secret Technique title atlas about 2600 blocks stayed above 6
# with both encoders `bc7_mode6` tries (median 7.5, worst 13.9, 2026-11-20), and each re-run re-encoded
# them. This sits just above that worst, so a block the encoder already wrote is left alone.
BC7_MATCH_MEAN = 14.0
# A restoration crop is used only while the device's copy of the sprite, outside the blocks the old port
# wrote, still matches it this closely. The same art re-encoded at another block phase measured <= 5.3.
RESTORE_MATCH_MEAN = 12.0

# Repeated label strips are small. Bound retained pixels to 2 MiB, plus encoded
# bytes and Python overhead; full images keep the uncached native path.
ASTC_CACHE_MAX_INPUT = 4096
ASTC_CACHE_ENTRIES = 512
# Encoder worker threads per context. Each block is still encoded with the same
# settings; the full audited call sequence is byte-identical at 1-12 threads.
ASTC_THREADS = max(1, os.cpu_count() or 1)

# The ASTC encoder: "native" requires the Rust extension (`crates/hok_astc`, byte for byte with the
# wheel on Windows, ADR-026), "python" forces the `astc_encoder` wheel; unset, native when it loads,
# else the wheel. Checks set it so no fallback passes. The Android app installs its ARM64 `hok_astc`
# wheel too, so the phone gets the Windows bytes; its device cycle is pending.
ASTC_ENCODER_ENV = "HOK_ASTC_ENCODER"
_astc_backend: dict = {}  # "name", and "encoder" for native; resolved once by `astc_backend_name`
_contexts: dict[tuple[int, int], astc_encoder.ASTCContext] = {}


def catalog_graphics(graphics: dict[int, dict]) -> dict[int, dict]:
    """<graphics> plus each edit's device revision, keyed by the hash the device carries it under."""
    merged = dict(graphics)
    for device_hash, catalog_hash in DEVICE_REVISIONS.items():
        if catalog_hash in graphics:
            merged.setdefault(device_hash, graphics[catalog_hash])
    return merged


def oodle_stored(raw: bytes, decoder_type: int = 0x0C) -> bytes:
    """Wrap <raw> as uncompressed Oodle blocks (header 0xCC = reset + raw + magic nibble).

    No Oodle compressor exists for Python, only ooz's decompressor, and the game accepts stored
    blocks, so a relocated chunk keeps the container the shard expects without being recompressed.
    """
    return codec_backend.oodle_stored(raw, decoder_type)


def oodle_decompress(payload: bytes, raw_size: int) -> bytes:
    return codec_backend.oodle_decompress(payload, raw_size)


def astc_layout(raw_size: int, width: int, height: int) -> tuple[int, int] | None:
    """The ASTC block footprint that makes <raw_size> bytes hold a <width>x<height> image."""
    for bx, by in ASTC_FOOTPRINTS:
        if math.ceil(width / bx) * math.ceil(height / by) * 16 == raw_size:
            return bx, by
    return None


def label_rows(graphic: dict, height: int) -> tuple[int, int] | None:
    """The label's row range in the decoded payload buffer.

    ``label_box`` is stated in display order (top-down) like the review renders, while the payload
    buffer is bottom-up, so the box has to be mirrored to index it. Cropping the payload at the raw
    ``label_box`` rows returns a blank band; mirroring first returns the text.
    """
    box = graphic.get("label_box")
    if not box:
        return None
    top, bottom = height - box[3], height - box[1]
    if top >= bottom or top < 0:
        return None
    return top, bottom


def offset_layouts(raw_size: int, width: int, height: int) -> list[tuple[int, int, int]]:
    """(device_height, bx, by) whose blocks fill <raw_size> at the catalog's width.

    The block count pins the geometry to within a block, so this returns the band's tallest height:
    every height in the band covers the same block grid, so they share one decode and one encode and
    the choice between them cannot change the output bytes.
    """
    layouts = []
    for bx, by in ASTC_FOOTPRINTS:
        blocks_x = math.ceil(width / bx)
        if not blocks_x or raw_size % (blocks_x * 16):
            continue
        blocks_y = raw_size // (blocks_x * 16)
        tallest, lowest = blocks_y * by, (blocks_y - 1) * by + 1
        if lowest - ALIGNMENT_SEARCH <= height <= tallest + ALIGNMENT_SEARCH:
            layouts.append((tallest, bx, by))
    return layouts


def row_diff(left: bytes, right: bytes, width: int, left_row: int, right_row: int) -> float:
    """Mean absolute difference between two rows, sampled. Alpha is skipped: it is flat here."""
    left_at, right_at = left_row * width * 4, right_row * width * 4
    total = count = 0
    for x in range(0, width * 4, ALIGNMENT_STEP_X * 4):
        for channel in (0, 1, 2):
            total += abs(left[left_at + x + channel] - right[right_at + x + channel])
            count += 1
    return total / count


def align_rows(catalog_rgba: bytes, device_rgba: bytes, width: int, catalog_height: int,
               device_height: int, rows: tuple[int, int]) -> int | None:
    """The offset putting the catalog image's row y at the device's row y+offset, or None.

    BC7 on the PC and ASTC on the device never decode the same source to identical pixels, so the
    overlap is compared and the winner must both stay under ``ALIGNMENT_MAX_MEAN`` and dip well below
    the median offset. Unrelated art, or the wrong block footprint, scores flat and is refused.
    """
    scored: list[tuple[int, float]] = []
    # The label is the one place the two images are expected to differ, so it is left out. The rows
    # compared do not depend on the offset, so they are picked once.
    compared = list(range(0, rows[0], ALIGNMENT_STEP_ROWS)) + \
        list(range(rows[1], catalog_height, ALIGNMENT_STEP_ROWS))
    for offset in range(-ALIGNMENT_SEARCH, ALIGNMENT_SEARCH + 1):
        total = count = 0.0
        for y in compared:
            target = y + offset
            if 0 <= target < device_height:
                total += row_diff(catalog_rgba, device_rgba, width, y, target)
                count += 1
        scored.append((offset, total / count if count else math.inf))
    usable = [item for item in scored if item[1] != math.inf]
    if not usable:
        return None
    best = min(usable, key=lambda item: item[1])
    median = sorted(value for _, value in usable)[len(usable) // 2]
    if best[1] > ALIGNMENT_MAX_MEAN or best[1] > ALIGNMENT_MIN_GAIN * median:
        return None
    return best[0]


def label_diff(catalog_rgba: bytes, device_rgba: bytes, width: int, device_height: int,
               rows: tuple[int, int], box: list[int], offset: int) -> float | None:
    """Mean absolute difference between the catalog's label and the device's, or None if it does not fit."""
    stride = width * 4
    left = box[0] * 4
    length = (box[2] - box[0]) * 4
    total = count = 0
    for y in range(rows[0], rows[1], 2):
        target = y + offset
        if not 0 <= target < device_height:
            return None
        source_at, target_at = y * stride + left, target * stride + left
        for x in range(0, length, ALIGNMENT_STEP_X * 4):
            for channel in (0, 1, 2):
                total += abs(catalog_rgba[source_at + x + channel]
                             - device_rgba[target_at + x + channel])
                count += 1
    return total / count if count else None


def splice_label(mobile_raw: bytes, graphic: dict, catalog: Path, width: int, height: int,
                 fmt: str) -> bytes | None:
    """Land <graphic>'s label on a device texture whose geometry moved, or return None.

    Used when the device revision no longer matches the catalog's recorded size, which is a rejection
    for a whole-image replacement. The art is still the same art, so rather than rescaling the payload
    -- which would resample every glyph -- this finds the alignment between the two images and copies
    only the ``label_box`` pixels across, then re-encodes just the blocks that touch. Every other byte
    of the device texture, including any art the mobile build genuinely re-drew, is left alone.
    """
    rows = label_rows(graphic, height)
    if rows is None:
        return None
    box = graphic["label_box"]
    payload = payload_path(catalog, graphic["payload"]).read_bytes()
    catalog_rgba = decode_pc(payload, width, height, fmt)
    for device_height, bx, by in offset_layouts(len(mobile_raw), width, height):
        device_rgba = bytearray(decode_astc(mobile_raw, width, device_height, bx, by))
        offset = align_rows(bytes(catalog_rgba), bytes(device_rgba), width, height, device_height, rows)
        if offset is None:
            continue
        existing = label_diff(catalog_rgba, bytes(device_rgba), width, device_height, rows, box, offset)
        if existing is not None and existing <= LABEL_MATCH_MEAN:
            # Already spliced. Returning the bytes untouched keeps a re-run idempotent: re-encoding the
            # same region from a lossy decode would perturb the blocks along the label's edge.
            return mobile_raw
        touched: set[tuple[int, int]] = set()
        stride = width * 4
        for y in range(rows[0], rows[1]):
            target = y + offset
            if not 0 <= target < device_height:
                return None
            source_at, target_at = y * stride + box[0] * 4, target * stride + box[0] * 4
            length = (box[2] - box[0]) * 4
            device_rgba[target_at:target_at + length] = catalog_rgba[source_at:source_at + length]
            for x in range(box[0], box[2], bx):
                touched.add((x // bx, target // by))
        encoded = encode_astc(bytes(device_rgba), width, device_height, bx, by)
        blocks_x = math.ceil(width / bx)
        out = bytearray(mobile_raw)
        for block_x, block_y in touched:
            at = (block_y * blocks_x + block_x) * 16
            out[at:at + 16] = encoded[at:at + 16]
        return bytes(out)
    return None


def _context(bx: int, by: int) -> astc_encoder.ASTCContext:
    if (bx, by) not in _contexts:
        config = astc_encoder.ASTCConfig(astc_encoder.ASTCProfile.LDR, bx, by, 1, 85)
        _contexts[(bx, by)] = astc_encoder.ASTCContext(config, ASTC_THREADS)
    return _contexts[(bx, by)]


def encode_astc(rgba: bytes, width: int, height: int, bx: int, by: int) -> bytes:
    """Encode with unchanged settings, reusing only small exact-input results."""
    if len(rgba) <= ASTC_CACHE_MAX_INPUT:
        return _encode_astc_cached(rgba, width, height, bx, by)
    return _encode_astc(rgba, width, height, bx, by)


@lru_cache(maxsize=ASTC_CACHE_ENTRIES)
def _encode_astc_cached(rgba: bytes, width: int, height: int, bx: int, by: int) -> bytes:
    # Pixel bytes and all geometry are in the key; no package or catalog state.
    return _encode_astc(rgba, width, height, bx, by)


def _encode_astc(rgba: bytes, width: int, height: int, bx: int, by: int) -> bytes:
    if astc_backend_name() == "native":
        return _astc_backend["encoder"].encode(rgba, width, height, bx, by)
    image = astc_encoder.ASTCImage(astc_encoder.ASTCType.U8, width, height, 1, rgba)
    return _context(bx, by).compress(image, astc_encoder.ASTCSwizzle())


def astc_backend_name() -> str:
    """The encoder `encode_astc` runs, chosen once: `ASTC_ENCODER_ENV` if set, else native when it
    loads. "native" set and the extension absent raises, so a check that names it never passes on
    the wheel."""
    if not _astc_backend:
        from engine_hooks import load_native_extension

        wanted = os.environ.get(ASTC_ENCODER_ENV, "").strip().lower()
        if wanted not in ("", "native", "python"):
            raise ValueError(f"{ASTC_ENCODER_ENV}={wanted!r}: expected native or python")
        module = None if wanted == "python" else load_native_extension("hok_astc")
        if wanted == "native" and module is None:
            raise RuntimeError("the native ASTC encoder (hok_astc) is not built")
        if module is None:
            _astc_backend["name"] = "python"
        else:
            _astc_backend["name"], _astc_backend["encoder"] = "native", module.Encoder(ASTC_THREADS)
    return _astc_backend["name"]


def decode_pc(raw: bytes, width: int, height: int, fmt: str) -> bytes:
    """PC texture data -> RGBA8, in the PC's own row order (bottom-up)."""
    if fmt == "bc7":
        return codec_backend.decode_bc7(raw, width, height)
    if fmt == "rgba32":
        return raw[: width * height * 4]
    raise ValueError(f"unsupported PC format {fmt}")


def decode_astc(raw: bytes, width: int, height: int, bx: int, by: int) -> bytes:
    return codec_backend.decode_astc(raw, width, height, bx, by)


def dimensions(graphic: dict) -> tuple[int, int, str | None]:
    """The texture's declared geometry, falling back to MISSING_METADATA for the six bare entries."""
    try:
        width = int(graphic.get("width") or 0)
        height = int(graphic.get("height") or 0)
    except (TypeError, ValueError):
        return 0, 0, None
    raw_fmt = graphic.get("format")
    fmt = raw_fmt.lower() if isinstance(raw_fmt, str) else None
    if not width or not height or fmt not in PC_FORMATS:
        fallback = MISSING_METADATA.get(graphic.get("hash", ""))
        if fallback is not None:
            fmt, width, height = fallback
        elif fmt not in PC_FORMATS:
            fmt = None
    return width, height, fmt


def _decode(raw: bytes, width: int, height: int, codec: str) -> bytes:
    """A 4x4-block texture in <codec> -> RGBA8, in its own (bottom-up) row order."""
    return decode_pc(raw, width, height, "bc7") if codec == "bc7" else decode_astc(raw, width, height, 4, 4)


def apply_blocks(raw: bytes, graphic: dict, payload: bytes) -> bytes:
    """A BC7 ``.blocks`` payload written into a BC7 texture as it is, run by run, at the catalog's offsets."""
    out = bytearray(raw)
    cursor = 0
    for offset, length in graphic["patch_ranges"]:
        out[offset:offset + length] = payload[cursor:cursor + length]
        cursor += length
    return bytes(out)


def port_blocks(mobile_raw: bytes, graphic: dict, payload: bytes) -> bytes:
    """Port a BC7 ``.blocks`` payload onto a 4x4 ASTC texture at the same byte offsets.

    Each range is a 16-byte-aligned run of BC7 blocks, which decode and re-encode independently of where
    they sit in the image, so a run is handed to the codecs as one <blocks*4>x4 strip and written back
    at the same offset.
    """
    out = bytearray(mobile_raw)
    cursor = 0
    for offset, length in graphic["patch_ranges"]:
        row = payload[cursor:cursor + length]
        cursor += length
        blocks = length // 16
        rgba = decode_pc(row, blocks * 4, 4, "bc7")
        out[offset:offset + length] = encode_astc(rgba, blocks * 4, 4, 4, 4)
    return bytes(out)


def atlas_art(catalog: Path, texture: str, sprites: dict[str, tuple[int, int, int, int]]
              ) -> tuple[dict[str, bytes], dict[str, bytes]]:
    """This repo's art for <texture>'s device sprites: ``(labels, restorations)``, top-down RGBA each.

    Only a sprite the device table carries at the art's own size is returned; anything else is left out,
    so a later layout that drops or resizes a sprite stops drawing it rather than drawing it wrong.
    """
    root = Path(catalog).parent / SPRITE_ART / texture
    codes = list(dict.fromkeys((for_catalog(catalog).code, ENGLISH.code, "")))
    labels = [next((path for path in (root / "labels" / code / f"{name}.png" for code in codes)
                    if path.is_file()), root / "labels" / f"{name}.png")
              for name in sorted(ATLAS_LABELS.get(texture, {}))]
    art: tuple[dict[str, bytes], dict[str, bytes]] = ({}, {})
    for found, paths in zip(art, (labels, sorted((root / "restore").glob("Image_*.png")))):
        for path in paths:
            box = sprites.get(path.stem)
            if box is None or not path.is_file():
                continue
            pixels = codec_backend.png_pixels(path, (box[2] - box[0], box[3] - box[1]))
            if pixels is not None:
                found[path.stem] = pixels
    return art



def port_atlas(mobile_raw: bytes, graphic: dict, catalog: Path,
               sprites: dict[str, tuple[int, int, int, int]], codec: str = "astc") -> bytes | None:
    """Port a regioned atlas edit sprite by sprite, at the device's own sprite rects, or return None.

    <codec> is the texture's own block format: ``"astc"`` (4x4) on the mobile edition, ``"bc7"`` on the
    PC edition, whose launcher updates re-packed the Career and lobby atlases just as the mobile builds
    did. Both are 16-byte blocks on a 4x4 grid, so only the decode and the re-encode differ
    (``CODECS``); <mobile_raw> is then the PC texture, and an unmoved edit is the catalog's own blocks.

    The catalog drew its ``.blocks`` patch on the PC atlas layout, and the mobile atlas may pack the same
    sprites elsewhere: ported offset for offset, a moved sprite's English lands on whatever the device
    keeps there (9 of the Career atlas's 13 labels did). So each region's English pixels are decoded out
    of the payload at the region's PC box and composited into the same sprite's **device** box.

    A region whose sprite the device's table no longer carries is left out: no screen can draw it, and
    the other regions still land at their own boxes (1.11.0.2 dropped CONFIRM CHOICE from
    ``E86DF43167CA2143`` and kept CANCEL READY and WAITING FOR PLAYERS). A region the table carries at
    another size refuses the whole atlas, and so does an atlas with no region left and no label to draw.
    On PC, when every catalog region is gone, the remaining labels only touch blocks in their own boxes.

    The phone may already carry the old offset port's damage, so the pixels it could have damaged are
    taken from data rather than from the device copy wherever data exists: the blocks that port wrote
    (the payload's ``patch_ranges``) are redrawn from this repo's restoration crops (``atlas_art``),
    transparent where no sprite lies. A sprite there with no crop, or whose crop no longer matches the
    device's art (``_same_art``), keeps the device's pixels. Labels this repo draws are written over
    their whole device box, then each region's English over its own.

    Only the 4x4 blocks those pixels touch are re-encoded, and of those only the ones whose decoded pixels
    do not already show the target (``BLOCK_MATCH_MEAN``), which keeps a pristine block's own bytes and
    spares a re-run re-encoding a lossy decode of itself. When nothing moved and there is no art to
    draw, this is exactly the offset port.
    """
    width, height, fmt = dimensions(graphic)
    if (codec not in CODECS or fmt != "bc7" or not graphic["payload"].endswith(".blocks") or width % 4
            or height % 4 or astc_layout(len(mobile_raw), width, height) != (4, 4)):
        return None
    moves: list[tuple[tuple[int, ...], tuple[int, ...]]] = []
    for region in graphic["regions"]:
        pc, device = tuple(region["box"]), sprites.get(region.get("sprite", ""))
        if device is None:
            continue  # the device dropped this sprite: nothing draws it, so its English is left out
        if (device[2] - device[0], device[3] - device[1]) != (pc[2] - pc[0], pc[3] - pc[1]):
            return None
        moves.append((pc, tuple(device)))
    labels, restorations = atlas_art(catalog, graphic["hash"], sprites)
    if not moves and not labels:
        return None
    if codec == "bc7" and not moves:
        # The PC atlas dropped every catalog sprite. Its new labels have no old port to repair.
        return _render_labels(mobile_raw, labels, sprites, width, height, codec)
    payload = payload_path(catalog, graphic["payload"]).read_bytes()
    if (len(moves) == len(graphic["regions"]) and all(pc == device for pc, device in moves)
            and not labels and not restorations):
        if codec == "bc7":
            return apply_blocks(mobile_raw, graphic, payload)
        return port_blocks(mobile_raw, graphic, payload)

    blocks_x, stride = width // 4, width * 4

    def block_of(x: int, y: int) -> int:
        """Raw-order block index of top-down pixel (x, y); textures are stored bottom-up."""
        return ((height - 1 - y) // 4) * blocks_x + x // 4

    def at(x: int, y: int) -> int:
        return (height - 1 - y) * stride + x * 4

    # The English pixels, decoded out of the payload's own runs, and the blocks those runs cover.
    english = bytearray(width * height * 4)
    damaged: set[int] = set()
    cursor = 0
    for offset, length in graphic["patch_ranges"]:
        first, count = offset // 16, length // 16
        strip = decode_pc(payload[cursor:cursor + length], count * 4, 4, "bc7")
        cursor += length
        raw_row, column = (first // blocks_x) * 4, (first % blocks_x) * 4
        for row in range(4):
            start = (raw_row + row) * stride + column * 4
            english[start:start + count * 16] = strip[row * count * 16:(row + 1) * count * 16]
        damaged.update(range(first, first + count))
    for pc, _device in moves:
        if any(block_of(x, y) not in damaged for y in range(pc[1], pc[3]) for x in range(pc[0], pc[2])):
            return None  # the payload does not carry this region's pixels; refuse rather than guess

    device_rgba = _decode(mobile_raw, width, height, codec)
    target = bytearray(device_rgba)
    decided = bytearray(width * height)

    def put(x: int, y: int, source: bytes | bytearray, source_at: int) -> None:
        here = at(x, y)
        target[here:here + 4] = source[source_at:source_at + 4]
        decided[here // 4] = 1

    # 1. The old port's footprint: transparent, then every sprite in it from its restoration crop.
    for block in damaged:
        raw_row, column = (block // blocks_x) * 4, (block % blocks_x) * 4
        for row in range(raw_row, raw_row + 4):
            target[row * stride + column * 4:row * stride + column * 4 + 16] = bytes(16)
            decided[row * width + column:row * width + column + 4] = b"\1\1\1\1"
    owned = {region.get("sprite") for region in graphic["regions"]} | set(labels)
    for name, (x0, y0, x1, y1) in sprites.items():
        if name in owned:
            continue
        crop = restorations.get(name)
        inside = [(x, y) for y in range(y0, y1) for x in range(x0, x1) if block_of(x, y) in damaged]
        if not inside:
            continue
        if crop is not None and not _same_art(crop, device_rgba, (x0, y0, x1, y1), damaged, block_of, at):
            crop = None  # the device redrew this sprite since the crop was taken: never paint stale art
        for x, y in inside:
            if crop is None:
                here = at(x, y)
                target[here:here + 4] = device_rgba[here:here + 4]
                decided[here // 4] = 0
            else:
                put(x, y, crop, ((y - y0) * (x1 - x0) + x - x0) * 4)
    # 2. This repo's labels, then 3. the catalog's English, each over its whole device box.
    _draw_labels(target, decided, labels, sprites, width, height)
    for pc, device in moves:
        for dy in range(pc[3] - pc[1]):
            for dx in range(pc[2] - pc[0]):
                put(device[0] + dx, device[1] + dy, english, at(pc[0] + dx, pc[1] + dy))

    touched = set(damaged) | box_blocks([sprites[name] for name in labels] + [d for _pc, d in moves],
                                        width, height)
    return _reencode(mobile_raw, target, device_rgba, decided, touched, width, codec)


def label_atlas(mobile_raw: bytes, texture: str, catalog: Path,
                sprites: dict[str, tuple[int, int, int, int]], codec: str = "astc") -> bytes | None:
    """Draw this repo's labels into an atlas the catalog has no edit for (``LABEL_ATLASES``), or None.

    <codec> is the texture's own block format, as in ``port_atlas``. Every label of ``ATLAS_LABELS[texture]`` must be in the device's sprite table at its art's own size;
    a layout that drops or resizes one refuses the whole atlas, so it is reported as skipped instead of
    drawn in part. Only the 4x4 blocks the labels touch are re-encoded, as in ``port_atlas``.
    """
    width, height = LABEL_ATLASES[int(texture, 16)]
    if codec not in CODECS or width % 4 or height % 4 or astc_layout(len(mobile_raw), width, height) != (4, 4):
        return None
    labels, _restorations = atlas_art(catalog, texture, sprites)
    if not labels or set(labels) != set(ATLAS_LABELS.get(texture, {})):
        return None
    return _render_labels(mobile_raw, labels, sprites, width, height, codec)


def _render_labels(raw: bytes, labels: dict[str, bytes], sprites: dict[str, tuple[int, int, int, int]],
                   width: int, height: int, codec: str) -> bytes:
    """Draw labels and re-encode the blocks their boxes touch."""
    touched = box_blocks([sprites[name] for name in labels], width, height)
    # A block a box only half covers keeps the device's pixels outside the box, so after one re-encode it
    # meets different neighbours and can encode closer; redraw until nothing changes, so a re-run over
    # this output changes nothing. One extra pass settles it on the dump's atlas.
    for _attempt in range(LABEL_PASSES):
        device_rgba = _decode(raw, width, height, codec)
        target, decided = bytearray(device_rgba), bytearray(width * height)
        _draw_labels(target, decided, labels, sprites, width, height)
        drawn = _reencode(raw, target, device_rgba, decided, touched, width, codec)
        if drawn == raw:
            break
        raw = drawn
    return raw


def label_texture_art(catalog: Path, texture: str) -> bytes | None:
    """<texture>'s art (``LABEL_TEXTURES``) for <catalog>'s language, top-down RGBA, or None."""
    width, height, name = LABEL_TEXTURES[int(texture, 16)]
    labels = Path(catalog).parent / SPRITE_ART / texture / "labels"
    for code in dict.fromkeys((for_catalog(catalog).code, ENGLISH.code)):
        path = labels / code / f"{name}.png"
        if path.is_file():
            return codec_backend.png_pixels(path, (width, height))
    return None


def label_texture(raw: bytes, texture: str, catalog: Path, codec: str = "astc") -> bytes | None:
    """<raw> replaced by this repo's art for a ``LABEL_TEXTURES`` label, or None when it cannot land.

    <codec> is the texture's own format: ``astc`` on the phone (footprint from the raw size, the whole
    image re-encoded, and a texture that already decodes to the art kept as it is, so a re-run over the
    output changes nothing) or ``rgba32`` or ``bc7`` on the PC edition. The source must match
    the registered dimensions and the requested format's size.
    """
    width, height, _name = LABEL_TEXTURES[int(texture, 16)]
    art = label_texture_art(catalog, texture)
    if art is None:
        return None
    if codec == "bc7":
        if width % 4 or height % 4 or len(raw) != width * height:
            return None
        return _render_labels(raw, {texture: art}, {texture: (0, 0, width, height)}, width, height, codec)
    stride = width * 4
    rows = b"".join(art[row * stride:(row + 1) * stride] for row in reversed(range(height)))  # bottom-up
    if codec == "rgba32":
        return rows if len(raw) == len(rows) else None
    if codec != "astc":
        return None
    layout = astc_layout(len(raw), width, height)
    if layout is None:
        return None
    new = encode_astc(rows, width, height, *layout)
    # The same art encoded in another process can differ in a few blocks (measured on the staged event
    # label: 1-4 of 1054 blocks, no channel off by more than 1), so an earlier run's output that already
    # decodes to the art within LABEL_TEXTURE_KEEP is kept as it is.
    if new != raw:
        old, drawn = decode_astc(raw, width, height, *layout), decode_astc(new, width, height, *layout)
        if max(abs(a - b) for a, b in zip(old, drawn)) <= LABEL_TEXTURE_KEEP:
            return raw
    return new


def _draw_labels(target: bytearray, decided: bytearray, labels: dict[str, bytes],
                 sprites: dict[str, tuple[int, int, int, int]], width: int, height: int) -> None:
    """Write each top-down label over its whole device box of the bottom-up <target>."""
    for name, pixels in labels.items():
        x0, y0, x1, y1 = sprites[name]
        for y in range(y0, y1):
            row = (height - 1 - y) * width
            source = (y - y0) * (x1 - x0) * 4
            target[(row + x0) * 4:(row + x1) * 4] = pixels[source:source + (x1 - x0) * 4]
            decided[row + x0:row + x1] = b"\1" * (x1 - x0)


def box_blocks(boxes: list[tuple[int, ...]], width: int, height: int) -> set[int]:
    """Raw-order indices of the 4x4 blocks that top-down <boxes> touch (textures are stored bottom-up)."""
    blocks_x = width // 4
    touched: set[int] = set()
    for x0, y0, x1, y1 in boxes:
        for y in range(y0, y1):
            row = ((height - 1 - y) // 4) * blocks_x
            touched.update(row + x // 4 for x in range(x0 - x0 % 4, x1, 4))
    return touched


def _reencode(mobile_raw: bytes, target: bytearray, device_rgba: bytes, decided: bytearray,
              touched: set[int], width: int, codec: str = "astc") -> bytes:
    """<mobile_raw> with each touched block re-encoded from <target> unless it already shows it.

    ASTC encodes each run of stale blocks in a row as one strip; BC7 (``bc7_mode6``) encodes block by
    block. Either way only the stale blocks' 16 bytes are written.
    """
    blocks_x, stride = width // 4, width * 4
    threshold = BC7_MATCH_MEAN if codec == "bc7" else BLOCK_MATCH_MEAN
    stale = stale_blocks(bytes(target), bytes(device_rgba), bytes(decided), sorted(touched), width, threshold)
    if not stale:
        return mobile_raw
    out = bytearray(mobile_raw)
    if codec == "bc7":
        from bc7_mode6 import encode_block

        for block in stale:
            raw_row, column = (block // blocks_x) * 4, (block % blocks_x) * 4
            pixels = []
            for row in range(raw_row, raw_row + 4):
                start = row * stride + column * 4
                pixels += [tuple(target[start + i:start + i + 4]) for i in range(0, 16, 4)]
            out[block * 16:block * 16 + 16] = encode_block(pixels)
        return bytes(out)
    rows: dict[int, list[int]] = {}
    for block in stale:
        rows.setdefault(block // blocks_x, []).append(block % blocks_x)
    for block_row, columns in rows.items():
        first, last = min(columns), max(columns) + 1
        strip = bytearray()
        for row in range(block_row * 4, block_row * 4 + 4):
            strip += target[row * stride + first * 16:row * stride + last * 16]
        encoded = encode_astc(bytes(strip), (last - first) * 4, 4, 4, 4)
        for column in columns:
            block = block_row * blocks_x + column
            out[block * 16:block * 16 + 16] = encoded[(column - first) * 16:(column - first + 1) * 16]
    return bytes(out)




def sprite_diff(image: bytes, width: int, height: int, box: tuple[int, int, int, int],
                pixels: bytes) -> float:
    """Mean premultiplied difference between a decoded bottom-up texture's top-down <box> and <pixels>."""
    x0, y0, x1, y1 = box
    total = count = 0
    for y in range(y0, y1):
        for x in range(x0, x1):
            at = ((height - 1 - y) * width + x) * 4
            src = ((y - y0) * (x1 - x0) + x - x0) * 4
            total += premultiplied_diff(image[at:at + 4], pixels[src:src + 4], 0)
            count += 1
    return total / count if count else 0.0


def _same_art(crop: bytes, device: bytes, box: tuple[int, int, int, int], damaged: set[int],
              block_of, at) -> bool:
    """Whether a restoration crop is still the device's art, judged where the old port never wrote."""
    x0, y0, x1, y1 = box
    total = count = 0
    for y in range(y0, y1):
        for x in range(x0, x1):
            if block_of(x, y) in damaged:
                continue
            crop_at, here = ((y - y0) * (x1 - x0) + x - x0) * 4, at(x, y)
            total += premultiplied_diff(crop[crop_at:crop_at + 4], device[here:here + 4], 0)
            count += 1
    return not count or total / count <= RESTORE_MATCH_MEAN


def english_raw(mobile_raw: bytes, graphic: dict, catalog: Path,
                sprites: dict[str, tuple[int, int, int, int]] | None = None) -> bytes | None:
    """Return the Android texture with the English edit applied, or None if unsupported.

    <sprites> is the device's own sprite table for a regioned atlas (``sprite_table.sprite_rects``).
    An atlas in ``REGION_SPRITE_ASSETS`` is refused without it: its PC offsets are not the device's.
    """
    width, height, fmt = dimensions(graphic)
    if not width or not height or fmt not in PC_FORMATS:
        return None
    if int(graphic.get("hash") or "0", 16) in REGION_SPRITE_ASSETS:
        return port_atlas(mobile_raw, graphic, catalog, sprites) if sprites else None
    layout = astc_layout(len(mobile_raw), width, height)
    if layout is None:
        # The device revision is a different size from the catalog's record, so no block-for-block
        # mapping exists. A whole-image replacement can still land, by moving just its label across.
        if graphic["payload"].endswith(".assets"):
            return splice_label(mobile_raw, graphic, catalog, width, height, fmt)
        return None
    bx, by = layout
    # A non-English catalog ships only the images it re-draws; the rest are the English edits.
    payload = payload_path(catalog, graphic["payload"]).read_bytes()

    if graphic["payload"].endswith(".blocks") and fmt == "bc7" and layout == (4, 4):
        return port_blocks(mobile_raw, graphic, payload)

    if graphic["payload"].endswith(".blocks"):
        if fmt != "rgba32":
            return None
        # Partial RGBA32 patch: paste the PC pixels onto the decoded image, then re-encode only the
        # ASTC blocks those pixels touch so the rest of the texture stays bit-identical.
        rgba = bytearray(decode_astc(mobile_raw, width, height, bx, by))
        touched: set[tuple[int, int]] = set()
        cursor = 0
        for offset, length in graphic["patch_ranges"]:
            rgba[offset:offset + length] = payload[cursor:cursor + length]
            cursor += length
            for pixel in range(offset // 4, (offset + length + 3) // 4):
                touched.add(((pixel % width) // bx, (pixel // width) // by))
        encoded = encode_astc(bytes(rgba), width, height, bx, by)
        blocks_x = math.ceil(width / bx)
        out = bytearray(mobile_raw)
        for block_x, block_y in touched:
            at = (block_y * blocks_x + block_x) * 16
            out[at:at + 16] = encoded[at:at + 16]
        return bytes(out)

    # Full replacement: rebuild the PC image, then re-encode it at the Android block footprint.
    return encode_astc(decode_pc(payload, width, height, fmt), width, height, bx, by)


def lobby_buttons_moved(source: bytes, table: bytes | None, entry: dict) -> bool:
    """Recognize the S2 lobby atlas after its old button sprites were removed."""
    if len(source) != 1024 * 512 or not table:
        return False
    # Read every registered name at its legacy bounds so a surviving old sprite still triggers a refusal.
    sprites = sprite_rects(table, 1024, 1024)
    old_buttons = {region["sprite"] for region in entry["regions"]} | ATLAS_LABELS[entry["hash"]].keys()
    return bool(sprites) and old_buttons.isdisjoint(sprites)


TITLE_LAYOUT_FILE = "layout.json"
SPRITE_CLASS = 213
RECT_TRANSFORM_CLASS = 224
PIXELS_PER_UNIT = 100.0  # every sprite of LordSkillCardAtlas; vertices are the rect in units about the pivot


def load_title_layout(catalog_dir: Path) -> dict | None:
    """The shipped title layout beside the catalogs (``resources/sprites/<HASH>/layout.json``), or None."""
    path = Path(catalog_dir).parent / SPRITE_ART / f"{TITLE_ATLAS:016X}" / TITLE_LAYOUT_FILE
    return json.loads(path.read_text(encoding="utf-8")) if path.is_file() else None


class _SerializedReader:
    """Little-endian reads over one serialized Unity object."""

    def __init__(self, data: bytes) -> None:
        self.data, self.at = data, 0

    def take(self, fmt: str) -> tuple:
        values = struct.unpack_from("<" + fmt, self.data, self.at)
        self.at += struct.calcsize("<" + fmt)
        return values

    def align(self) -> None:
        self.at = (self.at + 3) & ~3

    def string(self) -> str:
        (length,) = self.take("i")
        text = self.data[self.at:self.at + length].decode("utf-8", "replace")
        self.at += length
        self.align()
        return text

    def skip_bytes(self) -> int:
        """Skip a length-prefixed byte array; return where its bytes start."""
        (length,) = self.take("i")
        start = self.at
        self.at += length
        self.align()
        return start


def sprite_fields(obj: bytes) -> tuple[str, dict[str, int], tuple[float, ...]]:
    """A Unity 2022 Sprite's name, the offsets of the fields a move rewrites, and its ``m_Rect``.

    Offsets are within the object: ``rect`` (4 floats), ``vertices`` (4 xyz positions), ``texture_rect``
    (4 floats) and ``uv_transform`` (4 floats, ``textureRect`` + 36 bytes).
    """
    r = _SerializedReader(obj)
    name = r.string()
    at = {"rect": r.at}
    rect = r.take("4f")
    r.take("2f4ff2fI")  # offset, border, pixelsToUnits, pivot, extrude
    r.at += 1           # isPolygon
    r.align()
    r.at += 24          # render data key
    for _ in range(r.take("i")[0]):
        r.string()      # atlas tags
    r.take("iq")        # sprite atlas
    r.take("iqiq")      # texture, alpha texture
    for _ in range(r.take("i")[0]):
        r.take("iq")
        r.string()      # secondary textures
    (submeshes,) = r.take("i")
    r.at += submeshes * 48
    r.skip_bytes()      # index buffer
    (vertices,) = r.take("I")
    (channels,) = r.take("i")
    r.at += channels * 4
    data_at = r.skip_bytes()
    if vertices != 4 or r.at - data_at < 4 * 12:
        raise ValueError(f"{name}: {vertices} vertices, not the quad a move rewrites")
    at["vertices"] = data_at
    (bind_poses,) = r.take("i")
    r.at += 64 * bind_poses
    at["texture_rect"] = r.at
    at["uv_transform"] = r.at + 36
    return name, at, rect


def serialized_objects(raw: bytes, class_id: int):
    """``(path_id, start, size)`` of every object of <class_id> in a serialized file."""
    from unity_text import SerializedFile

    parsed = SerializedFile(raw)
    for _pos, path_id, start, size, type_index in parsed.objects:
        if parsed.class_ids[type_index] == class_id:
            yield path_id, parsed.data_offset + start, size


def rect_size_at(obj: bytes) -> int:
    """Offset of a RectTransform's ``sizeDelta`` (2 floats) within the object."""
    at = 12 + 16 + 12 + 12  # GameObject, rotation, position, scale
    (children,) = struct.unpack_from("<i", obj, at)
    return at + 4 + 12 * children + 12 + 24  # father, then anchorMin, anchorMax, anchoredPosition


def _move_title_sprites(table: bytes, layout: dict) -> bytes | None:
    titles, art = layout["titles"], layout["art"]
    out = bytearray(table)
    seen = set()
    for _path_id, start, size in serialized_objects(table, SPRITE_CLASS):
        name, at, rect = sprite_fields(table[start:start + size])
        if name in art:
            if list(rect) != art[name]:
                return None
            seen.add(name)
            continue
        if name not in titles or list(rect) not in (titles[name]["was"], titles[name]["now"]):
            return None
        x, y, w, h = titles[name]["now"]
        half_w, half_h = w / 2 / PIXELS_PER_UNIT, h / 2 / PIXELS_PER_UNIT
        struct.pack_into("<4f", out, start + at["rect"], x, y, w, h)
        struct.pack_into("<12f", out, start + at["vertices"], -half_w, half_h, 0, half_w, half_h, 0,
                         -half_w, -half_h, 0, half_w, -half_h, 0)
        struct.pack_into("<4f", out, start + at["texture_rect"], x, y, w, h)
        struct.pack_into("<4f", out, start + at["uv_transform"],
                         PIXELS_PER_UNIT, x + w / 2, PIXELS_PER_UNIT, y + h / 2)
        seen.add(name)
    return bytes(out) if seen == set(titles) | set(art) else None


def _move_title_index(index: bytes, layout: dict) -> bytes | None:
    """The TimiAtlas: each name, 4-aligned, then rect (x, y, w, h), border (4), pivot in pixels (2)."""
    out = bytearray(index)
    for name, title in layout["titles"].items():
        key = struct.pack("<i", len(name)) + name.encode()
        if index.count(key) != 1:
            return None
        at = (index.index(key) + len(key) + 3) & ~3
        rect = list(struct.unpack_from("<4f", index, at))
        pivot = struct.unpack_from("<2f", index, at + 32)
        if rect not in (title["was"], title["now"]) or pivot != (rect[2] / 2, rect[3] / 2):
            return None
        x, y, w, h = title["now"]
        struct.pack_into("<4f", out, at, x, y, w, h)
        struct.pack_into("<2f", out, at + 32, w / 2, h / 2)
    return bytes(out)


def _move_title_box(prefab: bytes, box: dict, size: tuple[float, float]) -> bytes | None:
    for path_id, start, length in serialized_objects(prefab, RECT_TRANSFORM_CLASS):
        if path_id != box["path_id"]:
            continue
        at = start + rect_size_at(prefab[start:start + length])
        if list(struct.unpack_from("<2f", prefab, at)) not in (box["was"], list(size)):
            return None
        out = bytearray(prefab)
        struct.pack_into("<2f", out, at, *size)
        return bytes(out)
    return None


def _guarded_relayout(move, *args) -> bytes | None:
    """<move>'s result, or None when the asset does not parse as the layout expects."""
    from unity_text import UnsupportedFile

    try:
        return move(*args)
    except (UnsupportedFile, ValueError, struct.error):
        return None


def relayout_titles(read: Callable[[int], bytes | None], layout: dict) -> dict[int, bytes] | None:
    """New raw bytes for every asset the Secret Technique title layout changes (ADR 0009), or None.

    <read> returns an asset's raw bytes from the package being patched, or None if it lacks it.
    Returns an empty dict when all assets already match the target layout.
    """
    jobs: dict[int, bytes] = {}
    sources = {int(layout["sprite_table"], 16): _move_title_sprites,
               int(layout["timi_atlas"], 16): _move_title_index}
    for asset, move in sources.items():
        raw = read(asset)
        new = _guarded_relayout(move, raw, layout) if raw else None
        if new is None:
            return None
        if new != raw:
            jobs[asset] = new
    for asset, box in layout["boxes"].items():
        raw = read(int(asset, 16))
        _x, _y, w, h = layout["titles"][box["sprite"]]["now"]
        new = _guarded_relayout(_move_title_box, raw, box, (w, h)) if raw else None
        if new is None:
            return None
        if new != raw:
            jobs[int(asset, 16)] = new
    return jobs


def translate_regioned_atlas(
    atlas: int,
    source: bytes,
    table: bytes | None,
    catalog: Path,
    *,
    codec: str = "astc",
    graphic: dict | None = None,
    read_asset: Callable[[int], bytes | None] | None = None,
    can_write: Callable[[dict[int, bytes]], bool] | None = None,
    render_atlas: Callable[[bytes, bytes, Path, dict, bool], bytes | None] | None = None,
    log: Callable[[str], None] = lambda _msg: None,
) -> AtlasTranslation:
    """Translate a regioned or label atlas by its sprite table, with atomic title relayout.

    Never falls back to PC offsets when <table > is missing or empty (ADR 0006). For Secret
    Technique titles (ADR 0009), a refused relayout or failed atlas render discards all moved
    assets so nothing is half-moved.
    """
    if graphic is not None:
        if atlas == LOBBY_ATLAS and lobby_buttons_moved(source, table, graphic):
            return AtlasTranslation(None, dropped=True)
        if not table:
            return AtlasTranslation(None)
        if render_atlas is not None:
            result = render_atlas(source, table, catalog, graphic, False)
        else:
            sprites = sprite_rects(table, *dimensions(graphic)[:2])
            result = port_atlas(source, graphic, catalog, sprites, codec=codec) if sprites else None
        if result is None or len(result) != len(source):
            return AtlasTranslation(None)
        return AtlasTranslation(result)

    if atlas in LABEL_ATLASES:
        if not table:
            return AtlasTranslation(None)
        moved: dict[int, bytes] = {}
        if atlas == TITLE_ATLAS and read_asset is not None:
            layout = load_title_layout(catalog)
            if layout is not None:
                jobs = relayout_titles(read_asset, layout)
                if jobs is not None and can_write is not None and not can_write(jobs):
                    jobs = None
                if jobs is None:
                    log("the Secret Technique title layout does not match this installation; "
                        "its titles stay as they are")
                    return AtlasTranslation(None)
                moved = jobs
                table = jobs.get(REGION_SPRITE_ASSETS[atlas], table)
        width, height = LABEL_ATLASES[atlas]
        if render_atlas is not None:
            title_entry = {"hash": f"{atlas:016X}", "format": codec, "width": width, "height": height}
            result = render_atlas(source, table, catalog, title_entry, True)
        else:
            sprites = sprite_rects(table, width, height)
            result = label_atlas(source, f"{atlas:016X}", catalog, sprites, codec=codec) if sprites else None
        if result is None or len(result) != len(source):
            return AtlasTranslation(None)
        return AtlasTranslation(result, moved=moved)

    return AtlasTranslation(None)


def pc_label_codec(texture: int, source: bytes) -> str:
    """The PC edition's installed codec for a standalone ``LABEL_TEXTURES`` asset."""
    width, height, _name = LABEL_TEXTURES[texture]
    return "bc7" if (width, height) == (380, 120) and len(source) == width * height else "rgba32"


def translate_label_texture(
    source: bytes,
    texture: str,
    catalog: Path,
    codec: str = "astc",
    *,
    render_label: Callable[[bytes, str, Path, str], bytes | None] | None = None,
) -> bytes | None:
    """Translate a standalone ``LABEL_TEXTURES`` asset in <codec>."""
    if render_label is not None:
        return render_label(source, texture, catalog, codec)
    return label_texture(source, texture, catalog, codec=codec)


def banner_edits(catalog: Path, codec: str = "astc") -> dict:
    """Measured banner and card-title block edits for <codec> (``"astc"`` or ``"bc7"``)."""
    import hand_card_titles

    if codec == "bc7":
        return hand_card_titles.load_pc_faction_edits(catalog)
    return hand_card_titles.load_card_edits(catalog)
