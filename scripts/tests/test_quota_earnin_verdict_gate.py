import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from quota_earnin_verdict_gate import promotion, rerun_due, verdict


class T(unittest.TestCase):
    def test_wake_needs_two_weeks_and_two_resets(self):
        self.assertTrue(rerun_due(14, 2)["due"])
        self.assertFalse(rerun_due(13, 5)["due"])
        self.assertFalse(rerun_due(30, 1)["due"])

    def test_first_run_day_type_does_not_beat(self):
        self.assertEqual(
            verdict("day_type", 58, 199.3, 194.6)["verdict"], "does_not_beat"
        )

    def test_spike_zero_records_cannot_judge(self):
        v = verdict("spike_day", 0, None, None)
        self.assertEqual(v["verdict"], "cannot_judge")
        self.assertEqual(v["floor"], 5)

    def test_spike_below_floor_cannot_judge_even_if_better(self):
        self.assertEqual(verdict("spike_day", 4, 10.0, 99.0)["verdict"], "cannot_judge")

    def test_day_type_below_floor_cannot_judge(self):
        self.assertEqual(verdict("day_type", 29, 10.0, 99.0)["verdict"], "cannot_judge")

    def test_beats_requires_strictly_lower_error(self):
        self.assertEqual(
            verdict("day_type", 40, 194.6, 194.6)["verdict"], "does_not_beat"
        )
        self.assertEqual(verdict("day_type", 40, 190.0, 194.6)["verdict"], "beats")

    def test_no_winners_keeps_unadjusted(self):
        vs = [
            verdict("day_type", 58, 199.3, 194.6),
            verdict("spike_day", 0, None, None),
        ]
        self.assertEqual(promotion(vs, "v2", True)["action"], "keep_unadjusted")

    def test_promotion_needs_named_version_and_changelog(self):
        win = verdict("spike_day", 6, 100.0, 120.0)
        self.assertEqual(promotion([win], None, True)["action"], "blocked")
        self.assertEqual(promotion([win], "quota-2026-12", False)["action"], "blocked")
        p = promotion([win], "quota-2026-12", True)
        self.assertEqual(p["action"], "promote")
        self.assertEqual(p["promote"], ["spike_day"])


if __name__ == "__main__":
    unittest.main()
