import sys, unittest

sys.path.insert(0, "scripts")
from atlas_cache_tenant_epoch_guard import *

OK = [
    {"name": s, "threads_tenant": True, "threads_epoch": True, "uses_legacy": False}
    for s in SURFACES
]


class T(unittest.TestCase):
    def test_rest_bounded(self):
        self.assertEqual(authorize("rest", "t", 7, 7), ("bounded", []))

    def test_mcp_bounded(self):
        self.assertEqual(authorize("mcp", "t", 7, 7)[0], "bounded")

    def test_missing_tenant(self):
        self.assertEqual(authorize("rest", " ", 7, 7)[0], "refuse")

    def test_missing_epoch(self):
        self.assertTrue(any("epoch" in f for f in authorize("rest", "t", None, 7)[1]))

    def test_stale_epoch(self):
        self.assertEqual(authorize("rest", "t", 6, 7)[0], "refuse")

    def test_future_epoch(self):
        self.assertEqual(authorize("rest", "t", 8, 7)[0], "refuse")

    def test_meta(self):
        self.assertEqual(cache_policy_meta("bounded"), "bounded")
        self.assertIsNone(cache_policy_meta("refuse"))

    def test_census_and_legacy(self):
        self.assertEqual(audit_callers(OK), [])
        self.assertEqual(legacy_path_decision(OK), ("refuse", []))
        bad = [dict(OK[0], uses_legacy=True), OK[1]]
        self.assertTrue(audit_callers(bad))


if __name__ == "__main__":
    unittest.main()
