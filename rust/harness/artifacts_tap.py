"""Record ``tools/run_artifacts`` and ``tools/patch_summary`` for the Rust port (rust/MAP.md, wave 4).

Cases, each a line of ``<dir>/calls.jsonl`` (``{"fn", "args", "result"}``):

- ``canonical`` (``canonical_bytes`` and ``identity_key``), ``relative_path``, ``validate_manifest``
  and ``check_input`` (``make_input_identity``) over the shared vectors
  (``rust/hokace/core/fixtures/run_artifacts/vectors.json``) and generated mutations of them;
- ``read_record`` of written records (the vectors' invalid JSON, duplicates, constants, BOM, a hard
  link, the byte limit);
- ``installed_state_key`` mutations;
- ``script``: a list of steps over a fresh folder (write, unlink, link, tree, publish with a
  failpoint, verify, rewrite the receipt), each step's result recorded;
- ``count`` (``patch_summary``) of each ``--summary`` and synthetic ones.

    .venv\\Scripts\\python.exe rust\\harness\\artifacts_tap.py <dir> --work <scratch> [--summary <json> ...]
    cargo run --release -p hokace-core --example artifacts_replay -- <dir> <scratch>

Migration tooling, run by hand: the exe, the APK and ``tools/`` never import it.
"""
from __future__ import annotations

import argparse
import copy
import json
import os
import shutil
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "tools"))
sys.path.insert(0, str(HERE))

import patch_summary  # noqa: E402
import run_artifacts as ra  # noqa: E402
from relocate_tap import Recorder, _run  # noqa: E402

VECTORS = ROOT / "rust" / "hokace" / "core" / "fixtures" / "run_artifacts" / "vectors.json"


def _canonical(rec: Recorder, vectors: dict) -> None:
    values = [vector["value"] for vector in vectors["canonical"]]
    deep: object = 1
    for _ in range(33):
        deep = [deep]
    values += [
        None, True, 0, -1, ra.MAX_INTEGER, ra.MAX_INTEGER + 1, -ra.MAX_INTEGER - 1, 1.5, 1.0, "x",
        "中文 \"q\" \\ \n\t\x01\x7f", [1, [2, [3]]], {"b": 1, "a": 2, "B": 3, "_": 4},
        {"é": 1}, {"a": {"é": 1}}, {"a": [1.5]}, deep, deep[0], {"z": deep[0]},
        {"a": "x" * 100}, [], {}, {"": None},
    ]
    for value in values:
        rec.write("canonical", {"value": value},
                  _run(lambda: [ra.canonical_bytes(value).decode("utf-8"), ra.identity_key(value)]))


def _paths(rec: Recorder, vectors: dict) -> None:
    names = list(vectors["invalid_paths"]) + [
        "1/1_0.db", "a", "a/b/c.txt", "a.b.c", "COM10", "com1", "con.txt", "x/aux", "a ", "a.", ".a", "a..b",
        "a/", "/a", "a//b", "./a", "a/../b", "a\\b", "a:b", "a<b", "a|b", "a?b", "a*b", 'a"b', "a\x1fb",
        "é", "x" * 1024, "x" * 1025, "CLOCK$", "clock$.txt", "LPT0", "lpt9.x", 5, None, ["a"],
    ]
    for name in names:
        rec.write("relative_path", {"name": name}, _run(lambda: ra.relative_path(name)))
    item = {"size": 1, "sha256": "0" * 64}
    manifests = [
        {}, {"a": item}, {"A": item, "a": item}, {"a": {"size": 1}}, {"a": {"size": True, "sha256": "0" * 64}},
        {"a": {"size": -1, "sha256": "0" * 64}}, {"a": {"size": ra.MAX_INTEGER + 1, "sha256": "0" * 64}},
        {"a": {"size": 1.0, "sha256": "0" * 64}}, {"a": {"size": 1, "sha256": "A" * 64}},
        {"a": {"size": 1, "sha256": "0" * 63}}, {"a": {"size": 1, "sha256": 5}},
        {"a": {"size": 1, "sha256": "0" * 64, "x": 1}}, {"../a": item}, {"a": []}, [], None, "a",
    ]
    for manifest in manifests:
        rec.write("validate_manifest", {"manifest": manifest},
                  _run(lambda: ra.validate_manifest(manifest) is manifest))


