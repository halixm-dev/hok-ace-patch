"""Every hook this repo puts into the translation runtime in one place.

The runtime ships as compiled bytecode from the PC patcher, so this repo changes what it does only by
replacing module attributes. Each is looked up by name at call time (`adaptive._run`
calls `scan` and `commit` through the module, `commit` and `find_restore` call `receipt_root` the
same way), so the replacement is seen by every caller:

- `load_catalog`: the catalog as it loads gets the catalog supplement, the measured mode copies and update
  successors of its tables (`catalog_updates.admit_tables`) and the terminology table (`terminology`). Both editions take it; the mobile pipeline installs it before its first load.
- `scan`: the language's resource terms are expanded in the replacements the scan materialized
  (`resource_tokens.expand_staged`). PC jobs use the Windows Rust scanner when it can handle the
  inputs. The mobile pipeline calls `expand_staged` itself after dropping uncatalogued tables.
- `receipt_root`: the PC edition's receipts live under this patcher's working folder,
  `<receipts>/<game id>`, never in the engine's default folder (the upstream PC patcher's
  `%LOCALAPPDATA%\\HoK Ace English Patch\\adaptive`). PC edition only.
- `lz4`: the four runtime modules that use LZ4 use the Rust backend when the extension loads.
- `qtsvfs`: Rust reads package indexes, shard headers and asset payloads when the extension loads.
- `query_package_hash`, `stage_package_hash_metadata_batch`, `verify_staged_package`: Rust queries
  the game's DLLs, stages the internal index and verifies staged packages in PC jobs.
- `unity_package_installer._load_qtsvfs`: PC metadata builds set the same storage layout options as
  the standalone QtsVFS builder before calling the game's DLL.
- `run`: Windows PC jobs use the Rust transaction engine with callbacks into the scan and package
  staging hooks.
- `translate_table`: the Rust wire reader and validator translate whole tables when the extension
  loads. The runtime still owns package staging.

`install()` is idempotent: a hook already in place is never wrapped twice, and a second PC install
only moves the receipts root. The PC hooks are taken only when the caller passes `receipts`, which
only a PC job does; a PC job runs in its own child process, so they never reach a mobile run.

Measured on the 2026-11-20 runtime: between `scan` and `commit` the engine records no hash of a
replacement file, only the source files' fingerprints; `commit` hashes the staged packages itself.
That is what makes rewriting the replacements after the scan safe.
"""
from __future__ import annotations

from collections import Counter
import ctypes
import gzip
import hashlib
import importlib
import json
from pathlib import Path
import sys
from typing import NamedTuple

# The runtime attributes the hooks replace; `check` and `--smoketest` fail when one is missing.
HOOKED_ATTRIBUTES = ("load_catalog", "scan", "receipt_root", "run")

_state: dict[str, object] = {"receipts": None, "log": print}
_installed: dict[str, object] = {}


def is_installed(name: str) -> bool:
    """Whether runtime hook <name> is currently installed on the active `wxq_patch` module."""
    hooked = _installed.get(name)
    if hooked is None:
        return False
    if name in ("load_catalog", "translate_table", "scan", "native_scan", "receipt_root", "pc_run"):
        from wxq_patch import adaptive

        attr = "scan" if name == "native_scan" else ("run" if name == "pc_run" else name)
        return getattr(adaptive, attr, None) is hooked
    if name == "qts_readers":
        from wxq_patch import qtsvfs

        return getattr(qtsvfs, "parse_index", None) is hooked
    if name == "qts_extract":
        from wxq_patch import qtsvfs

        return getattr(qtsvfs.QtsPackage, "extract", None) is hooked
    if name == "btree_slot_map":
        from wxq_patch import qtsvfs

        return getattr(qtsvfs.QtsPackage, "build_slot_map", None) is hooked
    if name == "pc_builder_layout":
        from wxq_patch import unity_package_installer

        return getattr(unity_package_installer, "_load_qtsvfs", None) is hooked
    return True


def is_btree_slot_map_installed() -> bool:
    """Whether `QtsPackage.build_slot_map` currently has the B-tree-aware wrapper installed."""
    return is_installed("btree_slot_map")


def install_btree_slot_map() -> None:
    """Make `QtsPackage.build_slot_map` follow the shard B-tree, like the game does."""
    from qts_relocate import resolve_btree_slot_map
    from wxq_patch import qtsvfs

    if is_btree_slot_map_installed():
        return
    original = qtsvfs.QtsPackage.build_slot_map

    def build_slot_map(self):
        slot_map = original(self)
        live_replacements = getattr(_runtime_extension(), "qts_live_replacements", None)
        return resolve_btree_slot_map(self, slot_map, live_slot_replacements=live_replacements)

    _installed["btree_slot_map"] = build_slot_map
    qtsvfs.QtsPackage.build_slot_map = build_slot_map


