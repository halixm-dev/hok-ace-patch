"""Headless CLI dispatch, self-tests, and frozen smoke test for the Windows patcher."""
from __future__ import annotations

import json
import sys
import traceback
from pathlib import Path

from app_paths import BUNDLE
import languages

# The runtime modules a run imports; the runtime ships as data, so PyInstaller never sees their imports.
SMOKE_RUNTIME_MODULES = ("wxq_patch.adaptive", "wxq_patch.qtsvfs", "wxq_patch.unity_package_installer")
# A block `bc7_mode6.encode_block` takes to mode 7 and keeps there, and the bytes the Python reference
# writes for it (synthetic corpus record 69, `tools/research/bc7_corpus.py`, 2026-11-26).
MODE7_FIXTURE = (
    bytes.fromhex("c6e1b537734fd5acb447678d30f38941d33402d23cfecb4cd58f38c2e7ea93b4"
                  "95b4c8c4a403ffc2e3995e9b4adfc1762da9a57ca668da050d1883fe999fdfdc"),
    bytes.fromhex("80a4279c70607ead81479f8df31c997e"),
)


def selftest(game: Path, out: Path, language: str = languages.DEFAULT_LANGUAGE) -> None:
    """Headless check of the frozen translation runtime: <exe> --selftest <game> <out> [language]."""
    from build_device_patch import build_patch

    with (out.parent / (out.name + ".log")).open("w", encoding="utf-8") as log_file:
        sys.stdout = sys.stderr = log_file
        try:
            summary = build_patch(game, languages.catalog_dir(BUNDLE, language), out / "build", out / "staged")
            (out / "selftest.json").write_text(json.dumps(
                {"ok": True, "packages": [(p["package_id"], p["stage_report"]["replacement_count"])
                                          for p in summary["packages"]]}))
        except Exception:
            traceback.print_exc()


