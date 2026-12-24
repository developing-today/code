import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from agents_bolt_dispatch_guard import GOOD, findings


class AgentsBoltDispatchGuardTest(unittest.TestCase):
    def test_good_dispatch_passes(self):
        self.assertEqual(findings(GOOD), [])

    def test_pending_run_blocks_duplicate(self):
        out = findings(
            {**GOOD, "pending_run": 51650826358, "pending_age_seconds": 3600}
        )
        self.assertTrue(any("duplicate" in f for f in out))

    def test_stale_pending_must_be_cancelled_first(self):
        out = findings({**GOOD, "pending_run": 1, "pending_age_seconds": 7 * 3600})
        self.assertTrue(any("not cancelled" in f for f in out))

    def test_stale_pending_cancelled_passes(self):
        out = findings(
            {
                **GOOD,
                "pending_run": 1,
                "pending_age_seconds": 7 * 3600,
                "pending_cancelled": True,
            }
        )
        self.assertEqual(out, [])

    def test_same_head_redispatch_flagged(self):
        out = findings({**GOOD, "head_sha": "aaa"})
        self.assertTrue(any("cannot change" in f for f in out))

    def test_upstream_change_allows_same_head(self):
        out = findings({**GOOD, "head_sha": "aaa", "upstream_changed": True})
        self.assertEqual(out, [])

    def test_dispatched_without_run_id_flagged(self):
        out = findings({**GOOD, "run_id": None})
        self.assertTrue(any("run id" in f for f in out))

    def test_missing_task_flagged(self):
        out = findings({**GOOD, "task": ""})
        self.assertTrue(any("unattributable" in f for f in out))


if __name__ == "__main__":
    unittest.main()
