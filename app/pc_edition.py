"""The PC edition's workflow: everything the Windows patcher does for the game on this computer.

The GUI talks to `patcher_core` for a phone and to this module for the PC edition (`WXQ.exe`). The
runtime engine (`wxq_patch.adaptive.run`) writes the files: it installs a catalog into the packages
under `WXQ_Data\\Package\\builtin\\<id>\\`, keeps a receipt of the originals it replaced, verifies
every texture against the catalog's `patched_sha256`, and recovers its own pending files on its next
run. This module owns what goes around it:

- **Finding the game**: the engine's launcher records (`installation.discover_installations`, with no
  drive search) and a folder the player picked, checked by `resolve_game_root` and remembered in the
  patcher's settings file.
- **The process guard**: no job starts while the game (`wxq*.exe`, the engine's own check) or its
  launcher (`王者万象棋.exe`) runs. Processes are listed through `CreateToolhelp32Snapshot`, because
  `tasklist` mangles the launcher's name. A file either holds open fails the engine with WinError 32,
  and an install must not start while the launcher updates (ADR 0002's rule, on the PC edition).
- **The per-install catalog**: `pc_catalog.build`, cached per game and language.
- **The hooks**: `engine_hooks.install(receipts=...)`, so the receipts live in
  `<work>\\pc\\receipts\\<game id>\\`, owned by this patcher alone, and resource tokens are expanded
  after the engine's scan. Nothing is read from the engine's default receipts folder (the upstream PC
  patcher's) or the azydev fork's files.
- **`<work>\\replacements\\`** is emptied before every Install and Check. It is the engine's build
  output and the engine never empties it; a file left there for an asset a game update removed stops
  the next install.
- **The state file** `<work>\\pc\\<game id>\\state.json`: the language installed and, for every file
  the last verified install wrote, the hash it left. Check reads it against the files.
- **Errors**: every failure a player can meet is a `PatchError` with keys from
  `resources/ui/strings.json`.

**Check** (`status`) reports one of four states (`STATES`): installed, not installed, replaced by an
update, partly installed. A game found translated with no receipt of ours (the upstream PC patcher's
or the fork's install) is *foreign*: Install refuses it with the launcher's repair as advice, and
nothing of theirs is imported.

**Install** in another language or from a different patcher version restores from the receipts first.
When a launcher update replaced every translated file, Install checks the updated files and builds a
fresh catalog without carrying over the old patch's texture hashes. A mix of updated and translated
files is set right without Repair when every file is either the update's or still exactly ours: the still-translated
files get their originals back from the receipts (`_restore_after_update`), and Install goes on as after an
update. Any other mix requires launcher Repair before Install or Remove. A completed restore cancels the earlier
install receipts. The engine keeps them beside its restore receipt until its next run prunes both
(2026-11-20). Each write job cleans up the engine's `<work>\\staged\\` folder, about 4 GB of staged
packages. The receipts hold the originals.

**A job runs in a child process**: the exe re-invoked as
`--pc-job <action> <game> <work> <answer.json> <language>` at low priority, answering through a JSON
file written atomically (`job`). A PC cycle runs the job from source with `--cycle-asset <hash>` after
those five, which turns one `extra_text.CANDIDATE_ASSETS` config bin on for that job (pc-cycle runbook);
the window never passes it. The engine holds the GIL for minutes and would freeze the window.
`--pc-selftest <game copy> <out>` stages both languages against a copy without writing to it.
"""
from __future__ import annotations

import ctypes
import errno
import hashlib
import json
import os
import re
import shutil
import stat
import sys
import time
import traceback
from ctypes import wintypes
from pathlib import Path

PROJECT = Path(__file__).resolve().parents[1]
BUNDLE = Path(getattr(sys, "_MEIPASS", PROJECT / "resources"))
if not getattr(sys, "frozen", False):
    sys.path.insert(0, str(PROJECT / "tools"))  # the exe gets these via PyInstaller --paths
if str(BUNDLE / "runtime") not in sys.path:
    sys.path.append(str(BUNDLE / "runtime"))  # appended, as in patcher_core: the project stdlib wins

import engine_hooks  # noqa: E402
import languages  # noqa: E402
import pc_catalog  # noqa: E402
from ui_strings import PatchError  # noqa: E402

ACTIONS = ("install", "status", "restore")
# Check's four answers, plus the one Install refuses.
INSTALLED, NOT_INSTALLED, REPLACED, PARTLY, FOREIGN = (
    "installed", "not_installed", "replaced_by_update", "partly_installed", "foreign")
STATES = (INSTALLED, NOT_INSTALLED, REPLACED, PARTLY)
STATE_FILE = "state.json"
STATE_SCHEMA = 1
# The engine's own process names (`wxq_patch.installer`), the launcher's, and any other `wxq*.exe`.
LAUNCHER_PROCESS = "王者万象棋.exe"
GAME_PROCESS_PREFIX = "wxq"
SETTINGS_KEY = "pc_game"
BELOW_NORMAL_PRIORITY_CLASS = 0x4000


