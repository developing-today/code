import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import globalping_outside_in_watch_guard as guard


class GlobalpingOutsideInWatchGuardTest(unittest.TestCase):
    def plan(self):
        return copy.deepcopy(guard.GOOD_PLAN)

    def test_good_plan_clean(self):
        self.assertEqual(guard.evaluate(self.plan()), [])

    def test_probes_from_outside_own_network(self):
        p = self.plan()
        p["probes_from_outside_own_network"] = False
        self.assertTrue(guard.evaluate(p))

    def test_hourly_cadence(self):
        p = self.plan()
        p["hourly_cadence"] = False
        self.assertTrue(guard.evaluate(p))

    def test_http_and_ping_probes(self):
        p = self.plan()
        p["http_and_ping_probes"] = False
        self.assertTrue(guard.evaluate(p))

    def test_public_pages_covered(self):
        p = self.plan()
        p["public_pages_covered"] = False
        self.assertTrue(guard.evaluate(p))

    def test_silent_unless_down(self):
        p = self.plan()
        p["silent_unless_down"] = False
        self.assertTrue(guard.evaluate(p))

    def test_down_alert_names_target(self):
        p = self.plan()
        p["down_alert_names_target"] = False
        self.assertTrue(guard.evaluate(p))

    def test_inside_out_only_claim(self):
        p = self.plan()
        p["inside_out_only_claim"] = True
        self.assertTrue(guard.evaluate(p))


if __name__ == "__main__":
    unittest.main()
