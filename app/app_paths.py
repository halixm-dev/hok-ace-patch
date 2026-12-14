"""Shared path bootstrap and package constants for the Windows patcher modules."""
from __future__ import annotations

import os
import sys
from pathlib import Path

PROJECT = Path(__file__).resolve().parents[1]
BUNDLE = Path(getattr(sys, "_MEIPASS", PROJECT / "resources"))
VERSION_FILE = Path(getattr(sys, "_MEIPASS", PROJECT)) / "VERSION"
SETTINGS = Path(os.environ.get("APPDATA", Path.home())) / "HOKAceEnglishPatcher" / "settings.json"
PACKAGE = "com.tencent.tmgp.osgame"
LAYER = Path("game") / "WXQ_Data" / "Package" / "builtin"


def bootstrap_paths() -> None:
    """Idempotently add ``tools/`` and ``resources/runtime/`` to ``sys.path``."""
    if not getattr(sys, "frozen", False):
        tools_dir = str(PROJECT / "tools")
        if tools_dir not in sys.path:
            sys.path.insert(0, tools_dir)  # the exe gets these via PyInstaller --paths
    runtime_dir = str(BUNDLE / "runtime")
    if runtime_dir not in sys.path:
        sys.path.append(runtime_dir)  # appended so the project stdlib wins


bootstrap_paths()