def scan_text(game: Path, catalog: Path, work: Path) -> tuple:
    """Run `adaptive.scan` while tracking uncatalogued tables that produce no replacement."""
    from wxq_patch import adaptive

    translate = adaptive.translate_table
    uncatalogued: Counter[str] = Counter()

    def track(raw: bytes, asset: int, active_catalog, *, build_output: bool = True) -> tuple:
        result, counts = translate(raw, asset, active_catalog, build_output=build_output)
        if asset not in active_catalog.known and not counts.get("translated"):
            uncatalogued.update(counts)
            uncatalogued["tables"] += 1
        return result, counts

    adaptive.translate_table = track
    try:
        plans, fingerprints, counts, skipped = adaptive.scan(game, catalog, work, materialize=True)
    finally:
        adaptive.translate_table = translate
    for key, count in uncatalogued.items():
        counts[key] -= count
    return plans, fingerprints, counts, skipped


def check() -> list[str]:
    """The hooked attributes the runtime lacks (empty when every hook has a place to go)."""
    from wxq_patch import adaptive

    return [name for name in HOOKED_ATTRIBUTES if not callable(getattr(adaptive, name, None))]


def game_id(game: Path) -> str:
    """The engine's own identity for a PC installation: ``sha256(resolved path, casefolded)[:24]``.

    Mirrors `adaptive.receipt_root`, so the receipts folder and the per-install stage of one game share
    a name.
    """
    from codec_backend import native_module

    path = str(Path(game).resolve())
    native = native_module()
    if native is not None and hasattr(native, "pc_game_id"):
        try:
            return native.pc_game_id(path)
        except UnicodeEncodeError:
            pass
    return hashlib.sha256(path.casefold().encode()).hexdigest()[:24]


def install(*, receipts: Path | None = None, log=print) -> None:
    """Install the catalog and codec hooks, plus the PC hooks when <receipts> is given.

    <receipts> is the PC edition's receipts root, `<work>/pc/receipts`; each game's receipts go into
    `<receipts>/<game id>`. <log> takes the PC `scan` hook's one line per run.
    """
    from wxq_patch import adaptive

    native = _runtime_extension()
    native_catalog = getattr(native, "RuntimeCatalog", None)
    if not is_installed("load_catalog"):
        hook = _load_catalog_hook(adaptive.Catalog, native_catalog)
        _installed["load_catalog"] = hook
        adaptive.load_catalog = hook
    if native_catalog is not None and not is_installed("translate_table"):
        hook = _translate_table_hook(adaptive.translate_table, adaptive.ProtobufError)
        _installed["translate_table"] = hook
        adaptive.translate_table = hook
    _install_codecs()
    if getattr(native, "qts_index", None) is not None:
        _install_qts_readers(native)
    if receipts is None:
        return
    missing = check()
    if missing:
        raise RuntimeError(f"translation runtime lacks {', '.join(missing)}; no PC hook installed")

    _state["receipts"] = Path(receipts)
    _state["log"] = log
    if not is_installed("scan"):
        native_scan = getattr(native, "pc_scan", None)
        hook = _scan_hook(adaptive.scan, native_scan)
        _installed["scan"] = hook
        if native_scan is not None:
            _installed["native_scan"] = hook
        adaptive.scan = hook
    if not is_installed("receipt_root"):
        _installed["receipt_root"] = _receipt_root
        adaptive.receipt_root = _receipt_root
    _install_pc_builder_layout()
    if native is not None:
        _install_pc_package_hooks(native)
        pc_run = getattr(native, "pc_run", None)
        if pc_run is not None:
            _installed["pc_run"] = pc_run
            adaptive.run = pc_run


def _install_pc_builder_layout() -> None:
    from wxq_patch import unity_package_installer

    from qts_builder import MAX_STORAGE_SIZE

    load_qtsvfs = unity_package_installer._load_qtsvfs
    if is_installed("pc_builder_layout"):
        return

    def load(game: Path):
        dll, cookie, bin_dir = load_qtsvfs(game)
        build_package = dll.VFS_BuildPackage
        # The runtime sets these on `dll.VFS_BuildPackage`, which is this wrapper once it is in place.
        build_package.argtypes = [ctypes.c_char_p] * 4
        build_package.restype = ctypes.c_bool

        def build(source: bytes, output: bytes, config: bytes, package_id: bytes) -> bool:
            layout = Path(config.decode("utf-8")) / "qts_layout_desc.json"
            data = json.loads(layout.read_text(encoding="utf-8"))
            # The DLL can read an uninitialized shard size when this field is omitted.
            data.setdefault("MaxStorageSize", MAX_STORAGE_SIZE)
            data.setdefault("AllInOne", False)
            layout.write_text(json.dumps(data), encoding="utf-8")
            return bool(build_package(source, output, config, package_id))

        dll.VFS_BuildPackage = build
        return dll, cookie, bin_dir

    _installed["pc_builder_layout"] = load
    unity_package_installer._load_qtsvfs = load


