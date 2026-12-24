import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from openchamber_dispatch_admission_guard import check  # noqa: E402

OK = {
    "decision": "admit",
    "executor": "openchamber",
    "location_has_capacity": True,
    "quota_read_fresh": True,
    "pool_window_pct": 40,
    "heavy": True,
    "tier": "workhorse",
    "binding": {
        "session_id": "s1",
        "location": "amd-6",
        "pool_route": "opencode-route/workhorse",
        "started_at": "2026-12-24T21:00:00Z",
    },
}


class TestAdmission(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(check(copy.deepcopy(OK)), [])

    def test_wrong_executor(self):
        r = copy.deepcopy(OK)
        r["executor"] = "claude"
        self.assertTrue(any("executor" in f for f in check(r)))

    def test_at_capacity(self):
        r = copy.deepcopy(OK)
        r["location_has_capacity"] = False
        self.assertTrue(any("capacity" in f for f in check(r)))

    def test_stale_quota_read(self):
        r = copy.deepcopy(OK)
        r["quota_read_fresh"] = False
        self.assertTrue(any("fresh" in f for f in check(r)))

    def test_heavy_at_ceiling(self):
        r = copy.deepcopy(OK)
        r["pool_window_pct"] = 85
        self.assertTrue(any("85%" in f for f in check(r)))

    def test_missing_binding(self):
        r = copy.deepcopy(OK)
        r["binding"] = {"session_id": "s1"}
        self.assertEqual(len(check(r)), 3)

    def test_hand_back_silent(self):
        r = {
            "decision": "hand_back",
            "park_reason": "executor-saturated",
            "issue_noted": False,
        }
        self.assertTrue(any("silent" in f for f in check(r)))

    def test_wall_payg_and_frontier(self):
        r = {
            "decision": "wall_park",
            "wall_named": True,
            "payg_fallback": True,
            "tier": "frontier",
        }
        found = check(r)
        self.assertTrue(any("PAYG" in f for f in found))
        self.assertTrue(any("Frontier" in f for f in found))


if __name__ == "__main__":
    unittest.main()
