"""Toolkit for translating the S2 (game data 2.0.1.2) strings the catalogs lack into the catalog supplement.

The 43 package-1 tables S2 moved to new hashes (`tables.json`, the same list as
`catalog_updates.SEASON_TABLE_SUCCESSORS`) hold rows neither catalog translates. This script lets a
translator work in small JSON batches and merges the results into `resources/catalog_supplement/texts.json`
with the repo's own checks. Run from the repo root with Python 3.12:

    .venv\\Scripts\\python.exe .scratch\\s2-supplement\\s2_supplement.py extract
    .venv\\Scripts\\python.exe .scratch\\s2-supplement\\s2_supplement.py batches --size 80
    .venv\\Scripts\\python.exe .scratch\\s2-supplement\\s2_supplement.py merge .scratch\\s2-supplement\\done\\batch-001.json
    .venv\\Scripts\\python.exe .scratch\\s2-supplement\\s2_supplement.py remaining

`extract` and `remaining` read the pristine 2.0.1.2 package 1 (`--game`) and the 1.12.0.3 package 1
(`--previous`), whose matching rows give each string its previous wording and that wording's catalog
English, as a hint. Nothing here writes game data or the catalog files.
"""
from __future__ import annotations

import argparse
import json
import re
import sys
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT / "tools"))
sys.path.insert(0, str(ROOT / "app"))
sys.path.append(str(ROOT / "resources" / "runtime"))

GAME = Path(r"D:\scratch\s2-2.0.1.2\game\WXQ_Data\Package\builtin\1")
PREVIOUS = Path(r"D:\scratch\timed-run\game-1.12.0.3\packages\1")
TEXTS = ROOT / "resources" / "catalog_supplement" / "texts.json"
SECTION_NOTE = ("S2 (2.0.1.2): strings the successor text tables added (catalog_updates."
                "SEASON_TABLE_SUCCESSORS); card, hero, talent, equipment, tower and event texts.")
TOKENS = re.compile(r"\{[^{}]*\}")
HINT_MIN, HINT_MAX, HINT_COUNT = 2, 14, 10


def _catalogs() -> dict:
    from engine_hooks import install
    from wxq_patch import adaptive

    install()
    return {code: adaptive.load_catalog(ROOT / "resources" / folder)
            for code, folder in (("en", "catalog"), ("id", "catalog_id"))}


def _rows(folder: Path) -> dict[int, dict[str, str]]:
    """Every readable text table in the package: {asset: {row key: text}}."""
    from qts_relocate import install_btree_slot_map, read_raw
    from wxq_patch import adaptive
    from wxq_patch.qtsvfs import QtsPackage

    install_btree_slot_map()
    package = QtsPackage(folder)
    slots = package.build_slot_map()
    out = {}
    for asset in package.entries:
        raw = read_raw(package, slots, asset)
        if not raw:
            continue
        try:
            table = {}
            for _tag, nested, _encoded in adaptive.fields(raw):
                fields = {tag: value.decode("utf-8") for tag, value, _ in adaptive.fields(nested)}
                table[fields[10]] = fields[18]
            out[asset] = table
        except Exception:
            continue
    return out


def _missing(game: Path, previous: Path, catalogs: dict) -> list[dict]:
    from wxq_patch import adaptive

    tables = json.loads((HERE / "tables.json").read_text(encoding="utf-8"))
    new = _rows(game)
    old = _rows(previous)
    found: dict[str, dict] = {}
    for new_hex, (old_hex, _shared, _old_rows) in tables.items():
        asset, old_table = int(new_hex, 16), old.get(int(old_hex, 16), {})
        old_by_suffix = {key[5:-1]: text for key, text in old_table.items()}
        for key, text in new.get(asset, {}).items():
            if not adaptive.CJK_RE.search(TOKENS.sub("", text)):
                continue
            if all(catalog.lookup(asset, key, text) is not None for catalog in catalogs.values()):
                continue
            entry = found.setdefault(text, {"zh": text, "rows": 0, "tables": [], "previous": None})
            entry["rows"] += 1
            if new_hex not in entry["tables"]:
                entry["tables"].append(new_hex)
            before = old_by_suffix.get(key[5:-1])
            if entry["previous"] is None and before and before != text:
                english = catalogs["en"].unique.get(before)
                indonesian = catalogs["id"].unique.get(before)
                if english:
                    entry["previous"] = {"zh": before, "en": english, "id": indonesian}
    return sorted(found.values(), key=lambda e: (e["tables"][0], len(e["zh"]), e["zh"]))


def _hints(text: str, catalogs: dict) -> dict[str, list[str]]:
    """The catalog's own terms inside <text>, longest first and not overlapping, as {zh: [en, id]}."""
    en, indonesian = catalogs["en"].unique, catalogs["id"].unique
    spans = []
    for length in range(min(HINT_MAX, len(text) - 1), HINT_MIN - 1, -1):
        for start in range(len(text) - length + 1):
            piece = text[start:start + length]
            if piece in en and piece in indonesian:
                spans.append((start, start + length, piece))
    taken: set[int] = set()
    hints: dict[str, list[str]] = {}
    for start, end, piece in spans:
        if len(hints) >= HINT_COUNT or taken.intersection(range(start, end)):
            continue
        taken.update(range(start, end))
        hints[piece] = [en[piece], indonesian[piece]]
    return hints