def _version() -> str:
    for folder in (BUNDLE, PROJECT):
        path = folder / "VERSION"
        if path.is_file():
            return path.read_text(encoding="utf-8").strip()
    return "0"


# ---------------------------------------------------------------------------------------------------
# Finding the game

def _launcher_config_paths(folder: Path, native, reference) -> list[Path]:
    if not hasattr(native, "pc_launcher_config_values"):
        return reference(folder)
    values = native.pc_launcher_config_values(folder)
    if values is None:
        return reference(folder)
    paths = []
    for value in values:
        value = os.path.expandvars(value.strip().strip('"'))
        if re.match(r"^[A-Za-z]:[\\/]", value) or value.startswith("\\\\"):
            paths.append(Path(value))
    return paths


def find_games(settings: Path | None = None) -> list[Path]:
    """Game roots from the remembered folder and the launcher's records; never a drive search."""
    from codec_backend import native_module

    found: list[Path] = []
    remembered = remembered_game(settings) if settings else None
    if remembered is not None:
        found.append(remembered)
    try:
        native = native_module()
        if os.environ.get("HOK_PC_WORKFLOW") == "native" and hasattr(native, "pc_discover_installed_games"):
            records = native.pc_discover_installed_games()
        else:
            from wxq_patch import installation

            if hasattr(native, "pc_discover_game_roots"):
                registry = installation.registry_candidates()
                configs = [Path(os.environ[key]) / name
                           for key in ("LOCALAPPDATA", "APPDATA", "PROGRAMDATA") if key in os.environ
                           for name in ("WXQLauncher", "Tencent/WXQLauncher")]
                candidates = [path for root in (*configs, *registry)
                              for path in _launcher_config_paths(root, native, installation.config_candidates)] + registry
                # Keep Python's per-path quote and home handling for unusual launcher records.
                if all(path.is_absolute() and str(path) == str(path).strip().strip('"')
                       for path in candidates):
                    records = native.pc_discover_game_roots(candidates)
                else:
                    records = installation.discover_installations(drives=(), records=registry,
                                                                   config_roots=configs)
            else:
                records = installation.discover_installations(drives=())
    except OSError:
        records = []
    for record in records:
        path = record.get("path") if isinstance(record, dict) else record
        try:
            root = resolve(Path(path))
        except PatchError:
            continue
        if all(root != known for known in found):
            found.append(root)
    return found


def resolve(folder: Path) -> Path:
    """The game root for a picked folder or `WXQ.exe`, or `PatchError` when it is not the PC edition."""
    from codec_backend import native_module

    try:
        native = native_module()
        if native is not None and hasattr(native, "pc_resolve_game_root"):
            selected = Path(str(Path(folder)).strip().strip('"')).expanduser()
            root = native.pc_resolve_game_root(selected)
        else:
            from wxq_patch import installation

            root = installation.resolve_game_root(Path(folder))
    except (OSError, ValueError, RuntimeError):
        root = None
    if not root:
        raise PatchError("pc_game_folder_invalid", path=folder)
    return Path(root)


def remembered_game(settings: Path) -> Path | None:
    try:
        value = json.loads(Path(settings).read_text(encoding="utf-8")).get(SETTINGS_KEY)
        return resolve(Path(value)) if value else None
    except (OSError, ValueError, AttributeError, PatchError):
        return None


def remember_game(settings: Path, game: Path) -> None:
    """Keep <game> in the patcher's settings file beside what the phone target keeps there."""
    try:
        data = json.loads(Path(settings).read_text(encoding="utf-8"))
        data = data if isinstance(data, dict) else {}
    except (OSError, ValueError):
        data = {}
    data[SETTINGS_KEY] = str(game)
    Path(settings).parent.mkdir(parents=True, exist_ok=True)
    Path(settings).write_text(json.dumps(data), encoding="utf-8")


# ---------------------------------------------------------------------------------------------------
# The process guard

class _ProcessEntry(ctypes.Structure):
    _fields_ = [("dwSize", wintypes.DWORD), ("cntUsage", wintypes.DWORD), ("th32ProcessID", wintypes.DWORD),
                ("th32DefaultHeapID", ctypes.c_size_t), ("th32ModuleID", wintypes.DWORD),
                ("cntThreads", wintypes.DWORD), ("th32ParentProcessID", wintypes.DWORD),
                ("pcPriClassBase", ctypes.c_long), ("dwFlags", wintypes.DWORD),
                ("szExeFile", wintypes.WCHAR * 260)]


