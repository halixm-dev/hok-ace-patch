"""Offline local-substitutable tests for PC edition coarse backend seam, receipt scanning, and lifecycle."""
from __future__ import annotations

import hashlib
import json
import os
import shutil
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from types import ModuleType, SimpleNamespace
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
APP_DIR = ROOT / "app"
TOOLS_DIR = ROOT / "tools"
for folder in (APP_DIR, TOOLS_DIR):
    if str(folder) not in sys.path:
        sys.path.insert(0, str(folder))

import codec_backend  # noqa: E402
import pc_catalog  # noqa: E402
import pc_edition  # noqa: E402


def _sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _make_fake_game(root: Path) -> tuple[bytes, dict[str, bytes]]:
    """Create a tiny local-substitutable PC game directory with LocalFileList.json."""
    root.mkdir(parents=True, exist_ok=True)
    (root / "WXQ.exe").write_bytes(b"MZ")
    title = root / "WXQ_Data" / "StreamingAssets" / "Config" / "AppTitleName.txt"
    title.parent.mkdir(parents=True, exist_ok=True)
    title.write_text("王者万象棋", encoding="utf-8")

    builtin = root / "WXQ_Data" / "Package" / "builtin"
    files = {
        "WXQ_Data/Package/builtin/0/0.qts": b"ORIGINAL_PKG_0_DATA",
        "WXQ_Data/Package/builtin/10/10.qts": b"ORIGINAL_PKG_10_DATA",
    }
    manifest = []
    for rel, content in files.items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)
        manifest.append({"file": rel, "file_size": len(content)})
    manifest.append({
        "file": "WXQ_Data/StreamingAssets/Config/AppTitleName.txt",
        "file_size": title.stat().st_size,
    })
    manifest_bytes = json.dumps(manifest, indent=2).encode("utf-8")
    (root / "LocalFileList.json").write_bytes(manifest_bytes)
    return manifest_bytes, files