def cmd_extract(args) -> None:
    missing = _missing(args.game, args.previous, _catalogs())
    (HERE / "missing.json").write_text(json.dumps(missing, ensure_ascii=False, indent=1), encoding="utf-8")
    print(f"{len(missing)} distinct strings, {sum(e['rows'] for e in missing)} rows -> missing.json")


def cmd_batches(args) -> None:
    catalogs = _catalogs()
    missing = json.loads((HERE / "missing.json").read_text(encoding="utf-8"))
    out = HERE / "batches"
    out.mkdir(exist_ok=True)
    for old in out.glob("batch-*.json"):
        old.unlink()
    for number, start in enumerate(range(0, len(missing), args.size), 1):
        batch = [{"zh": e["zh"], "previous": e["previous"], "hints": _hints(e["zh"], catalogs)}
                 for e in missing[start:start + args.size]]
        (out / f"batch-{number:03d}.json").write_text(json.dumps(batch, ensure_ascii=False, indent=1),
                                                      encoding="utf-8")
    print(f"{number} batches of up to {args.size} in {out}")


def _problems(zh: str, pair: object) -> list[str]:
    import catalog_supplement
    from wxq_patch import adaptive

    if not (isinstance(pair, list) and len(pair) == 2 and all(isinstance(p, str) and p.strip() for p in pair)):
        return ["value must be [English, Indonesian], both non-empty"]
    problems = []
    for code, target in zip(("en", "id"), pair):
        ok, reason = adaptive.validate_translation(zh, target)
        if not ok:
            problems.append(f"{code}: {reason}")
        if catalog_supplement.check({zh: target}):
            problems.append(f"{code}: placeholders or tags differ from the source")
        if adaptive.CJK_RE.search(TOKENS.sub("", target)):
            problems.append(f"{code}: Chinese left in the target")
    return problems


def _write_section(section: dict) -> None:
    """Write <section> as the last section of texts.json, leaving every other byte of the file as it was.

    The file mixes one-line and wrapped entries and uses CRLF, so it is never re-serialized whole.
    """
    original = TEXTS.read_bytes().decode("utf-8")
    body = json.dumps(section, ensure_ascii=False, indent=2).replace("\n", "\r\n  ")
    marker = '  {\r\n    "note": ' + json.dumps(SECTION_NOTE, ensure_ascii=False)
    if marker in original:
        head = original[:original.index(marker)].rstrip()
        if json.loads(original)[-1]["note"] != SECTION_NOTE:
            raise SystemExit("the S2 successor section is not the last section of texts.json; fix by hand")
        head = head.rstrip(",")
    else:
        head = original.rstrip()
        if not head.endswith("]"):
            raise SystemExit("texts.json does not end with ']'")
        head = head[:-1].rstrip()
    text = f"{head},\r\n  {body}\r\n]\r\n"
    json.loads(text)
    TEXTS.write_bytes(text.encode("utf-8"))


def cmd_merge(args) -> None:
    wanted = {e["zh"] for e in json.loads((HERE / "missing.json").read_text(encoding="utf-8"))}
    data = json.loads(TEXTS.read_text(encoding="utf-8"))
    section = next((s for s in data if s["note"] == SECTION_NOTE), None)
    if section is None:
        section = {"note": SECTION_NOTE, "texts": {}}
        data.append(section)
    existing = {zh for s in data for zh in s["texts"]}
    added, refused = 0, defaultdict(list)
    for path in args.files:
        for zh, pair in json.loads(Path(path).read_text(encoding="utf-8")).items():
            if zh not in wanted:
                refused["not in missing.json (source changed or invented)"].append(zh)
            elif zh in existing and section["texts"].get(zh) != pair:
                refused["already in another supplement section"].append(zh)
            elif problems := _problems(zh, pair):
                refused["; ".join(problems)].append(zh)
            else:
                section["texts"][zh] = pair
                existing.add(zh)
                added += 1
    _write_section(section)
    print(f"merged {added}; section now {len(section['texts'])}")
    for reason, sources in refused.items():
        print(f"REFUSED {len(sources)}: {reason}")
        for zh in sources[:5]:
            print("   ", zh)
    if refused:
        sys.exit(1)


def cmd_remaining(args) -> None:
    missing = _missing(args.game, args.previous, _catalogs())
    print(f"{len(missing)} distinct strings, {sum(e['rows'] for e in missing)} rows still untranslated")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    for name in ("extract", "remaining"):
        p = sub.add_parser(name)
        p.add_argument("--game", type=Path, default=GAME)
        p.add_argument("--previous", type=Path, default=PREVIOUS)
    sub.add_parser("batches").add_argument("--size", type=int, default=80)
    sub.add_parser("merge").add_argument("files", nargs="+")
    args = parser.parse_args()
    {"extract": cmd_extract, "batches": cmd_batches, "merge": cmd_merge, "remaining": cmd_remaining}[args.command](args)


if __name__ == "__main__":
    main()
