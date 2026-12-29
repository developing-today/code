"""Tests for aggregate-only checkpoint writer-history classification.

Oracle: category counts are hand-computed from an exact identity map and
timestamp ordering; the serialized report must not contain row identities or
checkpoint values.
"""

import importlib.util
import io
import json
import unittest
from pathlib import Path
from unittest.mock import Mock

SCRIPT = Path(__file__).with_name("queue_checkpoint_writer_history.py")
SPEC = importlib.util.spec_from_file_location("queue_checkpoint_writer_history", SCRIPT)
history = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(history)


class CheckpointWriterHistoryTests(unittest.TestCase):
    def test_writer_counts_match_hand_computed_identity_and_time_oracle(self):
        d1_rows = [
            {
                "worker_id": "private-worker",
                "key": "task:41",
                "value": '{"stage":"new"}',
                "updated_at": "2026-12-02T00:00:00Z",
            },
            {
                "worker_id": "fleet-sweeper",
                "key": "labels_sync",
                "value": '{"synced":3}',
                "updated_at": "2026-12-03T00:00:00Z",
            },
            {
                "worker_id": "private-worker",
                "key": "private-key",
                "value": "same",
                "updated_at": "2026-12-04T00:00:00Z",
            },
        ]
        turso_rows = [
            {
                "worker_id": "private-worker",
                "key": "task:41",
                "value": '{"stage":"old"}',
                "updated_at": "2026-12-01T00:00:00Z",
            },
            {
                "worker_id": "fleet-sweeper",
                "key": "labels_sync",
                "value": '{"synced":3}',
                "updated_at": "2026-12-02T00:00:00Z",
            },
            {
                "worker_id": "private-worker",
                "key": "private-key",
                "value": "same",
                "updated_at": "2026-12-04T00:00:00Z",
            },
            {
                "worker_id": "turso-only-worker",
                "key": "gone",
                "value": "not emitted",
                "updated_at": "2026-12-01T00:00:00Z",
            },
        ]

        report = history.summarize_writer_history(d1_rows, turso_rows)

        self.assertEqual(
            {
                key: report[key]
                for key in (
                    "d1_rows",
                    "turso_rows",
                    "common_rows",
                    "d1_only_rows",
                    "turso_only_rows",
                    "exact_shared_rows",
                )
            },
            {
                "d1_rows": 3,
                "turso_rows": 4,
                "common_rows": 3,
                "d1_only_rows": 0,
                "turso_only_rows": 1,
                "exact_shared_rows": 1,
            },
        )
        self.assertEqual(
            report["writer_categories"]["task_checkpoint"],
            {
                "d1_newer": 1,
                "shared_rows": 1,
                "timestamp_equal": 0,
                "timestamp_mismatch": 1,
                "turso_newer": 0,
                "value_mismatch": 1,
            },
        )
        self.assertEqual(
            report["writer_categories"]["label_sync"],
            {
                "d1_newer": 1,
                "shared_rows": 1,
                "timestamp_equal": 0,
                "timestamp_mismatch": 1,
                "turso_newer": 0,
                "value_mismatch": 0,
            },
        )
        self.assertEqual(
            report["writer_categories"]["unclassified"]["timestamp_equal"], 1
        )

    def test_duplicate_and_bad_timestamp_errors_do_not_echo_private_data(self):
        duplicate = [
            {
                "worker_id": "private-worker",
                "key": "private-key",
                "value": "private-value",
                "updated_at": "2026-12-01T00:00:00Z",
            }
        ] * 2
        with self.assertRaises(history.WriterHistoryError) as caught:
            history.summarize_writer_history(duplicate, [])
        self.assertNotIn("private-worker", str(caught.exception))
        self.assertNotIn("private-value", str(caught.exception))

        malformed = [
            {
                "worker_id": "w",
                "key": "k",
                "value": "secret",
                "updated_at": "not-a-timestamp",
            }
        ]
        with self.assertRaises(history.WriterHistoryError):
            history.summarize_writer_history(malformed, [])

    def test_report_serialization_emits_aggregate_counts_only(self):
        d1_rows = [
            {
                "worker_id": "private-worker",
                "key": "task:88",
                "value": "private-json-value",
                "updated_at": "2026-12-01T00:00:00Z",
            }
        ]
        turso_rows = [
            {
                "worker_id": "private-worker",
                "key": "task:88",
                "value": "old-private-json-value",
                "updated_at": "2026-11-30T00:00:00Z",
            }
        ]
        responses = iter(
            [
                {"success": True, "result": [{"results": d1_rows}]},
                {
                    "results": [
                        {
                            "type": "ok",
                            "response": {
                                "result": {
                                    "rows": [
                                        [
                                            {"value": row[field]}
                                            for field in (
                                                "worker_id",
                                                "key",
                                                "value",
                                                "updated_at",
                                            )
                                        ]
                                        for row in turso_rows
                                    ]
                                }
                            },
                        }
                    ]
                },
            ]
        )

        report = history.build_report(
            secret_get=lambda _name: "private-token",
            post=lambda *_args: next(responses),
            checked_at="2026-12-13T00:00:00Z",
        )

        self.assertEqual(
            report["writer_categories"]["task_checkpoint"]["value_mismatch"], 1
        )
        serialized = json.dumps(report)
        for private in (
            "private-worker",
            "task:88",
            "private-json-value",
            "old-private-json-value",
            "private-token",
        ):
            self.assertNotIn(private, serialized)

    def test_usage_error_precedes_secret_lookup_and_network(self):
        secret_get, post = Mock(), Mock()
        stderr = io.StringIO()

        self.assertEqual(
            history.main(
                ["--unexpected"], secret_get=secret_get, post=post, stderr=stderr
            ),
            2,
        )
        secret_get.assert_not_called()
        post.assert_not_called()


if __name__ == "__main__":
    unittest.main()