def running_processes() -> list[str]:
    """Every running process's executable name, through `CreateToolhelp32Snapshot`."""
    from codec_backend import native_module

    native = native_module() if os.environ.get("HOK_PC_WORKFLOW") == "native" else None
    if hasattr(native, "pc_running_processes"):
        return native.pc_running_processes()
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
    kernel.CreateToolhelp32Snapshot.argtypes = [wintypes.DWORD, wintypes.DWORD]
    kernel.Process32FirstW.argtypes = [wintypes.HANDLE, ctypes.POINTER(_ProcessEntry)]
    kernel.Process32NextW.argtypes = [wintypes.HANDLE, ctypes.POINTER(_ProcessEntry)]
    kernel.CloseHandle.argtypes = [wintypes.HANDLE]
    snapshot = kernel.CreateToolhelp32Snapshot(0x2, 0)  # TH32CS_SNAPPROCESS
    if snapshot in (None, wintypes.HANDLE(-1).value):
        raise ctypes.WinError(ctypes.get_last_error())
    names: list[str] = []
    try:
        entry = _ProcessEntry()
        entry.dwSize = ctypes.sizeof(entry)
        more = kernel.Process32FirstW(snapshot, ctypes.byref(entry))
        while more:
            names.append(entry.szExeFile)
            more = kernel.Process32NextW(snapshot, ctypes.byref(entry))
    finally:
        kernel.CloseHandle(snapshot)
    return names


def blocking_processes(names: list[str] | None = None) -> list[str]:
    """The running game and launcher processes that stop a PC job, by name, sorted."""
    from codec_backend import native_module

    names = running_processes() if names is None else names
    native = native_module()
    if native is not None and hasattr(native, "pc_blocking_processes"):
        # Windows can return names containing unpaired UTF-16 surrogates. Keep those
        # on the Python path because Rust strings require valid Unicode.
        try:
            return native.pc_blocking_processes(names)
        except UnicodeEncodeError:
            pass
    return sorted({name for name in names
                   if name.casefold().startswith(GAME_PROCESS_PREFIX) and name.casefold().endswith(".exe")
                   or name.casefold() == LAUNCHER_PROCESS.casefold()})


def guard() -> None:
    blocking = blocking_processes()
    if blocking:
        raise PatchError("pc_close_game", processes=", ".join(blocking))


# ---------------------------------------------------------------------------------------------------
# Receipts and the state file

TITLE_FILE = Path("WXQ_Data") / "StreamingAssets" / "Config" / "AppTitleName.txt"
GAME_TITLE = "王者万象棋"


def receipts_root(work: Path) -> Path:
    """This patcher's receipts root; each game's receipts go into `<root>/<game id>`."""
    return Path(work) / "pc" / "receipts"


def state_path(work: Path, game: Path) -> Path:
    return Path(work) / "pc" / engine_hooks.game_id(game) / STATE_FILE


def read_state(work: Path, game: Path) -> dict | None:
    from codec_backend import native_module

    try:
        path = state_path(work, game)
        native = native_module()
        if native is not None and hasattr(native, "pc_read_state"):
            fallback, text = native.pc_read_state(path)
            if not fallback:
                return json.loads(text) if text is not None else None
        state = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    return state if isinstance(state, dict) and state.get("schema") == STATE_SCHEMA else None


def _write_json(path: Path, value: object) -> None:
    """Write <path> whole or not at all: a sibling temporary file swapped in by `os.replace`."""
    from codec_backend import native_module

    native = native_module()
    if native is not None and hasattr(native, "pc_write_json"):
        native.pc_write_json(path, json.dumps(value, indent=1, ensure_ascii=False))
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(path.name + ".tmp")
    temporary.write_text(json.dumps(value, indent=1, ensure_ascii=False), encoding="utf-8")
    os.replace(temporary, path)


def _sha256(path: Path) -> str | None:
    from codec_backend import native_module

    native = native_module()
    if native is not None and hasattr(native, "pc_file_digest"):
        try:
            return native.pc_file_digest(path)
        except OSError:
            # Let pathlib report the original OS error with Python's path and errno.
            pass
    try:
        with path.open("rb") as handle:
            return hashlib.file_digest(handle, "sha256").hexdigest()
    except FileNotFoundError:
        return None


def _install_receipts(game: Path) -> list[dict]:
    """This patcher's completed install receipts for <game> since its last restore, oldest first.

    Receipt folders are named by their time (`<ns>-<id>`), so they sort in order. A restore leaves the
    install receipts it undid beside its own until the engine's next install or restore prunes them
    (measured 2026-11-20), so a completed restore cancels every install before it.
    """
    from codec_backend import native_module

    folder = receipts_root_for(game)
    native = native_module()
    if native is not None and hasattr(native, "pc_install_receipts"):
        installed = native.pc_install_receipts(folder)
        if installed is not None:
            return [json.loads(receipt) for receipt in installed]
    receipts: list[dict] = []
    for path in sorted(folder.glob("*/receipt.json")) if folder.is_dir() else ():
        try:
            receipt = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            continue
        if receipt.get("state") != "complete":
            continue
        if receipt.get("action") == "restore":
            receipts.clear()
        elif receipt.get("action") == "install":
            receipts.append(receipt)
    return receipts


def _native_engine_function(name: str):
    from codec_backend import native_module

    if os.environ.get("HOK_PC_WORKFLOW") == "native":
        return getattr(native_module(), name, None)
    return None


def receipts_root_for(game: Path) -> Path:
    """<game>'s receipts folder, as the hooked engine sees it (`engine_hooks.install` comes first)."""
    if root := _native_engine_function("pc_receipt_root"):
        return Path(root(engine_hooks.pc_receipts(), game))
    from wxq_patch import adaptive

    return Path(adaptive.receipt_root(Path(game)))


