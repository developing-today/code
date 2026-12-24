"""Tests for the aggregate-only checkpoint JSON shape report.

Oracle: the expected aggregate categories are hand-computed from the JSON
type and recursive object-key/array-element structure of the fixture pairs.
The serialized report must never contain checkpoint identities or values.
"""

import importlib.util
import io
import json
import unittest
from pathlib import Path
from unittest.mock import Mock

SCRIPT = Path(__file__).with_name("queue_checkpoint_json_shapes.py")
SPEC = importlib.util.spec_from_file_location("queue_checkpoint_json_shapes", SCRIPT)
shapes = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(shapes)


class CheckpointJsonShapeTests(unittest.TestCase):
    def test_aggregate_categories_match_hand_computed_fixture_oracle(self):
        d1_rows = [
            {
                "worker_id": "private-worker-a",
                "key": "secret-a",
                "value": '{"a":1,"b":[true]}',
            },
            {"worker_id": "private-worker-b", "key": "secret-b", "value": '{"a":1}'},
            {"worker_id": "private-worker-c", "key": "secret-c", "value": "[1,2]"},
            {"worker_id": "private-worker-d", "key": "secret-d", "value": "true"},
            {"worker_id": "private-worker-e", "key": "secret-e", "value": "{broken"},
        ]
        turso_rows = [
            {
                "worker_id": "private-worker-a",
                "key": "secret-a",
                "value": '{ "b" : [true], "a" : 1 }',
            },
            {
                "worker_id": "private-worker-b",
                "key": "secret-b",
                "value": '{"a":1.0,"c":null}',
            },
            {
                "worker_id": "private-worker-c",
                "key": "secret-c",
                "value": '[1,{"x":1}]',
            },
            {"worker_id": "private-worker-d", "key": "secret-d", "value": '"true"'},
            {
                "worker_id": "private-worker-e",
                "key": "secret-e",
                "value": "{also broken",
            },
        ]

        report = shapes.summarize_checkpoint_values(d1_rows, turso_rows)

        self.assertEqual(report["d1_rows"], 5)
        self.assertEqual(report["turso_rows"], 5)
        self.assertEqual(report["common_count"], 5)
        self.assertEqual(report["raw_value_equal_count"], 0)
        self.assertEqual(report["raw_value_mismatch_count"], 5)
        self.assertEqual(report["semantic_equal_count"], 1)
        self.assertEqual(report["semantic_different_count"], 3)
        self.assertEqual(report["json_unparseable_count"], 1)
        self.assertEqual(report["shape_equal_count"], 0)
        self.assertEqual(report["shape_changed_count"], 3)
        self.assertEqual(
            report["root_type_pairs"],
            {"array->array": 1, "boolean->string": 1, "object->object": 1},
        )
        self.assertEqual(
            report["object_key_set_relation"],
            {"same": 0, "d1_only": 0, "turso_only": 1, "both_differ": 0},
        )
        self.assertEqual(
            report["array_length_relation"],
            {"same": 1, "d1_longer": 0, "turso_longer": 0},
        )

    def test_json_object_key_order_and_number_spelling_are_semantically_equal(self):
        report = shapes.summarize_checkpoint_values(
            [{"worker_id": "w", "key": "k", "value": '{"a":1,"b":2}'}],
            [{"worker_id": "w", "key": "k", "value": '{ "b": 2.0, "a": 1.00 }'}],
        )

        self.assertEqual(report["semantic_equal_count"], 1)
        self.assertEqual(report["semantic_different_count"], 0)
        self.assertEqual(report["shape_equal_count"], 0)

    def test_duplicate_and_malformed_rows_fail_without_echoing_values(self):
        duplicate = [
            {
                "worker_id": "private-worker",
                "key": "private-key",
                "value": "secret-json",
            },
            {
                "worker_id": "private-worker",
                "key": "private-key",
                "value": "secret-json",
            },
        ]
        with self.assertRaises(shapes.JsonShapeError) as caught:
            shapes.summarize_checkpoint_values(duplicate, [])
        self.assertNotIn("private-worker", str(caught.exception))
        self.assertNotIn("secret-json", str(caught.exception))

        with self.assertRaises(shapes.JsonShapeError):
            shapes.summarize_checkpoint_values(
                [{"worker_id": "w", "key": "k", "value": 5}], []
            )

    def test_report_serialization_contains_only_aggregates(self):
        d1 = [
            {
                "worker_id": "private-worker",
                "key": "private-key",
                "value": '{"private_field":"private-value"}',
            }
        ]
        turso = [
            {
                "worker_id": "private-worker",
                "key": "private-key",
                "value": '{"private_field":"other-value"}',
            }
        ]
        responses = iter(
            [
                {"success": True, "result": [{"results": d1}]},
                {
                    "results": [
                        {
                            "type": "ok",
                            "response": {
                                "result": {
                                    "rows": [
                                        [
                                            {"value": row[field]}
                                            for field in ("worker_id", "key", "value")
                                        ]
                                        for row in turso
                                    ]
                                }
                            },
                        }
                    ]
                },
            ]
        )

        report = shapes.build_report(
            secret_get=lambda _name: "private-token",
            post=lambda *_args: next(responses),
            checked_at="2026-12-13T00:00:00Z",
        )

        self.assertEqual(report["semantic_different_count"], 1)
        serialized = json.dumps(report)
        for private in (
            "private-worker",
            "private-key",
            "private_field",
            "private-value",
            "other-value",
            "private-token",
        ):
            self.assertNotIn(private, serialized)

    def test_usage_error_precedes_secret_lookup_and_network(self):
        secret_get, post = Mock(), Mock()
        stderr = io.StringIO()

        self.assertEqual(
            shapes.main(
                ["--unexpected"], secret_get=secret_get, post=post, stderr=stderr
            ),
            2,
        )

        secret_get.assert_not_called()
        post.assert_not_called()


if __name__ == "__main__":
    unittest.main()
