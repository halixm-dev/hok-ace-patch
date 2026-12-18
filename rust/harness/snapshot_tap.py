"""Record ``tools/mobile_snapshot`` for the Rust port (rust/MAP.md, wave 4).

Cases, each a line of ``<dir>/calls.jsonl`` (``{"fn", "args", "result"}``):

- ``validate_path`` of names in both scopes;
- ``extract``: a tar this tap writes under ``<work>/tars`` (ustar, GNU and pax; long names, links,
  duplicates, refused paths, bad version files, truncated and corrupt streams, budgets, the file and
  entry limits), extracted from a path and from a stream, with what the destination holds after;
- ``package_files_at`` over manifests;
- ``script``: steps over a fresh folder (extract, verify, read_manifest, files_at, write, unlink,
  checkpoint publish and reuse), each step's result recorded.

    .venv\\Scripts\\python.exe rust\\harness\\snapshot_tap.py <dir> --work <scratch>
    cargo run --release -p hokace-core --example snapshot_replay -- <dir>

Migration tooling, run by hand: the exe, the APK and ``tools/`` never import it.
"""
from __future__ import annotations

import argparse
import copy
import hashlib
import io
import json
import shutil
import sys
import tarfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "tools"))
sys.path.insert(0, str(HERE))

import mobile_snapshot as ms  # noqa: E402
from artifacts_tap import VECTORS, _identity  # noqa: E402
from relocate_tap import Recorder, _run, payload  # noqa: E402

INFO = json.dumps({"version": "1.10.8.2", "res": 7}).encode()
GOOD = [
    ("packages", None), ("packages/1", None), ("packages/1/1.info", INFO), ("packages/1/1.db", payload(1, 3000)),
    ("packages/1/1_2.db", payload(2, 20000)), ("packages/10", None), ("packages/10/10_123.db", payload(3, 1)),
    ("packages/10/10.db", b""), ("packages/builtin", None), ("packages/builtin/Merge", None),
    ("packages/builtin/Merge/42", None), ("packages/builtin/CleanCopy", None), ("packages/builtin/Globalindex", None),
    ("packages/builtin/Globalindex/GlobalIndexPrime.data", payload(4, 700)),
    ("Watchdog", None), ("Watchdog/a", None), ("Watchdog/a/b.log", b"log line\n"),
    ("packages/4294967295/4294967295.db", payload(5, 10)),
]


def _member(name: str, data: bytes | None, kind: bytes | None = None, **extra) -> tuple:
    return (name, data, kind, extra)


def build_tar(entries: list, fmt: int = tarfile.GNU_FORMAT) -> bytes:
    out = io.BytesIO()
    with tarfile.open(fileobj=out, mode="w", format=fmt) as tar:
        for entry in entries:
            name, data, kind, extra = entry if len(entry) == 4 else (*entry, None, {})
            info = tarfile.TarInfo(name)
            info.mtime = 1700000000
            if data is None and kind is None:
                info.type = tarfile.DIRTYPE
                info.mode = 0o755
                tar.addfile(info)
                continue
            if kind is not None:
                info.type = kind
            for key, value in extra.items():
                setattr(info, key, value)
            if info.type in (tarfile.SYMTYPE, tarfile.LNKTYPE, tarfile.FIFOTYPE, tarfile.CHRTYPE):
                tar.addfile(info)
                continue
            info.size = len(data or b"")
            tar.addfile(info, io.BytesIO(data or b""))
    return out.getvalue()


def _set_checksum_bad(raw: bytes, offset: int) -> bytes:
    data = bytearray(raw)
    data[offset + 148:offset + 156] = b"0000000\x00"
    return bytes(data)


