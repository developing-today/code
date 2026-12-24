"""Multi-member gzip / ISIZE tests (#25882)."""
import gzip
import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "gzip_multimember_check.py"
spec = importlib.util.spec_from_file_location(
    "gzip_multimember_check", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class GzipMultimemberCheckTest(unittest.TestCase):
    def test_single_member(self):
        data = gzip.compress(b"hello")
        self.assertEqual(mod.decode_multimember(data), b"hello")
        members = mod.parse_members(data)
        self.assertEqual(len(members), 1)
        self.assertEqual(members[0]["isize"], 5)

    def test_multi_member_concatenation(self):
        data = (gzip.compress(b"first-") + gzip.compress(b"second-")
                + gzip.compress(b"third"))
        self.assertEqual(mod.decode_multimember(data),
                         b"first-second-third")
        self.assertEqual(len(mod.parse_members(data)), 3)

    def test_empty_member_in_middle(self):
        data = gzip.compress(b"a") + gzip.compress(b"") \
            + gzip.compress(b"b")
        self.assertEqual(mod.decode_multimember(data), b"ab")

    def test_trailing_garbage_rejected(self):
        data = gzip.compress(b"hello") + b"garbage"
        with self.assertRaises(ValueError):
            mod.parse_members(data)

    def test_truncated_member_rejected(self):
        data = gzip.compress(b"hello world")[:-6]
        with self.assertRaises(ValueError):
            mod.parse_members(data)

    def test_corrupt_crc_rejected(self):
        data = bytearray(gzip.compress(b"hello"))
        data[-8] ^= 0xFF
        with self.assertRaises(ValueError):
            mod.parse_members(bytes(data))

    def test_isize_mismatch_rejected(self):
        data = bytearray(gzip.compress(b"hello"))
        data[-1] ^= 0xFF
        with self.assertRaises(ValueError):
            mod.parse_members(bytes(data))

    def test_empty_input_rejected(self):
        with self.assertRaises(ValueError):
            mod.parse_members(b"")

    def test_allocation_never_trusts_isize(self):
        self.assertEqual(mod.initial_buffer_size(0xFFFFFFFF),
                         mod.MAX_CHUNK)
        self.assertEqual(mod.initial_buffer_size(10), 10)
        self.assertEqual(mod.initial_buffer_size(0), 1)
        with self.assertRaises(ValueError):
            mod.initial_buffer_size(-1)


if __name__ == "__main__":
    unittest.main()
