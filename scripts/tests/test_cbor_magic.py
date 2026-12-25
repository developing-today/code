import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cbor_magic import detect_magic, parse_header

SELF_DESCRIBED = bytes.fromhex("d9d9f7")


class CborMagicTests(unittest.TestCase):
    def test_magic_prefix_detected(self):
        self.assertTrue(detect_magic(SELF_DESCRIBED + b"\xa1\x61a\x01"))

    def test_magic_needs_six_bytes(self):
        self.assertFalse(detect_magic(SELF_DESCRIBED + b"\xa1\x61"))
        self.assertFalse(detect_magic(SELF_DESCRIBED))

    def test_non_cbor_blob_refused(self):
        self.assertFalse(detect_magic(b"\x89PNG\r\n\x1a\n"))

    def test_self_described_header(self):
        header = parse_header(SELF_DESCRIBED + b"\xa1\x61a\x01")
        self.assertEqual(header.tag, 55799)
        self.assertIsNone(header.content_format)
        self.assertEqual(header.header_len, 3)

    def test_truncated_header_rejected(self):
        for blob in [b"", b"\xd9", b"\xd9\xd9", SELF_DESCRIBED + b"\xa1"]:
            with self.assertRaises(ValueError, msg=blob.hex()):
                parse_header(blob)

    def test_sequence_content_format_extracted(self):
        # tag(55800) = d9 d9f8, content-format 60 (application/cbor)
        header = parse_header(bytes.fromhex("d9d9f8") + b"\x18\x3c" + b"\x01")
        self.assertEqual(header.tag, 55800)
        self.assertEqual(header.content_format, 60)
        self.assertEqual(header.header_len, 5)

    def test_sequence_content_format_wide_uint(self):
        # content-format 10000 = 0x2710, encoded 19 2710
        header = parse_header(bytes.fromhex("d9d9f8") + b"\x19\x27\x10\x01")
        self.assertEqual(header.content_format, 10000)

    def test_sequence_tag_55801(self):
        header = parse_header(bytes.fromhex("d9d9f9") + b"\x01\x02")
        self.assertEqual(header.tag, 55801)

    def test_other_tag_rejected(self):
        with self.assertRaises(ValueError):
            parse_header(b"\xc0\x01")  # tag(0) date/time


if __name__ == "__main__":
    unittest.main()
