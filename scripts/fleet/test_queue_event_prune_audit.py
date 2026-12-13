"""Tests for queue_event_prune_audit.py.

Oracle: the aggregate values are folded from D1/Turso `events_pruned` SQL
results; only counts, date bounds and configured retention are exposed.
"""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("queue_event_prune_audit.py")
SPEC = importlib.util.spec_from_file_location("queue_event_prune_audit", SCRIPT)
audit = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(audit)


class PruneAggregateTests(unittest.TestCase):
    def test_reports_retention_markers_without_event_rows(self):
        report = audit.summarize_prune_aggregates(
            {
                "run_count": 2,
                "deleted_total": 41,
                "first_run_at": "2026-12-11T11:20:00Z",
                "last_run_at": "2026-12-12T11:20:00Z",
                "runs_since_route": 2,
                "min_keep_days": 30,
                "max_keep_days": 30,
            },
            {
                "run_count": 1,
                "deleted_total": 7,
                "first_run_at": "2026-12-10T00:00:00Z",
                "last_run_at": "2026-12-10T00:00:00Z",
                "runs_since_route": 1,
                "min_keep_days": 30,
                "max_keep_days": 30,
            },
        )
        self.assertEqual(
            report,
            {
                "d1": {
                    "run_count": 2,
                    "deleted_total": 41,
                    "first_run_at": "2026-12-11T11:20:00Z",
                    "last_run_at": "2026-12-12T11:20:00Z",
                    "runs_since_route": 2,
                    "keep_days_min": 30,
                    "keep_days_max": 30,
                },
                "turso": {
                    "run_count": 1,
                    "deleted_total": 7,
                    "first_run_at": "2026-12-10T00:00:00Z",
                    "last_run_at": "2026-12-10T00:00:00Z",
                    "runs_since_route": 1,
                    "keep_days_min": 30,
                    "keep_days_max": 30,
                },
            },
        )
        self.assertNotIn("events", report)
        self.assertNotIn("detail", report)
        self.assertNotIn("id", report)

    def test_empty_marker_table_is_explicitly_unverified(self):
        empty = {
            "run_count": 0,
            "deleted_total": 0,
            "first_run_at": None,
            "last_run_at": None,
            "runs_since_route": 0,
            "min_keep_days": None,
            "max_keep_days": None,
        }
        report = audit.summarize_prune_aggregates(empty, empty)
        self.assertEqual(report["d1"]["run_count"], 0)
        self.assertEqual(report["d1"]["last_run_at"], None)
        self.assertEqual(report["turso"]["run_count"], 0)


if __name__ == "__main__":
    unittest.main()
