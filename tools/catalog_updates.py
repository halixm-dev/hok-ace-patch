"""Exact updates for previously installed translations and for untranslated format rows, and the
measured copies of catalog tables a mode reads, merged into the catalog in memory.

Each update names measured catalog tables, row keys and the full previous text. The runtime's
english_updates path checks all three before replacing a value, so reruns need no pristine data.

A copy (`MODE_TABLE_COPIES`) is a text table the game keeps for one mode beside the catalog tables it
duplicates. The catalog, built before the mode, does not list it, so the text pass would leave it
Chinese (`build_device_patch._drop_uncatalogued_tables`); `admit_tables` lists it, and the catalog's
string map translates it like the table it copies.

A successor (`SEASON_TABLE_SUCCESSORS`) is a catalog table a data update moved to a new asset hash and a
new row-key prefix, keeping its rows and adding the update's own. It is admitted the same way, on the
same kind of measurement: the rows it shares with the catalog table it replaces.
"""
from __future__ import annotations

# The card text tables ACE Quick Match (万象速决, `OSLab10GameplayClass`) reads, measured in package 1 of
# game data 1.11.0.2 (2026-11-22). The match draws the same cards as a normal match, all Chinese: these
# copies held 3051 of 3064 and 3212 of 3216 distinct strings in common with the catalog tables named
# here, and the mode's own 16 strings are in the supplement's "ACE Quick Match card tables" section.
MODE_TABLE_COPIES: dict[str, str] = {
    "39E980368CABE4A4": "card names and effects; a copy of C13DF45E3492CA0C, 9C4EC654D5454B46, ...",
    "FABFEBEB801B5CD9": "Chessplayer, faction and mode texts; a copy of 42E8DB43608C2FF1, 04F21C6735D0D555, ...",
}

# Package-1 text tables of game data 2.0.1.2 (S2: Gods and Demons, 2026-12-10), each the successor of the
# 1.12.0.3 table it names: S2 gave every table a new hash and a new 4-hex row-key prefix (`#PPPP...#`), so
# none was in the catalog and the Card screens read Chinese. Value: (the table it replaces, rows whose key
# minus that prefix it shares, that table's rows). 43 of the 45 uncatalogued override text tables; the
# other two, 44D25A051A81C0B7 (335 rows) and EC965FAABDD109D8 (6), share no key with a 1.12.0.3 override
# table and stay out (44D2 does share 335 of 345 with the prime-layer catalog table 3EA77516C19C61A4).
SEASON_TABLE_SUCCESSORS: dict[str, tuple[str, int, int]] = {
    "0CD7F7F4E024C086": ("39E980368CABE4A4", 8146, 8211),
    "0D284D2EE38751DC": ("39E980368CABE4A4", 8151, 8211),
    "1CC66D83A30F20B1": ("39E980368CABE4A4", 8146, 8211),
    "26816ECE82BAA63C": ("39E980368CABE4A4", 8111, 8211),
    "2D613E9ADC2E2388": ("FABFEBEB801B5CD9", 4043, 4102),
    "33D324E818D7523A": ("4476EC307E0F2142", 8152, 8212),
    "35BD8168FDC2341A": ("A336359CD92A858E", 9970, 10077),
    "383153676167EC95": ("39E980368CABE4A4", 8146, 8211),
    "4094B74D87557EFF": ("39E980368CABE4A4", 8146, 8211),
    "45FEE38788FD9935": ("39E980368CABE4A4", 8146, 8211),
    "475D2C155E5247A7": ("EABE356D0A0BB65F", 4712, 4769),
    "573908110E4A6423": ("FABFEBEB801B5CD9", 4043, 4102),
    "582A6DC66582E534": ("C13DF45E3492CA0C", 8243, 8303),
    "5A03763B9674ECC9": ("FABFEBEB801B5CD9", 4043, 4102),
    "5BA255E416B563B6": ("8D167C92A38E79A0", 474, 550),
    "61ADAF0CF69AE47E": ("39E980368CABE4A4", 8146, 8211),
    "633294F4B546C826": ("7F7F60ACED822B5E", 2343, 2373),
    "6405C17ED5E830EC": ("FABFEBEB801B5CD9", 4043, 4102),
    "64131F023FF6CE10": ("3D889D9ABCEDE2A8", 8166, 8237),
    "68E00D6C514C921E": ("39E980368CABE4A4", 8146, 8211),
    "6FDD05E66111CCF4": ("8D167C92A38E79A0", 550, 550),
    "7042B58913A0BFBB": ("FABFEBEB801B5CD9", 4043, 4102),
    "7BD613463C1F4AB4": ("39E980368CABE4A4", 8146, 8211),
    "836783028C4E8670": ("7F7F60ACED822B5E", 2343, 2373),
    "862D3F6DA593281F": ("9BE81CD52C660467", 4034, 4088),
    "8890073B93495749": ("42E8DB43608C2FF1", 4095, 4150),
    "8EB485D31643BE21": ("FABFEBEB801B5CD9", 4047, 4102),
    "A3490871118F9743": ("C4E32B49AE8B7FFB", 4044, 4099),
    "A9E9013049378D62": ("FABFEBEB801B5CD9", 4043, 4102),
    "B08D33392777698B": ("EABE356D0A0BB65F", 4712, 4769),
    "B0AC7529B33A0D5B": ("39E980368CABE4A4", 8146, 8211),
    "B79996FA434537E8": ("FABFEBEB801B5CD9", 4043, 4102),
    "B91D26C481D7BB36": ("A336359CD92A858E", 9970, 10077),
    "B984D5F06AA10222": ("9CAA7228F782AB5A", 8146, 8206),
    "BAEAA5B19A661683": ("7F7F60ACED822B5E", 2324, 2373),
    "BCD2DD0AE6AA7018": ("8D167C92A38E79A0", 550, 550),
    "C499549A2073AE68": ("FABFEBEB801B5CD9", 4043, 4102),
    "CA2FB43572919F87": ("7F7F60ACED822B5E", 2324, 2373),
    "CD7445DF7C9A666D": ("27BBF8CDFFFA177F", 4050, 4107),
    "D9225F54696AD586": ("F628F40CE23D983E", 4051, 4106),
    "DD6F067556F49B07": ("27BBF8CDFFFA177F", 4052, 4107),
    "EFD31C1AEA1FAD08": ("6B4BE06E1593DD1C", 2347, 2377),
    "F62440F64A0DF1E4": ("6B4BE06E1593DD1C", 2347, 2377),
    # Prime-only (the 2.0.1 APK's package 1): the relation and faction names the Card screen's faction
    # tabs read (`ResRelationConfDataBin.RelationName`). Both share all 60 suffixes and texts of
    # 6F2B902FC9DD911D; their uncatalogued sibling 7C7875CCD0721EBE is the game's own English copy.
    "51CC8F17B11178A5": ("6F2B902FC9DD911D", 60, 60),
    "EA74145EADCBE7AC": ("6F2B902FC9DD911D", 60, 60),
}

