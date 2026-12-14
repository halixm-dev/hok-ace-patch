"""Record ``tools/pristine_delta`` for the Rust port (rust/MAP.md, wave 4).

The tap builds its layers under ``--work`` from ``--pristine`` and ``--staged`` (two layers' package
folders, the 2026-11-25 dump's ``clean-game`` and ``game``), keeps them for the replay, and records, each
a line of ``<dir>/calls.jsonl`` (``{"fn", "args", "result"}``):

- ``make`` of four pristine/staged pairs, with and without fingerprints: the encoded delta's SHA-256,
  length and header; the bytes go to ``<dir>/deltas/`` for the later cases;
- ``decode`` of every delta and of corrupted copies (``<dir>/cases/``): the re-encoded SHA-256;
- ``rebuild`` into a separate folder and in place, over layers with files missing, changed, pristine
  and translated, with a fallback; ``accept_replaced`` after each; ``restore_assets`` on a package copy;
- ``text_not_pristine``, ``layer_verdict``, ``files_at``, ``load_staged_hashes`` /
  ``record_staged_hashes``.

    set HOK_CODECS=python
    .venv\\Scripts\\python.exe rust\\harness\\delta_tap.py <dir> --work <scratch> --pristine <builtin>
        --staged <builtin> [--staged-output <out-en>] [--summary <device_patch_summary.json> ...]
    cargo run --release -p hokace-core --example delta_replay -- <dir> <scratch>

Migration tooling, run by hand: the exe, the APK and ``tools/`` never import it.
"""
from __future__ import annotations

import argparse
import hashlib
import json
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
import pristine_delta as pd  # noqa: E402
import qts_relocate  # noqa: E402
from extensions_tap import tree  # noqa: E402
from relocate_tap import Recorder, _run  # noqa: E402

PACKAGES = ["1", "10", "21", "1050016095"]


def copy_layer(source: Path, target: Path) -> None:
    shutil.rmtree(target, ignore_errors=True)
    shutil.copytree(source, target)


def build_inputs(work: Path, pristine: Path, staged: Path) -> dict[str, Path]:
    """The layers the cases read; the replay reads the same folders."""
    p, s = work / "pristine", work / "staged"
    for folder in (p, s):
        shutil.rmtree(folder, ignore_errors=True)
        folder.mkdir(parents=True)
    for package in PACKAGES:
        shutil.copytree(pristine / package, p / package)
        shutil.copytree(staged / package, s / package)
    # A package the install created, and a file edited in place and grown.
    (s / "77").mkdir()
    for path in (pristine / "1050016095").iterdir():
        shutil.copyfile(path, s / "77" / path.name.replace("1050016095", "77"))
    shard = s / "1050016095" / "1050016095_0.db"
    data = bytearray(shard.read_bytes())
    data[9000:9064] = bytes(range(64))
    data[4096 * 3 + 10] ^= 0xFF
    data += b"\x5a" * 5000
    shard.write_bytes(bytes(data))
    (s / "notes").mkdir()
    (s / "notes" / "x.db").write_bytes(b"skip")
    (s / "1" / ".db").write_bytes(b"skip")
    return {"pristine": p, "staged": s}


def delta_digest(delta: pd.Delta) -> dict:
    data = pd.encode(delta)
    return {"sha256": hashlib.sha256(data).hexdigest(), "bytes": len(data)}


def _make(rec: Recorder, out: Path, pairs: list[tuple[str, Path, Path, bool]]) -> dict[str, Path]:
    deltas = {}
    (out / "deltas").mkdir(exist_ok=True)
    for name, pristine, staged, fingerprint in pairs:
        info = {"name": name, "language": "en", "n": 1.5, "中": [True, None]}
        result = _run(lambda: pd.make(pristine, staged, info=info, fingerprint=fingerprint))
        args = {"name": name, "pristine": str(pristine), "staged": str(staged), "fingerprint": fingerprint,
                "info": info}
        if "ok" in result:
            data = pd.encode(result["ok"])
            path = out / "deltas" / f"{name}.bin"
            path.write_bytes(data)
            header_end = data.index(b"\n", len(pd.MAGIC))
            result = {"ok": {"sha256": hashlib.sha256(data).hexdigest(), "bytes": len(data),
                             "header": data[len(pd.MAGIC):header_end].decode(),
                             "staged_hashes": sorted(result["ok"].staged_hashes),
                             "range_bytes": result["ok"].range_bytes,
                             "kept_body_bytes": result["ok"].kept_body_bytes}}
            deltas[name] = path
        rec.write("make", args, result)
    return deltas


