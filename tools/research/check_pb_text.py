"""Check `pb_text` parameterized wire-string walker, Config bin translation, and resource-token expansion.

    .venv\\Scripts\\python.exe tools\\research\\check_pb_text.py
"""
from __future__ import annotations

import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))

import config_bin  # noqa: E402
import extra_text  # noqa: E402
import pb_text  # noqa: E402
import resource_tokens  # noqa: E402


def _varint(value: int) -> bytes:
    out = bytearray()
    while True:
        byte = value & 0x7F
        value >>= 7
        if value:
            out.append(byte | 0x80)
        else:
            out.append(byte)
            return bytes(out)


def _field_varint(field: int, value: int) -> bytes:
    return _varint((field << 3) | 0) + _varint(value)


def _field_fixed64(field: int, raw: bytes) -> bytes:
    assert len(raw) == 8
    return _varint((field << 3) | 1) + raw


def _field_fixed32(field: int, raw: bytes) -> bytes:
    assert len(raw) == 4
    return _varint((field << 3) | 5) + raw


def _field_bytes(field: int, payload: bytes) -> bytes:
    return _varint((field << 3) | 2) + _varint(len(payload)) + payload


def _field_str(field: int, text: str) -> bytes:
    return _field_bytes(field, text.encode("utf-8"))


def _nested_msg(inner: bytes) -> bytes:
    return _field_bytes(2, _field_bytes(9, b"\xff\xfe") + inner)


class WalkStringsTests(unittest.TestCase):
    def test_parameterized_predicate_and_transform(self) -> None:
        msg = (
            _field_varint(1, 42)
            + _field_str(2, "keep_me")
            + _field_str(3, "TAG:alpha")
            + _field_fixed64(4, b"\x01\x02\x03\x04\x05\x06\x07\x08")
            + _field_fixed32(5, b"\x0a\x0b\x0c\x0d")
        )
        out, changed = pb_text.walk_strings(
            msg,
            lambda s: s.startswith("TAG:"),
            lambda s: s.replace("TAG:", "EXPANDED:"),
        )
        self.assertEqual(changed, 1)
        expected = (
            _field_varint(1, 42)
            + _field_str(2, "keep_me")
            + _field_str(3, "EXPANDED:alpha")
            + _field_fixed64(4, b"\x01\x02\x03\x04\x05\x06\x07\x08")
            + _field_fixed32(5, b"\x0a\x0b\x0c\x0d")
        )
        self.assertEqual(out, expected)

    def test_unchanged_passthrough_when_no_match_or_none(self) -> None:
        msg = _field_varint(1, 7) + _field_str(2, "plain ascii")
        out_no_match, changed_no_match = pb_text.walk_strings(
            msg,
            lambda s: "TARGET" in s,
            lambda s: "REPLACED",
        )
        self.assertEqual((out_no_match, changed_no_match), (msg, 0))

        out_none, changed_none = pb_text.walk_strings(
            msg,
            lambda s: True,
            lambda s: None,
        )
        self.assertEqual((out_none, changed_none), (msg, 0))

        out_same, changed_same = pb_text.walk_strings(
            msg,
            lambda s: True,
            lambda s: s,
        )
        self.assertEqual((out_same, changed_same), (msg, 0))

    def test_nested_messages_and_depth_cap(self) -> None:
        # Depth 0 -> 1 -> ... -> 15 still walks (15 levels of nesting).
        # Include non-UTF-8 bytes in each wrapper so _as_text(submessage) is None and it recurses.
        leaf = _field_bytes(9, b"\xff\xfe") + _field_str(1, "HIT:one")
        msg15 = leaf
        for _ in range(15):
            msg15 = _nested_msg(msg15)
        out15, changed15 = pb_text.walk_strings(msg15, lambda s: s.startswith("HIT:"), lambda s: "DONE")
        self.assertEqual(changed15, 1)
        self.assertIn(b"DONE", out15)

        # Depth 20 exceeds the depth-16 cap and is left untouched.
        msg20 = leaf
        for _ in range(20):
            msg20 = _nested_msg(msg20)
        out20, changed20 = pb_text.walk_strings(msg20, lambda s: s.startswith("HIT:"), lambda s: "DONE")
        self.assertEqual((out20, changed20), (msg20, 0))

    def test_opaque_non_message_bytes_preserved(self) -> None:
        opaque = b"\xff\x00\xfe\x80\x81"
        msg = _field_bytes(1, opaque) + _field_str(2, "HIT:ok")
        out, changed = pb_text.walk_strings(msg, lambda s: s.startswith("HIT:"), lambda s: "REPLACED")
        self.assertEqual(changed, 1)
        self.assertEqual(out, _field_bytes(1, opaque) + _field_str(2, "REPLACED"))

    def test_invalid_wire_bytes_raise_not_message(self) -> None:
        bad_inputs = [
            _field_varint(0, 1),                      # field 0
            _varint((1 << 3) | 3),                    # wire type 3 (deprecated group)
            b"\x08\x80",                              # truncated varint
            _varint((1 << 3) | 2) + _varint(99) + b"abc",  # overrunning length
        ]
        for bad in bad_inputs:
            with self.subTest(bad=bad):
                with self.assertRaises(pb_text.NotMessage):
                    pb_text.walk_strings(bad, lambda _s: True, lambda _s: "x")


