import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from pm_console_stale_deploy_guard import evaluate  # noqa: E402


BASE = {
    "host_seen_age_s": 30,
    "host_version": "abc",
    "main_head": "abc",
    "commits_behind": 0,
    "sync_failures": 0,
    "detached_head": False,
    "local_unpushed_commits": 0,
}


class TestGuard(unittest.TestCase):
    def test_healthy(self):
        self.assertEqual(evaluate(BASE), [])

    def test_stale_fresh_heartbeat(self):
        s = {**BASE, "host_version": "old", "commits_behind": 9}
        self.assertIn("stale-serving-fresh-heartbeat", evaluate(s))

    def test_lagging_when_heartbeat_stale(self):
        s = {
            **BASE,
            "host_seen_age_s": 9999,
            "host_version": "old",
            "commits_behind": 2,
        }
        self.assertIn("deploy-lagging-main", evaluate(s))
        self.assertNotIn("stale-serving-fresh-heartbeat", evaluate(s))

    def test_diverged_not_lagging(self):
        s = {**BASE, "host_version": "other"}
        self.assertIn("served-version-diverged-from-main", evaluate(s))

    def test_unpushed_blocks_ff(self):
        s = {**BASE, "local_unpushed_commits": 1}
        self.assertIn("local-unpushed-commit-blocks-fast-forward", evaluate(s))

    def test_detached_head(self):
        self.assertIn(
            "detached-head-blocks-sync", evaluate({**BASE, "detached_head": True})
        )

    def test_repeated_sync_failures_escalate(self):
        self.assertIn("sync-failing-repeatedly", evaluate({**BASE, "sync_failures": 3}))
        self.assertNotIn(
            "sync-failing-repeatedly", evaluate({**BASE, "sync_failures": 2})
        )

    def test_malformed_and_unknown_version(self):
        self.assertEqual(
            evaluate({**BASE, "commits_behind": -1}), ["malformed-deploy-state"]
        )
        self.assertIn(
            "served-version-unknown", evaluate({**BASE, "host_version": None})
        )


if __name__ == "__main__":
    unittest.main()