def _identity(vectors: dict) -> dict:
    return copy.deepcopy(vectors["receipt"]["identity"])


def _setter(path: list, value):
    def apply(identity: dict) -> dict:
        target = identity
        for key in path[:-1]:
            target = target[key]
        if value == "<delete>":
            del target[path[-1]]
        else:
            target[path[-1]] = value
        return identity
    return apply


def identity_mutations(vectors: dict) -> list[tuple[str, dict]]:
    base = _identity(vectors)
    out = [("base", base)]
    edits = [
        (["schema"], 2), (["schema"], True), (["schema"], "<delete>"), (["extra"], 1),
        (["target"], {}), (["request"], []), (["game"], None), (["translation"], {}),
        (["target", "device"], None), (["target", "provider"], ""), (["target", "package"], " "),
        (["target", "package"], "\x1c"), (["target", "android_user"], True), (["target", "android_user"], -1),
        (["target", "android_user"], ra.MAX_INTEGER + 1), (["target", "device"], "<delete>"),
        (["request", "action"], "remove"), (["request", "action"], "other"), (["request", "action"], ["x"]),
        (["request", "language"], "id"), (["request", "language"], "fr"), (["request", "options"], []),
        (["request", "options"], "<delete>"), (["game", "readiness"], "<delete>"), (["game", "files"], None),
        (["game", "files"], {"A": {"size": 1, "sha256": "0" * 64}, "a": {"size": 1, "sha256": "0" * 64}}),
        (["apks"], {}), (["apks"], None), (["apks"], [1]), (["delta"], {"x": 1}), (["delta"], {}),
        (["producer"], None), (["producer"], {}),
        (["producer", "complete"], False), (["producer", "complete"], 1), (["producer", "kind"], "windows-frozen"),
        (["producer", "kind"], ["x"]), (["producer", "schema"], 2), (["producer", "components"], {}),
        (["translation", "extra"], 1.5), (["request", "options", "é"], 1),
    ]
    components = base["producer"]["components"]
    for name in list(components):
        edits.append((["producer", "components", name], "<delete>"))
        edits.append((["producer", "components", name], {"size": 1, "sha256": "f" * 64}))
        edits.append((["producer", "components", name], "text"))
        edits.append((["producer", "components", name], [1]))
        edits.append((["producer", "components", name], {"packaged_in_apks": True}))
        edits.append((["producer", "components", name], {"packaged_in_apks": 1}))
        edits.append((["producer", "components", name], {"manifest_key": "a" * 64, "files": 3}))
        edits.append((["producer", "components", name], {"manifest_key": "a" * 64, "files": -1}))
        edits.append((["producer", "components", name], {"manifest_sha256": "a" * 64, "files_key": "b"}))
        edits.append((["producer", "components", name], {}))
        edits.append((["producer", "components", name], []))
    for path, value in edits:
        out.append((f"{'.'.join(path)}={json.dumps(value)}", _setter(path, value)(_identity(vectors))))
    windows = _identity(vectors)
    tree = {"manifest_key": "a" * 64, "files": 2}
    exe = {"size": 5, "sha256": "b" * 64}
    for kind, comps in (
        ("windows-frozen", {"executable": exe, "bundle": tree, "native": {"0": exe}}),
        ("windows-frozen", {"executable": {"size": 0, "sha256": "b" * 64}, "bundle": tree, "native": {"0": exe}}),
        ("windows-frozen", {"executable": exe, "bundle": {"manifest_key": "a" * 64, "files": 0}, "native": {"0": exe}}),
        ("windows-frozen", {"executable": exe, "bundle": tree, "native": {}}),
        ("windows-frozen", {"executable": None, "bundle": tree, "native": {"0": exe}}),
        ("windows-source", {"executable": exe, "app": tree, "tools": tree, "resources": tree, "python": tree,
                            "dependencies": [exe, tree], "native": {"0": exe}}),
        ("windows-source", {"executable": exe, "app": tree, "tools": tree, "resources": tree, "python": tree,
                            "dependencies": [], "native": {"0": exe}}),
        ("windows-source", {"executable": exe, "app": tree, "tools": tree, "resources": tree, "python": exe,
                            "dependencies": [], "native": {"0": exe}}),
    ):
        changed = copy.deepcopy(windows)
        changed["producer"] = {"schema": 1, "complete": True, "kind": kind, "components": comps}
        out.append((f"producer {kind} {len(out)}", changed))
    return out


