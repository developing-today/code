import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from restic_snapshot_freshness_guard import evaluate

OK = {"latest_snapshot_age_hours": 5, "max_snapshot_age_hours": 48,
      "snapshot_host": "amd-6", "expected_host": "amd-6",
      "snapshot_paths": ["/db"], "expected_paths": ["/db"],
      "keep_policy": {"keep_daily": 7},
      "check_age_hours": 24, "last_check_ok": True}

class T(unittest.TestCase):
    def test_ok(self): self.assertEqual(evaluate(OK), [])
    def test_age_unknown(self):
        self.assertIn("snapshot-age-unknown",
                      evaluate(dict(OK, latest_snapshot_age_hours=None)))
    def test_stale(self):
        self.assertIn("snapshot-stale",
                      evaluate(dict(OK, latest_snapshot_age_hours=100)))
    def test_host_mismatch(self):
        self.assertIn("snapshot-host-mismatch",
                      evaluate(dict(OK, snapshot_host="other")))
    def test_path_missing(self):
        self.assertIn("snapshot-path-missing",
                      evaluate(dict(OK, snapshot_paths=[])))
    def test_keep_policy_missing(self):
        self.assertIn("keep-policy-missing",
                      evaluate(dict(OK, keep_policy={})))
    def test_check_stale_and_unknown(self):
        self.assertIn("check-stale",
                      evaluate(dict(OK, check_age_hours=24 * 30)))
        self.assertIn("check-age-unknown",
                      evaluate(dict(OK, check_age_hours=None)))
    def test_prune_after_failed_check(self):
        self.assertIn("prune-after-failed-check", evaluate(
            dict(OK, prune_ran=True, last_check_ok=False)))
        self.assertEqual(evaluate(dict(OK, prune_ran=True)), [])

if __name__ == "__main__":
    unittest.main()
