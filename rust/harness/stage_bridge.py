"""Serve the runtime's in-place stager to the Rust `build_patch` port (rust/MAP.md, wave 4).

`hokace_core::build_device_patch` takes the stager (`wxq_patch.unity_package_installer`, a Wave 7
unit) as a host. Until that unit is ported, `examples/build_patch_replay.rs` reaches the Python one
through this process: one JSON request per stdin line, one JSON answer per stdout line.

    {"op": "stage", "game", "replacements", "output", "package_dir", "donations", "source_hashes"}
    {"op": "capacity", "package_dir", "replacements"}

An answer is ``{"ok": <report>}`` or ``{"error": {"class", "message", "runtime", "hash"}}``, where
``hash`` is the ``file_hash`` local of the last ``stage_unity_package`` frame, as
``build_device_patch.attribute_failure`` reads it. The stager's metadata builder is
``build_mobile_patch.synthetic_metadata_builder`` over the source package, as ``build_patch`` passes it.

Migration tooling, run by hand: the exe, the APK and ``tools/`` never import it.
"""
from __future__ import annotations

import json
import os
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "tools"))
sys.path.append(str(ROOT / "resources" / "runtime"))
os.environ.setdefault("HOK_CODECS", "python")
os.environ.setdefault("HOK_ASTC_ENCODER", "python")

from build_mobile_patch import synthetic_metadata_builder  # noqa: E402
from engine_hooks import install as install_engine_hooks  # noqa: E402
from qts_relocate import install_btree_slot_map  # noqa: E402
from wxq_patch import qtsvfs  # noqa: E402
from wxq_patch.unity_package_installer import capacity_report, stage_unity_package  # noqa: E402


def _failure(error: BaseException) -> dict:
    found = None
    tb = error.__traceback__
    while tb:
        if tb.tb_frame.f_code.co_name == "stage_unity_package":
            found = tb.tb_frame.f_locals.get("file_hash")
        tb = tb.tb_next
    return {"class": type(error).__name__, "message": str(error), "runtime": isinstance(error, RuntimeError),
            "hash": f"{found:016X}" if isinstance(found, int) else None}


def _serve(request: dict):
    if request["op"] == "capacity":
        return capacity_report(Path(request["package_dir"]), Path(request["replacements"]))
    package = qtsvfs.QtsPackage(Path(request["package_dir"]))

    def builder(game_dir, assets, build_root):
        return synthetic_metadata_builder(package, game_dir, assets, build_root)

    return stage_unity_package(
        Path(request["game"]),
        Path(request["replacements"]),
        Path(request["output"]),
        source_package_dir=package.package_dir,
        metadata_builder=builder,
        verify_all_unrelated=False,
        global_donations=bool(request["donations"]),
        source_hashes=dict(request["source_hashes"]),
    )


def main() -> None:
    answers = sys.stdout
    sys.stdout = sys.stderr  # anything the stager prints must not reach the answers
    install_btree_slot_map()
    install_engine_hooks(log=lambda line: print(line, file=sys.stderr))
    for line in sys.stdin:
        if not line.strip():
            continue
        try:
            answer = {"ok": _serve(json.loads(line))}
        except Exception as error:  # noqa: BLE001 - the failure is the answer
            answer = {"error": _failure(error)}
        answers.write(json.dumps(answer) + "\n")
        answers.flush()


if __name__ == "__main__":
    main()