def _inputs(rec: Recorder, vectors: dict) -> None:
    for name, identity in identity_mutations(vectors):
        rec.write("check_input", {"name": name, "identity": identity},
                  _run(lambda: ra.identity_key(ra._input(identity))))
        fields = {key: identity.get(key) for key in ("target", "request", "game", "apks", "delta", "translation",
                                                    "producer")}
        if all(key in identity for key in fields):
            rec.write("make_input_identity", {"name": name, "fields": fields},
                      _run(lambda: ra.make_input_identity(**fields)))
    identity = _identity(vectors)
    files = {"packages/1/1.db": {"size": 4, "sha256": "a" * 64}}
    normal = {"size": 4, "sha256": "b" * 64, "debuggable": False}
    delta = {"delta.bin": {"size": 4, "sha256": "c" * 64}, "staged-hashes.json": None}
    cases = [(identity, files, normal, delta), (identity, {}, normal, delta), (identity, files, {}, delta),
             (identity, files, normal, None), (identity, files, normal, {}), (identity, None, normal, delta),
             (identity, files, {**normal, "sha256": "d" * 64}, delta), ({}, files, normal, delta)]
    for name, changed in identity_mutations(vectors)[1:20]:
        cases.append((changed, files, normal, delta))
    for one, two, three, four in cases:
        rec.write("installed_state_key", {"identity": one, "files": two, "installed": three, "delta": four},
                  _run(lambda: ra.installed_state_key(one, files=two, installed=three, delta=four)))


def _records(rec: Recorder, work: Path, vectors: dict) -> None:
    folder = work / "records"
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    path = folder / "record.json"
    texts = list(vectors["invalid_json"]) + [
        '{"a": 1}', ' {"a": [1, {"b": null}]} ', '{"a": 1, "a": 2}', '{"a": {"b": 1, "b": 1}}', '[1]', '"x"',
        '{"a": NaN}', '{"a": Infinity}', '{"a": -Infinity}', '{"a": 1.5}', '{"a": 9007199254740992}',
        '﻿{"a": 1}', '{"a": "\\ud800"}', '{"é": 1}', '{"a": 1} x', '', '{', '{"a": "中"}',
        '{"a": 1}\n', '{"a":' + "[" * 40 + "]" * 40 + "}",
    ]
    for text in texts:
        path.write_text(text, encoding="utf-8", newline="")
        rec.write("read_record", {"case": "text", "bytes": text.encode("utf-8").hex()}, _run(lambda: ra.read_record(path)))
    for name, data in (("bad-utf8", b'{"a": "\xff"}'), ("oversize", b" " * (ra.MAX_JSON + 1)),
                       ("at-limit", b"{}" + b" " * (ra.MAX_JSON - 2))):
        path.write_bytes(data)
        rec.write("read_record", {"case": name, "bytes": data.hex() if len(data) < 100 else None,
                                  "size": len(data)}, _run(lambda: ra.read_record(path)))
    path.write_text('{"a": 1}', encoding="utf-8")
    os.link(path, folder / "alias.json")
    rec.write("read_record", {"case": "hard-link", "path": str(path)}, _run(lambda: ra.read_record(path)))
    (folder / "alias.json").unlink()
    path.unlink()
    rec.write("read_record", {"case": "missing", "path": str(path)}, _run(lambda: ra.read_record(path)))
    rec.write("read_record", {"case": "directory", "path": str(folder)}, _run(lambda: ra.read_record(folder)))
    shutil.rmtree(folder)