class PbTextTranslationTests(unittest.TestCase):
    def test_rewrite_and_collect_cjk(self) -> None:
        nested = _field_bytes(9, b"\xff\xfe") + _field_str(1, "获得能量")
        msg = _field_str(1, "Already English") + _field_bytes(2, nested) + _field_str(3, "未知词条")
        collected = pb_text.collect(msg)
        self.assertEqual(collected, ["获得能量", "未知词条"])

        table = {"获得能量": "Gain Energy"}
        out, changed = pb_text.rewrite(msg, table.get)
        self.assertEqual(changed, 1)
        expected_nested = _field_bytes(9, b"\xff\xfe") + _field_str(1, "Gain Energy")
        expected = _field_str(1, "Already English") + _field_bytes(2, expected_nested) + _field_str(3, "未知词条")
        self.assertEqual(out, expected)


class ResourceTokensTests(unittest.TestCase):
    def test_not_message_is_shared_with_pb_text(self) -> None:
        self.assertIs(resource_tokens.NotMessage, pb_text.NotMessage)

    def test_expand_tokens_in_flat_and_nested_messages(self) -> None:
        nested = _field_bytes(9, b"\xff\xfe") + _field_str(1, "Gain 1{Energy}and {LordExp}+{3|2}")
        msg = (
            _field_varint(1, 99)
            + _field_str(2, "{HeroName} keeps {0|1}")
            + _field_bytes(3, nested)
            + _field_str(4, "Restore {LordHp}")
        )
        out, changed = resource_tokens.expand_tokens_in_message(msg)
        self.assertEqual(changed, 2)
        expected_nested = _field_bytes(9, b"\xff\xfe") + _field_str(1, "Gain 1 Energy and Chessplayer EXP +{3|2}")
        expected = (
            _field_varint(1, 99)
            + _field_str(2, "{HeroName} keeps {0|1}")
            + _field_bytes(3, expected_nested)
            + _field_str(4, "Restore Chessplayer HP")
        )
        self.assertEqual(out, expected)

        # Idempotent re-walk
        out2, changed2 = resource_tokens.expand_tokens_in_message(out)
        self.assertEqual((out2, changed2), (out, 0))

    def test_unchanged_passthrough_without_tokens(self) -> None:
        # Even invalid wire bytes without any token bytes pass through untouched without walking.
        raw = b"\x00\xffnot a protobuf"
        out, changed = resource_tokens.expand_tokens_in_message(raw)
        self.assertEqual((out, changed), (raw, 0))

    def test_invalid_wire_bytes_with_token(self) -> None:
        bad = _field_varint(0, 1) + b"{Energy}"
        with self.assertRaises(pb_text.NotMessage):
            resource_tokens.expand_tokens_in_message(bad)

        logs: list[str] = []
        self.assertEqual(resource_tokens.expand_tokens(bad, log=logs.append), bad)
        self.assertEqual(len(logs), 1)
        self.assertIn("token expand skipped", logs[0])


class ConfigBinResealingTests(unittest.TestCase):
    def test_rewrite_config_translates_expands_tokens_and_reseals(self) -> None:
        row = _field_varint(1, 1001) + _field_str(2, "获得{Energy}")
        index = _field_bytes(1, (1001).to_bytes(4, "little"))
        unsealed = config_bin.encode(config_bin.reseal([
            (config_bin.DIGEST_FIELD, 2, b""),
            (config_bin.ROW_FIELD, 2, row),
            (config_bin.INDEX_FIELD, 2, index),
            (config_bin.CHECKSUM_FIELD, 0, 0),
        ]))
        self.assertTrue(config_bin.is_sealed(unsealed))

        class FakeCatalog:
            unique = {"获得{Energy}": "Gain{Energy}"}

        logs: list[str] = []
        rewritten = extra_text.rewrite_config(0x123456789ABCDEF0, unsealed, FakeCatalog(), log=logs.append)
        self.assertIsNotNone(rewritten)
        assert rewritten is not None
        self.assertTrue(config_bin.is_sealed(rewritten))
        self.assertIn(b"Gain Energy", rewritten)
        self.assertNotIn(b"{Energy}", rewritten)


if __name__ == "__main__":
    unittest.main()