class _LocalSubstitutableRuntime:
    """In-memory/temp-dir substitute for wxq_patch.adaptive & installation without a multi-GB game."""

    def __init__(self, receipts_base: Path) -> None:
        self.receipts_base = receipts_base
        self.calls: list[str] = []
        self.counter = 0

    def make_modules(self) -> tuple[ModuleType, ModuleType, ModuleType, ModuleType, ModuleType]:
        runtime = self

        class FakeCatalog:
            def __init__(self, data):
                self.data = data
                self.known = set()
                self.context = {}
                self.unique = {}
                self.english_updates = {}
                self.english_sources = {}
                self.graphics = {}

        adaptive = ModuleType("wxq_patch.adaptive")
        adaptive.Catalog = FakeCatalog
        adaptive.ProtobufError = ValueError
        adaptive.load_catalog = lambda folder: FakeCatalog({})
        adaptive.translate_table = lambda raw, asset, cat, build_output=True: (raw, {})
        adaptive.scan = lambda game, catalog, work, materialize=True: ([], {}, {}, [])
        adaptive.receipt_root = lambda game: runtime.receipts_base / pc_edition.engine_hooks.game_id(game)
        adaptive.pending_recovery = lambda game: False
        adaptive.recover_pending = lambda game: False
        adaptive.query_package_hash = lambda *a, **kw: None
        adaptive.stage_package_hash_metadata_batch = lambda *a, **kw: None

        def run(action: str, game: Path, assets: Path, work: Path) -> dict:
            runtime.calls.append(action)
            if action == "status":
                return {"state": "ok", "counts": {"already_english": 0, "translated": 100}, "message": "ok"}

            receipts_dir = adaptive.receipt_root(game)
            receipts_dir.mkdir(parents=True, exist_ok=True)
            rel_files = [
                "WXQ_Data/Package/builtin/0/0.qts",
                "WXQ_Data/Package/builtin/10/10.qts",
            ]
            if action == "install":
                # Drop stale install receipts whose recorded `after` no longer matches disk (e.g. post-update).
                for folder, rec in pc_edition._receipt_folders(game):
                    if any(
                        _sha256_bytes((game / item["relative"]).read_bytes()) != item.get("after")
                        for item in rec.get("files", [])
                    ):
                        shutil.rmtree(folder, ignore_errors=True)
                lang = "id" if "catalog_id" in str(assets) else "en"
                runtime.counter += 1
                rec_dir = receipts_dir / f"{runtime.counter:06d}-install"
                orig_dir = rec_dir / "originals"
                items = []
                for rel in rel_files:
                    target = game / rel
                    before_bytes = target.read_bytes()
                    # Preserve exact byte length (ADR 0011).
                    tag = f"PATCH_{lang.upper()}_".encode("ascii")
                    after_bytes = (tag + before_bytes)[: len(before_bytes)]
                    save_path = orig_dir / rel
                    save_path.parent.mkdir(parents=True, exist_ok=True)
                    save_path.write_bytes(before_bytes)
                    target.write_bytes(after_bytes)
                    items.append({
                        "relative": rel,
                        "before": _sha256_bytes(before_bytes),
                        "after": _sha256_bytes(after_bytes),
                    })
                rec_dir.mkdir(parents=True, exist_ok=True)
                (rec_dir / "receipt.json").write_text(
                    json.dumps({"state": "complete", "action": "install", "files": items}),
                    encoding="utf-8",
                )
                return {"state": "ok", "counts": {"translated": 100}, "message": f"installed {lang}"}

            if action == "restore":
                folders = pc_edition._receipt_folders(game)
                if not folders:
                    raise RuntimeError("No matching restore backup")
                originals: dict[str, tuple[Path, str | None]] = {}
                for folder, rec in folders:
                    for item in rec.get("files", []):
                        originals.setdefault(item["relative"], (folder, item.get("before")))
                for rel, (folder, _before) in originals.items():
                    src = folder / "originals" / rel
                    (game / rel).write_bytes(src.read_bytes())
                runtime.counter += 1
                rec_dir = receipts_dir / f"{runtime.counter:06d}-restore"
                rec_dir.mkdir(parents=True, exist_ok=True)
                (rec_dir / "receipt.json").write_text(
                    json.dumps({"state": "complete", "action": "restore", "files": []}),
                    encoding="utf-8",
                )
                return {"state": "ok", "message": "restored"}
            raise ValueError(f"unexpected action {action}")

        adaptive.run = run

        installation = ModuleType("wxq_patch.installation")
        installation.registry_candidates = lambda: []
        installation.config_candidates = lambda folder: []
        installation.discover_installations = lambda **kw: []
        installation.resolve_game_root = (
            lambda path: path if (Path(path) / "WXQ.exe").is_file() else None
        )

        qtsvfs = ModuleType("wxq_patch.qtsvfs")
        qtsvfs.parse_index = lambda p: {}
        qtsvfs.iter_chunk_slots = lambda p, **kw: iter(())
        qtsvfs.QtsPackage = SimpleNamespace(extract=lambda self, h, s=None: b"", build_slot_map=lambda self: {})

        installer = ModuleType("wxq_patch.installer")
        installer.lz4 = None
        native_verify = ModuleType("wxq_patch.native_verify")
        native_verify.lz4 = None
        native_verify.verify_staged_package = lambda *a, **kw: None
        unity_installer = ModuleType("wxq_patch.unity_package_installer")
        unity_installer.lz4 = None
        unity_installer._load_qtsvfs = lambda g: None

        wxq = ModuleType("wxq_patch")
        wxq.adaptive = adaptive
        wxq.installation = installation
        wxq.qtsvfs = qtsvfs
        wxq.installer = installer
        wxq.native_verify = native_verify
        wxq.unity_package_installer = unity_installer
        return wxq, adaptive, installation, qtsvfs, unity_installer


