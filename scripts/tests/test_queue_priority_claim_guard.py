import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from queue_priority_claim_guard import evaluate  # noqa: E402


BASE = {
    "priority": 15,
    "broker_accepted": True,
    "claimed_after_lower_band": False,
    "waiting_lower_band": 0,
}


class TestGuard(unittest.TestCase):
    def test_priority_15_accepted_healthy(self):
        self.assertEqual(evaluate(BASE), [])

    def test_priority_15_rejected_is_scale_drift(self):
        self.assertEqual(
            evaluate({**BASE, "broker_accepted": False}),
            ["in-range-priority-rejected-scale-drift"],
        )

    def test_bounds_accepted(self):
        for p in (1, 999):
            self.assertEqual(evaluate({**BASE, "priority": p}), [])

    def test_out_of_range_accepted_breach(self):
        for p in (0, 1000):
            self.assertIn(
                "out-of-range-priority-accepted", evaluate({**BASE, "priority": p})
            )

    def test_out_of_range_rejected(self):
        self.assertIn(
            "priority-out-of-range",
            evaluate({**BASE, "priority": 0, "broker_accepted": False}),
        )

    def test_expedite_after_lower_band(self):
        s = {**BASE, "claimed_after_lower_band": True, "waiting_lower_band": 3}
        self.assertIn("expedite-claimed-after-lower-band", evaluate(s))

    def test_normal_band_order_not_expedite(self):
        s = {
            **BASE,
            "priority": 100,
            "claimed_after_lower_band": True,
            "waiting_lower_band": 3,
        }
        self.assertEqual(evaluate(s), [])

    def test_malformed_priority(self):
        for p in (None, "15", True, 15.0):
            self.assertEqual(evaluate({**BASE, "priority": p}), ["malformed-priority"])


if __name__ == "__main__":
    unittest.main()
