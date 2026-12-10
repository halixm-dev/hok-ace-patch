"""Port only recovery to the clean release checkout; never alter the source WIP."""
from pathlib import Path
import json
import shutil

SOURCE = Path(r"D:\Projects\hok-ace-android-en")
ROOT = Path(r"C:\Users\M1n3r4I5\.codex\worktrees\recovery-release\hok-ace-android-en")

def edit(name, old, new):
    path = ROOT / name
    text = path.read_text(encoding="utf-8")
    assert text.count(old) == 1, (name, old[:100], text.count(old))
    path.write_text(text.replace(old, new), encoding="utf-8")

def write(name, text):
    path = ROOT / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")

shutil.copyfile(SOURCE / "tools/qts_relocate.py", ROOT / "tools/qts_relocate.py")
bridge = "android/app/src/main/python/android_bridge.py"
src = (SOURCE / bridge).read_text(encoding="utf-8")
scan = src[src.index("def _graphics_candidates("):src.index("def plan_redownload(")]
scan = scan.replace("_accepted, _taken, mixed, _failed =", "_accepted, _taken, mixed =")
edit(bridge, "def plan_redownload(", scan + "def plan_redownload(")
edit(bridge, '''    try:
        mixed = _mixed_packages(session, keep, manifest)
    except Exception:  # noqa: BLE001 - a stuck layer may not read; its stuck packages still re-download
        if not packages:
            raise
        mixed = {}
    packages = {**mixed, **packages}''', '''    mixed = _mixed_packages(session, keep, manifest)
    packages = {**mixed, **packages, **_unreachable_packages(root, session, keep, manifest)}
    packages.update(_inspect_graphics_packages(root, session, keep, manifest, set(packages)))''')
edit(bridge, '''    summary = json.loads(_build_scratch(root, session, language, trusted=session / "snapshot"))''', '''    from qts_relocate import UnreachableSlot
    try:
        summary = json.loads(_build_scratch(root, session, language, trusted=session / "snapshot"))
    except UnreachableSlot as error:
        if keep_root and _record_unreachable_slot(root, session, Path(keep_root), manifest, error):
            raise PatchError(f"{PACKAGE_UNREACHABLE}: package {error.path.parent.name}. "
                             "Review Re-download to replace the affected package files. " + str(error)) from error
        raise''')
