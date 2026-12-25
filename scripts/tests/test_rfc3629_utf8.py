"""RFC 3629 UTF-8 tests (#27318). Oracle: RFC 3629 section 4 table."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc3629_utf8.py"
spec = importlib.util.spec_from_file_location("rfc3629_utf8", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class Rfc3629Test(unittest.TestCase):
    def test_valid_boundaries(self):
        cases = {
            b"\x00": [0x00],
            b"\x7f": [0x7F],
            b"\xc2\x80": [0x80],  # smallest 2-byte
            b"\xdf\xbf": [0x7FF],  # largest 2-byte
            b"\xe0\xa0\x80": [0x800],  # smallest 3-byte
            b"\xed\x9f\xbf": [0xD7FF],  # just below surrogates
            b"\xee\x80\x80": [0xE000],  # just above surrogates
            b"\xef\xbf\xbf": [0xFFFF],
            b"\xf0\x90\x80\x80": [0x10000],  # smallest 4-byte
            b"\xf4\x8f\xbf\xbf": [0x10FFFF],  # largest valid
            "aé€\U0001f600".encode("utf-8"): [0x61, 0xE9, 0x20AC, 0x1F600],
        }
        for data, expected in cases.items():
            self.assertEqual(mod.validate_utf8(data), expected, data)

    def test_overlongs_rejected(self):
        for data in (
            b"\xc0\x80",  # overlong NUL
            b"\xc1\xbf",  # overlong U+007F
            b"\xe0\x80\x80",  # E0 with low second byte
            b"\xe0\x9f\xbf",
            b"\xf0\x80\x80\x80",
            b"\xf0\x8f\xbf\xbf",
        ):
            with self.assertRaises(mod.Utf8Error, msg=repr(data)) as ctx:
                mod.validate_utf8(data)
            self.assertEqual(ctx.exception.reason, "overlong", data)

    def test_surrogates_rejected(self):
        for data in (b"\xed\xa0\x80", b"\xed\xbf\xbf"):  # U+D800, U+DFFF
            with self.assertRaises(mod.Utf8Error, msg=repr(data)) as ctx:
                mod.validate_utf8(data)
            self.assertEqual(ctx.exception.reason, "surrogate", data)

    def test_out_of_range_rejected(self):
        for data in (b"\xf4\x90\x80\x80", b"\xf5\x80\x80\x80", b"\xfe", b"\xff"):
            with self.assertRaises(mod.Utf8Error, msg=repr(data)) as ctx:
                mod.validate_utf8(data)
            self.assertEqual(ctx.exception.reason, "out-of-range", data)

    def test_truncated_and_stray_continuation(self):
        for data, reason in (
            (b"\xc2", "truncated"),
            (b"\xe2\x82", "truncated"),
            (b"\xf0\x9f\x98", "truncated"),
            (b"\x80", "invalid-continuation"),
            (b"a\xbfb", "invalid-continuation"),
            (b"\xc2A", "invalid-continuation"),
            (b"\xe2(\xa1", "invalid-continuation"),
        ):
            with self.assertRaises(mod.Utf8Error, msg=repr(data)) as ctx:
                mod.validate_utf8(data)
            self.assertEqual(ctx.exception.reason, reason, data)

    def test_error_offset_points_at_sequence(self):
        with self.assertRaises(mod.Utf8Error) as ctx:
            mod.validate_utf8(b"ok\xed\xa0\x80")
        self.assertEqual(ctx.exception.offset, 2)

    def test_encode_round_trip_and_refusals(self):
        for cp in (
            0x00,
            0x7F,
            0x80,
            0x7FF,
            0x800,
            0xD7FF,
            0xE000,
            0xFFFF,
            0x10000,
            0x10FFFF,
        ):
            self.assertEqual(mod.validate_utf8(mod.encode_codepoint(cp)), [cp])
        for cp in (-1, 0xD800, 0xDFFF, 0x110000):
            with self.assertRaises(mod.Utf8Error, msg=hex(cp)):
                mod.encode_codepoint(cp)


if __name__ == "__main__":
    unittest.main()