def _recompose(data: bytes, mutate) -> bytes:
    end = data.index(b"\n", len(pd.MAGIC))
    header = json.loads(data[len(pd.MAGIC):end])
    mutate(header)
    return pd.MAGIC + json.dumps(header, separators=(",", ":")).encode() + data[end:]


def _first_body(header: dict) -> dict:
    package = next(p for p, a in header["asset_bodies"].items() if a)
    return header["asset_bodies"][package][next(iter(header["asset_bodies"][package]))]


def corruptions(plain: bytes, fingerprinted: bytes) -> dict[str, bytes]:
    end = fingerprinted.index(b"\n", len(pd.MAGIC))
    cases = {
        "no-magic": b"X" + fingerprinted[1:],
        "bad-json": pd.MAGIC + b"{bad\n" + fingerprinted[end + 1:],
        "bad-utf8": pd.MAGIC + b"\xff\xfe\n",
        "no-newline": pd.MAGIC + b'{"schema":1}',
        "list-header": pd.MAGIC + b"[1]\n",
        "schema-2": fingerprinted.replace(b'"schema":1', b'"schema":2', 1),
        "schema-missing": fingerprinted.replace(b'"schema":1,', b"", 1),
        "cut-body": fingerprinted[:end + 30],
        "cut-trailer": plain[:-2],
        "flipped-body": fingerprinted[:end + 40] + bytes([fingerprinted[end + 40] ^ 0x55]) + fingerprinted[end + 41:],
        "bad-zlib-header": fingerprinted[:end + 1] + b"\x78\x00" + fingerprinted[end + 3:],
        "body-bytes": fingerprinted.replace(b'"body_bytes":', b'"body_bytes":1', 1),
        "invalid-path": _recompose(fingerprinted, lambda h: h["files"][0].update(path="1/..")),
        "deep-path": _recompose(fingerprinted, lambda h: h["files"][0].update(path="a/1/b")),
        "bad-assets": _recompose(fingerprinted, lambda h: h["assets"].update(x={})),
        "bad-asset-pair": _recompose(fingerprinted, lambda h: h["assets"][next(iter(h["assets"]))].update(z=[1])),
        "assets-null": _recompose(fingerprinted, lambda h: h.update(assets=None)),
        "kept-flipped": fingerprinted[:-1] + bytes([fingerprinted[-1] ^ 1]),
        "extra-bytes": plain + b"extra",
        "bodies-package": _recompose(fingerprinted, lambda h: h["asset_bodies"].update(x={})),
        "bodies-empty-chunks": _recompose(fingerprinted, lambda h: _first_body(h).update(chunks=[])),
        "bodies-negative-raw": _recompose(fingerprinted, lambda h: _first_body(h)["chunks"][0].__setitem__(0, -1)),
        "bodies-span": _recompose(fingerprinted, lambda h: _first_body(h)["chunks"][0].__setitem__(1, 10**12)),
        "bodies-span-float": _recompose(fingerprinted, lambda h: _first_body(h)["chunks"][0].__setitem__(2, 1.0)),
        "bodies-short-chunk": _recompose(fingerprinted, lambda h: _first_body(h)["chunks"][0].pop()),
        "bodies-int-chunk": _recompose(fingerprinted, lambda h: _first_body(h)["chunks"].__setitem__(0, 7)),
        "bodies-record-int": _recompose(fingerprinted, lambda h: _first_body(h).update(record=5)),
        "bodies-record-short": _recompose(fingerprinted, lambda h: _first_body(h).update(record=[0])),
        "bodies-record-long": _recompose(fingerprinted, lambda h: _first_body(h).update(record=[0, 1, 2])),
        "bodies-head": _recompose(fingerprinted, lambda h: _first_body(h).update(head="a")),
        "bodies-no-chunks": _recompose(fingerprinted, lambda h: _first_body(h).pop("chunks")),
        "bodies-no-head": _recompose(fingerprinted, lambda h: _first_body(h).pop("head")),
        "bodies-list": _recompose(fingerprinted, lambda h: h["asset_bodies"].update({"1": [1]})),
        "bodies-item-list": _recompose(fingerprinted, lambda h: h["asset_bodies"].update({"1": {"A": [1]}})),
        "bodies-bytes": _recompose(fingerprinted, lambda h: h.update(asset_body_bytes=1)),
        "info-empty": _recompose(plain, lambda h: h.update(info=[])),
    }
    return cases


