"""Record ``tools/extra_text`` for the Rust port (rust/MAP.md, wave 4).

Cases, each a line of ``<dir>/calls.jsonl`` (``{"fn", "args", "result"}``):

- ``resolve_candidates`` over good, ambiguous, unknown and malformed selectors;
- ``pinyin_name`` over the AI opponent names of each ``--layer`` and synthetic text;
- ``rewrite_script`` on every SCRIPT_ASSETS script each layer carries, its output again, and copies
  with a literal doubled or cut;
- ``rewrite_config`` on every package-1 asset of each layer, the bot-name asset (pinyin) and the
  lineup bins, per ``--catalog`` and per language's terms;
- ``plan_scripts``, ``plan_package`` (with no candidates and with every candidate) and
  ``plan_unity_package`` per package;
- ``extend_text`` over each layer and catalog into an empty output, with and without the candidates.

Outputs are SHA-256 digests; a result is ``{"ok": ...}`` or ``{"error": ...}`` beside the log.

    .venv\\Scripts\\python.exe rust\\harness\\extra_text_tap.py <dir> --work <scratch> ^
        --layer <game> ... --catalog resources\\catalog --catalog resources\\catalog_id
    cargo run --release -p hokace-core --example extra_text_replay -- <dir> <scratch>

Migration tooling, run by hand: the exe, the APK and ``tools/`` never import it.
"""
from __future__ import annotations

import argparse
import hashlib
import os
import shutil
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "tools"))
sys.path.insert(0, str(HERE))
sys.path.append(str(ROOT / "resources" / "runtime"))
os.environ.setdefault("HOK_CODECS", "python")

import engine_hooks  # noqa: E402
import extra_text as et  # noqa: E402
import languages  # noqa: E402
import lineup_codes  # noqa: E402
import pb_text  # noqa: E402
import qts_relocate  # noqa: E402
from extensions_tap import tree  # noqa: E402
from relocate_tap import Recorder, _run  # noqa: E402
from wxq_patch import adaptive, qtsvfs  # noqa: E402

BUILTIN = Path("WXQ_Data") / "Package" / "builtin"
SELECTORS = ["9E92", "9e924aab", "6A2B, C0C5", "6A2B 6A2B", "0", "XYZW", "", " , ", "41", "3F4DD9B1D383FD83",
             "3F4DD9B1D383FD8300", "1B", "7B40,1BAE", "'q'", "a\"b'"]
PINYIN = ["张三", "李四abc王五", "ＡＢＣ中文", "绿色", "女儿", "长城长", "重庆火锅", "银行行长", "〇一", "豈", "",
          "abc", "蝉儿", "行行好", "朝阳区"]


def digest(data: bytes | None):
    return None if data is None else {"sha256": hashlib.sha256(data).hexdigest(), "len": len(data)}


def _packages(layer: Path):
    for folder in sorted((layer / BUILTIN).iterdir(), key=lambda p: p.name):
        if folder.is_dir() and folder.name.isdigit():
            try:
                yield qtsvfs.QtsPackage(folder)
            except Exception:  # noqa: BLE001
                continue


