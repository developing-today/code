import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from partition_key_cardinality import (  # noqa: E402
    analyze_keys, TokenBucket, check_bucket)


def codes(r):
    return {f["code"] for f in r["findings"]}


class TestCardinality(unittest.TestCase):
    def test_even_spread_quiet(self):
        keys = [f"user-{i % 500}" for i in range(5000)]
        r = analyze_keys(keys, partitions=16)
        self.assertEqual(r["cardinality"], 500)
        self.assertEqual(r["findings"], [])

    def test_hot_key_flagged(self):
        keys = ["celebrity"] * 500 + [f"user-{i}" for i in range(500)]
        r = analyze_keys(keys, partitions=16)
        self.assertIn("hot-partition-key", codes(r))
        self.assertEqual(r["hottest_key"], "celebrity")

    def test_low_cardinality_warns(self):
        keys = [f"k{i % 20}" for i in range(1000)]
        self.assertIn("low-cardinality",
                      codes(analyze_keys(keys, partitions=16)))

    def test_empty_samples_error(self):
        self.assertIn("no-samples", codes(analyze_keys([], partitions=4)))

    def test_bucket_burst_then_refill(self):
        b = TokenBucket(100, 5)
        self.assertEqual(sum(b.admit(0.0) for _ in range(600)), 500)
        self.assertFalse(b.admit(0.0))
        self.assertTrue(b.admit(1.0))  # 100 tokens refilled

    def test_bucket_capacity_caps(self):
        b = TokenBucket(10, 2)
        b.admit(0.0)
        admitted = sum(b.admit(1000.0) for _ in range(100))
        self.assertEqual(admitted, 20)

    def test_bucket_over_budget_flagged(self):
        f = check_bucket(refill_per_second=500, burst_seconds=5,
                         partition_budget_per_second=200)
        self.assertEqual(f[0]["code"], "bucket-exceeds-partition-budget")

    def test_bucket_invalid_params(self):
        with self.assertRaises(ValueError):
            TokenBucket(0, 5)


if __name__ == "__main__":
    unittest.main()