def tars() -> list[tuple[str, bytes, int]]:
    """(name, bytes, maximum_bytes)."""
    out: list[tuple[str, bytes, int]] = []
    good = build_tar(GOOD)
    out += [("good-gnu", good, ms.MAX_BYTES), ("good-ustar", build_tar(GOOD, tarfile.USTAR_FORMAT), ms.MAX_BYTES),
            ("good-pax", build_tar(GOOD, tarfile.PAX_FORMAT), ms.MAX_BYTES)]
    long = "Watchdog/" + "/".join(["d" * 100, "e" * 60])
    lines = [("packages/1/1.info", INFO), (long, b"long")]
    out += [("long-gnu", build_tar(lines), ms.MAX_BYTES), ("long-pax", build_tar(lines, tarfile.PAX_FORMAT), ms.MAX_BYTES)]
    base = [("packages/1/1.info", INFO)]
    for label, extra in (
        ("duplicate", [("packages/1/1.db", b"a"), ("packages/1/1.db", b"b")]),
        ("duplicate-dir", [("packages/1", None), ("packages/1", None)]),
        ("symlink", [_member("packages/1/1.db", None, tarfile.SYMTYPE, linkname="x")]),
        ("hardlink", [_member("packages/1/1.db", None, tarfile.LNKTYPE, linkname="packages/1/1.info")]),
        ("fifo", [_member("packages/1/1.db", None, tarfile.FIFOTYPE)]),
        ("contiguous", [_member("packages/1/1.db", b"cont", tarfile.CONTTYPE)]),
        ("old-regular", [_member("packages/1/1.db", b"old", tarfile.AREGTYPE)]),
        ("old-dir", [_member("packages/7/", b"", tarfile.AREGTYPE)]),
        ("dotdot", [("packages/../x", b"1")]),
        ("absolute", [("/packages/1/1.db", b"1")]),
        ("backslash", [("packages\\1\\1.db", b"1")]),
        ("other-package", [("packages/1/2.db", b"1")]),
        ("bad-id", [("packages/x/x.db", b"1")]),
        ("big-id", [("packages/4294967296/4294967296.db", b"1")]),
        ("long-id", [("packages/12345678901/12345678901.db", b"1")]),
        ("shard-4", [("packages/1/1_1234.db", b"1")]),
        ("root-file", [("readme.txt", b"1")]),
        ("deep", [("packages/1/x/1.db", b"1")]),
        ("merge-bad", [("packages/builtin/Merge/x", None)]),
        ("merge-file", [("packages/builtin/Merge/5/5.db", b"1")]),
        ("watchdog-root-file", [("Watchdog", b"1")]),
        ("watchdog-deep", [("Watchdog/a/b/c/d/e", b"1")]),
        ("watchdog-name", [("Watchdog/a b", b"1")]),
        ("watchdog-dir", [("Watchdog", None), ("Watchdog/a/b/c/d", None)]),
        ("dot", [("packages/./1", None)]),
        ("empty-part", [("packages//1", None)]),
        ("trailing-slash-file", [("packages/1/1.db/", b"x")]),
        ("too-long", [("Watchdog/" + "a" * 120 + "/" + "b" * 120 + "/" + "c" * 120 + "/" + "d" * 120 + "/e", b"x")]),
    ):
        out.append((label, build_tar(base + extra), ms.MAX_BYTES))
    for label, info in (("no-info", None), ("info-list", b"[1]"), ("info-int-version", b'{"version": 1}'),
                        ("info-bad-json", b"{oops"), ("info-bom", b'\xef\xbb\xbf{"version": "x"}'),
                        ("info-latin1", b'{"version": "\xe9"}'), ("info-crlf", b'{\r\n"version":\r\n"x"}'),
                        ("info-unicode", json.dumps({"version": "版本", "n": [1.5, None, True]}).encode())):
        entries = [("packages/1/1.db", b"db")] + ([("packages/1/1.info", info)] if info is not None else [])
        out.append((label, build_tar(entries), ms.MAX_BYTES))
    out.append(("dirs-only", build_tar([("packages", None)]), ms.MAX_BYTES))
    out += [("empty", b"", ms.MAX_BYTES), ("zeros", b"\0" * 1024, ms.MAX_BYTES), ("zeros-short", b"\0" * 512, ms.MAX_BYTES),
            ("short-header", good[:300], ms.MAX_BYTES), ("cut-member", good[:good.index(INFO) + 10], ms.MAX_BYTES),
            ("cut-second-header", good[:2048 + 100], ms.MAX_BYTES), ("bad-first", _set_checksum_bad(good, 0), ms.MAX_BYTES),
            ("garbage", payload(9, 4000), ms.MAX_BYTES), ("no-eof-blocks", good[:len(good) - 10240], ms.MAX_BYTES)]
    # A bad checksum past the first header: tarfile ends the archive there.
    second = build_tar([("packages/1/1.info", INFO), ("packages/1/1.db", b"db")])
    out.append(("bad-second", _set_checksum_bad(second, 1024), ms.MAX_BYTES))
    for limit in (0, -1, ms.MAX_BYTES + 1, 1, 5000, 10240, 10241, 20480, 30000, len(good) - 1, len(good), 26000):
        out.append((f"budget-{limit}", good, limit))
    many = [("packages/1/1.info", INFO)] + [(f"Watchdog/f{i}", b"") for i in range(ms.MAX_FILES)]
    out.append(("too-many-files", build_tar(many), ms.MAX_BYTES))
    dirs = [("packages/1/1.info", INFO)] + [(f"Watchdog/d{i}", None) for i in range(ms.MAX_FILES * 2)]
    out.append(("too-many-entries", build_tar(dirs), ms.MAX_BYTES))
    return out


