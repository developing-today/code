"""Tests for queue_event_prune_receipts.py.

Oracles: a mocked database aggregate maps to the exact sanitized report;
receipt counts/latest fields are preserved without raw detail or event IDs;
invalid command-line arguments perform no secret or network I/O.
"""

import importlib.util
import io
import json
import sqlite3
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("queue_event_prune_receipts.py")
SPEC = importlib.util.spec_from_file_location("queue_event_prune_receipts", SCRIPT)
receipts = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(receipts)

D1_ROW = {
    "receipt_count": 2,
    "min_cutoff": "2026-12-11T10:00:00Z",
    "max_cutoff": "2026-12-12T10:00:00Z",
    "min_keep_days": 30,
    "max_keep_days": 30,
    "deleted_rows_reported_sum": 144,
    "incomplete_receipts": 0,
    "latest_recorded_at": "2026-12-12T10:00:01Z",
    "latest_cutoff": "2026-12-12T10:00:00Z",
    "latest_keep_days": 30,
    "latest_deleted": 64,
}
TURSO_ROW = {
    "receipt_count": 0,
    "min_cutoff": None,
    "max_cutoff": None,
    "min_keep_days": None,
    "max_keep_days": None,
    "deleted_rows_reported_sum": 0,
    "incomplete_receipts": 0,
    "latest_recorded_at": None,
    "latest_cutoff": None,
    "latest_keep_days": None,
    "latest_deleted": None,
}