def _install_pc_package_hooks(native) -> None:
    from wxq_patch import adaptive, native_verify

    for module, name in (
        (adaptive, "query_package_hash"),
        (adaptive, "stage_package_hash_metadata_batch"),
        (native_verify, "verify_staged_package"),
    ):
        function = getattr(native, f"pc_{name}", None)
        if function is not None:
            setattr(module, name, function)


def pc_receipts() -> Path:
    return Path(_state["receipts"])


def run_native_pc(run, action: str, game: Path, assets: Path, work: Path):
    """Pass the PC job's paths and log to the callback-free transaction engine."""
    from catalog_supplement import data_dir
    from wxq_patch import qtsvfs

    return run(action, game, assets, work, pc_receipts(), data_dir(), _state["log"],
               follow_btree=is_btree_slot_map_installed())


def _install_codecs() -> None:
    import lz4.block
    from types import SimpleNamespace

    import codec_backend

    if codec_backend.backend_name() != "native":
        return
    from wxq_patch import installer, native_verify, qtsvfs, unity_package_installer

    def compress(data: bytes, *, mode: str, compression: int, store_size: bool) -> bytes:
        if (mode, compression, store_size) == ("high_compression", 12, False):
            return codec_backend.lz4_compress(data)
        return lz4.block.compress(data, mode=mode, compression=compression, store_size=store_size)

    bridge = SimpleNamespace(block=SimpleNamespace(
        compress=compress, decompress=codec_backend.lz4_decompress,
    ))
    for module in (installer, native_verify, qtsvfs, unity_package_installer):
        if getattr(module, "lz4", None) is lz4:
            module.lz4 = bridge


def load_native_extension(name: str, *, required_attr: str | None = None):
    """Load native extension <name> from sys.path or `build/native/<name>.pyd` on Windows source runs."""
    try:
        module = importlib.import_module(name)
        return module if (required_attr is None or hasattr(module, required_attr)) else None
    except ImportError:
        pass
    if sys.platform != "win32" or getattr(sys, "frozen", False):
        return None
    built = Path(__file__).resolve().parents[1] / "build" / "native" / f"{name}.pyd"
    if not built.is_file():
        return None
    from importlib.machinery import ExtensionFileLoader
    from importlib.util import module_from_spec, spec_from_loader

    loader = ExtensionFileLoader(name, str(built))
    module = module_from_spec(spec_from_loader(name, loader))
    try:
        loader.exec_module(module)
    except ImportError:
        return None
    if required_attr is not None and not hasattr(module, required_attr):
        return None
    sys.modules[name] = module
    return module


def _runtime_extension():
    import codec_backend

    return codec_backend.native_module()


def _install_qts_readers(native) -> None:
    from wxq_patch import qtsvfs

    if is_installed("qts_readers"):
        return
    original_index = qtsvfs.parse_index
    original_slots = qtsvfs.iter_chunk_slots
    original_extract = qtsvfs.QtsPackage.extract

    def parse_index(index_path):
        try:
            rows = native.qts_index(Path(index_path))
        except (OSError, ValueError):
            return original_index(index_path)
        return {row[0]: qtsvfs.IndexEntry(*row) for row in rows}

    def iter_slots(shard_path, *, include_reserved_variants=False):
        path = Path(shard_path)
        try:
            rows = native.qts_slots(path, bool(include_reserved_variants))
        except (OSError, ValueError):
            yield from original_slots(path, include_reserved_variants=include_reserved_variants)
            return
        for row in rows:
            yield qtsvfs.ChunkSlot(path, *row)

    def extract(self, file_hash, slots=None):
        entry = self.entries.get(file_hash)
        if entry is None:
            return original_extract(self, file_hash, slots)
        if slots is None:
            if self._slots is None:
                self._slots = self.build_slot_map()
            slots = self._slots
        try:
            chunks = {
                chunk_id: (slot.shard_path, slot.payload_offset,
                           slot.compressed_size, slot.uncompressed_size)
                for chunk_id, slot in slots.get(file_hash, {}).items()
            }
            return native.qts_extract(entry.compression, chunks)
        except (AttributeError, OSError, ValueError, OverflowError, TypeError):
            return original_extract(self, file_hash, slots)

    _installed["qts_readers"] = parse_index
    qtsvfs.parse_index = parse_index
    qtsvfs.iter_chunk_slots = iter_slots
    if getattr(native, "qts_extract", None) is not None:
        _installed["qts_extract"] = extract
        qtsvfs.QtsPackage.extract = extract


