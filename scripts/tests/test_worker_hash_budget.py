import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from worker_hash_budget import *


class T(unittest.TestCase):
    def test_pure_js_blows_cap(self):
        a = assess_stream(1024 * MIB, 9.86)
        self.assertFalse(a.ok)
        self.assertGreater(a.cpu_seconds, 100)

    def test_direct_r2_zero_cpu(self):
        a = assess_stream(10 * 1024 * MIB, 9.86, direct_to_r2=True)
        self.assertTrue(a.ok)
        self.assertEqual(a.cpu_seconds, 0)

    def test_fast_enough(self):
        self.assertTrue(assess_stream(100 * MIB, 50).ok)

    def test_range_leaf_bound(self):
        self.assertEqual(range_verify_bytes(40, 64 * 1024), 64 * 1024)
        self.assertEqual(range_verify_bytes(100 * 1024, 64 * 1024), 128 * 1024)

    def test_leaf_bounds_refused(self):
        with self.assertRaises(ValueError):
            range_verify_bytes(40, 4 * 1024**2)

    def test_latency(self):
        self.assertLess(range_latency_ms(40, 64 * 1024, 100), 10)

    def test_choose_leaf(self):
        self.assertEqual(choose_leaf(1024 * MIB), 8 * 1024)
        with self.assertRaises(ValueError):
            choose_leaf(10**15)


if __name__ == "__main__":
    unittest.main()
