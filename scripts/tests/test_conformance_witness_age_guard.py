import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import conformance_witness_age_guard as g

GOOD = {"package": "id-cards", "witnessed_day": 100, "witness_run": "123", "gap": False}


class T(unittest.TestCase):
    def test_fresh(self):
        self.assertEqual(g.evaluate([GOOD], 190), [])

    def test_boundary_age_ok(self):
        self.assertEqual(g.evaluate([GOOD], 190, max_age_days=90), [])

    def test_stale(self):
        self.assertTrue(any("older" in f for f in g.evaluate([GOOD], 191)))

    def test_waiver_covers_stale(self):
        self.assertEqual(g.evaluate([dict(GOOD, waiver_until_day=200)], 191), [])

    def test_expired_waiver(self):
        self.assertTrue(
            any(
                "older" in f
                for f in g.evaluate([dict(GOOD, waiver_until_day=150)], 191)
            )
        )

    def test_future_witness(self):
        self.assertTrue(any("future" in f for f in g.evaluate([GOOD], 50)))

    def test_unpinned_and_unwitnessed(self):
        fs = g.evaluate(
            [dict(GOOD, witness_run=None), {"package": "x", "gap": False}], 120
        )
        self.assertTrue(any("pinned" in f for f in fs))
        self.assertTrue(any("not a declared gap" in f for f in fs))

    def test_gap_expiry_rules(self):
        self.assertEqual(
            g.evaluate([{"package": "x", "gap": True, "gap_expires_day": 200}], 120), []
        )
        self.assertTrue(
            any(
                "without expiry" in f
                for f in g.evaluate([{"package": "x", "gap": True}], 120)
            )
        )
        self.assertTrue(
            any(
                "gap expired" in f
                for f in g.evaluate(
                    [{"package": "x", "gap": True, "gap_expires_day": 100}], 120
                )
            )
        )


if __name__ == "__main__":
    unittest.main()
