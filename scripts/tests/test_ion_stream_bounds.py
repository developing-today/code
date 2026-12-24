"""Tests for ion_stream_bounds (lane FW)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "ion_stream_bounds.py"
spec = importlib.util.spec_from_file_location("ion_stream_bounds", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class IonStreamBoundsTest(unittest.TestCase):
    def test_varuint(self):
        self.assertEqual(mod.decode_varuint(bytes((0x81,))), (1, 1))
        self.assertEqual(mod.decode_varuint(bytes((0x01, 0x80))), (128, 2))

    def test_varuint_truncated(self):
        with self.assertRaises(mod.IonError):
            mod.decode_varuint(bytes((0x01,)))

    def test_ivm_required(self):
        with self.assertRaises(mod.IonError):
            mod.check_stream_start(b"\xe0\x01\x00\x00")
        mod.check_stream_start(mod.IVM + b"\x10")

    def test_concatenation_each_chunk_resets(self):
        self.assertEqual(mod.validate_concatenation([mod.IVM, mod.IVM + b"\x10"]), 2)
        with self.assertRaises(mod.IonError):
            mod.validate_concatenation([mod.IVM, b"\x10"])

    def test_symbol_id_bounds(self):
        mod.check_symbol_id(10, 10)
        with self.assertRaises(mod.IonError):
            mod.check_symbol_id(11, 10)
        with self.assertRaises(mod.IonError):
            mod.check_symbol_id(-1, 10)

    def test_dollar_prefixed_application_symbol_rejected(self):
        with self.assertRaises(mod.IonError):
            mod.validate_local_symbols(["$mine"])
        mod.validate_local_symbols(["name", "age"])

    def test_shared_imports_bounds(self):
        self.assertEqual(
            mod.validate_shared_imports([{"name": "t", "version": 1, "max_id": 5}]), 5
        )
        with self.assertRaises(mod.IonError):
            mod.validate_shared_imports([{"name": "t", "version": 0, "max_id": 5}])
        with self.assertRaises(mod.IonError):
            mod.validate_shared_imports([{"name": "t", "version": 1, "max_id": -1}])

    def test_local_max_id_counts_imports(self):
        self.assertEqual(mod.local_max_id(["a", "b"], [{"max_id": 5}]), 16)


if __name__ == "__main__":
    unittest.main()