def _decode(rec: Recorder, out: Path, deltas: dict[str, Path]) -> None:
    cases_dir = out / "cases"
    cases_dir.mkdir(exist_ok=True)
    inputs = {name: path for name, path in deltas.items()}
    for name, data in corruptions(deltas["plain"].read_bytes(), deltas["fingerprinted"].read_bytes()).items():
        path = cases_dir / f"{name}.bin"
        path.write_bytes(data)
        inputs[name] = path
    for name, path in inputs.items():
        result = _run(lambda: delta_digest(pd.read(path)))
        rec.write("decode", {"name": name, "path": str(path)}, result)
    rec.write("decode", {"name": "absent", "path": str(cases_dir / "absent.bin")},
              _run(lambda: delta_digest(pd.read(cases_dir / "absent.bin"))))


def _report(report: pd.RebuildReport) -> dict:
    return {"rebuilt": report.rebuilt, "pristine": report.pristine, "unmatched": report.unmatched}


def _rebuild_case(rec: Recorder, work: Path, name: str, source: Path, delta: Path, fallback: Path | None,
                  in_place: bool) -> None:
    layer = work / "case-layer"
    copy_layer(source, layer)
    out = layer if in_place else work / "case-out"
    if not in_place:
        shutil.rmtree(out, ignore_errors=True)
        out.mkdir()
    logs: list[str] = []
    main = pd.read(delta)
    extra = pd.read(fallback) if fallback else None
    result = _run(lambda: _report(pd.rebuild(layer, main, out, fallback=extra, log=logs.append)))
    files = tree(out)
    accepted = None
    if "ok" in result and not in_place:
        report = pd.RebuildReport(result["ok"]["rebuilt"], result["ok"]["pristine"], result["ok"]["unmatched"])
        accepted = _run(lambda: [list(x) if isinstance(x, list) else x
                                 for x in pd.accept_replaced(layer, main, report, fallback=extra)])
    rec.write("rebuild", {"name": name, "source": str(source), "delta": str(delta),
                          "fallback": str(fallback) if fallback else None, "in_place": in_place},
              {"result": result, "log": logs, "files": files, "accept": accepted})


def junk(path: Path, count: int = 100) -> None:
    with path.open("ab") as stream:
        stream.write(b"\xa5" * count)


def build_layers(work: Path, inputs: dict[str, Path], staged_output: Path | None) -> dict[str, Path]:
    p, s = inputs["pristine"], inputs["staged"]
    layers = {}
    mixed = work / "layer-mixed"  # missing, changed, pristine and translated files
    copy_layer(s, mixed)
    (mixed / "10" / "10_0.db").unlink()
    junk(mixed / "1" / "1_0.db")
    shutil.rmtree(mixed / "21")
    shutil.copytree(p / "21", mixed / "21")
    layers["mixed"] = mixed
    update = work / "layer-update"  # an update replaced files
    copy_layer(s, update)
    for name in ("1.db", "1_0.db"):
        junk(update / "1" / name)
    shutil.rmtree(update / "21")
    shutil.copytree(p / "21", update / "21")
    junk(update / "21" / "21_0.db")
    shutil.rmtree(update / "10")
    (update / "1050016095" / "1050016095.db").unlink()
    layers["update"] = update
    removed = work / "layer-removed"  # the update removed an index but left a changed shard
    copy_layer(p, removed)
    (removed / "1" / "1.db").unlink()
    junk(removed / "1" / "1_0.db")
    junk(removed / "10" / "10_0.db")
    layers["removed"] = removed
    if staged_output is not None:
        other = work / "layer-other"  # the fallback's install
        copy_layer(s, other)
        for path in (staged_output / "1").iterdir():
            shutil.copyfile(path, other / "1" / path.name)
        layers["other"] = other
    layers["staged"] = s
    layers["pristine"] = p
    return layers


