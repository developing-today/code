import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from id_full_tier_run_guard import evaluate, MAX_PENDING_AGE_S, MAX_SUCCESS_HEAD_AGE_S

NOW = 2_000_000.0


class T(unittest.TestCase):
    def test_fresh_success_clean(self):
        self.assertEqual(
            evaluate([{"id": 1, "conclusion": "success", "created_at": NOW - 10}], NOW),
            [],
        )

    def test_stale_pending_named(self):
        r = [
            {
                "id": 2,
                "status": "queued",
                "created_at": NOW - MAX_PENDING_AGE_S - 5,
                "head_sha": "a",
            }
        ]
        self.assertIn("stale-pending-run:2", evaluate(r, NOW))

    def test_duplicate_pending_named(self):
        r = [
            {"id": i, "status": "in_progress", "created_at": NOW - 10, "head_sha": "a"}
            for i in (1, 2)
        ]
        self.assertIn("duplicate-pending-full-tier-runs", evaluate(r, NOW))

    def test_pending_without_head_named(self):
        r = [{"id": 3, "status": "queued", "created_at": NOW - 10}]
        self.assertIn("pending-run-without-head:3", evaluate(r, NOW))

    def test_failure_without_success_named(self):
        r = [
            {
                "id": 4,
                "conclusion": "failure",
                "created_at": NOW - 10,
                "tracked_issue": 29822,
            }
        ]
        self.assertIn("no-terminal-success-on-record", evaluate(r, NOW))

    def test_old_success_not_certifying(self):
        r = [
            {
                "id": 5,
                "conclusion": "success",
                "created_at": NOW - MAX_SUCCESS_HEAD_AGE_S - 1,
            }
        ]
        self.assertIn("success-too-old-to-certify-main", evaluate(r, NOW))

    def test_old_success_with_pending_ok(self):
        r = [
            {
                "id": 5,
                "conclusion": "success",
                "created_at": NOW - MAX_SUCCESS_HEAD_AGE_S - 1,
            },
            {"id": 6, "status": "in_progress", "created_at": NOW - 10, "head_sha": "b"},
        ]
        self.assertNotIn("success-too-old-to-certify-main", evaluate(r, NOW))

    def test_untracked_failure_named(self):
        r = [
            {"id": 7, "conclusion": "failure", "created_at": NOW - 10},
            {"id": 8, "conclusion": "success", "created_at": NOW - 5},
        ]
        self.assertIn("untracked-terminal-failure:7", evaluate(r, NOW))


if __name__ == "__main__":
    unittest.main()
