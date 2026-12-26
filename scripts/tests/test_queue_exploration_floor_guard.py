import sys, unittest

sys.path.insert(0, "scripts")
import queue_exploration_floor_guard as g


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(g.validate(g.GOOD), [])

    def test_below_floor(self):
        self.assertEqual(
            g.validate({**g.GOOD, "exploration_share": 0.01}),
            ["exploration-share-below-floor"],
        )

    def test_over_half(self):
        self.assertEqual(
            g.validate({**g.GOOD, "exploration_share": 0.9}),
            ["exploration-share-over-half"],
        )

    def test_starvation_missing(self):
        self.assertEqual(
            g.validate(
                {k: v for k, v in g.GOOD.items() if k != "starvation_age_bound_s"}
            ),
            ["starvation-bound-missing"],
        )

    def test_starvation_over(self):
        self.assertEqual(
            g.validate({**g.GOOD, "starvation_age_bound_s": 9999999}),
            ["starvation-bound-over-max"],
        )

    def test_seed_missing(self):
        self.assertEqual(
            g.validate({**g.GOOD, "seed_recorded": False}), ["seed-not-recorded"]
        )

    def test_weight_over(self):
        self.assertEqual(
            g.validate({**g.GOOD, "max_weight_ratio": 1000}), ["weight-cap-over-bound"]
        )

    def test_starved_no_action(self):
        self.assertEqual(
            g.validate({**g.GOOD, "starved_item_action": "ignore"}),
            ["starved-item-no-action"],
        )


if __name__ == "__main__":
    unittest.main()