def _translate_table_hook(translate_table, protobuf_error):
    def translate(raw, asset, catalog, *, build_output=True):
        native = getattr(catalog, "_runtime_catalog", None)
        if native is not None:
            try:
                output, counts = native.translate(raw, asset, build_output)
                return output, Counter(counts)
            except (UnicodeError, OverflowError):
                # Let Python construct its UnicodeDecodeError from the exact field bytes.
                pass
            except ValueError as error:
                raise protobuf_error(str(error)) from None
        return translate_table(raw, asset, catalog, build_output=build_output)

    return translate


class CatalogData(NamedTuple):
    data: dict
    supplemented: int
    terminology: dict[str, int]


def load_catalog_data(folder: Path) -> CatalogData:
    """Load `catalog.json.gz` from <folder> with supplement, mode tables, terminology, and updates."""
    import catalog_supplement
    import catalog_updates
    import terminology
    from languages import for_catalog

    with gzip.open(Path(folder) / "catalog.json.gz", "rt", encoding="utf-8") as handle:
        data = json.load(handle)
    language = for_catalog(folder)
    added = catalog_supplement.apply(data, language.code)
    catalog_updates.admit_tables(data)
    changed = terminology.apply(data, language.terms)
    catalog_updates.apply(data, language.code)
    return CatalogData(data, added, changed)


def _load_catalog_hook(catalog_class, native_catalog):
    """`adaptive.load_catalog` with the catalog supplement and the language's glossary applied.

    The scanner calls `load_catalog` by its module name, so the hook replaces the runtime's own
    function rather than being called beside it. Before the glossary it merges `catalog_supplement`,
    the strings the game added after the catalog was built, so they obey the same glossary. The
    returned catalog carries `terminology`, the per-term count of changed targets, and `supplemented`,
    the number of strings added, for the run's log.
    """

    def load_catalog(folder: Path):
        data, added, changed = load_catalog_data(folder)
        catalog = catalog_class(data)
        if native_catalog is not None:
            catalog._runtime_catalog = native_catalog(
                catalog.unique,
                [(*key, value) for key, value in catalog.context.items()],
                [(*key, value, catalog.english_sources[key]) for key, value in catalog.english_updates.items()],
            )
        catalog.terminology = changed
        catalog.supplemented = added
        return catalog

    return load_catalog


def _native_pc_scan(scan, game: Path, assets: Path, work: Path, materialize: bool):
    from shutil import rmtree

    from wxq_patch import adaptive, qtsvfs
    from qts_relocate import BTREE_FALLBACKS

    replacements = work / "replacements"
    existed = False
    if materialize:
        # PC jobs empty this folder. Keep any pre-existing files if another caller supplied them.
        try:
            existed = replacements.exists()
            if replacements.is_symlink() or replacements.is_junction():
                return None
            if existed and (not replacements.is_dir() or any(replacements.iterdir())):
                return None
        except OSError:
            return None
    catalog = adaptive.load_catalog(assets)
    text = getattr(catalog, "_runtime_catalog", None)
    if text is None:
        return None
    follow_btree = is_btree_slot_map_installed()
    try:
        result = scan(game, assets, work, text, (catalog.known, json.dumps(list(catalog.graphics.items()))),
                      (materialize, follow_btree))
    except (OverflowError, TypeError):
        # Python's catalog permits integers beyond the bridge's range.
        return None
    if result is None:
        # An error can occur after earlier packages wrote replacements. Retry with clean output.
        if materialize and replacements.exists():
            rmtree(replacements)
            if existed:
                replacements.mkdir()
        return None
    plans, fingerprints, total, skipped, fallbacks = result
    plans = [(qtsvfs.QtsPackage(Path(package)), Path(folder),
              {file_hash: Counter(dict(counts)) for file_hash, counts in per_asset})
             for package, folder, per_asset in plans]
    details = [dict(package=package, reason=reason) if asset is None
               else dict(package=package, asset=asset, reason=reason)
               for package, asset, reason in skipped]
    BTREE_FALLBACKS.update(fallbacks)
    return plans, dict(fingerprints), dict(total), details


def _scan_hook(scan, native_scan):
    def hooked(game: Path, assets: Path, work: Path, *, materialize=True):
        from languages import for_catalog
        from resource_tokens import expand_staged

        result = None
        if native_scan is not None:
            result = _native_pc_scan(native_scan, Path(game), Path(assets), Path(work), materialize)
        if result is None:
            result = scan(game, assets, work, materialize=materialize)
        if materialize:
            expand_staged(result[0], _state["log"], for_catalog(assets).resource_terms)
        return result

    return hooked


def _receipt_root(game: Path) -> Path:
    return Path(_state["receipts"]) / game_id(game)