def _files_written(receipts: list[dict]) -> dict[str, str | None]:
    """Every file the receipts' installs wrote, with the hash the newest left it at."""
    files: dict[str, str | None] = {}
    for receipt in receipts:
        for item in receipt.get("files", []):
            files[item["relative"]] = item.get("after")
    return files


type _ObservedFiles = dict[str, tuple[tuple[int, int, int, int] | None, str | None]]


def _matching(game: Path, files: dict[str, str | None],
              observed: _ObservedFiles | None = None) -> tuple[list[str], list[str]]:
    """The files of <files> that still hold the recorded hash, and the ones that do not."""
    same, changed = [], []
    if observed is None:
        observed = {}
    for relative, digest in sorted(files.items()):
        path = Path(game) / relative
        identity = None
        try:
            info = path.stat()
            if stat.S_ISREG(info.st_mode):
                identity = (info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns)
        except FileNotFoundError:
            pass
        if relative not in observed or observed[relative][0] != identity:
            observed[relative] = (identity, _sha256(path) if identity is not None else None)
        (same if observed[relative][1] == digest else changed).append(relative)
    return same, changed


def _receipt_folders(game: Path) -> list[tuple[Path, dict]]:
    """Like `_install_receipts`, with each receipt's folder: the originals sit in `<folder>/originals`."""
    folder = receipts_root_for(game)
    receipts: list[tuple[Path, dict]] = []
    for path in sorted(folder.glob("*/receipt.json")) if folder.is_dir() else ():
        try:
            receipt = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            continue
        if receipt.get("state") != "complete":
            continue
        if receipt.get("action") == "restore":
            receipts.clear()
        elif receipt.get("action") == "install":
            receipts.append((path.parent, receipt))
    return receipts


def _update_mix(game: Path) -> tuple[list[str], list[str], dict[str, tuple[Path, str | None]]] | None:
    """The files a launcher update left translated and the ones it replaced, when it did only some.

    An update rewrites only the packages it changes, so it can leave a mix: some files at the bytes our
    last install wrote, the others at the update's bytes (2026-12-11: packages `1` and `21` updated,
    the other ten still translated). Returns (still translated, replaced, each file's oldest saved
    original as (receipt folder, `before` hash)), or None for any other state. Reads only.
    """
    if title_changed(game):
        return None
    original: dict[str, tuple[Path, str | None]] = {}
    written: dict[str, str | None] = {}
    for folder, receipt in _receipt_folders(game):
        for item in receipt.get("files", []):
            original.setdefault(item["relative"], (folder, item.get("before")))
            written[item["relative"]] = item.get("after")
    translated, updated = [], []
    for relative, after in sorted(written.items()):
        digest = _sha256(Path(game) / relative)
        if digest == after:
            translated.append(relative)
        elif digest != original[relative][1]:
            updated.append(relative)
    if not translated or not updated:
        return None
    return translated, updated, original


def _restore_after_update(game: Path, work: Path, log) -> bool:
    """Put back the originals of the files a launcher update left translated (`_update_mix`).

    Each still-translated file gets its original back from the oldest receipt that saved it, checked
    against that receipt's `before` hash, written to a sibling file and swapped in. The game then holds
    no file of ours, which Install treats as replaced by an update, and the engine drops the old
    receipts on its next run. Returns whether anything was written. Refuses with
    `pc_receipts_mismatch` when a saved original is missing or damaged, before any write.
    """
    mix = _update_mix(game)
    if mix is None:
        return False
    translated, updated, original = mix
    sources = {}
    for relative in translated:
        folder, before = original[relative]
        source = folder / "originals" / Path(relative.replace("\\", "/"))
        if before is None or _sha256(source) != before:
            raise PatchError("pc_receipts_mismatch", "pc_repair_advice")
        sources[relative] = source
    guard()
    log(f"PC edition: a game update replaced {len(updated)} translated file(s); putting back the originals "
        f"of the other {len(translated)} before installing against the updated files")
    for relative, source in sources.items():
        target = Path(game) / relative
        temporary = target.with_name(target.name + ".hokace-restore")
        try:
            shutil.copyfile(source, temporary)
        except PermissionError as error:
            raise PatchError("pc_file_in_use") from error
        except OSError as error:
            if getattr(error, "winerror", None) == 32:
                raise PatchError("pc_file_in_use") from error
            raise PatchError("pc_engine_failed", detail=error) from error
        if _sha256(temporary) != original[relative][1]:
            temporary.unlink(missing_ok=True)
            raise PatchError("pc_receipts_mismatch", "pc_repair_advice")
        os.replace(temporary, target)
    state_path(work, game).unlink(missing_ok=True)
    return True


def title_changed(game: Path) -> bool:
    """Whether the window title file says anything but the game's own title (an earlier fork build)."""
    from codec_backend import native_module

    path = Path(game) / TITLE_FILE
    native = native_module()
    if native is not None and hasattr(native, "pc_title_changed"):
        return native.pc_title_changed(path)
    try:
        text = path.read_text(encoding="utf-8-sig").strip()
    except OSError:
        return False
    return text != GAME_TITLE


