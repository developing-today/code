import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from burn_window_after_measure_guard import evaluate

GOOD = {
    "after_window_days": 21,
    "before_snapshot_recorded": True,
    "grouping": "window_class",
    "peak_precondition_checked": True,
    "peak_background_attempts": 400,
    "comparison_claimed": True,
    "median_cost_per_1m_peak": 0.5,
    "failover_rate_compared": True,
}


def variant(**kw):
    import copy

    r = copy.deepcopy(GOOD)
    r.update(kw)
    return r


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(evaluate(GOOD), [])

    def test_short_window(self):
        self.assertTrue(
            any("two weeks" in f for f in evaluate(variant(after_window_days=7)))
        )

    def test_no_before(self):
        self.assertTrue(
            any(
                "before" in f for f in evaluate(variant(before_snapshot_recorded=False))
            )
        )

    def test_grouping(self):
        self.assertTrue(
            any("window_class" in f for f in evaluate(variant(grouping="clock")))
        )

    def test_precondition(self):
        self.assertTrue(
            any(
                "precondition" in f
                for f in evaluate(variant(peak_precondition_checked=False))
            )
        )

    def test_nil_peak_claimed(self):
        self.assertTrue(
            any(
                "noise" in f
                for f in evaluate(
                    variant(peak_background_attempts=2, nil_peak_reported=True)
                )
            )
        )

    def test_nil_peak_honest(self):
        self.assertEqual(
            evaluate(
                variant(
                    peak_background_attempts=2,
                    comparison_claimed=False,
                    nil_peak_reported=True,
                )
            ),
            [],
        )

    def test_comparison_parts(self):
        fs = evaluate(
            variant(median_cost_per_1m_peak=None, failover_rate_compared=False)
        )
        self.assertTrue(any("median" in f for f in fs))
        self.assertTrue(any("failover" in f for f in fs))


if __name__ == "__main__":
    unittest.main()
