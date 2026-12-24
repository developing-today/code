import os
import sys
import unittest

sys.path.insert(
    0, os.path.join(os.path.dirname(__file__), "..")
)

from dns_srv_resolver import SrvError, SrvUnavailable, order_targets


def record(priority, weight, target, port=443, **extra):
    base = {
        "priority": priority,
        "weight": weight,
        "port": port,
        "target": target,
    }
    base.update(extra)
    return base


class SrvResolverTests(unittest.TestCase):
    def test_lower_priority_tier_first(self):
        records = [
            record(10, 100, "backup.example."),
            record(0, 100, "primary.example."),
        ]
        ordered = order_targets(records, randbelow=lambda n: 0)
        self.assertEqual(
            [r["target"] for r in ordered],
            ["primary.example.", "backup.example."],
        )

    def test_weighted_selection_within_tier(self):
        records = [
            record(0, 10, "small.example."),
            record(0, 90, "big.example."),
        ]
        # Draw 50 lands past small's cumulative weight of 10.
        ordered = order_targets(records, randbelow=lambda n: 50)
        self.assertEqual(ordered[0]["target"], "big.example.")
        # Draw 5 lands inside small's share.
        ordered = order_targets(records, randbelow=lambda n: 5)
        self.assertEqual(ordered[0]["target"], "small.example.")

    def test_weight_zero_only_on_boundary_draw(self):
        records = [
            record(0, 0, "zero.example."),
            record(0, 100, "weighted.example."),
        ]
        ordered = order_targets(records, randbelow=lambda n: min(1, n - 1))
        self.assertEqual(ordered[0]["target"], "weighted.example.")

    def test_all_zero_weights_still_order(self):
        records = [
            record(0, 0, "a.example."),
            record(0, 0, "b.example."),
        ]
        ordered = order_targets(records, randbelow=lambda n: n - 1)
        self.assertEqual(len(ordered), 2)

    def test_root_target_aborts(self):
        with self.assertRaises(SrvUnavailable):
            order_targets(
                [record(0, 0, ".", port=0)], randbelow=lambda n: 0
            )

    def test_root_target_among_others_is_error(self):
        with self.assertRaises(SrvError):
            order_targets(
                [record(0, 0, ".", port=0), record(0, 1, "a.example.")],
                randbelow=lambda n: 0,
            )

    def test_cname_target_rejected(self):
        with self.assertRaises(SrvError):
            order_targets(
                [record(0, 1, "alias.example.", target_is_cname=True)],
                randbelow=lambda n: 0,
            )

    def test_out_of_range_fields_rejected(self):
        with self.assertRaises(SrvError):
            order_targets(
                [record(0, 70000, "a.example.")],
                randbelow=lambda n: 0,
            )
        with self.assertRaises(SrvError):
            order_targets(
                [record(-1, 1, "a.example.")], randbelow=lambda n: 0
            )


if __name__ == "__main__":
    unittest.main()
