"""Tests for queue_event_prune_audit.py.

Oracle: the aggregate values are folded from D1/Turso `events_pruned` SQL
results; only counts, date bounds and configured retention are exposed.
"""

import importlib.util
import io
import json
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
        self.assertIsNone(report["d1"]["last_run_at"])
        self.assertEqual(report["turso"]["run_count"], 0)

    def test_live_report_uses_only_select_aggregates_and_emits_no_rows(self):
        d1_row = {
            "run_count": 2,
            "deleted_total": 41,
            "first_run_at": "2026-12-11T11:20:00Z",
            "last_run_at": "2026-12-12T11:20:00Z",
            "runs_since_route": 2,
            "min_keep_days": 30,
            "max_keep_days": 30,
        }
        turso_values = [1, 7, "2026-12-10T00:00:00Z", "2026-12-10T00:00:00Z", 1, 30, 30]
        secrets = {
            audit.parity.D1_TOKEN_SECRET: "D1-TEST-SECRET",
            audit.parity.TURSO_TOKEN_SECRET: "TURSO-TEST-SECRET",
        }
        calls = []

        def secret_get(name):
            return secrets[name]

        def post(url, token, payload):
            calls.append((url, token, payload))
            if url == audit.parity.D1_QUERY_URL:
                self.assertEqual(payload["params"], [])
                sql = payload["sql"]
                self.assertTrue(sql.startswith("SELECT"))
                self.assertIn("kind = 'events_pruned'", sql)
                return {"success": True, "result": [{"results": [d1_row]}]}
            request = payload["requests"][0]
            self.assertEqual(payload["requests"][-1], {"type": "close"})
            sql = request["stmt"]["sql"]
            self.assertTrue(sql.startswith("SELECT"))
            self.assertIn("kind = 'events_pruned'", sql)
            cells = [
                {"type": "null", "value": None}
                if value is None
                else {
                    "type": "text" if isinstance(value, str) else "integer",
                    "value": value,
                }
                for value in turso_values
            ]
            return {
                "results": [{"type": "ok", "response": {"result": {"rows": [cells]}}}]
            }

        report = audit.build_report(
            secret_get=secret_get,
            post=post,
            checked_at="2026-12-13T10:30:00Z",
        )
        self.assertEqual(report["stores"]["d1"]["deleted_total"], 41)
        self.assertEqual(report["stores"]["turso"]["run_count"], 1)
        self.assertEqual(report["route_started_at"], audit.D1_ROUTE_STARTED_AT)
        self.assertTrue(report["read_only"])
        self.assertNotIn("detail", report)
        self.assertNotIn("id", report)
        self.assertEqual(len(calls), 2)
        self.assertNotIn("D1-TEST-SECRET", str(report))
        self.assertNotIn("TURSO-TEST-SECRET", str(report))

    def test_unexpected_arguments_are_rejected_before_io(self):
        calls = []

        def forbidden(*_args):
            calls.append(True)
            raise AssertionError("unexpected-argument path performed I/O")

        error = io.StringIO()
        status = audit.main(
            ["--force"], secret_get=forbidden, post=forbidden, stderr=error
        )
        self.assertEqual(status, 2)
        self.assertIn("usage:", error.getvalue())
        self.assertEqual(calls, [])

    def test_snapshot_and_receipt_are_consistent_and_aggregate_only(self):
        root = SCRIPT.parents[2]
        snapshot = json.loads(
            (
                root / "doc/evidence/2026-12-13_fleet-queue-events-prune-audit.json"
            ).read_text()
        )
        receipt = (
            root / "doc/evidence/2026-12-13_fleet-queue-events-prune-audit.md"
        ).read_text()
        d1 = snapshot["stores"]["d1"]
        turso = snapshot["stores"]["turso"]
        self.assertTrue(snapshot["read_only"])
        self.assertEqual(d1["run_count"], 29)
        self.assertEqual(d1["deleted_total"], 189810)
        self.assertEqual(d1["runs_since_route"], 15)
        self.assertEqual(turso["run_count"], 23)
        self.assertEqual(turso["runs_since_route"], 0)
        self.assertIn(snapshot["checked_at"], receipt)
        self.assertIn("189,810", receipt)
        self.assertIn("claim row-content parity", receipt)
        self.assertNotIn("detail", snapshot)
        self.assertNotIn("worker_id", snapshot)
        self.assertNotIn("task_id", snapshot)
        self.assertNotIn('"id"', json.dumps(snapshot))


if __name__ == "__main__":
    unittest.main()