helpers = '''PACKAGE_UNREACHABLE = "A game package could not be patched safely"
PACKAGE_REFUSED_NAME = "package-refused.json"


def _digest(value: dict) -> str:
    return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(",", ":")).encode()).hexdigest()


def _recovery_identity(root: Path, session: Path, keep: Path, manifest: dict) -> dict:
    """Bind measurements to this verified snapshot, engine and this patcher's kept records."""
    import pristine_delta
    records = {}
    for name in (pristine_delta.DELTA_NAME, pristine_delta.STAGED_HASHES_NAME,
                 RESTORE_REFUSED_NAME, REDOWNLOAD_NAME):
        path = keep / name
        records[name] = pristine_delta.sha256_file(path) if path.exists() else None
    return {"snapshot": _digest(manifest), "engine": root.name, "records": records}


def _record_unreachable_slot(root: Path, session: Path, keep: Path, manifest: dict, error) -> bool:
    """Only a typed, measured failure in a staged copy can nominate a snapshot package."""
    from mobile_snapshot import verify_snapshot
    from pristine_delta import write_atomic
    path = error.path.absolute()
    package = path.parent.name
    shard = path.name.removeprefix(f"{package}_").removesuffix(".db")
    if (not package.isascii() or not package.isdecimal() or str(int(package)) != package
            or not shard.isascii() or not shard.isdecimal() or path.name != f"{package}_{shard}.db"
            or path.parent != session / "out" / package
            or not path.resolve().is_relative_to(session.resolve())
            or f"packages/{package}/{path.name}" not in manifest["files"]
            or verify_snapshot(session / "snapshot") != manifest):
        return False
    write_atomic(session / PACKAGE_REFUSED_NAME, json.dumps({"schema": 1,
        "identity": _recovery_identity(root, session, keep, manifest),
        "packages": {package: str(error)}}).encode())
    return True


def _unreachable_packages(root: Path, session: Path, keep: Path, manifest: dict) -> dict[str, str]:
    marker = session / PACKAGE_REFUSED_NAME
    if not marker.exists():
        return {}
    try:
        value = json.loads(marker.read_text(encoding="utf-8"))
        packages = value["packages"]
        if (value["schema"] != 1 or not isinstance(packages, dict) or not packages
                or any(not name.isascii() or not name.isdecimal() or str(int(name)) != name
                       or not isinstance(reason, str) or not reason
                       or not any(path.startswith(f"packages/{name}/") for path in manifest["files"])
                       for name, reason in packages.items())
                or value["identity"] != _recovery_identity(root, session, keep, manifest)):
            return {}
        return packages
    except (OSError, ValueError, KeyError, TypeError):
        return {}


def _review_scope(root: Path, session: Path, keep: Path) -> dict:
    from mobile_snapshot import verify_snapshot
    manifest = verify_snapshot(session / "snapshot")
    summary = json.loads((session / "out/device_patch_summary.json").read_text(encoding="utf-8"))
    hashes = json.loads((session / "staged-hashes.json").read_text(encoding="utf-8"))
    expected = {name.removeprefix("packages/"): entry["sha256"]
                for name, entry in manifest["files"].items()
                if name.startswith("packages/") and name.split("/")[1] in summary["packages"]}
    if not expected or hashes != expected or set(summary["redownload"]) != set(expected):
        raise PatchError("Re-download plan differs from its verified snapshot")
    return {"identity": _recovery_identity(root, session, keep, manifest), "summary": summary,
            "files": {name: manifest["files"][f"packages/{name}"] for name in sorted(expected)}}


def review_redownload(engine_root: str, session_root: str, keep_root: str) -> str:
    """Save the exact combined deletion scope for an explicit inline review; no game changes."""
    from pristine_delta import write_atomic
    root, session, keep = Path(engine_root).resolve(), Path(session_root).resolve(), Path(keep_root).resolve()
    plan_redownload(str(root), str(session), str(keep))
    scope = _review_scope(root, session, keep)
    digest = _digest(scope)
    write_atomic(session / "redownload-review.json", json.dumps({"digest": digest, "scope": scope}).encode())
    return json.dumps({"digest": digest, "packages": sorted(scope["summary"]["packages"], key=int),
                       "files": len(scope["files"]), "bytes": sum(item["bytes"] for item in scope["files"].values())})


def check_redownload_review(engine_root: str, session_root: str, keep_root: str, approved: str) -> str:
    root, session, keep = Path(engine_root).resolve(), Path(session_root).resolve(), Path(keep_root).resolve()
    _prepare(root)
    record = json.loads((session / "redownload-review.json").read_text(encoding="utf-8"))
    scope = _review_scope(root, session, keep)
    if not approved or approved != record["digest"] or _digest(scope) != approved or scope != record["scope"]:
        raise PatchError("The Re-download plan changed. Review it again before deleting anything.")
    return json.dumps(scope["summary"])


'''
edit(bridge, "def _graphics_candidates(", helpers + "def _graphics_candidates(")
edit(bridge, '''    names ({package: reason}), in one run:''', '''    names ({package: reason}), plus measured unreachable texture slots, in one run:''')
edit(bridge, '''    cleared, the game downloaded them and finished the update. Refuses, before any game file is changed, when no translated package is stuck or mixed.''', '''    cleared, the game downloaded them and finished the update. The remaining packages are inspected
    read-only for missing texture slots, after trying the delta in disposable copies where needed.
    Any incomplete inspection refuses a partial plan. Refuses before game writes when nothing qualifies.''')

# The real relocation/plan regression is ported to the legacy build seam, without RunStore/checkpoints.
test = (SOURCE / "tools/research/check_unreachable_redownload.py").read_text(encoding="utf-8")
test = test.replace("from run_artifacts import file_identity", '''import hashlib

def file_identity(path):
    return {"size": path.stat().st_size, "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}''')
test = test.replace('''bridge.build_checkpoint(str(self.engine), str(self.session),
                    "91e93575-6767-45f6-8144-80bfa64ece0f", str(self.apk),''', '''bridge.build_snapshot(str(self.engine), str(self.session), str(self.apk),''')
test = test.replace('''bridge.redownload_plan(str(self.engine), str(self.session), str(self.keep),
            str(self.session / "redownload-plans" / name))''', '''bridge.review_redownload(str(self.engine), str(self.session), str(self.keep))''')
test = test.replace('''        return json.loads(bridge.review_redownload(str(self.engine), str(self.session), str(self.keep)))''', '''        bridge.review_redownload(str(self.engine), str(self.session), str(self.keep))
        record = json.loads((self.session / "redownload-review.json").read_text())
        scope = record["scope"]
        return {"packages": scope["summary"]["packages"], "files": {"packages/" + name: item for name, item in scope["files"].items()}}''')
start = test.index('''        attempt = next((self.session / "build-attempts").iterdir())''')
end = test.index("        plan = self.plan()", start)
test = test[:start] + '        bridge.clear_build(str(self.session))\n' + test[end:]
test = test.replace('bridge.NOTHING_TO_REDOWNLOAD', '"No game files hold a translation"')
# Later tests refer to the old attempt reset and producer identities; replace after the first run.
write("tools/research/check_unreachable_redownload.py", test)

write("VERSION", "1.10.1.2\n")
