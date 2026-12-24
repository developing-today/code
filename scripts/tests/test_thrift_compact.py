"""Thrift Compact Protocol wire-vector tests (#25652)."""
import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "thrift_compact.py"
spec = importlib.util.spec_from_file_location("thrift_compact", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class ThriftCompactTest(unittest.TestCase):
    def test_header_protocol_id_and_version(self):
        header = mod.message_header(mod.TYPE_CALL, 0, "ping")
        self.assertEqual(header[0], 0x82)
        self.assertEqual(header[1], 0x22)  # version 2 | CALL<<5

    def test_seq_id_raw_uvarint_not_zigzag(self):
        # seq 300 raw ULEB128 is ac 02; ZigZag would be d8 04.
        header = mod.message_header(mod.TYPE_REPLY, 300, "f")
        self.assertEqual(header[2:4], b"\xac\x02")

    def test_length_raw_uvarint_not_zigzag(self):
        self.assertEqual(mod.write_binary(b"x" * 300)[:2], b"\xac\x02")

    def test_i64_zigzag_vectors(self):
        self.assertEqual(mod.write_i64(0), b"\x00")
        self.assertEqual(mod.write_i64(-1), b"\x01")
        self.assertEqual(mod.write_i64(1), b"\x02")
        self.assertEqual(mod.write_i64(-2), b"\x03")
        self.assertEqual(mod.write_i64(63), b"\x7e")
        self.assertEqual(mod.write_i64(-64), b"\x7f")

    def test_i64_round_trip(self):
        for value in (0, -1, 1, -123456789, 2**62, -(2**62)):
            decoded, pos = mod.read_i64(mod.write_i64(value))
            self.assertEqual(decoded, value)
            self.assertEqual(pos, len(mod.write_i64(value)))

    def test_container_bool_bytes(self):
        self.assertEqual(mod.container_bool(True), b"\x01")
        self.assertEqual(mod.container_bool(False), b"\x02")
        self.assertEqual(mod.read_container_bool(b"\x02"), (False, 1))
        with self.assertRaises(ValueError):
            mod.read_container_bool(b"\x00")

    def test_struct_bool_in_header_nibble(self):
        self.assertEqual(mod.struct_bool_field(1, 0, True), b"\x11")
        self.assertEqual(mod.struct_bool_field(1, 0, False), b"\x12")
        # Large delta: bare type byte + i16 field id, no value byte.
        self.assertEqual(mod.struct_bool_field(100, 0, False),
                         b"\x02\x00\x64")

    def test_uvarint_truncation_rejected(self):
        with self.assertRaises(ValueError):
            mod.read_uvarint(b"\x80")


if __name__ == "__main__":
    unittest.main()