def smoketest(out: Path) -> None:
    """Headless check of the frozen exe that needs no game dump: <exe> --smoketest <out>.

    It imports the pipeline and the runtime modules a run loads, reads every language's catalog, and runs
    each codec once on a tiny input, so a module or data file the build left out (``HIDDEN_IMPORTS``, the
    ``--collect-all`` codecs) fails here rather than on a user's first texture. It writes
    ``<out>/smoketest.json`` with ``ok`` and one line per check; a failure's traceback goes to ``<out>.log``.
    """
    import gzip
    import importlib
    import io
    from tempfile import TemporaryDirectory

    from PIL import Image

    out.mkdir(parents=True, exist_ok=True)
    passed: list[str] = []
    with (out.parent / (out.name + ".log")).open("w", encoding="utf-8") as log_file:
        sys.stdout = sys.stderr = log_file
        try:
            for name in ("build_device_patch", *SMOKE_RUNTIME_MODULES):
                importlib.import_module(name)
                passed.append(f"import {name}")
            for code in languages.LANGUAGES:
                with gzip.open(languages.catalog_dir(BUNDLE, code) / "catalog.json.gz", "rt", encoding="utf-8") as handle:
                    json.load(handle)
                passed.append(f"catalog {code}")
            import catalog_supplement
            assert catalog_supplement.TEXTS and catalog_supplement.LEADERBOARDS
            passed.append("catalog supplement")

            import lz4.block
            import ooz  # noqa: F401 - only decompress exists; the import loads the native module
            import zstandard
            from pypinyin import lazy_pinyin
            import codec_backend
            import hok_codecs
            import mobile_graphics

            sample = bytes(range(256)) * 4
            assert lz4.block.decompress(lz4.block.compress(sample)) == sample
            assert zstandard.ZstdDecompressor().decompress(zstandard.ZstdCompressor().compress(sample)) == sample
            assert lazy_pinyin("王者") == ["wang", "zhe"]
            block = bytes((200, 100, 50, 255)) * 16
            decoded = mobile_graphics.decode_astc(mobile_graphics.encode_astc(block, 4, 4, 4, 4), 4, 4, 4, 4)
            assert max(abs(a - b) for a, b in zip(decoded, block)) <= 8
            png = io.BytesIO()
            Image.new("RGBA", (4, 4), (200, 100, 50, 255)).save(png, "PNG")
            passed += ["lz4", "ooz", "zstandard", "pypinyin", "astc round trip", "png"]
            assert codec_backend.backend_name() == "native", "the native codecs did not load"
            compressed = lz4.block.compress(sample, mode="high_compression", compression=12, store_size=False)
            assert hok_codecs.lz4_compress(sample) == compressed
            assert hok_codecs.lz4_decompress(compressed, len(sample)) == sample
            assert hok_codecs.zstd_decompress(zstandard.ZstdCompressor().compress(sample), len(sample)) == sample
            stored = hok_codecs.oodle_stored(sample)
            assert stored == b"\xcc\x0c" + sample and hok_codecs.oodle_decompress(stored, len(sample)) == sample
            assert hok_codecs.decode_png(png.getvalue()) == (4, 4, block)
            passed.append("native codecs")
            runtime_catalog = hok_codecs.RuntimeCatalog({"中": "English"}, [], [])
            assert runtime_catalog.translate(b"\n\x08\n\x01k\x12\x03" + "中".encode(), 0, True) == (
                b"\n\x0c\n\x01k\x12\x07English", {"records": 1, "translated": 1}
            )
            import engine_hooks
            from wxq_patch import adaptive, native_verify, qtsvfs

            engine_hooks.install()
            assert engine_hooks.is_installed("translate_table")
            assert engine_hooks.is_installed("qts_readers")
            assert callable(hok_codecs.qts_slots)
            assert engine_hooks.is_installed("qts_extract")
            assert callable(hok_codecs.qts_live_replacements)
            with TemporaryDirectory(dir=out) as scratch:
                shard = Path(scratch) / "shard.bin"
                shard.write_bytes(compressed)
                assert hok_codecs.qts_extract(1, {0: (shard, 0, len(compressed), len(sample))}) == sample
            passed.append("native runtime readers and table translation")
            assert mobile_graphics.astc_backend_name() == "native", "the native ASTC encoder did not load"
            import astc_encoder

            gradient = bytes(c for y in range(9) for x in range(13)
                             for c in (x * 19, y * 28, (x * y * 7) % 256, 255 - x * 3))
            for bx, by in ((4, 4), (6, 6)):
                wheel = mobile_graphics._context(bx, by).compress(
                    astc_encoder.ASTCImage(astc_encoder.ASTCType.U8, 13, 9, 1, gradient), astc_encoder.ASTCSwizzle())
                assert mobile_graphics.encode_astc(gradient, 13, 9, bx, by) == wheel, f"native ASTC {bx}x{by} bytes differ"
            passed.append("astc native encoder")

            for name in ("engine_hooks", "pc_catalog", "pc_edition"):
                importlib.import_module(name)
                passed.append(f"import {name}")
            import bc7_mode6
            import etcpak  # noqa: F401 - bc7_mode6 imports it only when it encodes; fail here, not there

            missing = engine_hooks.check()
            assert not missing, f"runtime lacks {missing}"
            passed.append("engine hook attributes")
            assert adaptive.query_package_hash is not hok_codecs.pc_query_package_hash
            assert not engine_hooks.is_installed("scan")
            assert adaptive.run is not hok_codecs.pc_run
            engine_hooks.install(receipts=out / "receipts")
            assert engine_hooks.is_installed("native_scan")
            passed.append("native PC scan hook")
            assert adaptive.run is hok_codecs.pc_run
            passed.append("native PC run hook")
            assert adaptive.query_package_hash is hok_codecs.pc_query_package_hash
            assert adaptive.stage_package_hash_metadata_batch is hok_codecs.pc_stage_package_hash_metadata_batch
            assert native_verify.verify_staged_package is hok_codecs.pc_verify_staged_package
            passed.append("native PC package hooks")
            for code in languages.LANGUAGES:
                catalog = languages.catalog_dir(BUNDLE, code)
                for texture, (width, height, _name) in mobile_graphics.LABEL_TEXTURES.items():
                    name = f"{texture:016X}"
                    raw = bytes(width * height * 4)
                    expected = mobile_graphics.label_texture(raw, name, catalog, codec="rgba32")
                    assert expected is not None, f"PC label art missing for {code}: {name}"
                    assert hok_codecs.pc_catalog_render_label(raw, name, catalog) == expected, (
                        f"native PC label differs for {code}: {name}"
                    )
                    assert hok_codecs.pc_catalog_render_label(raw[:-4], name, catalog) is None, (
                        f"native PC label accepts a different size for {code}: {name}"
                    )
                    if (width, height) == (380, 120):
                        bc7 = bc7_mode6.encode_block([(0, 0, 0, 0)] * 16) * (width * height // 16)
                        expected = mobile_graphics.label_texture(bc7, name, catalog, codec="bc7")
                        assert expected is not None and expected != bc7 and len(expected) == len(bc7)
                        assert hok_codecs.pc_catalog_render_label(bc7, name, catalog, "bc7") == expected
            passed.append("native PC label textures")
            pixels = [(200, 100, 50, 255)] * 16
            decoded = mobile_graphics.decode_pc(bc7_mode6.encode_block(pixels), 4, 4, "bc7")
            assert max(abs(a - b) for a, b in zip(decoded, bytes(c for p in pixels for c in p))) <= 8
            passed.append("bc7 round trip")
            assert bc7_mode6.backend_name() == "native", "the native BC7 encoder did not load"
            assert hok_codecs.encode_bc7(MODE7_FIXTURE[0]) == (MODE7_FIXTURE[1], len(bc7_mode6.ENCODERS))
            pixels = [tuple(MODE7_FIXTURE[0][i:i + 4]) for i in range(0, 64, 4)]
            calls = bc7_mode6.MODE7_CALLS["native"]
            assert bc7_mode6.encode_block(pixels) == MODE7_FIXTURE[1], "native BC7 search bytes differ"
            assert bc7_mode6.MODE7_CALLS["native"] == calls + 1, "encode_block did not reach native mode 7"
            assert bc7_mode6._mode7_python(pixels)[0] == MODE7_FIXTURE[1], "Python mode 7 bytes differ"
            passed.append("bc7 native search")
            import block_scan

            assert block_scan.stale_blocks.__module__ == "stale_blocks_rs._native", "the native block scan did not load"
            target, device, every = bytes((255,)) * 128, (bytes((255,)) * 16 + bytes(16)) * 4, bytes((1,)) * 32
            measured = [block for block in (0, 1) if block_scan.block_mismatch(target, device, every, block, 2, 8) > 6.0]
            assert measured == [1] and block_scan.stale_blocks(target, device, every, [0, 1], 8, 6.0) == measured
            passed.append("native block scan")
            ok = True
        except Exception:  # noqa: BLE001 - the report records the failure; CI reads ``ok``
            traceback.print_exc()
            ok = False
    (out / "smoketest.json").write_text(json.dumps({"ok": ok, "passed": passed}, indent=1), encoding="utf-8")


def dispatch(argv: list[str]) -> int | None:
    """Run headless CLI modes without importing Tk, PIL, or ADB; return None for GUI mode."""
    if len(argv) in (3, 4) and argv[0] == "--selftest":
        selftest(Path(argv[1]), Path(argv[2]), *argv[3:])
        return 0
    if len(argv) == 2 and argv[0] == "--smoketest":
        smoketest(Path(argv[1]))
        return 0
    if len(argv) in (6, 7, 8) and argv[0] == "--pc-job":
        import pc_edition

        return int(pc_edition.job(*argv[1:]))
    if len(argv) in (3, 5) and argv[0] == "--pc-selftest":
        import pc_edition

        cycle = frozenset()
        if len(argv) == 5:
            import extra_text

            if argv[3] != "--cycle-asset":
                sys.exit(f"unknown option {argv[3]!r}; expected --cycle-asset <hash>")
            cycle = frozenset(extra_text.resolve_candidates(argv[4]))
        pc_edition.selftest(Path(argv[1]), Path(argv[2]), cycle)
        return 0
    return None