# ---------------------------------------------------------------------------------------------------
# The jobs

def _empty_replacements(work: Path) -> None:
    """Empty `<work>/replacements/`, the engine's build output; the originals are in the receipts."""
    folder = Path(work) / "replacements"
    if folder.exists():
        shutil.rmtree(folder)
    folder.mkdir(parents=True, exist_ok=True)


def _engine(action: str, game: Path, catalog: Path, work: Path) -> dict:
    """`adaptive.run`, with every failure a player can meet turned into a `PatchError`."""
    try:
        if native_run := _native_engine_function("pc_run_native"):
            result = engine_hooks.run_native_pc(native_run, action, game, catalog, work)
        else:
            from wxq_patch import adaptive

            result = adaptive.run(action, Path(game), Path(catalog), Path(work))
    except PermissionError as error:
        raise PatchError("pc_file_in_use") from error
    except OSError as error:
        if getattr(error, "winerror", None) == 32:
            raise PatchError("pc_file_in_use") from error
        # A full drive: the engine stages whole packages (about 4 GB) in <work> and copies one to %TEMP%
        # to hash it; a failed `shutil` copy carries the WinError only in its text (2026-11-20).
        if (error.errno == errno.ENOSPC or getattr(error, "winerror", None) == 112
                or "WinError 112" in str(error)):
            raise PatchError("pc_disk_full", folder=work) from error
        raise PatchError("pc_engine_failed", detail=error) from error
    except RuntimeError as error:
        text = str(error)
        if text.startswith("No matching restore backup"):
            raise PatchError("pc_no_receipt", "pc_repair_advice") from error
        if text.startswith("Close the game before patching"):
            raise PatchError("pc_close_game", processes=text.partition(":")[2].strip()) from error
        raise PatchError("pc_engine_failed", detail=error) from error
    if not isinstance(result, dict) or result.get("state") == "error":
        detail = result.get("message") if isinstance(result, dict) else result
        raise PatchError("pc_engine_failed", detail=detail)
    return result


def _looks_translated(counts: dict) -> bool:
    """Whether the engine's scan found most known strings already in the target language.

    On the untranslated 2026-11-20 game the scan counts 248321 strings to translate and 32617 already
    English (catalog entries whose text is the same in both); after an install, 0 and 276513.
    """
    return int(counts.get("already_english", 0)) > int(counts.get("translated", 0))


def _bundled_catalog(language: str) -> Path:
    catalog = languages.catalog_dir(BUNDLE, language)
    if not (catalog / "catalog.json.gz").is_file():
        raise PatchError("pc_catalog_missing", language=language)
    return catalog


def _stage(game: Path, work: Path, language: str, state: dict | None, log,
           cycle_assets: frozenset[int] = frozenset()) -> "pc_catalog.Stage":
    _bundled_catalog(language)
    previous = state.get("patched", {}) if state and state.get("language") == language else {}
    return pc_catalog.build(game, BUNDLE, language, work, version=_version(), previous=previous,
                            cycle_assets=cycle_assets, log=log)


def _classify(game: Path, state: dict | None, receipts: list[dict],
              observed: _ObservedFiles | None = None) -> str:
    """Identify the patch from saved file hashes and the game title."""
    from codec_backend import native_module

    files = (state or {}).get("files") or _files_written(receipts)
    native = native_module()
    if native is not None and hasattr(native, "pc_classify"):
        same, changed = _matching(game, files, observed) if files else ([], [])
        return native.pc_classify(bool(state), bool(files), bool(same), bool(changed),
                                  lambda: title_changed(game))
    if files:
        same, changed = _matching(game, files, observed)
        if not changed:
            return INSTALLED if state else PARTLY  # receipts with no state: an install cut short
        if same:
            return PARTLY
    if title_changed(game):
        return FOREIGN
    return REPLACED if files else NOT_INSTALLED


def _pending(game: Path) -> bool:
    if pending := _native_engine_function("pc_pending_recovery"):
        return pending(engine_hooks.pc_receipts(), game)
    from wxq_patch import adaptive

    return adaptive.pending_recovery(game)


def _recover_pending(game: Path) -> bool:
    if not _pending(game):
        return False
    guard()
    try:
        if recover := _native_engine_function("pc_recover_pending"):
            return recover(engine_hooks.pc_receipts(), game)
        from wxq_patch import adaptive

        return bool(adaptive.recover_pending(game))
    except (OSError, RuntimeError, ValueError) as error:
        raise PatchError("pc_engine_failed", detail=error) from error


