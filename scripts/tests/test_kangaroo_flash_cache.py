import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from kangaroo_flash_cache import (
    admission_decision, bloom_false_positive_rate, capacity_split,
    validate_design, write_amplification,
)

# 70% one-hit wonders, 20% hit twice, 10% hit 5+ times in KLog.
HISTOGRAM = {1: 0.7, 2: 0.2, 5: 0.1}


class KangarooFlashCacheTest(unittest.TestCase):
    def test_capacity_split_defaults_to_five_percent_klog(self):
        split = capacity_split(1000)
        self.assertEqual({"klog_bytes": 50, "kset_bytes": 950}, split)
        with self.assertRaises(ValueError):
            capacity_split(1000, 1.5)

    def test_threshold_admission(self):
        self.assertEqual("drop", admission_decision(1, 2))
        self.assertEqual("promote", admission_decision(2, 2))
        self.assertEqual("promote", admission_decision(9, 2))
        with self.assertRaises(ValueError):
            admission_decision(1, 0)

    def test_write_amplification_falls_with_threshold(self):
        at_one = write_amplification(object_bytes=100, threshold=1,
                                     hit_histogram=HISTOGRAM)
        at_two = write_amplification(object_bytes=100, threshold=2,
                                     hit_histogram=HISTOGRAM)
        at_six = write_amplification(object_bytes=100, threshold=6,
                                     hit_histogram=HISTOGRAM)
        self.assertAlmostEqual(2.0, at_one["amplification"])
        self.assertAlmostEqual(1.3, at_two["amplification"])
        self.assertAlmostEqual(0.3, at_two["promoted_fraction"])
        self.assertAlmostEqual(1.0, at_six["amplification"])
        self.assertAlmostEqual(130, at_two["bytes_written_per_object"])

    def test_histogram_must_sum_to_one(self):
        with self.assertRaises(ValueError):
            write_amplification(object_bytes=100, threshold=2,
                                hit_histogram={1: 0.5})

    def test_bloom_sizing(self):
        self.assertLess(bloom_false_positive_rate(16),
                        bloom_false_positive_rate(8))
        self.assertLess(bloom_false_positive_rate(16), 0.001)
        self.assertGreater(bloom_false_positive_rate(4), 0.01)

    def test_validate_design_budget_and_warnings(self):
        base = {"flash_bytes": 10**12, "object_bytes": 100,
                "hit_histogram": HISTOGRAM, "write_budget": 1.5,
                "bloom_bits_per_entry": 16}
        errors, warnings = validate_design({**base, "threshold": 2})
        self.assertEqual([], errors)
        self.assertEqual([], warnings)
        errors, warnings = validate_design({**base, "threshold": 1})
        self.assertTrue(any("budget" in e for e in errors))
        self.assertTrue(any("threshold 1" in w for w in warnings))
        _, warnings = validate_design(
            {**base, "threshold": 2, "klog_fraction": 0.5,
             "bloom_bits_per_entry": 4})
        self.assertEqual(2, len(warnings))


if __name__ == "__main__":
    unittest.main()
