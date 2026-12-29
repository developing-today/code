import sys, os, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import quota_plane_stage3_guard as M


class T(unittest.TestCase):
    def test_ok(self):
        r = M.validate(
            {
                "design_reviewed_by_drew": True,
                "child_started": True,
                "history_days": 33,
                "gatherer_live": True,
                "tuning_cap_pct": 10,
                "proposed_adjustment_pct": 5,
            }
        )
        self.assertEqual(r, [])

    def test_review(self):
        r = M.validate(
            {
                "child_started": True,
                "history_days": 33,
                "gatherer_live": True,
                "tuning_cap_pct": 10,
            }
        )
        self.assertTrue(any(x.startswith("started-before-review") for x in r), r)

    def test_history(self):
        r = M.validate({"history_days": 3, "gatherer_live": True, "tuning_cap_pct": 10})
        self.assertTrue(any(x.startswith("thin-evidence") for x in r), r)

    def test_gatherer(self):
        r = M.validate({"history_days": 33, "tuning_cap_pct": 10})
        self.assertTrue(any(x.startswith("gatherer-down") for x in r), r)

    def test_cap(self):
        r = M.validate(
            {
                "history_days": 33,
                "gatherer_live": True,
                "tuning_cap_pct": 10,
                "proposed_adjustment_pct": 25,
            }
        )
        self.assertTrue(any(x.startswith("unbounded-tuning") for x in r), r)

    def test_standdown(self):
        r = M.validate(
            {
                "history_days": 33,
                "gatherer_live": True,
                "tuning_cap_pct": 10,
                "weekly_used_pct": 100,
                "lanes_running": True,
            }
        )
        self.assertTrue(any(x.startswith("quota-stand-down") for x in r), r)

    def test_projection(self):
        r = M.validate(
            {
                "history_days": 33,
                "gatherer_live": True,
                "tuning_cap_pct": 10,
                "projection_pct": 130,
            }
        )
        self.assertTrue(any(x.startswith("over-projection") for x in r), r)

    def test_audit(self):
        r = M.validate(
            {
                "history_days": 33,
                "gatherer_live": True,
                "tuning_cap_pct": 10,
                "tuning_applied": True,
            }
        )
        self.assertTrue(any(x.startswith("unaudited-tuning") for x in r), r)


if __name__ == "__main__":
    unittest.main()