class PcEditionCoarseBackendTests(unittest.TestCase):
    def test_callback_shim_removed_and_python_track_uses_no_inline_native_probes(self) -> None:
        self.assertFalse(hasattr(pc_edition, "_workflow_backend"))
        self.assertFalse(hasattr(pc_edition, "_native_workflow"))

        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            game = root / "game"
            work = root / "work"
            _make_fake_game(game)
            runtime = _LocalSubstitutableRuntime(work / "pc" / "receipts")
            wxq, adaptive, installation, qtsvfs, unity = runtime.make_modules()

            class ExplodingNative:
                def __getattr__(self, name: str):
                    if name == "pc_game_id":
                        raise AttributeError(name)
                    raise AssertionError(f"Python track probed native attribute {name!r}")

            fake_stage = SimpleNamespace(
                catalog=pc_edition.BUNDLE / "catalog",
                patched={"0": "abc"},
                skipped=[],
            )
            saved_mods = {
                k: sys.modules.get(k)
                for k in (
                    "wxq_patch", "wxq_patch.adaptive", "wxq_patch.installation",
                    "wxq_patch.qtsvfs", "wxq_patch.installer",
                    "wxq_patch.native_verify", "wxq_patch.unity_package_installer",
                )
            }
            sys.modules["wxq_patch"] = wxq
            sys.modules["wxq_patch.adaptive"] = adaptive
            sys.modules["wxq_patch.installation"] = installation
            sys.modules["wxq_patch.qtsvfs"] = qtsvfs
            sys.modules["wxq_patch.installer"] = wxq.installer
            sys.modules["wxq_patch.native_verify"] = wxq.native_verify
            sys.modules["wxq_patch.unity_package_installer"] = unity
            try:
                with patch.dict(os.environ, {"HOK_PC_WORKFLOW": "python"}), \
                     patch.object(codec_backend, "native_module", return_value=ExplodingNative()), \
                     patch.object(pc_edition, "guard"), \
                     patch.object(pc_edition.engine_hooks, "install"), \
                     patch.object(pc_catalog, "build", return_value=fake_stage):
                    res = pc_edition.run("status", game, work, "en", log=lambda _: None)
                    self.assertEqual(res["state"], pc_edition.NOT_INSTALLED)
            finally:
                for k, v in saved_mods.items():
                    if v is None:
                        sys.modules.pop(k, None)
                    else:
                        sys.modules[k] = v

    def test_native_track_routes_through_coarse_job_adapter(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            game = root / "game"
            work = root / "work"
            _make_fake_game(game)
            calls: list[tuple] = []

            def fake_pc_job_native(action, g, w, bundle, supp, ver, lang, log, *, quick=False, cycle_assets=()):
                calls.append((action, g, w, lang, quick, list(cycle_assets)))
                return json.dumps({"ok": {"action": action, "state": pc_edition.NOT_INSTALLED, "seconds": 0.1}})

            fake_native = SimpleNamespace(
                pc_resolve_game_root=lambda p: str(game),
                pc_job_native=fake_pc_job_native,
            )
            with patch.dict(os.environ, {"HOK_PC_WORKFLOW": "native", "HOK_BC7_ENCODER": "native"}), \
                 patch.object(codec_backend, "native_module", return_value=fake_native):
                res = pc_edition.run("status", game, work, "en", quick_status=True, log=lambda _: None)
                self.assertEqual(res["state"], pc_edition.NOT_INSTALLED)
                self.assertEqual(len(calls), 1)
                self.assertEqual(calls[0][0], "status")
                self.assertTrue(calls[0][4])

    def test_invalid_workflow_env_raises_value_error_and_missing_native_raises_runtime_error(self) -> None:
        with TemporaryDirectory() as tmp:
            game = Path(tmp) / "game"
            work = Path(tmp) / "work"
            _make_fake_game(game)

            with patch.dict(os.environ, {"HOK_PC_WORKFLOW": "bogus"}):
                with self.assertRaises(ValueError):
                    pc_edition.run("status", game, work, "en", log=lambda _: None)

            with patch.dict(os.environ, {"HOK_PC_WORKFLOW": "native", "HOK_BC7_ENCODER": "native"}), \
                 patch.object(codec_backend, "native_module", return_value=None):
                with self.assertRaises(RuntimeError):
                    pc_edition.run("status", game, work, "en", log=lambda _: None)


class PcEditionLifecycleTests(unittest.TestCase):
    def _assert_adr_0011(self, game: Path, original_manifest: bytes) -> None:
        actual = (game / "LocalFileList.json").read_bytes()
        self.assertEqual(actual, original_manifest)
        for entry in json.loads(actual.decode("utf-8")):
            path = game / entry["file"]
            self.assertEqual(path.stat().st_size, int(entry["file_size"]))

    def test_check_install_partial_update_recovery_switch_and_restore(self) -> None:
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            game = root / "game"
            work = root / "work"
            original_manifest, original_files = _make_fake_game(game)
            runtime = _LocalSubstitutableRuntime(work / "pc" / "receipts")
            wxq, adaptive, installation, qtsvfs, unity = runtime.make_modules()

            def fake_stage_build(game_path, bundle, language, work_dir, *, version, previous, cycle_assets, log):
                return SimpleNamespace(
                    catalog=pc_edition.languages.catalog_dir(bundle, language),
                    patched={"pkg": f"{language}-{version}"},
                    skipped=[],
                )

            saved_mods = {
                k: sys.modules.get(k)
                for k in (
                    "wxq_patch", "wxq_patch.adaptive", "wxq_patch.installation",
                    "wxq_patch.qtsvfs", "wxq_patch.installer",
                    "wxq_patch.native_verify", "wxq_patch.unity_package_installer",
                )
            }
            sys.modules["wxq_patch"] = wxq
            sys.modules["wxq_patch.adaptive"] = adaptive
            sys.modules["wxq_patch.installation"] = installation
            sys.modules["wxq_patch.qtsvfs"] = qtsvfs
            sys.modules["wxq_patch.installer"] = wxq.installer
            sys.modules["wxq_patch.native_verify"] = wxq.native_verify
            sys.modules["wxq_patch.unity_package_installer"] = unity
            try:
                with patch.dict(os.environ, {"HOK_PC_WORKFLOW": "python"}), \
                     patch.object(codec_backend, "native_module", return_value=None), \
                     patch.object(pc_edition, "guard"), \
                     patch.object(pc_edition.engine_hooks, "install"), \
                     patch.object(pc_catalog, "build", side_effect=fake_stage_build):

                    # 1. Initial check -> not_installed
                    ans = pc_edition.run("status", game, work, "en", log=lambda _: None)
                    self.assertEqual(ans["state"], pc_edition.NOT_INSTALLED)
                    self._assert_adr_0011(game, original_manifest)

                    # 2. Install English
                    ans = pc_edition.run("install", game, work, "en", log=lambda _: None)
                    self.assertEqual(ans["state"], pc_edition.INSTALLED)
                    self.assertEqual(ans["language"], "en")
                    self._assert_adr_0011(game, original_manifest)
                    self.assertEqual(
                        pc_edition.run("status", game, work, "en", quick_status=True, log=lambda _: None)["state"],
                        pc_edition.INSTALLED,
                    )

                    # 3. Simulate partial launcher update on package 0 only (leaving package 10 translated)
                    updated_pkg0 = b"LAUNCHER_UPDATED_0!"
                    self.assertEqual(len(updated_pkg0), len(original_files["WXQ_Data/Package/builtin/0/0.qts"]))
                    (game / "WXQ_Data/Package/builtin/0/0.qts").write_bytes(updated_pkg0)

                    # Check must classify partial update as replaced_by_update
                    ans = pc_edition.run("status", game, work, "en", log=lambda _: None)
                    self.assertEqual(ans["state"], pc_edition.REPLACED)

                    # Install recovers pkg 10 to its original, then installs against updated pkg 0
                    ans = pc_edition.run("install", game, work, "en", log=lambda _: None)
                    self.assertEqual(ans["state"], pc_edition.INSTALLED)
                    self._assert_adr_0011(game, original_manifest)

                    # Verify receipt of latest install saved updated_pkg0 as 'before'
                    receipts = pc_edition._install_receipts(game)
                    folders = pc_edition._receipt_folders(game)
                    self.assertEqual(len(receipts), len(folders))
                    latest_pkg0 = next(
                        item for item in receipts[-1]["files"]
                        if item["relative"] == "WXQ_Data/Package/builtin/0/0.qts"
                    )
                    self.assertEqual(latest_pkg0["before"], _sha256_bytes(updated_pkg0))

                    # 4. Language switch: en -> id (must restore then install)
                    runtime.calls.clear()
                    ans = pc_edition.run("install", game, work, "id", log=lambda _: None)
                    self.assertEqual(ans["state"], pc_edition.INSTALLED)
                    self.assertEqual(ans["language"], "id")
                    self.assertEqual(runtime.calls, ["restore", "install"])
                    self._assert_adr_0011(game, original_manifest)

                    # 5. Restore -> returns pkg 0 to updated_pkg0 and pkg 10 to original_pkg10
                    ans = pc_edition.run("restore", game, work, "id", log=lambda _: None)
                    self.assertEqual(ans["state"], pc_edition.NOT_INSTALLED)
                    self.assertEqual((game / "WXQ_Data/Package/builtin/0/0.qts").read_bytes(), updated_pkg0)
                    self.assertEqual(
                        (game / "WXQ_Data/Package/builtin/10/10.qts").read_bytes(),
                        original_files["WXQ_Data/Package/builtin/10/10.qts"],
                    )
                    self._assert_adr_0011(game, original_manifest)
                    self.assertEqual(
                        pc_edition.run("status", game, work, "id", log=lambda _: None)["state"],
                        pc_edition.NOT_INSTALLED,
                    )

                    # 6. Partial update followed by restore (without reinstall) and corrupted-receipt refusal
                    ans = pc_edition.run("install", game, work, "en", log=lambda _: None)
                    self.assertEqual(ans["state"], pc_edition.INSTALLED)
                    updated2_pkg0 = b"LAUNCHER_UPDATED_2!"
                    self.assertEqual(len(updated2_pkg0), len(updated_pkg0))
                    (game / "WXQ_Data/Package/builtin/0/0.qts").write_bytes(updated2_pkg0)

                    # Corrupt saved original of pkg 10 -> must raise pc_receipts_mismatch before any write
                    rec_folder, _ = pc_edition._receipt_folders(game)[-1]
                    orig10 = rec_folder / "originals" / "WXQ_Data/Package/builtin/10/10.qts"
                    saved_orig10 = orig10.read_bytes()
                    pkg10_before = (game / "WXQ_Data/Package/builtin/10/10.qts").read_bytes()
                    orig10.write_bytes(b"CORRUPTED")
                    with self.assertRaises(pc_edition.PatchError) as ctx:
                        pc_edition.run("restore", game, work, "en", log=lambda _: None)
                    self.assertIn("pc_receipts_mismatch", ctx.exception.keys)
                    self.assertEqual((game / "WXQ_Data/Package/builtin/10/10.qts").read_bytes(), pkg10_before)

                    # Repair saved original and restore -> restores pkg 10 and returns not_installed
                    orig10.write_bytes(saved_orig10)
                    ans = pc_edition.run("restore", game, work, "en", log=lambda _: None)
                    self.assertEqual(ans["state"], pc_edition.NOT_INSTALLED)
                    self.assertEqual(
                        (game / "WXQ_Data/Package/builtin/10/10.qts").read_bytes(),
                        original_files["WXQ_Data/Package/builtin/10/10.qts"],
                    )
                    self.assertEqual((game / "WXQ_Data/Package/builtin/0/0.qts").read_bytes(), updated2_pkg0)
                    self._assert_adr_0011(game, original_manifest)
            finally:
                for k, v in saved_mods.items():
                    if v is None:
                        sys.modules.pop(k, None)
                    else:
                        sys.modules[k] = v


if __name__ == "__main__":
    unittest.main()