class Script:
    """Steps over one fresh folder; the replay runs the same steps."""

    def __init__(self, root: Path) -> None:
        self.root = root

    def run(self, step: dict):
        op = step["op"]
        root = self.root
        if op == "write":
            path = root / step["path"]
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(bytes.fromhex(step["hex"]))
            return None
        if op == "unlink":
            (root / step["path"]).unlink()
            return None
        if op == "rmdir":
            shutil.rmtree(root / step["path"])
            return None
        if op == "link":
            os.link(root / step["source"], root / step["path"])
            return None
        if op == "tree":
            return ra.tree_manifest(root / step.get("path", ""), exclude=frozenset(step.get("exclude", [])))
        if op == "verify_manifest":
            return ra.verify_manifest(root, step["manifest"], exclude=frozenset(step.get("exclude", [])))
        if op == "file_identity":
            return ra.file_identity(root / step["path"])
        if op == "publish":
            def kill(name: str) -> None:
                if name == step.get("failpoint"):
                    raise InterruptedError(name)
            return ra.publish_receipt(root, identity=step["identity"], run_id=step["run_id"], stage=step["stage"],
                                      references=step.get("references"),
                                      expected_artifacts=step.get("expected"), failpoint=kill)
        if op == "verify":
            return ra.verify_receipt(root, identity=step.get("identity"), input_key=step.get("input_key"),
                                     stage=step.get("stage"))
        if op == "rewrite":
            record = json.loads((root / ra.RECEIPT_NAME).read_text(encoding="utf-8"))
            if step["value"] == "<delete>":
                del record[step["field"]]
            else:
                record[step["field"]] = step["value"]
            (root / ra.RECEIPT_NAME).write_bytes(ra.canonical_bytes(record))
            return None
        if op == "clean_temps":
            for path in root.glob(f".{ra.RECEIPT_NAME}.*.tmp"):
                path.unlink()
            return None
        if op == "create_attempt":
            made = ra.create_attempt(root, run_id=step["run_id"], stage=step["stage"])
            return [len(made.name), (made / "attempt-owner.json").read_bytes().decode()]
        raise ValueError(op)


def _identity_of(data: bytes) -> dict:
    import hashlib
    return {"size": len(data), "sha256": hashlib.sha256(data).hexdigest()}


def staged_steps() -> list[dict]:
    package = b"tiny staged package"
    manifest = ra.canonical_bytes({"schema": 1, "files": {"1/1_0.db": _identity_of(package)}})
    def write(path: str, data: bytes) -> dict:
        return {"op": "write", "path": path, "hex": data.hex()}
    return [write("1/1_0.db", package), write("device_patch_summary.json", b"{}"),
            write("pristine-delta.bin", b"fixture delta bytes; not a real game delta"),
            write("expected-output-manifest.json", manifest)]


REFS = {"summary": "device_patch_summary.json", "delta": "pristine-delta.bin", "manifest": "expected-output-manifest.json"}


