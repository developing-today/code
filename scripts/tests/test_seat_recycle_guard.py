import sys, unittest

sys.path.insert(0, "scripts")
from seat_recycle_guard import TimerState, timer_findings, tmp_decision, prune_plan


class T(unittest.TestCase):
    def test_lost_timer_flagged(self):
        self.assertTrue(
            timer_findings([TimerState("a.timer", "enabled", False, False)])
        )

    def test_healthy_timer_quiet(self):
        self.assertEqual(
            timer_findings([TimerState("a.timer", "enabled", True, True)]), []
        )

    def test_retired_resurrected_flagged(self):
        self.assertTrue(timer_findings([TimerState("b.timer", "retired", True, True)]))

    def test_unknown_expectation_fails_closed(self):
        self.assertTrue(timer_findings([TimerState("c.timer", "?!", True, True)]))

    def test_tmp_refuse_near_full(self):
        self.assertEqual(tmp_decision(0.90, 10, 100)[0], "refuse")

    def test_tmp_warn(self):
        self.assertEqual(tmp_decision(0.75, 10, 100)[0], "warn")

    def test_tmp_ok(self):
        self.assertEqual(tmp_decision(0.10, 10, 100)[0], "ok")

    def test_prune_never_unlanded(self):
        self.assertEqual(
            prune_plan([("/tmp/a", 99, True), ("/tmp/b", 99, False)]), ["/tmp/b"]
        )


if __name__ == "__main__":
    unittest.main()
