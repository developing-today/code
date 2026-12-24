"""Kangaroo flash-cache model tests (#27146)."""
import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "kangaroo_flash_cache.py"
spec = importlib.util.spec_from_file_location("kangaroo_flash_cache", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)

GOOD = mod.Layout(flash_bytes=1_000_000, klog_bytes=50_000,
                  klog_partitioned_index=True, kset_bloom_filters=True,
                  collision_threshold=8, write_amp_budget=2.0)


class KangarooTest(unittest.TestCase):
    def test_good_layout_passes(self):
        self.assertEqual(mod.check_layout(GOOD), [])

    def test_oversized_klog_flagged(self):
        bad = mod.Layout(1_000_000, 500_000, True, True, 8, 2.0)
        self.assertTrue(any("KLog is" in v for v in mod.check_layout(bad)))

    def test_missing_partition_and_bloom_flagged(self):
        bad = mod.Layout(1_000_000, 50_000, False, False, 8, 2.0)
        text = " ".join(mod.check_layout(bad))
        self.assertIn("partitioned", text)
        self.assertIn("Bloom", text)

    def test_threshold_below_two_flagged(self):
        bad = mod.Layout(1_000_000, 50_000, True, True, 1, 2.0)
        self.assertTrue(any("collision_threshold" in v
                            for v in mod.check_layout(bad)))

    def test_admission_tiny_vs_large_vs_full(self):
        self.assertEqual(mod.admit(100, 1024, 0.5), "klog")
        self.assertEqual(mod.admit(4096, 1024, 0.5), "bypass")
        self.assertEqual(mod.admit(100, 1024, 1.0), "bypass")

    def test_flush_only_at_threshold(self):
        self.assertFalse(mod.should_flush(7, 8))
        self.assertTrue(mod.should_flush(8, 8))
        self.assertTrue(mod.should_flush(20, 8))

    def test_write_amp_budget(self):
        self.assertEqual(mod.write_amplification(100, 100, 50), 1.5)
        self.assertEqual(
            mod.check_write_amp_budget(GOOD, 100, 100, 50), [])
        self.assertTrue(mod.check_write_amp_budget(GOOD, 100, 100, 150))


if __name__ == "__main__":
    unittest.main()