def scripts(vectors: dict) -> list[tuple[str, list[dict]]]:
    identity = _identity(vectors)
    removal = copy.deepcopy(identity)
    removal["request"]["action"] = "remove"
    other = copy.deepcopy(identity)
    other["request"]["language"] = "id"
    out = []
    publish = lambda run_id, **extra: {"op": "publish", "identity": identity, "run_id": run_id, "stage": "staged",  # noqa: E731
                                       "references": REFS, **extra}
    for boundary in ("artifacts_verified", "artifacts_synced", "receipt_synced", "receipt_committed", "receipt_read_back"):
        for old in (False, True):
            steps = staged_steps() + ([publish("old")] if old else [])
            steps += [publish("new", failpoint=boundary), {"op": "verify", "identity": identity, "stage": "staged"},
                      {"op": "clean_temps"}, {"op": "verify", "identity": identity, "stage": "staged"}]
            out.append((f"boundary {boundary} old={old}", steps))
    steps = staged_steps() + [publish("first"), publish("later"), {"op": "verify"},
                              {"op": "verify", "identity": other}, {"op": "verify", "stage": "pristine"},
                              {"op": "verify", "input_key": "0" * 64}, {"op": "tree"},
                              {"op": "tree", "exclude": [ra.RECEIPT_NAME]},
                              {"op": "write", "path": "1/1_0.db", "hex": (b"X" * 19).hex()}, {"op": "verify"},
                              {"op": "write", "path": "1/1_0.db", "hex": b"tiny staged package".hex()},
                              {"op": "write", "path": "extra", "hex": b"unexpected".hex()}, {"op": "verify"},
                              {"op": "unlink", "path": "extra"}, {"op": "unlink", "path": "1/1_0.db"},
                              {"op": "verify"}, {"op": "write", "path": "1/1_0.db", "hex": b"tiny staged package".hex()},
                              {"op": "verify"}]
    for field, value in (("schema", 999), ("committed", False), ("producer_key", "0" * 64), ("input_key", "0" * 64),
                         ("stage", "other"), ("run_id", ""), ("references", {}), ("references", None),
                         ("artifacts", {}), ("artifacts", {"device_patch_summary.json": {"size": 2, "sha256": "4" * 64}}),
                         ("extra", 1), ("identity", "<delete>"), ("identity", {})):
        steps += [publish("later"), {"op": "rewrite", "field": field, "value": value}, {"op": "verify"}]
    steps += [publish("later")]
    for bad in (None, {}, {"schema": 1, "kind": "windows-frozen", "complete": False, "components": {}}):
        changed = copy.deepcopy(identity)
        changed["producer"] = bad
        steps.append({**publish("bad"), "identity": changed})
    steps += [{"op": "link", "source": "1/1_0.db", "path": "alias"}, {"op": "verify"}, {"op": "tree"},
              {"op": "unlink", "path": "alias"}, {"op": "verify"}, {"op": "unlink", "path": ra.RECEIPT_NAME},
              {"op": "verify"}, {"op": "file_identity", "path": "1/1_0.db"}, {"op": "file_identity", "path": "1"},
              {"op": "file_identity", "path": "nothing"},
              {"op": "verify_manifest", "manifest": {"1/1_0.db": _identity_of(b"tiny staged package")}},
              {**publish("x"), "run_id": ""}, {**publish("x"), "stage": "nope"}, {**publish("x"), "references": {}},
              {**publish("x"), "references": {"summary": None}},
              {**publish("x"), "references": {**REFS, "delta": "absent.bin"}},
              {**publish("x"), "references": {**REFS, "delta": REFS["summary"]}},
              {**publish("x"), "references": {**REFS, "delta": None}},
              {**publish("x"), "references": {**REFS, "summary": None}},
              {**publish("x"), "references": {**REFS, "delta": "../x"}},
              {**publish("x"), "expected": {}}, {**publish("x"), "stage": "snapshot"},
              {**publish("x"), "stage": "snapshot", "references": None}]
    out.append(("mutations", steps))
    out.append(("summary-only", [{"op": "write", "path": "device_patch_summary.json", "hex": b"{}".hex()},
                                 {**publish("summary-only"),
                                  "references": {"summary": "device_patch_summary.json", "delta": None, "manifest": None}},
                                 {"op": "verify"}]))
    steps = staged_steps() + [{"op": "unlink", "path": "pristine-delta.bin"},
                              {**publish("remove"), "identity": removal, "references": {**REFS, "delta": None}},
                              {"op": "verify", "identity": removal}, {**publish("remove"), "identity": identity,
                                                                      "references": {**REFS, "delta": None}}]
    out.append(("remove", steps))
    steps = [{"op": "write", "path": "1/1_0.db", "hex": b"tiny".hex()},
             {"op": "write", "path": "expected-output-manifest.json",
              "hex": ra.canonical_bytes({"schema": 1, "files": {}}).hex()},
             {"op": "write", "path": "device_patch_summary.json", "hex": b"{}".hex()},
             {"op": "write", "path": "pristine-delta.bin", "hex": b"".hex()}, publish("empty-delta"),
             {"op": "write", "path": "expected-output-manifest.json",
              "hex": ra.canonical_bytes({"schema": 2, "files": {}}).hex()}, publish("schema"),
             {"op": "write", "path": "expected-output-manifest.json", "hex": b"[1]".hex()}, publish("list"),
             {"op": "write", "path": "device_patch_summary.json", "hex": b"{bad".hex()}, publish("summary")]
    out.append(("manifests", steps))
    steps = [{"op": "write", "path": "a/b/c.txt", "hex": b"1".hex()}, {"op": "write", "path": "a/d", "hex": b"22".hex()},
             {"op": "write", "path": "Z", "hex": b"".hex()}, {"op": "tree"}, {"op": "tree", "exclude": ["Z", "a/d"]},
             {"op": "tree", "path": "a"}, {"op": "tree", "path": "missing"}, {"op": "tree", "path": "Z"},
             {"op": "write", "path": "a/con.txt", "hex": b"".hex()}, {"op": "tree"}, {"op": "unlink", "path": "a/con.txt"},
             {"op": "write", "path": "a/é", "hex": b"".hex()}, {"op": "tree"}, {"op": "tree", "exclude": ["a/é"]},
             {"op": "unlink", "path": "a/é"}, {"op": "create_attempt", "run_id": "r", "stage": "staged"},
             {"op": "create_attempt", "run_id": "", "stage": "staged"},
             {"op": "create_attempt", "run_id": "r", "stage": "x"}]
    out.append(("trees", steps))
    return out


