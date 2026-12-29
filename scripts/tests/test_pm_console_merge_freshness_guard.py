import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from pm_console_merge_freshness_guard import evaluate


class T(unittest.TestCase):
    B = {
        "host_version": "a",
        "main_version": "a",
        "synced": True,
        "redeployed_after_sync": True,
    }

    def test_ok(self):
        self.assertEqual(evaluate(self.B), [])

    def test_stale(self):
        self.assertTrue(
            evaluate({**self.B, "main_version": "b", "version_age_s": 9999})
        )

    def test_masked(self):
        self.assertTrue(
            evaluate({**self.B, "main_version": "b", "host_seen_fresh": True})
        )

    def test_unpushed(self):
        self.assertTrue(evaluate({**self.B, "local_unpushed_commits": 1}))

    def test_detached(self):
        self.assertTrue(evaluate({**self.B, "detached_head": True}))

    def test_silent_failures(self):
        self.assertTrue(evaluate({**self.B, "sync_failures": 5}))

    def test_no_redeploy(self):
        self.assertTrue(evaluate({**self.B, "redeployed_after_sync": False}))

    def test_no_parked(self):
        self.assertTrue(evaluate({**self.B, "preserved_branch_required": True}))


if __name__ == "__main__":
    unittest.main()