def check(game: Path, work: Path, language: str, *, log=print, cycle_assets: frozenset[int] = frozenset(),
          quick_status: bool = False) -> dict:
    """Report the game state. The window skips the per-install catalog and coverage report."""
    _empty_replacements(work)
    state = read_state(work, game)
    receipts = _install_receipts(game)
    if _pending(game):
        return {"action": "status", "state": PARTLY, "recoverable": True}
    observed: _ObservedFiles = {}
    current = _classify(game, state, receipts, observed)
    recoverable = False
    # An update replaced only some of our files: Install puts back the originals of the rest
    # (`_restore_after_update`). Those still read translated, so the scan below would call it foreign.
    mixed = current == PARTLY and _update_mix(game) is not None
    if mixed:
        current = REPLACED
    if current == PARTLY and not (state or {}).get("files"):
        written = _files_written(receipts)
        recoverable = bool(written) and not _matching(game, written, observed)[1]
    answer = {"action": "status", "state": current, "language": (state or {}).get("language"),
              "version": (state or {}).get("version"), "recoverable": recoverable, "counts": {},
              "message": "", "skipped_atlases": []}
    if mixed or current in (PARTLY, FOREIGN) or (quick_status and current == INSTALLED):
        return answer
    if quick_status:
        # Foreign install detection uses text counts. The per-install catalog adds asset edits.
        stage = None
        catalog = _bundled_catalog(language)
    else:
        stage = _stage(game, work, language, state if current == INSTALLED else None, log, cycle_assets)
        catalog = stage.catalog
    result = _engine("status", game, catalog, work)
    counts = result.get("counts", {})
    if current in (NOT_INSTALLED, REPLACED) and _looks_translated(counts):
        answer["state"] = FOREIGN
    if stage is not None:
        answer.update(counts=counts, message=result.get("message", ""), skipped_atlases=stage.skipped)
    return answer


def _drop_staged(work: Path) -> None:
    """Remove the engine's staged packages (4 GB) once a job is over; the receipts hold the originals."""
    shutil.rmtree(Path(work) / "staged", ignore_errors=True)


def install(game: Path, work: Path, language: str, *, log=print,
            cycle_assets: frozenset[int] = frozenset()) -> dict:
    """Install a fresh patch, or restore a matching patch before changing language or version."""
    _recover_pending(game)
    _restore_after_update(game, work, log)
    state = read_state(work, game)
    receipts = _install_receipts(game)
    written = _files_written(receipts)
    # Receipts and state often name the same multi-GB files. Share observations
    # only during preflight; the post-install verification reads fresh bytes.
    observed: _ObservedFiles = {}
    current = _classify(game, state, receipts, observed)
    if current == FOREIGN:
        raise PatchError("pc_foreign_install", "pc_repair_advice")
    if current == PARTLY and (state or {}).get("files"):
        raise PatchError("pc_receipts_mismatch", "pc_repair_advice")
    if current in (NOT_INSTALLED, REPLACED):
        stage = _stage(game, work, language, None, log, cycle_assets)
        _empty_replacements(work)
        scan = _engine("status", game, stage.catalog, work)
        if _looks_translated(scan.get("counts", {})):
            raise PatchError("pc_foreign_install", "pc_repair_advice")
        if current == REPLACED:
            log("PC edition: the launcher replaced the previous patch; installing against the updated files")
    else:
        previous = (state or {}).get("language"), (state or {}).get("version")
        if not written or _matching(game, written, observed)[1]:
            raise PatchError("pc_receipts_mismatch", "pc_repair_advice")
        if previous != (language, _version()):
            log("PC edition: restoring the previous patch before installing the selected translation")
            _engine("restore", game, languages.catalog_dir(BUNDLE, languages.DEFAULT_LANGUAGE), work)
            state_path(work, game).unlink(missing_ok=True)
            state = None
        stage = _stage(game, work, language, state, log, cycle_assets)
    _empty_replacements(work)
    result = _engine("install", game, stage.catalog, work)
    files = {relative: digest for relative, digest in _files_written(_install_receipts(game)).items()
             if _sha256(Path(game) / relative) == digest}
    if not files:
        raise PatchError("pc_engine_failed", detail=result.get("message", ""))
    _write_json(state_path(work, game), {"schema": STATE_SCHEMA, "version": _version(), "language": language,
                                          "files": files, "patched": stage.patched})
    return {"action": "install", "state": INSTALLED, "language": language, "counts": result.get("counts", {}),
            "message": result.get("message", ""), "skipped_atlases": stage.skipped}


def restore(game: Path, work: Path, *, log=print) -> dict:
    """Remove translation: put back the originals this patcher's receipts hold."""
    recovered = _recover_pending(game)
    if _restore_after_update(game, work, log):
        return {"action": "restore", "state": NOT_INSTALLED, "language": None, "message": ""}
    written = _files_written(_install_receipts(game))
    observed: _ObservedFiles = {}
    same, changed = _matching(game, written, observed)
    if changed or (same and _classify(game, read_state(work, game), [], observed) in (PARTLY, REPLACED)):
        raise PatchError("pc_receipts_mismatch", "pc_repair_advice")
    if not same and not recovered:
        raise PatchError("pc_no_receipt", "pc_repair_advice")
    result = _engine("restore", game, languages.catalog_dir(BUNDLE, languages.DEFAULT_LANGUAGE), work) if same else {}
    state_path(work, game).unlink(missing_ok=True)
    log("PC edition: " + str(result.get("message", "")))
    return {"action": "restore", "state": NOT_INSTALLED, "language": None, "message": result.get("message", "")}