def build_synthetic(work: Path, pristine: Path) -> dict[str, Path]:
    """Package 10 with a few assets rewritten in place at the same length: the restorable case."""
    import device_extensions as de
    from wxq_patch import qtsvfs

    p, s = work / "syn-pristine", work / "syn-staged"
    for folder in (p, s):
        shutil.rmtree(folder, ignore_errors=True)
        folder.mkdir(parents=True)
    shutil.copytree(pristine / "10", p / "10")
    shutil.copytree(pristine / "10", s / "10")
    package = qtsvfs.QtsPackage(p / "10")
    slots = package.build_slot_map()
    jobs = {}
    for file_hash in sorted(package.entries):
        if len(jobs) == 6:
            break
        entry = package.entries[file_hash]
        if entry.compression not in de.WRITABLE_COMPRESSION or len(slots.get(file_hash) or {}) != 1:
            continue
        raw = qts_relocate.read_raw(package, slots, file_hash)
        if raw and len(raw) > 64:
            jobs[file_hash] = bytes(b ^ 0x21 for b in raw[:32]) + raw[32:]
    written, refused = de.write_assets(s / "10", jobs)
    print(f"synthetic: {len(written)} written, {len(refused)} refused")
    layer = work / "layer-synthetic"
    copy_layer(s, layer)
    junk(layer / "10" / "10_0.db")
    return {"pristine": p, "staged": s, "layer": layer}


def _restore(rec: Recorder, work: Path, inputs: dict[str, Path], delta: Path, cases=None) -> None:
    main = pd.read(delta)
    for name, package, prep, only in cases or (("staged", "1", None, False), ("junk", "1", "junk", False),
                                      ("pristine", "1", "pristine", False), ("token", "1", "token", False),
                                      ("staged-10", "10", None, False), ("modified", "1", None, True),
                                      ("modified-junk", "1", "junk", True), ("modified-token", "1", "token", True),
                                      ("modified-10", "10", None, True), ("modified-21", "21", None, True),
                                      ("modified-pristine", "1", "pristine", True)):
        target = work / "restore" / package
        source = inputs["pristine" if prep == "pristine" else "staged"] / package
        shutil.rmtree(target.parent, ignore_errors=True)
        shutil.copytree(source, target)
        if prep == "junk":
            junk(target / f"{package}_0.db")
        if prep == "token":
            # The update rewrote one recorded asset's check token.
            from wxq_patch.qtsvfs import QtsPackage
            pkg = QtsPackage(target)
            index = bytearray(pkg.index_path.read_bytes())
            first = next(n for n, (before, _) in main.assets[package].items() if before is not None)
            entry = pkg.entries[int(first, 16)]
            index[entry.entry_offset + 60] ^= 0xFF
            pkg.index_path.write_bytes(bytes(index))
        recorded = (main.assets or {}).get(package, {})
        if only:  # the assets the install modified, not the ones it appended
            recorded = {n: pair for n, pair in recorded.items() if pair[0] is not None}
        bodies = (main.bodies or {}).get(package, {})
        result = _run(lambda: pd.restore_assets(target, recorded, bodies))
        rec.write("restore_assets", {"name": name, "package": package, "source": str(source), "prep": prep,
                                     "only_modified": only, "delta": str(delta)},
                  {"result": result, "files": tree(target)})
    shutil.rmtree(work / "restore", ignore_errors=True)


