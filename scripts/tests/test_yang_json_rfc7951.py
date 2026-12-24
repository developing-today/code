import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import yang_json_rfc7951 as y


class YangJsonTest(unittest.TestCase):
    def test_int64_string_round_trip(self):
        self.assertEqual(y.decode_int64(y.encode_int64(-(2**63))), -(2**63))
        self.assertEqual(y.encode_int64(2**63 - 1), "9223372036854775807")

    def test_int64_number_rejected(self):
        with self.assertRaises(ValueError):
            y.decode_int64(42)

    def test_uint64_bounds(self):
        self.assertEqual(y.decode_uint64("18446744073709551615"), 2**64 - 1)
        with self.assertRaises(ValueError):
            y.encode_uint64(2**64)
        with self.assertRaises(ValueError):
            y.decode_uint64("-1")

    def test_decimal64_canonical(self):
        self.assertEqual(y.encode_decimal64("-12.5", 2), "-12.50")
        self.assertEqual(y.encode_decimal64("-0.0", 2), "0.00")
        with self.assertRaises(ValueError):
            y.encode_decimal64("1.234", 2)

    def test_empty_leaf(self):
        self.assertEqual(y.encode_empty(), [None])
        self.assertTrue(y.decode_empty([None]))
        with self.assertRaises(ValueError):
            y.decode_empty(None)
        with self.assertRaises(ValueError):
            y.decode_empty([])

    def test_binary_standard_base64(self):
        self.assertEqual(y.encode_binary(b"\xfb\xff"), "+/8=")
        self.assertEqual(y.decode_binary("+/8="), b"\xfb\xff")
        with self.assertRaises(ValueError):
            y.decode_binary("-_8=")  # base64url is not RFC 7951 binary

    def test_identityref_prefix(self):
        self.assertEqual(
            y.encode_identityref("other", "my-id", "leaf"), "other:my-id")
        self.assertEqual(y.encode_identityref("leaf", "my-id", "leaf"), "my-id")
        self.assertEqual(y.decode_identityref("other:my-id", "leaf"),
                         ("other", "my-id"))
        self.assertEqual(y.decode_identityref("my-id", "leaf"),
                         ("leaf", "my-id"))

    def test_vectors(self):
        self.assertTrue(y.check_vectors())


if __name__ == "__main__":
    unittest.main()