def _workflow_backend():
    from codec_backend import native_module

    mode = os.environ.get("HOK_PC_WORKFLOW", "python")
    if mode == "python":
        return None
    if mode != "native":
        raise ValueError("HOK_PC_WORKFLOW must be native or python")
    workflow = getattr(native_module(), "pc_workflow", None)
    if workflow is None:
        raise RuntimeError("HOK_PC_WORKFLOW=native requires the Rust PC workflow binding")
    return workflow


def _native_workflow(workflow, action: str, game: Path, work: Path, language: str, log,
                     cycle_assets: frozenset[int], quick_status: bool) -> dict:
    observed: _ObservedFiles = {}

    def stage(state):
        built = _stage(game, work, language, state, log, cycle_assets)
        return {"catalog": str(built.catalog), "patched": built.patched, "skipped": built.skipped}

    def verify_written(files):
        return {relative: digest for relative, digest in files.items()
                if _sha256(game / relative) == digest}

    def log_line(line):
        log(line)

    callbacks = {
        "empty_replacements": lambda _: _empty_replacements(work),
        "read_state": lambda _: read_state(work, game),
        "receipts": lambda _: _install_receipts(game),
        "pending": lambda _: _pending(game),
        "recover": lambda _: _recover_pending(game),
        "classify": lambda args: _classify(game, *args, observed),
        "files_written": _files_written,
        "matching": lambda files: _matching(game, files, observed),
        "stage": stage,
        "bundled_catalog": lambda _: str(_bundled_catalog(language)),
        "restore_catalog": lambda _: str(languages.catalog_dir(BUNDLE, languages.DEFAULT_LANGUAGE)),
        "engine": lambda args: _engine(args[0], game, Path(args[1]), work),
        "looks_translated": _looks_translated,
        "version": lambda _: _version(),
        "clear_state": lambda _: state_path(work, game).unlink(missing_ok=True),
        "verify_written": verify_written,
        "save_state": lambda value: _write_json(state_path(work, game), value),
        "log": log_line,
    }

    def call(operation: str, argument: str) -> str:
        return json.dumps(callbacks[operation](json.loads(argument)))

    result = json.loads(workflow(action, language, quick_status, call))
    match result.get("repair"):
        case "pc_foreign_install":
            raise PatchError("pc_foreign_install", "pc_repair_advice")
        case "pc_receipts_mismatch":
            raise PatchError("pc_receipts_mismatch", "pc_repair_advice")
        case "pc_no_receipt":
            raise PatchError("pc_no_receipt", "pc_repair_advice")
    if "failed" in result:
        raise PatchError("pc_engine_failed", detail=result["failed"])
    return result["ok"]


def run(action: str, game: Path, work: Path, language: str, *, log=print,
        cycle_assets: frozenset[int] = frozenset(), quick_status: bool = False) -> dict:
    """One PC job: `install`, `status` (Check) or `restore`, on the game at or under <game>.

    <cycle_assets> is a PC cycle's one candidate config bin (`extra_text.resolve_candidates`), staged
    for Check and Install beside `extra_text.PC_SAFE_ASSETS`.

    Returns a JSON-able answer with ``state`` (one of `STATES`, or `FOREIGN` from Check).
    Check with <quick_status> returns the state without a coverage report.
    Every failure a player can meet raises `PatchError`.
    """
    from bc7_mode6 import python_requested

    if action not in ACTIONS:
        raise ValueError(f"unknown PC action {action!r}")
    game, work = resolve(Path(game)), Path(work)
    languages.get(language)
    if not python_requested() and (native_job := _native_engine_function("pc_job_native")):
        from catalog_supplement import _data_dir

        # This job owns its receipt paths and scans the PC installation with the stock slot map.
        result = json.loads(native_job(action, game, work, BUNDLE, _data_dir(), _version(), language,
                                       log, quick=quick_status, cycle_assets=sorted(cycle_assets)))
        if "keys" in result:
            raise PatchError.rebuilt(result["keys"], result["values"], ", ".join(result["keys"]))
        return result["ok"]
    guard()
    engine_hooks.install(receipts=receipts_root(work), log=log)
    started = time.perf_counter()
    workflow = _workflow_backend()
    try:
        if workflow is not None:
            answer = _native_workflow(workflow, action, game, work, language, log, cycle_assets, quick_status)
        elif action == "status":
            answer = check(game, work, language, log=log, cycle_assets=cycle_assets, quick_status=quick_status)
        elif action == "install":
            answer = install(game, work, language, log=log, cycle_assets=cycle_assets)
        else:
            answer = restore(game, work, log=log)
    finally:
        if action != "status":
            _drop_staged(work)
    answer["seconds"] = round(time.perf_counter() - started, 1)
    if cycle_assets:
        answer["cycle_assets"] = [f"{asset:016X}" for asset in sorted(cycle_assets)]
    return answer


# ---------------------------------------------------------------------------------------------------
# The child process and the selftest

