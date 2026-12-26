import sys, unittest, copy

sys.path.insert(0, "scripts")
import backup_watchdog_escalation_guard as g


class T(unittest.TestCase):
    def v(self, mut):
        r = copy.deepcopy(g.GOOD)
        mut(r)
        return g.validate(r)

    def test_good(self):
        self.assertEqual(g.validate(g.GOOD), [])

    def test_divergence_unescalated(self):
        self.assertEqual(
            self.v(
                lambda r: r["legs"][0].update(escalated=False, failed_since_hours=2)
            ),
            ["timer-effect-divergence-unescalated-state-backup"],
        )

    def test_stale_unescalated(self):
        self.assertEqual(
            self.v(lambda r: r["legs"][0].update(escalated=False, timer_ok=False)),
            ["stale-failure-unescalated-state-backup"],
        )

    def test_both_unescalated(self):
        self.assertEqual(
            self.v(lambda r: r["legs"][0].update(escalated=False)),
            [
                "timer-effect-divergence-unescalated-state-backup",
                "stale-failure-unescalated-state-backup",
            ],
        )

    def test_retired_counted(self):
        self.assertEqual(
            self.v(lambda r: r["legs"][1].update(counted_in_verdict=True)),
            ["retired-leg-counted-home-backup"],
        )

    def test_verdict_ok_with_failure(self):
        self.assertEqual(
            self.v(lambda r: r.update(verdict="ok")), ["verdict-ok-with-failed-leg"]
        )

    def test_verdict_unnamed(self):
        self.assertEqual(self.v(lambda r: r.pop("verdict")), ["verdict-unnamed"])

    def test_legs_missing(self):
        self.assertEqual(self.v(lambda r: r.update(legs=[])), ["legs-missing"])


if __name__ == "__main__":
    unittest.main()
