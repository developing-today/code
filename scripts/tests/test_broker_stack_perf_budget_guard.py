import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from broker_stack_perf_budget_guard import evaluate, OK


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_1(self):
        self.assertIn(
            "gh-overhead-unmeasured",
            evaluate(dict(OK, **{"fleet_gh_overhead_vs_direct_measured": False})),
        )

    def test_2(self):
        self.assertIn(
            "tailnet-path-unnamed", evaluate(dict(OK, **{"tailnet_path_named": False}))
        )

    def test_3(self):
        self.assertIn(
            "no-perf-budget", evaluate(dict(OK, **{"hot_path_budget_declared": False}))
        )

    def test_4(self):
        self.assertIn(
            "perf-regression-unflagged",
            evaluate(dict(OK, **{"regression_flagged": False})),
        )

    def test_5(self):
        self.assertIn(
            "refresh-hang-no-fallback",
            evaluate(dict(OK, **{"refresh_hang_fallback": False})),
        )

    def test_6(self):
        self.assertIn(
            "measurements-without-load-context",
            evaluate(dict(OK, **{"load_context_recorded": False})),
        )

    def test_7(self):
        self.assertIn(
            "stale-perf-presented-fresh",
            evaluate(dict(OK, **{"stale_numbers_presented_fresh": True})),
        )


if __name__ == "__main__":
    unittest.main()
