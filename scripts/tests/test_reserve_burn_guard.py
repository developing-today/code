import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from reserve_burn_guard import assess_reserve_burn as f


class T(unittest.TestCase):
    def base(self, **k):
        d = dict(
            burn_pp_per_hour=0.5,
            attributed_to="run-1",
            reserve_remaining_pp=20.0,
            steward_approved=True,
        )
        d.update(k)
        return f(**d)

    def test_ready(self):
        self.assertEqual(self.base()["status"], "ready")

    def test_unattributed(self):
        self.assertIn(
            "final_reserve_burn_unattributed", self.base(attributed_to=None)["findings"]
        )

    def test_no_approval(self):
        self.assertIn(
            "final_reserve_draw_without_steward_approval",
            self.base(steward_approved=False)["findings"],
        )

    def test_rate(self):
        self.assertIn(
            "burn_rate_above_bound", self.base(burn_pp_per_hour=16.0)["findings"]
        )

    def test_exhausted(self):
        self.assertIn(
            "reserve_exhausted_still_burning",
            self.base(reserve_remaining_pp=0)["findings"],
        )

    def test_invalid(self):
        self.assertIn("invalid_burn_bounds", self.base(burn_pp_per_hour=-1)["findings"])

    def test_non_final(self):
        self.assertEqual(
            self.base(
                is_final_reserve=False, attributed_to=None, steward_approved=False
            )["status"],
            "ready",
        )

    def test_zero_burn(self):
        self.assertEqual(
            self.base(burn_pp_per_hour=0, attributed_to=None, steward_approved=False)[
                "status"
            ],
            "ready",
        )


if __name__ == "__main__":
    unittest.main()
