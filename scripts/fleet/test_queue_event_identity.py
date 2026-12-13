"""Tests for queue_event_identity.py.

Oracles: Python set intersection/difference gives exact identity counts; the
cutover window partitions each one-sided set by its UTC created_at timestamp;
no event IDs or details are emitted in the aggregate report.
"""

import importlib.util
import io
import json
import re
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("queue_event_identity.py")
SPEC = importlib.util.spec_from_file_location("queue_event_identity", SCRIPT)
identity = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(identity)


class EventIdentityTests(unittest.TestCase):
    def test_exact_set_overlap_and_cutover_time_partition(self):
        d1_rows = [
            {"id": 1, "created_at": "2026-11-26T12:00:00Z"},
            {"id": 2, "created_at": "2026-11-26T13:24:00Z"},
            {"id": 3, "created_at": "2026-11-26T13:30:00Z"},
            {"id": 4, "created_at": "2026-11-26T13:22:00Z"},
            {"id": 5, "created_at": "2026-11-26T13:29:38Z"},
        ]
        turso_rows = [
            {"id": 1, "created_at": "2026-11-26T12:00:00Z"},
            {"id": 6, "created_at": "2026-11-26T12:30:00Z"},
            {"id": 7, "created_at": "2026-11-26T13:25:00Z"},
        ]

        report = identity.summarize_event_rows(
            d1_rows, turso_rows, retention_cutoff_at=identity.D1_ROUTE_STARTED_AT
        )

        self.assertEqual(
            report,
            {
                "d1_rows": 5,
                "turso_rows": 3,
                "common_ids": 1,
                "d1_only_ids": 4,
                "turso_only_ids": 2,
                "d1_only_by_created_at": {
                    "before_route": 1,
                    "transition_window": 1,
                    "at_or_after_merge": 2,
                    "timezone_unknown": 0,
                },
                "turso_only_by_created_at": {
                    "before_route": 1,
                    "transition_window": 1,
                    "at_or_after_merge": 0,
                    "timezone_unknown": 0,
                },
                "d1_only_by_retention_age": {
                    "older_than_nominal_retention": 1,
                    "within_nominal_retention": 3,
                    "timezone_unknown": 0,
                },
                "turso_only_by_retention_age": {
                    "older_than_nominal_retention": 1,
                    "within_nominal_retention": 1,
                    "timezone_unknown": 0,
                },
                "common_created_at_comparable": 1,
                "common_created_at_timezone_unknown": 0,
                "common_created_at_mismatches": 0,
            },
        )

    def test_set_algebra_matches_reference_model_for_every_small_id_set(self):
        universe = range(1, 5)
        subsets = [
            {value for bit, value in enumerate(universe) if mask & (1 << bit)}
            for mask in range(1 << len(universe))
        ]
        timestamp = "2026-11-27T00:00:00Z"
        for d1_ids in subsets:
            for turso_ids in subsets:
                d1_rows = [{"id": value, "created_at": timestamp} for value in d1_ids]
                turso_rows = [
                    {"id": value, "created_at": timestamp} for value in turso_ids
                ]
                report = identity.summarize_event_rows(
                    d1_rows,
                    turso_rows,
                    retention_cutoff_at=identity.D1_ROUTE_STARTED_AT,
                )
                self.assertEqual(report["common_ids"], len(d1_ids & turso_ids))
                self.assertEqual(report["d1_only_ids"], len(d1_ids - turso_ids))
                self.assertEqual(report["turso_only_ids"], len(turso_ids - d1_ids))
                self.assertEqual(
                    report["d1_rows"] - report["turso_rows"],
                    report["d1_only_ids"] - report["turso_only_ids"],
                )

    def test_duplicates_fail_and_timezone_naive_rows_are_not_attributed(self):
        duplicate_rows = [
            {"id": 1, "created_at": "2026-11-27T00:00:00Z"},
            {"id": 1, "created_at": "2026-11-27T00:01:00Z"},
        ]
        with self.assertRaises(identity.EventIdentityError):
            identity.summarize_event_rows(
                duplicate_rows, [], retention_cutoff_at=identity.D1_ROUTE_STARTED_AT
            )
        report = identity.summarize_event_rows(
            [{"id": 1, "created_at": "2026-11-27 00:00:00"}],
            [],
            retention_cutoff_at=identity.D1_ROUTE_STARTED_AT,
        )
        self.assertEqual(report["d1_only_by_created_at"]["timezone_unknown"], 1)
        with self.assertRaises(identity.EventIdentityError):
            identity.summarize_event_rows(
                [{"id": 1, "created_at": "not-a-timestamp"}],
                [],
                retention_cutoff_at=identity.D1_ROUTE_STARTED_AT,
            )

    def test_common_identity_timestamp_mismatch_is_visible(self):
        report = identity.summarize_event_rows(
            [{"id": 1, "created_at": "2026-11-27T00:00:00Z"}],
            [{"id": 1, "created_at": "2026-11-27T00:01:00Z"}],
            retention_cutoff_at=identity.D1_ROUTE_STARTED_AT,
        )
        self.assertEqual(report["common_ids"], 1)
        self.assertEqual(report["common_created_at_mismatches"], 1)


