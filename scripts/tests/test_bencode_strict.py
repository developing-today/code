"""Strict canonical Bencode tests (#25661)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "bencode_strict.py"
spec = importlib.util.spec_from_file_location("bencode_strict", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class BencodeStrictTest(unittest.TestCase):
    def test_canonical_round_trip(self):
        value = {b"cow": b"moo", b"spam": [b"eggs", 42, -3]}
        self.assertEqual(mod.decode(mod.encode(value)), value)

    def test_negative_zero_rejected(self):
        with self.assertRaises(mod.BencodeError):
            mod.decode(b"i-0e")

    def test_leading_zero_int_rejected(self):
        with self.assertRaises(mod.BencodeError):
            mod.decode(b"i03e")

    def test_leading_zero_length_rejected(self):
        with self.assertRaises(mod.BencodeError):
            mod.decode(b"03:abc")

    def test_unsorted_dict_keys_rejected(self):
        with self.assertRaises(mod.BencodeError):
            mod.decode(b"d1:bi1e1:ai2ee")

    def test_duplicate_dict_keys_rejected(self):
        with self.assertRaises(mod.BencodeError):
            mod.decode(b"d1:ai1e1:ai2ee")

    def test_trailing_bytes_rejected(self):
        with self.assertRaises(mod.BencodeError):
            mod.decode(b"i1eXYZ")

    def test_deep_nesting_rejected(self):
        deep = b"l" * (mod.MAX_DEPTH + 2) + b"e" * (mod.MAX_DEPTH + 2)
        with self.assertRaises(mod.BencodeError):
            mod.decode(deep)

    def test_encode_sorts_keys_by_raw_bytes(self):
        self.assertEqual(mod.encode({b"b": 1, b"a": 2}), b"d1:ai2e1:bi1ee")


if __name__ == "__main__":
    unittest.main()