class PruneReceiptTests(unittest.TestCase):
    def test_prune_receipt_snapshot_matches_documented_readback(self):
        root = Path(__file__).parents[2]
        snapshot = json.loads(
            (
                root / "doc/evidence/2026-12-13_fleet-queue-event-prune-receipts.json"
            ).read_text()
        )
        receipt = (
            root / "doc/evidence/2026-12-13_fleet-queue-event-prune-receipts.md"
        ).read_text()
        self.assertTrue(snapshot["read_only"])
        self.assertEqual(snapshot["d1"]["receipt_count"], 29)
        self.assertEqual(snapshot["d1"]["latest_keep_days"], 30)
        self.assertEqual(snapshot["d1"]["latest_deleted"], 12_252)
        self.assertEqual(snapshot["turso"]["receipt_count"], 23)
        self.assertEqual(
            snapshot["turso"]["latest_recorded_at"], "2026-11-26T11:18:35Z"
        )
        self.assertEqual(snapshot["turso"]["latest_deleted"], 0)
        self.assertIn(snapshot["checked_at"], receipt)
        self.assertIn("does **not** map", receipt)
        self.assertNotIn("detail", snapshot)
        self.assertNotIn("id", snapshot)

    def test_aggregate_query_returns_only_recorded_prune_fields(self):
        database = sqlite3.connect(":memory:")
        database.execute(
            "CREATE TABLE events (id INTEGER PRIMARY KEY, kind TEXT, detail TEXT, created_at TEXT)"
        )
        database.executemany(
            "INSERT INTO events (id, kind, detail, created_at) VALUES (?, ?, ?, ?)",
            [
                (
                    1,
                    "events_pruned",
                    '{"cutoff":"2026-12-11T00:00:00Z","deleted":10,"keep_days":30}',
                    "2026-12-11T00:00:01Z",
                ),
                (
                    2,
                    "events_pruned",
                    '{"cutoff":"2026-12-12T00:00:00Z","deleted":20,"keep_days":30}',
                    "2026-12-12T00:00:01Z",
                ),
                (3, "enqueued", '{"task_id":999}', "2026-12-12T00:00:02Z"),
            ],
        )
        columns = [
            description[0]
            for description in database.execute(receipts.PRUNE_RECEIPT_SQL).description
        ]
        values = database.execute(receipts.PRUNE_RECEIPT_SQL).fetchone()
        result = dict(zip(columns, values, strict=True))
        summary = receipts._summary(result, "test")
        self.assertEqual(summary["receipt_count"], 2)
        self.assertEqual(summary["deleted_rows_reported_sum"], 30)
        self.assertEqual(summary["latest_recorded_at"], "2026-12-12T00:00:01Z")
        self.assertEqual(summary["latest_cutoff"], "2026-12-12T00:00:00Z")
        self.assertEqual(summary["latest_keep_days"], 30)
        self.assertEqual(summary["latest_deleted"], 20)
        self.assertNotIn("task_id", summary)
        database.close()

    def test_query_is_select_only_and_limited_to_prune_receipt_metadata(self):
        sql = receipts.PRUNE_RECEIPT_SQL
        self.assertTrue(sql.startswith("SELECT"))
        self.assertIn("WHERE kind = 'events_pruned'", sql)
        self.assertIn("json_extract(detail, '$.cutoff')", sql)
        self.assertIn("json_extract(detail, '$.deleted')", sql)
        self.assertNotIn("SELECT id", sql)
        self.assertNotIn("SELECT detail", sql)
        self.assertNotIn("DELETE FROM", sql.upper())
        self.assertNotIn("UPDATE ", sql.upper())

    def test_summary_preserves_invocation_and_cutoff_without_generic_detail(self):
        summary = receipts._summary(D1_ROW, "D1")
        self.assertEqual(summary["receipt_count"], 2)
        self.assertEqual(summary["latest_keep_days"], 30)
        self.assertEqual(summary["latest_deleted"], 64)
        self.assertEqual(summary["latest_cutoff"], "2026-12-12T10:00:00Z")
        self.assertNotIn("detail", summary)
        self.assertNotIn("id", summary)

    def test_build_report_maps_both_store_aggregates_and_never_emits_tokens(self):
        d1_token = "D1-RECEIPT-SECRET"
        turso_token = "TURSO-RECEIPT-SECRET"
        secrets = {
            receipts.parity.D1_TOKEN_SECRET: d1_token,
            receipts.parity.TURSO_TOKEN_SECRET: turso_token,
        }
        calls = []

        def secret_get(name):
            return secrets[name]

        def turso_cell(value):
            if value is None:
                return {"type": "null", "value": None}
            if type(value) is int:
                return {"type": "integer", "value": str(value)}
            return {"type": "text", "value": value}

        def post(url, token, payload):
            calls.append((url, token, payload))
            self.assertEqual(
                payload.get("sql") or payload["requests"][0]["stmt"]["sql"],
                receipts.PRUNE_RECEIPT_SQL,
            )
            if url == receipts.parity.D1_QUERY_URL:
                return {"success": True, "result": [{"results": [D1_ROW]}]}
            values = [TURSO_ROW[field] for field in receipts._FIELDS]
            return {
                "results": [
                    {
                        "type": "ok",
                        "response": {
                            "result": {
                                "rows": [[turso_cell(value) for value in values]]
                            }
                        },
                    }
                ]
            }

        report = receipts.build_report(
            secret_get=secret_get, post=post, checked_at="2026-12-13T00:00:00Z"
        )
        text = json.dumps(report)
        self.assertEqual(report["d1"]["receipt_count"], 2)
        self.assertEqual(report["d1"]["latest_deleted"], 64)
        self.assertEqual(report["turso"]["receipt_count"], 0)
        self.assertTrue(report["read_only"])
        self.assertNotIn(d1_token, text)
        self.assertNotIn(turso_token, text)
        self.assertNotIn('"detail"', text)
        self.assertNotIn('"id"', text)
        self.assertTrue(all(call[1] in secrets.values() for call in calls))

    def test_unexpected_arguments_are_rejected_before_secrets_or_network(self):
        calls = []

        def forbidden(*_args):
            calls.append("called")
            raise AssertionError("must not perform I/O")

        stderr = io.StringIO()
        code = receipts.main(
            ["--force"], secret_get=forbidden, post=forbidden, stderr=stderr
        )
        self.assertEqual(code, 2)
        self.assertIn("usage:", stderr.getvalue())
        self.assertEqual(calls, [])


if __name__ == "__main__":
    unittest.main()
