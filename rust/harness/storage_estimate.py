"""Compare the Rust Android storage estimate with the Python reference on a dump."""

from __future__ import annotations

import argparse
from importlib.machinery import ExtensionFileLoader
from importlib.util import module_from_spec, spec_from_loader
import json
from pathlib import Path
import subprocess
import sys
import tempfile
from unittest.mock import patch


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("replay", "packages", "apk", "scratch"):
        parser.add_argument(name, type=Path)
    parser.add_argument("catalogs", nargs="+", type=Path)
    parser.add_argument("--extension", type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[2]
    for directory in ("resources/runtime", "tools", "android/app/src/main/python"):
        sys.path.insert(0, str(root / directory))
    from build_storage import estimate
    if args.extension:
        import codec_backend

        loader = ExtensionFileLoader("hok_codecs", str(args.extension.resolve()))
        spec = spec_from_loader(loader.name, loader)
        native = module_from_spec(spec)
        loader.exec_module(native)

    manifest = {"files": {
        f"packages/{path.relative_to(args.packages).as_posix()}": {"bytes": path.stat().st_size}
        for path in args.packages.rglob("*") if path.is_file()
    }}
    with tempfile.TemporaryDirectory(dir=args.scratch) as temporary:
        folder = Path(temporary)
        request = folder / "request.json"
        cases = [(manifest, 0), (manifest, 120), (manifest, True), ({"files": {}}, 0)]
        for catalog in args.catalogs:
            for files, pristine_copy in cases:
                request.write_text(json.dumps({"manifest": files, "pristine_copy_bytes": pristine_copy}), encoding="utf-8")
                try:
                    expected = {"ok": estimate(args.packages, catalog, args.apk, files, folder, pristine_copy)}
                except Exception as error:
                    expected = {"error": f"{type(error).__name__}: {error}"}
                result = subprocess.check_output([args.replay.resolve(), args.packages, catalog, args.apk, request, folder])
                actual = json.loads(result)
                assert actual == expected, (catalog, pristine_copy, expected, actual)
                if args.extension:
                    with patch.dict("os.environ", {"HOK_STORAGE": "native"}), patch.object(
                        codec_backend, "native_module", return_value=native
                    ):
                        try:
                            wired = {"ok": estimate(args.packages, catalog, args.apk, files, folder, pristine_copy)}
                        except Exception as error:
                            wired = {"error": f"{type(error).__name__}: {error}"}
                    assert wired == expected, (catalog, pristine_copy, expected, wired)
    print(f"Android storage estimate: {len(args.catalogs) * len(cases)} cases match")


if __name__ == "__main__":
    main()
