import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from fleet_tier_latency_measurement import evaluate, _good


class TestMeasurement(unittest.TestCase):
    def test_complete_record_measured(self):
        v = evaluate(_good())
        self.assertEqual(v["verdict"], "measured")
        self.assertEqual(v["rows"]["T1"]["n"], 12)
        self.assertLessEqual(v["rows"]["T1"]["p50_ms"], v["rows"]["T1"]["p95_ms"])

    def test_unreachable_waits_with_no_rows(self):
        v = evaluate(_good(laptop_reachable=False))
        self.assertEqual(v["verdict"], "wait")
        self.assertEqual(v["rows"], {})

    def test_estimated_rejected(self):
        self.assertEqual(evaluate(_good(estimated=True))["verdict"], "rejected")

    def test_missing_run_link_rejected(self):
        self.assertEqual(evaluate(_good(dispatched_run=""))["verdict"], "rejected")

    def test_thin_samples_rejected(self):
        rec = _good()
        rec["tiers"]["T2"] = {"latency_ms": [5, 6], "batch": {"1": 1, "8": 2}}
        self.assertEqual(evaluate(rec)["verdict"], "rejected")

    def test_missing_tier_rejected(self):
        rec = _good()
        del rec["tiers"]["T3"]
        self.assertEqual(evaluate(rec)["verdict"], "rejected")

    def test_single_batch_size_rejected(self):
        rec = _good()
        for t in rec["tiers"].values():
            t["batch"] = {"1": 12.0}
        self.assertEqual(evaluate(rec)["verdict"], "rejected")

    def test_empty_rejected(self):
        self.assertEqual(evaluate({})["verdict"], "rejected")


if __name__ == "__main__":
    unittest.main()
