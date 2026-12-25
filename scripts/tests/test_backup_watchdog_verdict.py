import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from backup_watchdog_verdict import classify_leg, overall


class T(unittest.TestCase):
    def test_sparse_fails(self):
        self.assertEqual(classify_leg("s", True, False, 58, 4260)["verdict"], "failed")

    def test_dense_ok(self):
        self.assertEqual(classify_leg("s", True, False, 4200, 4260)["verdict"], "ok")

    def test_retired_scored_retired(self):
        self.assertEqual(classify_leg("h", False, True)["verdict"], "retired")

    def test_resurrected_retired_is_finding(self):
        self.assertEqual(classify_leg("h", True, True)["verdict"], "finding")

    def test_disabled_not_retired_fails(self):
        self.assertEqual(classify_leg("h", False, False)["verdict"], "failed")

    def test_stalled_cycle_fails(self):
        self.assertEqual(
            classify_leg("m", True, False, cycle_age_s=296671, stall_bound_s=259200)[
                "verdict"
            ],
            "failed",
        )

    def test_overall_failed_wins(self):
        legs = [classify_leg("a", True, False, 1, 100), classify_leg("b", False, True)]
        self.assertEqual(overall(legs), "FAILED")

    def test_overall_ok_with_retired(self):
        legs = [
            classify_leg("a", True, False, 100, 100),
            classify_leg("b", False, True),
        ]
        self.assertEqual(overall(legs), "OK")


if __name__ == "__main__":
    unittest.main()
