import sys, unittest

sys.path.insert(0, "scripts")
from quota_producer_staleness_guard import evaluate


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(present=True, age_s=60, weekly_pct=42), [])

    def test_missing(self):
        self.assertTrue(
            any(
                "missing" in f
                for f in evaluate(present=False, age_s=None, weekly_pct=None)
            )
        )

    def test_stale(self):
        self.assertTrue(
            any("stale" in f for f in evaluate(present=True, age_s=7200, weekly_pct=42))
        )

    def test_future(self):
        self.assertTrue(
            any("future" in f for f in evaluate(present=True, age_s=-5, weekly_pct=42))
        )

    def test_age_unknown(self):
        self.assertTrue(
            any(
                "age-unknown" in f
                for f in evaluate(present=True, age_s=None, weekly_pct=42)
            )
        )

    def test_pct_missing(self):
        self.assertTrue(
            any(
                "pct-missing" in f
                for f in evaluate(present=True, age_s=60, weekly_pct=None)
            )
        )

    def test_pct_range(self):
        self.assertTrue(
            any(
                "out-of-range" in f
                for f in evaluate(present=True, age_s=60, weekly_pct=140)
            )
        )

    def test_boundary(self):
        self.assertEqual(evaluate(present=True, age_s=3600, weekly_pct=100), [])


if __name__ == "__main__":
    unittest.main()
