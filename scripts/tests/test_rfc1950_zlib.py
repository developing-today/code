import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rfc1950_zlib import adler32, frame, make_header, parse_header, unframe


class Rfc1950ZlibTest(unittest.TestCase):
    def test_known_headers_valid(self):
        # RFC 1950 examples: 32K window at each FLEVEL.
        for cmf, flg, flevel in (
            (0x78, 0x01, 0),
            (0x78, 0x5E, 1),
            (0x78, 0x9C, 2),
            (0x78, 0xDA, 3),
        ):
            header = parse_header(cmf, flg)
            self.assertEqual(7, header["cinfo"])
            self.assertEqual(32768, header["window_size"])
            self.assertFalse(header["fdict"])
            self.assertEqual(flevel, header["flevel"])

    def test_bad_fcheck_rejected(self):
        with self.assertRaises(ValueError):
            parse_header(0x78, 0x9D)

    def test_cinfo_above_7_rejected(self):
        cmf = (8 << 4) | 8
        flg = (31 - ((cmf * 256) % 31)) % 31  # correct FCHECK, bad CINFO
        with self.assertRaises(ValueError):
            parse_header(cmf, flg)
        with self.assertRaises(ValueError):
            make_header(cinfo=8)

    def test_adler32_vectors(self):
        self.assertEqual(1, adler32(b""))
        self.assertEqual(0x11E60398, adler32(b"Wikipedia"))
        self.assertEqual(0x001F0001, adler32(b"\x00" * 31))

    def test_roundtrip_including_all_zero_stream(self):
        for data in (b"", b"hello zlib", b"\x00" * 4096, bytes(range(256))):
            self.assertEqual(data, unframe(frame(data)))

    def test_fdict_roundtrip_and_dictid_enforced(self):
        dictionary = b"preset dictionary bytes"
        stream = frame(b"dictionary bytes repeat", dictionary=dictionary)
        self.assertTrue(parse_header(stream[0], stream[1])["fdict"])
        self.assertEqual(int.from_bytes(stream[2:6], "big"), adler32(dictionary))
        self.assertEqual(
            b"dictionary bytes repeat", unframe(stream, dictionary=dictionary)
        )
        with self.assertRaises(ValueError):
            unframe(stream)  # no dictionary supplied
        with self.assertRaises(ValueError):
            unframe(stream, dictionary=b"wrong dictionary")

    def test_adler_mismatch_and_truncation_rejected(self):
        stream = bytearray(frame(b"integrity matters"))
        stream[-1] ^= 0xFF
        with self.assertRaises(ValueError):
            unframe(bytes(stream))
        with self.assertRaises(ValueError):
            unframe(frame(b"integrity matters")[:-6])
        with self.assertRaises(ValueError):
            unframe(frame(b"x") + b"trailing")


if __name__ == "__main__":
    unittest.main()