def job_command(action: str, game: Path, work: Path, answer: Path, language: str) -> list[str]:
    """The command line of a PC job's child: the exe, or `hok_patcher.py` from source."""
    head = [sys.executable] if getattr(sys, "frozen", False) else [sys.executable, str(PROJECT / "app" / "hok_patcher.py")]
    return [*head, "--pc-job", action, str(game), str(work), str(answer), language]


def start_job(action: str, game: Path, work: Path, answer: Path, language: str):
    """Start a PC job as a low-priority child with no console; read its answer with `read_answer`."""
    import subprocess

    Path(answer).unlink(missing_ok=True)
    flags = BELOW_NORMAL_PRIORITY_CLASS | getattr(subprocess, "CREATE_NO_WINDOW", 0)
    command = job_command(action, game, work, answer, language)
    if action == "status":
        command.append("--quick-status")
    return subprocess.Popen(command, creationflags=flags,
                            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def read_answer(answer: Path, *, exit_code: int) -> dict:
    """A finished child's answer, or the `PatchError` it raised; a child that left none failed outright."""
    try:
        data = json.loads(Path(answer).read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        if isinstance(error, FileNotFoundError) and exit_code:
            raise PatchError("pc_job_exited", code=f"0x{exit_code & 0xFFFFFFFF:08X}") from error
        raise PatchError("pc_engine_failed", detail=error) from error
    if not data.get("ok"):
        raise PatchError.rebuilt(data.get("keys") or [], data.get("values") or {}, str(data.get("error", "")))
    return data["result"]


def job(action: str, game: str, work: str, answer: str, language: str, *options: str) -> int:
    """`--pc-job`: run one job, log to `<answer>.log`, answer `{"ok": ..., "result" | "keys": ...}` atomically.

    The window passes `--quick-status` for Check. A source job can pass `--cycle-asset <hash>`
    to inspect a candidate.
    """
    try:
        kernel = ctypes.windll.kernel32
        kernel.SetPriorityClass(kernel.GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS)
    except (AttributeError, OSError):
        pass
    answer_path = Path(answer)
    with answer_path.with_name(answer_path.name + ".log").open("w", encoding="utf-8") as log_file:
        def log(line: str) -> None:
            print(line, file=log_file, flush=True)

        sys.stdout = sys.stderr = log_file
        try:
            cycle_assets: frozenset[int] = frozenset()
            quick_status = action == "status" and options == ("--quick-status",)
            if options and not quick_status:
                import extra_text

                if len(options) != 2 or options[0] != "--cycle-asset":
                    raise ValueError(f"unknown PC job options {options!r}")
                cycle_assets = frozenset(extra_text.resolve_candidates(options[1]))
                log("PC cycle: enabling " + ", ".join(f"{asset:016X}" for asset in sorted(cycle_assets)))
            payload = {"ok": True, "result": run(action, Path(game), Path(work), language, log=log,
                                                 cycle_assets=cycle_assets, quick_status=quick_status)}
        except PatchError as error:
            payload = {"ok": False, "keys": list(error.keys), "error": str(error),
                       "values": {name: str(value) for name, value in error.values.items()}}
        except Exception as error:  # noqa: BLE001 - the parent shows it as an engine failure
            traceback.print_exc()
            payload = {"ok": False, "keys": ["pc_engine_failed"], "error": repr(error),
                       "values": {"detail": repr(error)}}
    _write_json(answer_path, payload)
    return 0 if payload["ok"] else 1


def selftest(game: Path, out: Path, cycle_assets: frozenset[int] = frozenset()) -> None:
    """`--pc-selftest <game copy> <out> [--cycle-asset <hash>]`: stage each language and let the engine
    verify it, writing nothing. <cycle_assets> is a PC cycle's candidate, staged as `run` stages it.

    The engine's `stage` action materializes the replacements and checks them without a commit, so the
    copy is never written and no process guard applies. `<out>/pc_selftest.json` has one entry per
    language; a failure's traceback goes to `<out>.log`.
    """
    out.mkdir(parents=True, exist_ok=True)
    report: dict = {"ok": False, "languages": {}}
    with (out.parent / (out.name + ".log")).open("w", encoding="utf-8") as log_file:
        sys.stdout = sys.stderr = log_file
        try:
            root, work = resolve(game), out / "work"
            engine_hooks.install(receipts=receipts_root(work))
            for code in languages.LANGUAGES:
                stage = _stage(root, work, code, None, print, cycle_assets)
                _empty_replacements(work)
                started = time.perf_counter()
                result = _engine("stage", root, stage.catalog, work)
                _drop_staged(work)
                report["languages"][code] = {
                    "counts": result.get("counts", {}), "skipped_atlases": stage.skipped,
                    "packages": [(item.get("package_id"), item.get("replacement_count"))
                                 for item in result.get("stages", [])],
                    "seconds": round(time.perf_counter() - started, 1)}
            report["ok"] = True
        except Exception:  # noqa: BLE001 - the report records the failure
            traceback.print_exc()
    (out / "pc_selftest.json").write_text(json.dumps(report, indent=1), encoding="utf-8")