def _listing(path: Path) -> list | None:
    if not path.exists():
        return None
    return sorted(p.relative_to(path).as_posix() + ("/" if p.is_dir() else f" {p.stat().st_size}")
                  for p in path.rglob("*"))


def _extracts(rec: Recorder, work: Path) -> None:
    folder = work / "tars"
    folder.mkdir(parents=True, exist_ok=True)
    for name, data, limit in tars():
        source = folder / f"{name}.tar"
        source.write_bytes(data)
        for mode in ("path", "stream"):
            if mode == "path" and limit != ms.MAX_BYTES and not name.startswith("budget-0"):
                continue
            destination = work / "out" / f"{name}-{mode}"
            shutil.rmtree(destination, ignore_errors=True)
            if mode == "path":
                result = _run(lambda: ms.extract_snapshot(source, destination, maximum_bytes=limit))
            else:
                def stream() -> dict:
                    with source.open("rb") as handle:
                        return ms.extract_snapshot_stream(handle, destination, maximum_bytes=limit)
                result = _run(stream)
            manifest = destination / "manifest.json"
            raw = manifest.read_bytes().hex() if manifest.exists() else None
            rec.write("extract", {"name": name, "tar": str(source), "dest": str(destination), "mode": mode,
                                  "maximum": limit},
                      {"result": result, "after": _listing(destination), "manifest": raw})
            shutil.rmtree(destination, ignore_errors=True)
    # An existing destination is refused and left alone.
    destination = work / "out" / "exists"
    destination.mkdir(parents=True, exist_ok=True)
    rec.write("extract", {"name": "exists", "tar": str(folder / "good-gnu.tar"), "dest": str(destination),
                          "mode": "path", "maximum": ms.MAX_BYTES, "keep": True},
              {"result": _run(lambda: ms.extract_snapshot(folder / "good-gnu.tar", destination)),
               "after": _listing(destination), "manifest": None})
    missing = folder / "missing.tar"
    destination = work / "out" / "missing"
    rec.write("extract", {"name": "missing", "tar": str(missing), "dest": str(destination), "mode": "path",
                          "maximum": ms.MAX_BYTES},
              {"result": _run(lambda: ms.extract_snapshot(missing, destination)), "after": _listing(destination),
               "manifest": None})


def _validate(rec: Recorder) -> None:
    names = [name for name, _ in GOOD] + [
        "", "/", "a\\b", "/packages", "packages/", "packages/1/", ".", "..", "packages/./1", "Watchdog",
        "Watchdog/a", "Watchdog/a/b/c/d", "Watchdog/a/b/c/d/e", "Watchdog/" + "a" * 128, "Watchdog/" + "a" * 129,
        "Watchdog/é", "Watchdog/a:b", "packages/builtin/Merge", "packages/builtin/Merge/0000000000",
        "packages/builtin/Merge/4294967296", "packages/builtin/CleanCopy/12", "packages/builtin/Other",
        "packages/builtin/Merge/1/2", "packages/0/0.db", "packages/01/01_1.db", "packages/1/1_.db",
        "packages/1/1_12.db", "packages/1/1.info", "packages/1/1.INFO", "packages/1/1.db.bak", "packages/1",
        "packages/١/١.db", "packages/1/1_١.db", GLOBAL_INDEX_DIR, "x" * 513, "Watchdog/" + "a/" * 260,
        "packages/builtin/Globalindex", "packages/builtin", "packages/1/1.db\n", "Watchdog/a\n",
    ]
    for name in names:
        for directory in (False, True):
            rec.write("validate_path", {"name": name, "directory": directory},
                      _run(lambda: ms.validate_path(name, directory=directory)))


