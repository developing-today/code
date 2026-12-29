import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from parked_task_condition_guard import evaluate

BASE = {"id": "t1", "condition_kind": "issue-closed", "revalidate_interval_s": 900}


class T(unittest.TestCase):
    def test_clean(self):
        self.assertEqual(evaluate([dict(BASE)]), [])

    def test_unknown_condition(self):
        self.assertTrue(
            any(
                "not evaluable" in f
                for f in evaluate([dict(BASE, condition_kind="vibes")])
            )
        )

    def test_interval_too_small(self):
        self.assertTrue(
            any(
                "out of bounds" in f
                for f in evaluate([dict(BASE, revalidate_interval_s=5)])
            )
        )

    def test_interval_too_large(self):
        self.assertTrue(
            any(
                "out of bounds" in f
                for f in evaluate([dict(BASE, revalidate_interval_s=999999)])
            )
        )

    def test_interval_missing(self):
        t = dict(BASE)
        del t["revalidate_interval_s"]
        self.assertTrue(any("out of bounds" in f for f in evaluate([t])))

    def test_met_past_grace_still_parked(self):
        t = dict(BASE, condition_met=True, met_for_s=7200)
        self.assertTrue(any("still parked" in f for f in evaluate([t])))

    def test_met_within_grace_ok(self):
        t = dict(BASE, condition_met=True, met_for_s=60)
        self.assertEqual(evaluate([t]), [])

    def test_flapping_no_hysteresis(self):
        t = dict(BASE, flap_count=6)
        self.assertTrue(any("flapping" in f for f in evaluate([t])))


if __name__ == "__main__":
    unittest.main()
