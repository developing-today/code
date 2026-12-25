import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from deploy_drift_guard import assess


class T(unittest.TestCase):
    def test_4687_behind_drifts(self):
        r = assess("7d3dcebe", "m", 4687, 216, False)
        self.assertEqual(r["verdict"], "drift")
        self.assertEqual(len(r["findings"]), 3)

    def test_current(self):
        self.assertEqual(assess("a", "a", 0, 1, True)["verdict"], "current")

    def test_unknown_version_finding(self):
        self.assertTrue(assess(None, "m", 0, 1, True)["findings"])

    def test_unmeasured_drift_finding(self):
        self.assertTrue(assess("a", "m", None, 1, True)["findings"])

    def test_small_drift_following(self):
        self.assertEqual(assess("a", "m", 3, 2, True)["verdict"], "following")

    def test_old_build_flagged(self):
        self.assertTrue(
            any("old" in f for f in assess("a", "m", 0, 100, True)["findings"])
        )

    def test_health_must_show_version(self):
        self.assertTrue(
            any("/health" in f for f in assess("a", "a", 0, 1, False)["findings"])
        )

    def test_at_bound_ok(self):
        self.assertEqual(assess("a", "m", 50, 48, True)["verdict"], "following")


if __name__ == "__main__":
    unittest.main()