def _small(rec: Recorder, work: Path, inputs: dict[str, Path], deltas: dict[str, Path],
           summaries: list[Path]) -> None:
    for path in summaries:
        summary = json.loads(path.read_text(encoding="utf-8"))
        rec.write("text_not_pristine", {"summary": summary}, _run(lambda: pd.text_not_pristine(summary)))
    synthetic = [
        {}, {"counts": {"tables": 3}},
        {"counts": {"tables": 2}, "packages": [{"mode": "full", "stage_report": {"replacement_count": 2}}]},
        {"counts": {"tables": 5}, "packages": [{"mode": "fit-only", "stage_report": {"replacement_count": 1}},
                                               {"mode": "skipped"}],
         "text_skipped": [{"dropped_count": 2}, {}]},
        {"packages": [{"mode": "full"}]},
        {"packages": [{"mode": "relocated-text", "stage_report": {}}]},
    ]
    for summary in synthetic:
        rec.write("text_not_pristine", {"summary": summary}, _run(lambda: pd.text_not_pristine(summary)))
    reports = [None, pd.RebuildReport(), pd.RebuildReport(["1/1.db"], ["2/2.db"]),
               pd.RebuildReport(["1/1.db"], [], {"3/3_0.db": "changed", "3/3.db": "missing"})]
    for translated in ([], ["1/1.db"], ["1/1.db", "9/9.db"]):
        for report in reports:
            for refused in (None, {}, {"3": "why", "1": "no"}):
                verdict = pd.layer_verdict(translated, report, refused)
                rec.write("layer_verdict", {"translated": translated,
                                            "report": None if report is None else _report(report),
                                            "refused": refused},
                          {"ok": [verdict.kind.value, list(verdict.names)]})
    for name, path in deltas.items():
        hashes = pd.read(path).staged_hashes
        for layer in ("staged", "pristine"):
            rec.write("files_at", {"layer": str(inputs[layer]), "delta": str(path)},
                      _run(lambda: pd.files_at(inputs[layer], hashes)))
    rec.write("files_at", {"layer": str(inputs["staged"]), "delta": None}, _run(lambda: pd.files_at(inputs["staged"], set())))
    record = work / "hashes" / pd.STAGED_HASHES_NAME
    shutil.rmtree(record.parent, ignore_errors=True)
    steps = [("load", None), ("record", ["b" * 64, "a" * 64]), ("record", ["a" * 64, "c" * 64]), ("load", None),
             ("write", b"{bad"), ("load", None), ("write", b'{"sha256": "ab"}'), ("load", None),
             ("write", b'{"x": 1}'), ("load", None), ("record", ["d" * 64])]
    for kind, value in steps:
        if kind == "write":
            record.write_bytes(value)
            continue
        if kind == "record":
            pd.record_staged_hashes(record, value)
        rec.write("staged_hashes", {"kind": kind, "value": value},
                  {"ok": sorted(pd.load_staged_hashes(record)),
                   "file": record.read_bytes().hex() if record.exists() else None})


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("out", type=Path)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--pristine", type=Path, required=True)
    parser.add_argument("--staged", type=Path, required=True)
    parser.add_argument("--staged-output", type=Path)
    parser.add_argument("--summary", type=Path, action="append", default=[])
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    args.work.mkdir(parents=True, exist_ok=True)
    engine_hooks.install_btree_slot_map()
    rec = Recorder(args.out)
    inputs = build_inputs(args.work, args.pristine, args.staged)
    p, s = inputs["pristine"], inputs["staged"]
    pairs = [("plain", p, s, False), ("fingerprinted", p, s, True), ("reverse", s, p, True)]
    if args.staged_output:
        pairs.append(("output", p, args.staged_output, True))
    pairs.append(("empty", p, args.work / "empty-missing", False))
    synthetic = build_synthetic(args.work, args.pristine)
    pairs.append(("synthetic", synthetic["pristine"], synthetic["staged"], True))
    deltas = _make(rec, args.out, pairs)
    _decode(rec, args.out, deltas)
    layers = build_layers(args.work, inputs, args.staged_output)
    for layer_name, layer in layers.items():
        for delta_name in ("fingerprinted", "plain"):
            _rebuild_case(rec, args.work, f"{layer_name}/{delta_name}", layer, deltas[delta_name], None, False)
        if "output" in deltas:
            _rebuild_case(rec, args.work, f"{layer_name}/fallback", layer, deltas["fingerprinted"],
                          deltas["output"], False)
    _rebuild_case(rec, args.work, "staged/in-place", layers["staged"], deltas["fingerprinted"], None, True)
    _rebuild_case(rec, args.work, "mixed/in-place", layers["mixed"], deltas["fingerprinted"], None, True)
    _restore(rec, args.work, inputs, deltas["fingerprinted"])
    _rebuild_case(rec, args.work, "synthetic/update", synthetic["layer"], deltas["synthetic"], None, False)
    _rebuild_case(rec, args.work, "synthetic/staged", synthetic["staged"], deltas["synthetic"], None, False)
    _restore(rec, args.work, {"staged": synthetic["staged"], "pristine": synthetic["pristine"]},
             deltas["synthetic"], [("synthetic", "10", None, True), ("synthetic-junk", "10", "junk", True),
                                   ("synthetic-token", "10", "token", True), ("synthetic-all", "10", None, False)])
    _small(rec, args.work, inputs, deltas, args.summary)
    for folder in ("case-layer", "case-out"):
        shutil.rmtree(args.work / folder, ignore_errors=True)
    print(f"{rec.count} calls recorded in {args.out / 'calls.jsonl'}")


if __name__ == "__main__":
    main()
