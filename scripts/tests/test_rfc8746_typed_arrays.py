"""RFC 8746 CBOR typed-array vectors (#26582)."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc8746_typed_arrays.py"
spec = importlib.util.spec_from_file_location("rfc8746_typed_arrays", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class TypedArrayVectorTest(unittest.TestCase):
    # (kind, byte_order, values, expected hex) — hand-derived CBOR:
    # tag head, byte-string head, payload in the stated byte order.
    VECTORS = [
        ("uint8", "little", [1, 2, 255], "d840430102ff"),
        ("uint8clamped", "little", [300, -5, 12], "d84443ff000c"),
        ("sint8", "little", [-1, 127, -128], "d84843ff7f80"),
        ("uint16", "little", [1, 256], "d8454401000001"),
        ("uint16", "big", [1, 256], "d8414400010100"),
        ("uint32", "little", [0x01020304], "d8464404030201"),
        ("uint32", "big", [0x01020304], "d8424401020304"),
        ("uint64", "little", [1], "d847480100000000000000"),
        ("uint64", "big", [1], "d843480000000000000001"),
        ("sint16", "little", [-2], "d84d42feff"),
        ("sint16", "big", [-2], "d84942fffe"),
        ("sint32", "little", [-1], "d84e44ffffffff"),
        ("sint64", "big", [-1], "d84b48ffffffffffffffff"),
        ("float16", "little", [1.0], "d85442003c"),
        ("float16", "big", [1.0], "d850423c00"),
        ("float32", "little", [1.0], "d855440000803f"),
        ("float32", "big", [1.0], "d851443f800000"),
        ("float64", "little", [1.0], "d85648000000000000f03f"),
        ("float64", "big", [1.0], "d852483ff0000000000000"),
        ("uint8", "little", [], "d84040"),
    ]

    def test_vectors_encode_and_decode(self):
        for kind, order, values, hex_expected in self.VECTORS:
            with self.subTest(kind=kind, order=order, values=values):
                encoded = mod.encode(values, kind, order)
                self.assertEqual(encoded.hex(), hex_expected)
                tag, decoded = mod.decode(bytes.fromhex(hex_expected))
                self.assertEqual(tag, mod.select_tag(kind, order))
                expected = (
                    [max(0, min(255, v)) for v in values]
                    if kind == "uint8clamped"
                    else values
                )
                self.assertEqual(decoded, expected)

    def test_deterministic_endianness_default_is_little(self):
        self.assertEqual(mod.select_tag("uint16"), 69)
        self.assertEqual(mod.select_tag("sint64"), 79)
        self.assertEqual(mod.select_tag("float32"), 85)
        self.assertEqual(mod.select_tag("uint16", "big"), 65)
        self.assertEqual(mod.select_tag("uint8", "big"), 64)
        with self.assertRaises(ValueError):
            mod.select_tag("uint16", "middle")

    def test_decode_rejects_malformed(self):
        with self.assertRaises(ValueError):
            mod.decode(bytes.fromhex("d845440100"))  # truncated payload
        with self.assertRaises(ValueError):
            mod.decode(bytes.fromhex("d84543010000"))  # 3 bytes, uint16 elems
        with self.assertRaises(ValueError):
            mod.decode(bytes.fromhex("d8404101ff"))  # trailing byte
        with self.assertRaises(mod.UnsupportedTypedArray):
            mod.decode(bytes.fromhex("d85340"))  # float128 BE, recognised
        with self.assertRaises(ValueError):
            mod.decode(bytes.fromhex("820102"))  # not a tag

    def test_multi_dimensional_row_major(self):
        encoded = mod.encode_multi([2, 3], [1, 2, 3, 4, 5, 6], "uint8")
        self.assertEqual(encoded.hex(), "d82882820203d84046010203040506")
        dims, tag, values = mod.decode_multi(encoded)
        self.assertEqual((dims, tag, values), ([2, 3], 64, [1, 2, 3, 4, 5, 6]))

    def test_multi_dimensional_column_major(self):
        # Logical [[1,2,3],[4,5,6]] stored column-major: 1,4,2,5,3,6.
        encoded = mod.encode_multi(
            [2, 3], [1, 2, 3, 4, 5, 6], "uint8", column_major=True
        )
        self.assertEqual(encoded.hex(), "d9041082820203d84046010402050306")
        dims, tag, values = mod.decode_multi(encoded)
        self.assertEqual((dims, tag, values), ([2, 3], 64, [1, 2, 3, 4, 5, 6]))

    def test_multi_dimensional_3d_round_trip(self):
        values = list(range(24))
        for column_major in (False, True):
            encoded = mod.encode_multi(
                [2, 3, 4], values, "uint16", column_major=column_major
            )
            dims, tag, decoded = mod.decode_multi(encoded)
            self.assertEqual(dims, [2, 3, 4])
            self.assertEqual(tag, 69)
            self.assertEqual(decoded, values)

    def test_multi_dimensional_validation(self):
        with self.assertRaises(ValueError):
            mod.encode_multi([2, 3], [1, 2, 3], "uint8")
        with self.assertRaises(ValueError):
            mod.decode_multi(bytes.fromhex("d82882820203d84043010203"))


if __name__ == "__main__":
    unittest.main()
