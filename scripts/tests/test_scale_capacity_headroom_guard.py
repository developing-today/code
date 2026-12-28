import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import scale_capacity_headroom_guard as guard


GOOD = {
    "resources": [
        {
            "name": "journal",
            "used": 40,
            "capacity": 100,
            "measured": True,
            "growth_per_day": 1,
            "warning_raised": False,
            "capacity_plan": "compact weekly",
        },
    ]
}


class GuardTest(unittest.TestCase):
    def test_good_clean(self):
        r = copy.deepcopy(GOOD)
        self.assertEqual(guard.validate(r), [])

    def test_unmeasured(self):
        r = copy.deepcopy(GOOD)
        r["resources"][0]["measured"] = False
        self.assertTrue(guard.validate(r))

    def test_capacity_unknown(self):
        r = copy.deepcopy(GOOD)
        r["resources"][0]["capacity"] = 0
        self.assertTrue(guard.validate(r))

    def test_over_capacity(self):
        r = copy.deepcopy(GOOD)
        r["resources"][0]["used"] = 101
        self.assertTrue(guard.validate(r))

    def test_low_headroom_no_warning(self):
        r = copy.deepcopy(GOOD)
        r["resources"][0]["used"] = 90
        r["resources"][0]["growth_per_day"] = 0
        self.assertTrue(guard.validate(r))

    def test_low_headroom_warned_ok(self):
        r = copy.deepcopy(GOOD)
        r["resources"][0]["used"] = 90
        r["resources"][0]["growth_per_day"] = 0
        r["resources"][0]["warning_raised"] = True
        self.assertEqual(guard.validate(r), [])
        return

    def test_full_soon_no_plan(self):
        r = copy.deepcopy(GOOD)
        r["resources"][0]["capacity_plan"] = None
        r["resources"][0]["growth_per_day"] = 3
        self.assertTrue(guard.validate(r))

    def test_no_resources(self):
        r = copy.deepcopy(GOOD)
        r["resources"] = []
        self.assertTrue(guard.validate(r))


if __name__ == "__main__":
    unittest.main()
