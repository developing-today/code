import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import owner_report_v2 as orv  # noqa: E402

TOTAL = dict.fromkeys(orv.COST_VECTORS, 100)


class OwnerReportV2Test(unittest.TestCase):
    def test_cells_below_k_suppressed_and_named(self):
        cells = [
            orv.Cell(("linux", "full"), 40, 12.0),
            orv.Cell(("wasm", "lite"), 3, 1.0),
        ]
        published, suppressed = orv.suppress_cells(cells, k=5)
        self.assertEqual([c.key for c in published], [("linux", "full")])
        self.assertEqual(suppressed, (("wasm", "lite"),))

    def test_k_below_two_refused(self):
        with self.assertRaises(orv.OwnerReportError):
            orv.suppress_cells([], k=1)

    def test_duplicate_cell_key_refused(self):
        cells = [orv.Cell(("a",), 9, 1.0), orv.Cell(("a",), 9, 2.0)]
        with self.assertRaises(orv.OwnerReportError):
            orv.suppress_cells(cells, k=5)

    def test_shortfall_histogram_distinct_participants(self):
        records = [
            ("p1", "net.connect", 2),
            ("p2", "net.connect", 3),
            ("p1", "net.connect", 1),
        ]
        out = orv.shortfall_histogram(records, min_participants=2)
        self.assertEqual(out, {"net.connect": (2, 6)})

    def test_shortfall_bucket_below_floor_refuses_window(self):
        records = [("p1", "rare.cap", 1), ("p1", "rare.cap", 1)]
        with self.assertRaises(orv.OwnerReportError):
            orv.shortfall_histogram(records, min_participants=2)

    def test_cost_attribution_reconciles_and_shares(self):
        a = dict.fromkeys(orv.COST_VECTORS, 60)
        b = dict.fromkeys(orv.COST_VECTORS, 40)
        shares = orv.attribute_costs(TOTAL, {"a": a, "b": b})
        self.assertEqual(shares["a"]["cpu_fuel"], 0.6)
        bad = dict.fromkeys(orv.COST_VECTORS, 39)
        with self.assertRaises(orv.OwnerReportError):
            orv.attribute_costs(TOTAL, {"a": a, "b": bad})

    def test_otlp_label_guard(self):
        self.assertEqual(orv.check_otlp_labels({"tier": ["full", "lite"]}), {"tier": 2})
        with self.assertRaises(orv.OwnerReportError):
            orv.check_otlp_labels({"world_id": ["w1"]})
        with self.assertRaises(orv.OwnerReportError):
            orv.check_otlp_labels({"x": list(range(33))})


if __name__ == "__main__":
    unittest.main()