GLOBAL_INDEX_DIR = "packages/builtin/Globalindex/GlobalIndexPrime.data"


def _files_at(rec: Recorder) -> None:
    manifest = {"files": {
        "packages/10/10.db": {"sha256": "a"}, "packages/9/9.db": {"sha256": "a"}, "packages/1/1_2.db": {"sha256": "b"},
        "packages/1/1.db": {"sha256": "a"}, "packages/1/1.info": {"sha256": "a"}, "packages/x/x.db": {"sha256": "a"},
        "packages/builtin/Globalindex/GlobalIndexPrime.data": {"sha256": "a"}, "Watchdog/a.db": {"sha256": "a"},
        "packages/010/010.db": {"sha256": "a"}, "packages/2/2.db": {"sha256": "c"},
    }}
    for hashes in ([], ["a"], ["a", "b"], ["c"], ["d"]):
        rec.write("package_files_at", {"manifest": manifest, "hashes": hashes},
                  _run(lambda: ms.package_files_at(manifest, set(hashes))))


class Script:
    def __init__(self, root: Path, tars: Path) -> None:
        self.root, self.tars = root, tars

    def run(self, step: dict):
        root, op = self.root, step["op"]
        if op == "extract":
            return ms.extract_snapshot(self.tars / step["tar"], root / step["path"])
        if op == "verify":
            return ms.verify_snapshot(root / step["path"])
        if op == "read_manifest":
            return ms.read_manifest(root / step["path"])
        if op == "files_at":
            return ms.package_files_at(ms.verify_snapshot(root / step["path"]), set(step["hashes"]))
        if op == "write":
            target = root / step["path"]
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(bytes.fromhex(step["hex"]))
            return None
        if op == "unlink":
            (root / step["path"]).unlink()
            return None
        if op == "mkdir":
            (root / step["path"]).mkdir(parents=True)
            return None
        if op == "checkpoint":
            receipt, manifest = ms.checkpoint_snapshot(root / step["path"], identity=step["identity"],
                                                       run_id=step["run_id"], publish=step.get("publish", False))
            return [receipt, manifest]
        raise ValueError(op)


def _game_files() -> dict:
    return {name: {"size": len(data), "sha256": hashlib.sha256(data).hexdigest()}
            for name, data in GOOD if data is not None}


