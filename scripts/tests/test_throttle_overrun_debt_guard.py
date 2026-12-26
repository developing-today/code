import sys, unittest

sys.path.insert(0, "scripts")
import throttle_overrun_debt_guard as g


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(g.validate(g.GOOD), [])

    def test_overrun_dropped(self):
        self.assertEqual(
            g.validate({**g.GOOD, "window_spent": 130, "debt_carried_out": 0}),
            ["overrun-not-fully-carried"],
        )

    def test_overrun_carried(self):
        self.assertEqual(
            g.validate({**g.GOOD, "window_spent": 130, "debt_carried_out": 40}), []
        )

    def test_debt_over_cap(self):
        self.assertEqual(
            g.validate(
                {
                    **g.GOOD,
                    "window_spent": 200,
                    "debt_carried_out": 110,
                    "over_cap_action": "ignore",
                }
            ),
            ["debt-over-cap-no-action"],
        )

    def test_cap_missing(self):
        self.assertEqual(
            g.validate({k: v for k, v in g.GOOD.items() if k != "debt_cap"}),
            ["debt-cap-missing"],
        )

    def test_reset_forgives(self):
        self.assertEqual(
            g.validate({**g.GOOD, "reset_forgives_debt": True}),
            ["reset-forgives-debt-silently"],
        )

    def test_isolation_undeclared(self):
        self.assertEqual(
            g.validate({**g.GOOD, "ledger_isolation": "shared"}),
            ["ledger-isolation-undeclared"],
        )

    def test_window_id_missing(self):
        self.assertEqual(
            g.validate({k: v for k, v in g.GOOD.items() if k != "window_id"}),
            ["window-id-missing"],
        )


if __name__ == "__main__":
    unittest.main()
