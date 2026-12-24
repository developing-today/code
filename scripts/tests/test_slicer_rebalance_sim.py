import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from slicer_rebalance_sim import (Slice, compare,
                                  consistent_hash_assignment, plan_round,
                                  server_loads, split_hot_slices,
                                  tail_load_ratio)


class SlicerTests(unittest.TestCase):
    def test_split_hot_preserves_load(self):
        split, n = split_hot_slices([Slice("h", 90.0, "a")], 30.0)
        self.assertEqual(n, 1)
        self.assertEqual(len(split), 3)
        self.assertAlmostEqual(sum(s.load for s in split), 90.0)

    def test_exact_cap_not_split(self):
        split, n = split_hot_slices([Slice("h", 30.0, "a")], 30.0)
        self.assertEqual((n, len(split)), (0, 1))

    def test_split_rejects_bad_cap(self):
        with self.assertRaises(ValueError):
            split_hot_slices([], 0)

    def test_negative_load_rejected(self):
        with self.assertRaises(ValueError):
            Slice("x", -1.0, "a")

    def test_tail_ratio_balanced_is_one(self):
        slices = [Slice("a", 10.0, "s1"), Slice("b", 10.0, "s2")]
        self.assertEqual(tail_load_ratio(slices), 1.0)
        self.assertEqual(server_loads(slices), {"s1": 10.0, "s2": 10.0})

    def test_plan_round_respects_churn_budget(self):
        slices = [Slice(f"s{i}", 10.0, "hot") for i in range(10)]
        _, moved, total = plan_round(slices, ["hot", "cold"],
                                     churn_budget=0.09)
        self.assertLessEqual(moved, 0.09 * total + 1e-9)

    def test_plan_round_improves_balance_within_budget(self):
        slices = [Slice(f"s{i}", 5.0, "hot") for i in range(20)]
        new, moved, _ = plan_round(slices, ["hot", "cold"],
                                   churn_budget=0.5)
        self.assertGreater(moved, 0)
        loads = server_loads(new)
        self.assertGreater(loads.get("cold", 0), 0)
        self.assertLess(loads["hot"], 100.0)
        self.assertAlmostEqual(tail_load_ratio(new), 1.0)

    def test_compare_reports_both_and_budget(self):
        keys = {f"k{i}": float(1 + i % 7) for i in range(60)}
        result = compare(keys, ["a", "b", "c"])
        self.assertLessEqual(result["moved_fraction"], 0.09 + 1e-9)
        self.assertGreaterEqual(result["baseline_tail_ratio"], 1.0)
        baseline = consistent_hash_assignment(keys, ["a", "b", "c"])
        self.assertEqual(len(baseline), 60)


if __name__ == "__main__":
    unittest.main()