def scripts(vectors: dict) -> list[tuple[str, list[dict]]]:
    identity = _identity(vectors)
    identity["game"]["files"] = _game_files()
    snap = "snap"
    w = lambda path, data: {"op": "write", "path": f"{snap}/{path}", "hex": data.hex()}  # noqa: E731
    extract = {"op": "extract", "tar": "good-gnu.tar", "path": snap}
    verify = {"op": "verify", "path": snap}
    read = {"op": "read_manifest", "path": snap}
    out = [("verify", [extract, verify, read,
                       {"op": "files_at", "path": snap, "hashes": [_game_files()["packages/1/1.db"]["sha256"],
                                                                  _game_files()["packages/10/10.db"]["sha256"]]},
                       w("packages/1/1.db", b"changed"), verify, w("packages/1/1.db", payload(1, 3000)), verify,
                       w("packages/1/extra.db", b"x"), verify, {"op": "unlink", "path": f"{snap}/packages/1/extra.db"},
                       {"op": "mkdir", "path": f"{snap}/packages/empty"}, verify,
                       {"op": "unlink", "path": f"{snap}/packages/10/10.db"}, verify,
                       w("packages/10/10.db", b""), verify, w("other/file", b"x"), verify,
                       w("Watchdog/new", b"x"), verify, {"op": "unlink", "path": f"{snap}/Watchdog/new"}, verify])]
    manifests = [b"", b"\xff", b"[]", b"1", b'{"schema": 2, "files": {"a": 1}}', b'{"schema": true, "files": {"a": 1}}',
                 b'{"schema": 1.0, "files": {"a": 1}}', b'{"schema": 1, "files": {}}', b'{"schema": 1, "files": 5}',
                 b'{"schema": 1, "files": "ab"}', b'{"schema": 1, "files": null}', b'{"schema": 1}', b'{"files": {"a": 1}}',
                 b'{"schema": 1, "files": [1]}', b'{"schema": "1", "files": {"a": 1}}', b'{"schema": 1, "files": {"a": 1}} x']
    steps = [extract]
    for raw in manifests:
        steps += [w("manifest.json", raw), read]
    out.append(("manifests", steps))
    other = copy.deepcopy(identity)
    other["target"]["device"] = "other-device"
    changed = copy.deepcopy(identity)
    changed["game"]["files"]["packages/10/10.db"]["size"] = 1
    apks = copy.deepcopy(identity)
    apks["apks"] = {"base": {"size": 1, "sha256": "e" * 64}}
    game = copy.deepcopy(identity)
    game["game"]["readiness"] = {"other": True}
    cp = lambda ident, run_id, publish=False: {"op": "checkpoint", "path": snap, "identity": ident,  # noqa: E731
                                               "run_id": run_id, "publish": publish}
    out.append(("checkpoint", [extract, cp(identity, "run-1"), cp(identity, "run-1", True), cp(identity, "run-1", True),
                               cp(identity, "run-1"), cp(identity, "run-2"), cp(other, "run-1"), cp(changed, "run-1"),
                               cp(apks, "run-1"), cp(game, "run-1"),
                               w("packages/1/1.db", b"changed"), cp(identity, "run-1")]))
    out.append(("checkpoint-manifest", [extract, w("manifest.json", b'{"schema": 1, "files": {"a": {"bytes": 1, "sha256": "x"}}}'),
                                        cp(identity, "run-1", True), {"op": "unlink", "path": f"{snap}/manifest.json"},
                                        cp(identity, "run-1", True), {"op": "mkdir", "path": f"{snap}/manifest.json"},
                                        cp(identity, "run-1", True)]))
    s2_manifest = {
        "schema": 2,
        "files": {name: {"bytes": info["size"], "sha256": info["sha256"]} for name, info in _game_files().items()},
        "stored": sorted(name for name in _game_files() if name != "packages/10/10.db"),
        "directories": ["Watchdog", "packages", "packages/1", "packages/10"],
        "bytes": sum(info["size"] for info in _game_files().values()),
        "game_info": {"version": "9.1.1"},
    }
    s2_bytes = json.dumps(s2_manifest, indent=2, sort_keys=True).encode("utf-8")
    out.append(("schema2", [extract, {"op": "unlink", "path": f"{snap}/packages/10/10.db"},
                            w("manifest.json", s2_bytes), read, verify,
                            cp(identity, "run-s2", True), cp(identity, "run-s2"),
                            cp(changed, "run-s2"),
                            w("packages/10/10.db", b""), verify]))
    return out


def _scripts(rec: Recorder, work: Path, vectors: dict) -> None:
    for name, steps in scripts(vectors):
        root = work / "script"
        shutil.rmtree(root, ignore_errors=True)
        root.mkdir(parents=True)
        script = Script(root, work / "tars")
        results = [_run(lambda: script.run(step)) for step in steps]
        rec.write("script", {"name": name, "root": str(root), "tars": str(work / "tars"), "steps": steps},
                  {"ok": results})
    shutil.rmtree(work / "script", ignore_errors=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("out", type=Path)
    parser.add_argument("--work", type=Path, required=True)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    args.work.mkdir(parents=True, exist_ok=True)
    vectors = json.loads(VECTORS.read_text(encoding="utf-8"))
    rec = Recorder(args.out)
    _validate(rec)
    _files_at(rec)
    _extracts(rec, args.work)
    _scripts(rec, args.work, vectors)
    print(f"{rec.count} calls recorded in {args.out / 'calls.jsonl'}")


if __name__ == "__main__":
    main()
