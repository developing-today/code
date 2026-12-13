"""Oracle: checkpoint identity deltas equal the mathematical key-set differences."""

import contextlib
import importlib.util
import io
from itertools import combinations
from pathlib import Path
import unittest
from unittest.mock import patch


SCRIPT = Path(__file__).resolve().parents[3] / "scripts" / "fleet" / "queue_checkpoint_identity.py"
SPEC = importlib.util.spec_from_file_location("queue_checkpoint_identity", SCRIPT)
IDENTITY = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(IDENTITY)


class CheckpointIdentityTest(unittest.TestCase):
    def test_exhaustive_small_sets_match_set_difference_oracle(self):
        universe = [("worker-a", "a"), ("worker-a", "b"), ("worker-b", "a"), ("worker-b", "b")]
        subsets = [
            set(choice)
            for size in range(len(universe) + 1)
            for choice in combinations(universe, size)
        ]
        for d1_keys in subsets:
            for turso_keys in subsets:
                with self.subTest(d1_size=len(d1_keys), turso_size=len(turso_keys)):
                    report = IDENTITY.summarize_keys(d1_keys, turso_keys)
                    common = d1_keys & turso_keys
                    self.assertEqual(
                        report,
                        {
                            "identity_columns": ["worker_id", "key"],
                            "d1_count": len(d1_keys),
                            "turso_count": len(turso_keys),
                            "common_count": len(common),
                            "d1_only_count": len(d1_keys - turso_keys),
                            "turso_only_count": len(turso_keys - d1_keys),
                        },
                    )
                    serialized = repr(report)
                    for worker_id, key in d1_keys | turso_keys:
                        self.assertNotIn(worker_id, serialized)
                        self.assertNotIn(key, serialized)

    def test_live_row_decoders_keep_only_the_composite_identity(self):
        d1_rows = IDENTITY._d1_keys(
            {"success": True, "result": [{"results": [{"worker_id": "w", "key": "k", "value": "private"}]}]}
        )
        turso_rows = IDENTITY._turso_keys(
            {"results": [{"type": "ok", "response": {"result": {"rows": [
                [{"type": "text", "value": "w"}, {"type": "text", "value": "k"}]
            ]}}}]}
        )
        self.assertEqual(d1_rows, [("w", "k")])
        self.assertEqual(turso_rows, [("w", "k")])
        self.assertEqual(IDENTITY.CHECKPOINT_QUERY, "SELECT worker_id, key FROM checkpoints ORDER BY worker_id, key")

    def test_duplicate_primary_keys_fail_closed(self):
        with self.assertRaisesRegex(ValueError, "duplicate checkpoint identity"):
            IDENTITY.summarize_keys(
                [("worker-a", "cursor"), ("worker-a", "cursor")], []
            )

    def test_extra_arguments_are_rejected_before_secret_or_network_access(self):
        with (
            patch.object(IDENTITY, "build_report") as build,
            contextlib.redirect_stderr(io.StringIO()),
        ):
            with self.assertRaises(SystemExit) as error:
                IDENTITY.main(["unexpected"])
        self.assertEqual(error.exception.code, 2)
        build.assert_not_called()


if __name__ == "__main__":
    unittest.main()