# Measured in both layers of package 1 on 2026-10-17 (game data 1.6.0.1).
YAO_ROWS: tuple[tuple[str, tuple[str, str]], ...] = (
    ("23C9A9DEBB3BF40C", ("#FCC727E86456E964#", "#FCC762A70B7CDE1F#")),
    ("28D9F8B02CAA94E2", ("#23F727E86456E964#", "#23F762A70B7CDE1F#")),
    ("3D889D9ABCEDE2A8", ("#5AD127E86456E964#", "#5AD162A70B7CDE1F#")),
    ("4476EC307E0F2142", ("#801D27E86456E964#", "#801D62A70B7CDE1F#")),
    ("57C03656175B0904", ("#6D3B27E86456E964#", "#6D3B62A70B7CDE1F#")),
    ("9799DF91AB4F4FA3", ("#5A2E27E86456E964#", "#5A2E62A70B7CDE1F#")),
    ("9C4EC654D5454B46", ("#182527E86456E964#", "#182562A70B7CDE1F#")),
    ("9CAA7228F782AB5A", ("#BC6D27E86456E964#", "#BC6D62A70B7CDE1F#")),
    ("A07B2B9F994FB0ED", ("#6E6027E86456E964#", "#6E6062A70B7CDE1F#")),
    ("A336359CD92A858E", ("#8E5527E86456E964#", "#8E5562A70B7CDE1F#")),
    ("C13DF45E3492CA0C", ("#FBF327E86456E964#", "#FBF362A70B7CDE1F#")),
)
YAO_SOURCE = "你的英雄<a href=13><color=#ffffff>╦<b>合成</b></color></a>提升的等级+1。"
YAO_PREVIOUS = "Your Heroes gain +1 Level when <a href=13><color=#ffffff>╦<b>upgraded</b></color></a>."

# A match's Card Stats panel draws each line as the operation (CardStaticsOperate_Buy 购买, _Use 使用)
# and the card name joined with no space, which reads "购买狂铁" in Chinese and "BuyBiron" translated.
# The format row holds no Chinese, so only an exact row update reaches it, and it applies to every
# language. Measured in package 1 (prime-only) on 2026-10-30 (game data 1.8.0.1).
CARD_OPERATE_ROW = ("DD5B5EDFBB69FEED", "Dps_CardOperate")
CARD_OPERATE_PREVIOUS = "<color=#ffffff>{0}</color><color=#FFFFFFB2>{1}</color>"
CARD_OPERATE_TARGET = "<color=#ffffff>{0}</color> <color=#FFFFFFB2>{1}</color>"


def admit_tables(data: dict) -> int:
    """List `MODE_TABLE_COPIES` and `SEASON_TABLE_SUCCESSORS` among the catalog's tables; returns how many
    were added."""
    known = data.setdefault("table_hashes", [])
    added = [file_hash for file_hash in (*MODE_TABLE_COPIES, *SEASON_TABLE_SUCCESSORS) if file_hash not in known]
    known.extend(added)
    return len(added)


def apply(data: dict, code: str) -> int:
    """Add missing exact update rows after terminology; upstream update rows win.

    Indonesian already uses Combine, so it needs no Yao migration. Only known catalog tables may
    receive updates. Yao's target comes from the current catalog, keeping future wording authoritative.
    The Card Stats row has no Chinese source to carry, so it leaves index 4 out; measured, the runtime
    refuses the row as `invalid_translation` with an empty source there.
    """
    rows = data.setdefault("english_updates", [])
    existing = {tuple(row[:3]) for row in rows}
    known = set(data.get("table_hashes", []))
    added = 0

    def add(row: list[str]) -> None:
        nonlocal added
        if row[0] in known and tuple(row[:3]) not in existing:
            rows.append(row)
            existing.add(tuple(row[:3]))
            added += 1

    add([*CARD_OPERATE_ROW, CARD_OPERATE_PREVIOUS, CARD_OPERATE_TARGET])
    target = data.get("unique", {}).get(YAO_SOURCE)
    if code != "en" or not target or target == YAO_PREVIOUS:
        return added
    for asset, keys in YAO_ROWS:
        for key in keys:
            add([asset, key, YAO_PREVIOUS, target, YAO_SOURCE])
    return added