def _scripts(rec: Recorder, work: Path, vectors: dict) -> None:
    for name, steps in scripts(vectors):
        root = work / "script"
        shutil.rmtree(root, ignore_errors=True)
        root.mkdir(parents=True)
        script = Script(root)
        results = []
        for step in steps:
            result = _run(lambda: script.run(step))
            if step["op"] == "create_attempt" and "ok" in result:
                for path in root.iterdir():
                    if path.is_dir() and len(path.name) == 36:
                        shutil.rmtree(path)
            results.append(result)
        rec.write("script", {"name": name, "root": str(root), "steps": steps}, {"ok": results})
    shutil.rmtree(work / "script", ignore_errors=True)


def _counts(rec: Recorder, summaries: list[Path]) -> None:
    values = [json.loads(path.read_text(encoding="utf-8")) for path in summaries] + [
        {}, {"packages": [{"mode": "graphics", "stage_report": {"replacement_count": 3}},
                          {"mode": "rebuilt", "textures": 2, "stage_report": {"replacement_count": 5}},
                          {"mode": "added-from-apk", "stage_report": {"replacement_count": 4}},
                          {"stage_report": {"replacement_count": 1}}],
             "graphics_skipped": [{"skipped_count": 2}, {}], "append_skipped": [{"assets": 4, "textures": 1}, {}],
             "text_skipped": [{"dropped_count": 7}]},
        {"packages": [{"mode": "full"}]}, {"packages": [{"mode": "full", "stage_report": {}}]},
    ]
    for summary in values:
        rec.write("count", {"summary": summary},
                  {"translated": _run(lambda: list(patch_summary.count_translated(summary))),
                   "graphics": _run(lambda: patch_summary.count_untranslated_graphics(summary)),
                   "text": _run(lambda: patch_summary.count_untranslated_text(summary))})


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("out", type=Path)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--summary", type=Path, action="append", default=[])
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    args.work.mkdir(parents=True, exist_ok=True)
    vectors = json.loads(VECTORS.read_text(encoding="utf-8"))
    rec = Recorder(args.out)
    _canonical(rec, vectors)
    _paths(rec, vectors)
    _inputs(rec, vectors)
    _records(rec, args.work, vectors)
    _scripts(rec, args.work, vectors)
    _counts(rec, args.summary)
    print(f"{rec.count} calls recorded in {args.out / 'calls.jsonl'}")


if __name__ == "__main__":
    main()
