"""Tests for queue_checkpoint_identity.py.

Oracle: Python tuple-set intersection and difference over the declared
composite primary key determine the exact identity counts; report serialization
must not reveal either key component or checkpoint values.
"""

import importlib.util
import io
import json
import unittest
from pathlib import Path
from unittest.mock import Mock

SCRIPT = Path(__file__).with_name("queue_checkpoint_identity.py")
SPEC = importlib.util.spec_from_file_location("queue_checkpoint_identity", SCRIPT)
identity = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(identity)


class CheckpointIdentityTests(unittest.TestCase):
    def test_exact_composite_key_overlap(self):
        d1_rows = [
            {"worker_id": "worker-a", "key": "cursor"},
            {"worker_id": "worker-a", "key": "progress"},
            {"worker_id": "worker-b", "key": "cursor"},
        ]
        turso_rows = [
            {"worker_id": "worker-a", "key": "cursor"},
            {"worker_id": "worker-c", "key": "cursor"},
        ]
        report = identity.summarize_checkpoint_rows(d1_rows, turso_rows)
        self.assertEqual(
            report,
            {
                "d1_rows": 3,
                "turso_rows": 2,
                "common_identities": 1,
                "d1_only_identities": 2,
                "turso_only_identities": 1,
            },
        )

    def test_set_algebra_matches_reference_for_all_small_composite_sets(self):
        universe = [("w1", "a"), ("w1", "b"), ("w2", "a")]
        subsets = [
            {value for bit, value in enumerate(universe) if mask & (1 << bit)}
            for mask in range(1 << len(universe))
        ]
        for d1_ids in subsets:
            for turso_ids in subsets:
                report = identity.summarize_checkpoint_rows(
                    [dict(worker_id=worker, key=key) for worker, key in d1_ids],
                    [dict(worker_id=worker, key=key) for worker, key in turso_ids],
                )
                self.assertEqual(
                    report["common_identities"], len(d1_ids & turso_ids)
                )
                self.assertEqual(
                    report["d1_only_identities"], len(d1_ids - turso_ids)
                )
                self.assertEqual(
                    report["turso_only_identities"], len(turso_ids - d1_ids)
                )

    def test_duplicate_or_malformed_identity_fails_without_echoing_values(self):
        duplicate = [
            {"worker_id": "private-worker", "key": "secret-key"},
            {"worker_id": "private-worker", "key": "secret-key"},
        ]
        with self.assertRaises(identity.CheckpointIdentityError) as caught:
            identity.summarize_checkpoint_rows(duplicate, [])
        self.assertNotIn("private-worker", str(caught.exception))
        self.assertNotIn("secret-key", str(caught.exception))
        with self.assertRaises(identity.CheckpointIdentityError):
            identity.summarize_checkpoint_rows([{"worker_id": 4, "key": "x"}], [])

    def test_usage_error_precedes_secret_lookup_and_network(self):
        secret_get, post = Mock(), Mock()
        stderr = io.StringIO()
        self.assertEqual(
            identity.main(
                ["--unexpected"],
                secret_get=secret_get,
                post=post,
                stderr=stderr,
            ),
            2,
        )
        secret_get.assert_not_called()
        post.assert_not_called()

    def test_report_contains_only_aggregate_counts(self):
        d1_rows = [{"worker_id": "private-worker", "key": "secret-key"}]
        turso_rows = []
        responses = iter(
            [
                {"success": True, "result": [{"results": d1_rows}]},
                {
                    "results": [
                        {
                            "type": "ok",
                            "response": {
                                "result": {
                                    "rows": [],
                                }
                            },
                        }
                    ]
                },
            ]
        )
        report = identity.build_report(
            secret_get=lambda _name: "in-memory-secret",
            post=lambda *_args: next(responses),
            checked_at="2026-12-13T00:00:00Z",
        )
        serialized = json.dumps(report)
        self.assertEqual(report["d1_only_identities"], 1)
        self.assertNotIn("private-worker", serialized)
        self.assertNotIn("secret-key", serialized)
        self.assertNotIn("in-memory-secret", serialized)


if __name__ == "__main__":
    unittest.main()
