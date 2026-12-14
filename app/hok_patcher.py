"""HOK ACE Language Patcher entrypoint: dispatches headless CLI modes before loading Tk, PIL, or ADB."""
from __future__ import annotations

import sys

import app_paths  # noqa: F401 - ensures tools/ and runtime/ are on sys.path
import patcher_cli

# A block `bc7_mode6.encode_block` takes to mode 7 and keeps there, and the bytes the Python reference
# writes for it (synthetic corpus record 69, `tools/research/bc7_corpus.py`, 2026-11-26).
MODE7_FIXTURE = (
    bytes.fromhex("c6e1b537734fd5acb447678d30f38941d33402d23cfecb4cd58f38c2e7ea93b4"
                  "95b4c8c4a403ffc2e3995e9b4adfc1762da9a57ca668da050d1883fe999fdfdc"),
    bytes.fromhex("80a4279c70607ead81479f8df31c997e"),
)


def main(argv: list[str] | None = None) -> int:
    """Dispatch headless CLI modes first; launch the Tk GUI only when no CLI flag matched."""
    args = sys.argv[1:] if argv is None else argv
    result = patcher_cli.dispatch(args)
    if result is not None:
        return result
    import hok_gui

    hok_gui.run_gui()
    return 0


def __getattr__(name: str) -> object:
    if name in {"selftest", "smoketest", "SMOKE_RUNTIME_MODULES"}:
        return getattr(patcher_cli, name)
    import hok_gui

    return getattr(hok_gui, name)


if __name__ == "__main__":
    sys.exit(main())
