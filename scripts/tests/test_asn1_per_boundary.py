import sys, pathlib, unittest
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from asn1_per_boundary import *

class T(unittest.TestCase):
    def test_short_and_two_octet(self):
        self.assertEqual(encode_length(0).hex(), "00")
        self.assertEqual(encode_length(127).hex(), "7f")
        self.assertEqual(encode_length(128).hex(), "8080")
        self.assertEqual(encode_length(16383).hex(), "bfff")

    def test_16k_boundary(self):
        self.assertEqual(encode_length(16384).hex(), "c100")
        self.assertEqual(encode_length(16385).hex(), "c101")
        self.assertEqual(decode_length(bytes.fromhex("c100")), (16384, 2))

    def test_64k_boundary(self):
        self.assertEqual(encode_length(65535).hex(), "c3bfff")
        self.assertEqual(encode_length(65536).hex(), "c400")
        self.assertEqual(decode_length(bytes.fromhex("c400")), (65536, 2))

    def test_roundtrip_boundaries(self):
        for n, hexed in boundary_vectors().items():
            data = bytes.fromhex(hexed)
            self.assertEqual(decode_length(data), (n, len(data)))

    def test_fragment_plan(self):
        self.assertEqual(fragment_plan(100), [100])
        self.assertEqual(fragment_plan(16384), [16384, 0])
        self.assertEqual(fragment_plan(65535),
                         [16384, 16384, 16384, 16383])
        self.assertEqual(sum(fragment_plan(200000)), 200000)

    def test_reserved_and_truncated_refused(self):
        for bad in (b"\xc0\x00", b"\xc5\x00", b"\xff", b"\x80", b""):
            with self.assertRaises(ValueError):
                decode_length(bad)

    def test_negative_refused(self):
        with self.assertRaises(ValueError):
            encode_length(-1)

    def test_schema_range_guard(self):
        old = {"Count": {"range": (0, 255)}}
        tightened = {"Count": {"range": (0, 15)}}
        self.assertTrue(audit_schema_change(old, tightened))
        versioned = {"Count": {"range": (0, 15), "versioned": True}}
        self.assertEqual(audit_schema_change(old, versioned), [])
        self.assertTrue(audit_schema_change(old, {}))

if __name__ == "__main__":
    unittest.main()
