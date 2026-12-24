"""Masstree slice index tests (#27014)."""
import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "masstree_slice_index.py"
spec = importlib.util.spec_from_file_location("masstree_slice_index", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class SliceIndexTest(unittest.TestCase):
    def test_slices_8_byte(self):
        self.assertEqual(mod.slices(b"0123456789abcdefX"),
                         [b"01234567", b"89abcdef", b"X"])
        self.assertEqual(mod.slices(b""), [b""])

    def test_put_get_shared_prefix(self):
        idx = mod.SliceIndex()
        for i in range(100):
            idx.put(b"shared-prefix/" + f"{i:04d}".encode(), i)
        self.assertEqual(idx.size, 100)
        self.assertEqual(idx.get(b"shared-prefix/0042"), 42)
        self.assertIsNone(idx.get(b"shared-prefix/9999"))
        self.assertIn(b"shared-prefix/0001", idx)

    def test_overwrite_no_size_growth(self):
        idx = mod.SliceIndex()
        idx.put(b"key", 1)
        idx.put(b"key", 2)
        self.assertEqual((idx.size, idx.get(b"key")), (1, 2))

    def test_prefix_key_is_distinct(self):
        idx = mod.SliceIndex()
        idx.put(b"abcdefgh", "short")
        idx.put(b"abcdefghi", "long")
        self.assertEqual(idx.get(b"abcdefgh"), "short")
        self.assertEqual(idx.get(b"abcdefghi"), "long")

    def test_benchmark_go(self):
        r = mod.benchmark(n=500)
        self.assertEqual(r["hits"], 500)
        self.assertEqual(r["recommendation"], "go")


if __name__ == "__main__":
    unittest.main()