def _read(package, slots, file_hash):
    return qts_relocate.read_raw(package, slots, file_hash) if slots.get(file_hash) else None


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("out", type=Path)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--layer", type=Path, action="append", default=[])
    parser.add_argument("--catalog", type=Path, action="append", default=[])
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    engine_hooks.install_btree_slot_map()
    rec = Recorder(args.out)
    for selector in SELECTORS:
        rec.call("resolve_candidates", {"selector": selector},
                 lambda: [f"{h:016X}" for h in et.resolve_candidates(selector)])
    for text in PINYIN:
        rec.call("pinyin_name", {"text": text}, lambda: et.pinyin_name(text))
    catalogs = [(c, adaptive.load_catalog(c)) for c in args.catalog]
    candidates = sorted(et.CANDIDATE_ASSETS)
    for layer in args.layer:
        names: list[str] = []
        for package in _packages(layer):
            slots = package.build_slot_map()
            for bot in et.BOT_NAME_ASSETS:
                if bot in package.entries and (raw := _read(package, slots, bot)):
                    names = pb_text.collect(raw) if hasattr(pb_text, "collect") else []
            for script in et.SCRIPT_ASSETS:
                if script not in package.entries or not (raw := _read(package, slots, script)):
                    continue
                path = args.work / "scripts" / f"{layer.name}-{script:016X}.lua"
                path.parent.mkdir(parents=True, exist_ok=True)
                variants = {"raw": raw}
                edits = et.SCRIPT_EDITS.get(script, ())
                if edits:
                    old = edits[0][0].encode()
                    variants["doubled"] = raw + old
                    variants["cut"] = raw.replace(old, old[:-1])
                for name, data in variants.items():
                    path.with_suffix(f".{name}").write_bytes(data)
                for c, catalog in catalogs:
                    for name in variants:
                        data = path.with_suffix(f".{name}").read_bytes()
                        new = et.rewrite_script(script, data, catalog)
                        again = et.rewrite_script(script, new, catalog) if new else None
                        rec.write("rewrite_script", {"hash": f"{script:016X}", "path": str(path.with_suffix(f'.{name}')),
                                                     "catalog": str(c)},
                                  {"ok": {"once": digest(new), "twice": digest(again)}})
            for c, catalog in catalogs:
                for code in ("en", "id"):
                    terms = languages.get(code).resource_terms
                    wanted = [h for h in package.entries
                              if package.package_id == "1" or h in et.BOT_NAME_ASSETS
                              or h in lineup_codes.LINEUP_BINS]
                    for file_hash in wanted:
                        raw = _read(package, slots, file_hash)
                        if raw is None:
                            continue
                        logs: list[str] = []
                        result = _run(lambda: digest(et.rewrite_config(file_hash, raw, catalog, logs.append, terms)))
                        rec.write("rewrite_config", {"game": str(package.package_dir), "hash": f"{file_hash:016X}",
                                                     "catalog": str(c), "terms": code},
                                  {"result": result, "log": logs})
                skip = set(catalog.known) | set(catalog.graphics)
                for skip_name, skip_set in (("catalog", skip), ("none", set())):
                    rec.call("plan_scripts", {"game": str(package.package_dir), "catalog": str(c), "skip": skip_name},
                             lambda: [[f"{h:016X}", digest(r)] for h, r in et.plan_scripts(package, skip_set).items()])
                for cands in ([], candidates):
                    logs = []
                    result = _run(lambda: [[f"{h:016X}", digest(r)] for h, r in et.plan_package(
                        package, catalog, skip, logs.append, frozenset(cands)).items()])
                    rec.write("plan_package", {"game": str(package.package_dir), "catalog": str(c),
                                               "candidates": [f"{h:016X}" for h in cands]},
                              {"result": result, "log": logs})
                if sum(p.stat().st_size for p in package.shard_paths) < 60_000_000:
                    rec.call("plan_unity_package", {"game": str(package.package_dir), "catalog": str(c)},
                             lambda: [[f"{h:016X}", digest(r)] for h, r in et.plan_unity_package(package, catalog).items()])
        for text in names[:3000]:
            rec.call("pinyin_name", {"text": text}, lambda: et.pinyin_name(text))
        output = args.work / "extend-out"
        for c, catalog in catalogs:
            for cands, skip_packages in (([], []), (candidates, ["10"])):
                shutil.rmtree(output, ignore_errors=True)
                output.mkdir(parents=True)
                logs = []
                result = _run(lambda: et.extend_text(layer, catalog, output, logs.append, set(skip_packages),
                                                     frozenset(cands), languages.for_catalog(c).resource_terms))
                rec.write("extend_text", {"game": str(layer), "catalog": str(c),
                                          "candidates": [f"{h:016X}" for h in cands], "skip": skip_packages},
                          {"result": result, "log": logs, "files": tree(output)})
        shutil.rmtree(output, ignore_errors=True)
        print(f"{layer}: {rec.count} calls so far", flush=True)
    print(f"{rec.count} calls recorded in {args.out / 'calls.jsonl'}")


if __name__ == "__main__":
    main()