class ReportTests(unittest.TestCase):
    def test_snapshot_delta_and_receipt_match_without_exposing_event_rows(self):
        root = SCRIPT.parents[2]
        snapshot = json.loads(
            (
                root / "doc/evidence/2026-12-13_fleet-queue-events-id-snapshot.json"
            ).read_text()
        )
        receipt = (
            root / "doc/evidence/2026-12-13_fleet-queue-events-id-cutover.md"
        ).read_text()
        self.assertTrue(snapshot["read_only"])
        self.assertEqual(snapshot["selected_columns"], ["id", "created_at"])
        self.assertEqual(snapshot["d1_watermark_rows"], snapshot["d1_rows"])
        self.assertEqual(snapshot["turso_watermark_rows"], snapshot["turso_rows"])
        self.assertEqual(
            snapshot["d1_rows"] - snapshot["turso_rows"],
            snapshot["d1_only_ids"] - snapshot["turso_only_ids"],
        )
        self.assertEqual(
            sum(snapshot["d1_only_by_created_at"].values()),
            snapshot["d1_only_ids"],
        )
        self.assertEqual(
            sum(snapshot["turso_only_by_created_at"].values()),
            snapshot["turso_only_ids"],
        )
        self.assertEqual(
            snapshot["common_created_at_comparable"]
            + snapshot["common_created_at_timezone_unknown"],
            snapshot["common_ids"],
        )
        self.assertIn(snapshot["checked_at"], receipt)
        self.assertIn("not row-content parity", receipt)
        self.assertNotIn("worker_id", snapshot)
        self.assertNotIn("task_id", snapshot)
        self.assertNotIn("detail", snapshot)

    def test_retention_snapshot_and_receipt_keep_eligibility_separate_from_execution(
        self,
    ):
        root = SCRIPT.parents[2]
        snapshot = json.loads(
            (
                root
                / "doc/evidence/2026-12-13_fleet-queue-events-retention-snapshot.json"
            ).read_text()
        )
        receipt = (
            root / "doc/evidence/2026-12-13_fleet-queue-events-retention.md"
        ).read_text()
        self.assertEqual(snapshot["event_retention_default_days"], 30)
        self.assertTrue(snapshot["nominal_retention_cutoff_at"].endswith("Z"))
        self.assertEqual(
            sum(snapshot["turso_only_by_retention_age"].values()),
            snapshot["turso_only_ids"],
        )
        self.assertEqual(
            sum(snapshot["d1_only_by_retention_age"].values()),
            snapshot["d1_only_ids"],
        )
        self.assertEqual(
            snapshot["d1_rows"] - snapshot["turso_rows"],
            snapshot["d1_only_ids"] - snapshot["turso_only_ids"],
        )
        self.assertIn(snapshot["checked_at"], receipt)
        self.assertIn("eligible by timestamp", receipt)
        self.assertIn("do not prove", receipt)
        self.assertNotIn("detail", snapshot)

    def test_report_pages_bounded_selects_and_emits_aggregates_only(self):
        d1_secret = "D1-TEST-SECRET"
        turso_secret = "TURSO-TEST-SECRET"
        secrets = {
            identity.parity.D1_TOKEN_SECRET: d1_secret,
            identity.parity.TURSO_TOKEN_SECRET: turso_secret,
        }
        d1_events = [
            {"id": 1, "created_at": "2026-11-26T12:00:00Z"},
            {"id": 2, "created_at": "2026-11-26T13:24:00Z"},
            {"id": 4, "created_at": "2026-11-26T13:22:00Z"},
            {"id": 5, "created_at": "2026-11-26T13:30:00Z"},
        ]
        turso_events = [
            {"id": 1, "created_at": "2026-11-26T12:00:00Z"},
            {"id": 3, "created_at": "2026-11-26T13:25:00Z"},
        ]
        calls = []

        def secret_get(name):
            return secrets[name]

        def turso_row(values):
            return [
                {"type": "integer", "value": str(values[0])},
                {"type": "text", "value": values[1]},
            ]

        def post(url, token, payload):
            calls.append((url, token, payload))
            if url == identity.parity.D1_QUERY_URL:
                sql = payload["sql"]
                self.assertEqual(payload["params"], [])
                self.assertTrue(sql.startswith("SELECT "))
                if "MAX(id)" in sql:
                    return {
                        "success": True,
                        "result": [{"results": [{"row_count": 4, "max_id": 5}]}],
                    }
                match = re.search(r"id > (\d+) AND id <= (\d+).*LIMIT (\d+)$", sql)
                self.assertIsNotNone(match)
                cursor, maximum, limit = map(int, match.groups())
                page = [row for row in d1_events if cursor < row["id"] <= maximum][
                    :limit
                ]
                return {"success": True, "result": [{"results": page}]}

            sql = payload["requests"][0]["stmt"]["sql"]
            self.assertEqual(payload["requests"][-1], {"type": "close"})
            self.assertTrue(sql.startswith("SELECT "))
            if "MAX(id)" in sql:
                rows = [
                    [
                        {"type": "integer", "value": "2"},
                        {"type": "integer", "value": "3"},
                    ]
                ]
            else:
                match = re.search(r"id > (\d+) AND id <= (\d+).*LIMIT (\d+)$", sql)
                self.assertIsNotNone(match)
                cursor, maximum, limit = map(int, match.groups())
                page = [row for row in turso_events if cursor < row["id"] <= maximum][
                    :limit
                ]
                rows = [turso_row([row["id"], row["created_at"]]) for row in page]
            return {"results": [{"type": "ok", "response": {"result": {"rows": rows}}}]}

        report = identity.build_report(
            secret_get=secret_get,
            post=post,
            checked_at="2026-12-13T00:00:00Z",
            snapshot_started_at="2026-12-13T00:00:00Z",
            page_size=2,
        )
        text = json.dumps(report)
        self.assertEqual(report["d1_pages"], 2)
        self.assertEqual(report["turso_pages"], 1)
        self.assertEqual(report["d1_rows"], 4)
        self.assertEqual(report["turso_rows"], 2)
        self.assertEqual(report["d1_watermark_rows"], report["d1_rows"])
        self.assertEqual(report["turso_watermark_rows"], report["turso_rows"])
        self.assertEqual(report["event_retention_default_days"], 30)
        self.assertEqual(report["nominal_retention_cutoff_at"], "2026-11-13T00:00:00Z")
        self.assertEqual(
            report["d1_only_by_retention_age"],
            {
                "older_than_nominal_retention": 0,
                "within_nominal_retention": 3,
                "timezone_unknown": 0,
            },
        )
        self.assertEqual(
            report["turso_only_by_retention_age"],
            {
                "older_than_nominal_retention": 0,
                "within_nominal_retention": 1,
                "timezone_unknown": 0,
            },
        )
        self.assertEqual(report["common_ids"], 1)
        self.assertEqual(report["d1_only_ids"], 3)
        self.assertEqual(report["turso_only_ids"], 1)
        self.assertNotIn('"id":', text)
        self.assertNotIn(d1_secret, text)
        self.assertNotIn(turso_secret, text)
        self.assertTrue(all(call[1] in secrets.values() for call in calls))

    def test_scan_fails_closed_if_rows_change_below_the_captured_watermark(self):
        secrets = {
            identity.parity.D1_TOKEN_SECRET: "D1-TEST-SECRET",
            identity.parity.TURSO_TOKEN_SECRET: "TURSO-TEST-SECRET",
        }

        def secret_get(name):
            return secrets[name]

        def post(url, _token, payload):
            if url == identity.parity.D1_QUERY_URL:
                if "MAX(id)" in payload["sql"]:
                    return {
                        "success": True,
                        "result": [{"results": [{"row_count": 2, "max_id": 2}]}],
                    }
                return {
                    "success": True,
                    "result": [
                        {"results": [{"id": 2, "created_at": "2026-11-27T00:00:00Z"}]}
                    ],
                }
            if "MAX(id)" in payload["requests"][0]["stmt"]["sql"]:
                rows = [
                    [
                        {"type": "integer", "value": "0"},
                        {"type": "integer", "value": "0"},
                    ]
                ]
            else:
                rows = []
            return {"results": [{"type": "ok", "response": {"result": {"rows": rows}}}]}

        with self.assertRaises(identity.EventIdentityError):
            identity.build_report(secret_get=secret_get, post=post, page_size=2)

    def test_watermark_count_drift_fails_closed(self):
        secrets = {
            identity.parity.D1_TOKEN_SECRET: "D1-TEST-SECRET",
            identity.parity.TURSO_TOKEN_SECRET: "TURSO-TEST-SECRET",
        }

        def secret_get(name):
            return secrets[name]

        def post(url, _token, payload):
            if url == identity.parity.D1_QUERY_URL:
                sql = payload["sql"]
                self.assertTrue(sql.startswith("SELECT "))
                if "COUNT(*)" in sql:
                    return {
                        "success": True,
                        "result": [{"results": [{"row_count": 2, "max_id": 2}]}],
                    }
                return {
                    "success": True,
                    "result": [
                        {"results": [{"id": 2, "created_at": "2026-11-27T00:00:00Z"}]}
                    ],
                }
            sql = payload["requests"][0]["stmt"]["sql"]
            self.assertTrue(sql.startswith("SELECT "))
            if "COUNT(*)" in sql:
                rows = [
                    [
                        {"type": "integer", "value": "2"},
                        {"type": "integer", "value": "2"},
                    ]
                ]
            else:
                rows = []
            return {"results": [{"type": "ok", "response": {"result": {"rows": rows}}}]}

        with self.assertRaises(identity.EventIdentityError):
            identity.build_report(secret_get=secret_get, post=post, page_size=2)

    def test_unexpected_argument_is_rejected_before_secret_or_network(self):
        calls = []

        def forbidden(*_args):
            calls.append("called")
            raise AssertionError("must not perform I/O")

        err = io.StringIO()
        code = identity.main(
            ["--force"], secret_get=forbidden, post=forbidden, stderr=err
        )
        self.assertEqual(code, 2)
        self.assertIn("usage:", err.getvalue())
        self.assertEqual(calls, [])


if __name__ == "__main__":
    unittest.main()
