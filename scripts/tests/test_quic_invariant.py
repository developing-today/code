import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from quic_invariant import (InvariantError, build_long_header, demux_key,
                            header_form, parse_long_header,
                            parse_short_header, supported_versions)


class QuicInvariantTests(unittest.TestCase):
    def test_header_form(self):
        self.assertEqual(header_form(b"\xc0"), "long")
        self.assertEqual(header_form(b"\x40"), "short")
        with self.assertRaises(InvariantError):
            header_form(b"")

    def test_future_versions_parse_identically(self):
        for version in (1, 0x6B3343CF, 0xDEADBEEF, 0x12345678):
            packet = build_long_header(version, b"dcid", b"scid", b"rest")
            h = parse_long_header(packet)
            self.assertEqual((h.version, h.dcid, h.scid, h.rest),
                             (version, b"dcid", b"scid", b"rest"))

    def test_cid_length_bounds(self):
        for n in (0, 1, 20, 255):
            packet = build_long_header(1, bytes(n), bytes(n))
            self.assertEqual(len(parse_long_header(packet).dcid), n)
        with self.assertRaises(InvariantError):
            build_long_header(1, bytes(256), b"")

    def test_version_negotiation(self):
        packet = build_long_header(0, b"a", b"b",
                                   struct.pack(">III", 1, 2, 3))
        self.assertTrue(parse_long_header(packet).is_version_negotiation)
        self.assertEqual(supported_versions(packet), [1, 2, 3])
        with self.assertRaises(InvariantError):
            supported_versions(build_long_header(1, b"a", b"b"))
        with self.assertRaises(InvariantError):
            supported_versions(build_long_header(0, b"a", b"b", b"\x00\x01"))

    def test_truncation_rejected(self):
        packet = build_long_header(1, b"dcid", b"scid")
        for cut in range(len(packet)):
            with self.assertRaises(InvariantError):
                parse_long_header(packet[:cut])

    def test_short_header(self):
        h = parse_short_header(b"\x40\xaa\xbbpayload", 2)
        self.assertEqual((h.dcid, h.rest), (b"\xaa\xbb", b"payload"))
        with self.assertRaises(InvariantError):
            parse_short_header(b"\x40\xaa", 4)
        with self.assertRaises(InvariantError):
            parse_short_header(b"\xc0\xaa\xbb", 2)

    def test_demux_key(self):
        self.assertEqual(demux_key(build_long_header(9, b"key", b"")), b"key")
        self.assertEqual(demux_key(b"\x40key!", 3), b"key")
        with self.assertRaises(InvariantError):
            demux_key(b"\x40key!")

    def test_wrong_form_rejected(self):
        with self.assertRaises(InvariantError):
            parse_long_header(b"\x40\x00\x00\x00\x01\x00\x00")


if __name__ == "__main__":
    unittest.main()
