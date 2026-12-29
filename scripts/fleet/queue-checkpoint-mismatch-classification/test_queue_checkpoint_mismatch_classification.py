"""Oracle: strict JSON semantics and UTC timestamp order classify mismatches."""

import contextlib
import importlib.util
import io
import itertools
import unittest
from pathlib import Path
from unittest.mock import patch

SCRIPT = Path(__file__).with_name("queue_checkpoint_mismatch_classification.py")
SPEC = importlib.util.spec_from_file_location("checkpoint_mismatch", SCRIPT)
CLASSIFIER = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CLASSIFIER)


class CheckpointMismatchClassificationTest(unittest.TestCase):
    def test_exhaustive_small_json_values_match_semantic_oracle(self):
        encoded_values = [
            "null",
            "true",
            "1",
            "1.0",
            '"x"',
            '"\\u0078"',
            "[1,2]",
            "[1, 2]",
            '{"a":1,"b":2}',
            '{"b":2,"a":1}',
            '{"a":1,"a":2}',
            "not-json",
        ]
        for left, right in itertools.product(encoded_values, repeat=2):
            expected, decodable = self._oracle(left, right)
            actual = CLASSIFIER.classify_json_values(left, right)
            with self.subTest(left=left, right=right):
                if not decodable:
                    self.assertEqual(actual, "unparseable")
                else:
                    self.assertEqual(
                        actual,
                        "semantically_equal" if expected else "semantically_different",
                    )

    def test_timestamp_order_uses_instants_not_string_order(self):
        self.assertEqual(
            CLASSIFIER.compare_timestamps(
                "2026-12-13T10:00:00-06:00", "2026-12-13T16:30:00Z"
            ),
            "d1_earlier",
        )
        self.assertEqual(
            CLASSIFIER.compare_timestamps(
                "2026-12-13T17:00:00+01:00", "2026-12-13T16:00:00Z"
            ),
            "equal",
        )
        self.assertEqual(
            CLASSIFIER.compare_timestamps("not-a-time", "2026-12-13T16:00:00Z"),
            "unparseable",
        )

    def test_summary_aggregates_only_mismatched_rows(self):
        d1 = [
            ("worker-a", "key-a", '{"a":1,"b":2}', "2026-12-13T10:00:00Z"),
            ("worker-b", "key-b", "1", "2026-12-13T10:00:00Z"),
            ("worker-c", "key-c", "[]", "2026-12-13T10:00:00Z"),
        ]
        turso = [
            ("worker-a", "key-a", '{"b":2, "a":1}', "2026-12-13T11:00:00Z"),
            ("worker-b", "key-b", "true", "2026-12-13T09:00:00Z"),
            ("worker-c", "key-c", "[]", "2026-12-13T10:00:00Z"),
        ]
        report = CLASSIFIER.summarize_mismatches(d1, turso)
        self.assertEqual(
            report,
            {
                "common_count": 3,
                "exact_row_equal_count": 1,
                "row_mismatch_count": 2,
                "value_json_semantically_equal_count": 1,
                "value_json_semantically_different_count": 1,
                "value_json_unparseable_count": 0,
                "d1_timestamp_earlier_count": 1,
                "d1_timestamp_later_count": 1,
                "timestamp_equal_count": 0,
                "timestamp_unparseable_count": 0,
            },
        )
        self.assertNotIn("worker", repr(report))
        self.assertNotIn("key-a", repr(report))
        self.assertNotIn("2026-12-13", repr(report))

    def test_cli_rejects_extra_arguments_before_network_or_secret_lookup(self):
        with (
            patch.object(CLASSIFIER, "build_report") as build,
            contextlib.redirect_stderr(io.StringIO()),
            self.assertRaises(SystemExit) as error,
        ):
            CLASSIFIER.main(["unexpected"])
        self.assertEqual(error.exception.code, 2)
        build.assert_not_called()

    def test_duplicate_checkpoint_identities_fail_closed(self):
        row = ("worker-a", "key-a", "{}", "2026-12-13T10:00:00Z")
        with self.assertRaisesRegex(ValueError, "duplicate checkpoint identity"):
            CLASSIFIER.summarize_mismatches([row, row], [])

    @staticmethod
    def _oracle(left, right):
        """Reference equality distinguishes JSON types and ignores object order."""
        import json
        from decimal import Decimal

        def pairs(items):
            result = {}
            for key, value in items:
                if key in result:
                    raise ValueError("duplicate object key")
                result[key] = value
            return result

        try:
            a = json.loads(
                left, parse_int=Decimal, parse_float=Decimal, object_pairs_hook=pairs
            )
            b = json.loads(
                right, parse_int=Decimal, parse_float=Decimal, object_pairs_hook=pairs
            )
        except (json.JSONDecodeError, ValueError):
            return False, False

        def same(x, y):
            if isinstance(x, dict) and isinstance(y, dict):
                return x.keys() == y.keys() and all(same(x[k], y[k]) for k in x)
            if isinstance(x, list) and isinstance(y, list):
                return len(x) == len(y) and all(same(l, r) for l, r in zip(x, y))
            if isinstance(x, Decimal) and isinstance(y, Decimal):
                return x == y
            return type(x) is type(y) and x == y

        return same(a, b), True


if __name__ == "__main__":
    unittest.main()
