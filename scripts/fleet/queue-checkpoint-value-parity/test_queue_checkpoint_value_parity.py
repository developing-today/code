"""Oracle: aggregate checkpoint comparison equals exact row-map equality."""

import contextlib
import importlib.util
import io
import unittest
from pathlib import Path
from unittest.mock import patch

SCRIPT = Path(__file__).with_name("queue_checkpoint_value_parity.py")
SPEC = importlib.util.spec_from_file_location("queue_checkpoint_value_parity", SCRIPT)
PARITY = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(PARITY)


class CheckpointValueParityTest(unittest.TestCase):
    def test_exhaustive_small_maps_match_exact_tuple_oracle(self):
        keys = [("worker-a", "a"), ("worker-a", "b")]
        possible = []
        for first in [None, ("{}", "t1"), ('{"n":1}', "t2")]:
            for second in [None, ("{}", "t1"), ('{"n":1}', "t2")]:
                mapping = {}
                if first is not None:
                    mapping[keys[0]] = first
                if second is not None:
                    mapping[keys[1]] = second
                possible.append(mapping)
        for d1 in possible:
            for turso in possible:
                d1_rows = [
                    (worker, key, value, stamp)
                    for (worker, key), (value, stamp) in d1.items()
                ]
                turso_rows = [
                    (worker, key, value, stamp)
                    for (worker, key), (value, stamp) in turso.items()
                ]
                common = d1.keys() & turso.keys()
                exact = sum(d1[key] == turso[key] for key in common)
                values_equal = sum(d1[key][0] == turso[key][0] for key in common)
                timestamps_equal = sum(d1[key][1] == turso[key][1] for key in common)
                report = PARITY.summarize_rows(d1_rows, turso_rows)
                with self.subTest(d1=len(d1), turso=len(turso), common=len(common)):
                    self.assertEqual(report["d1_count"], len(d1))
                    self.assertEqual(report["turso_count"], len(turso))
                    self.assertEqual(report["common_count"], len(common))
                    self.assertEqual(
                        report["d1_only_count"], len(d1.keys() - turso.keys())
                    )
                    self.assertEqual(
                        report["turso_only_count"], len(turso.keys() - d1.keys())
                    )
                    self.assertEqual(report["full_row_equal_count"], exact)
                    self.assertEqual(report["value_equal_count"], values_equal)
                    self.assertEqual(report["updated_at_equal_count"], timestamps_equal)
                    serialized = repr(report)
                    for worker, key in d1.keys() | turso.keys():
                        self.assertNotIn(worker, serialized)
                        self.assertNotIn(key, serialized)
                    for value, stamp in [*d1.values(), *turso.values()]:
                        self.assertNotIn(value, serialized)
                        self.assertNotIn(stamp, serialized)

    def test_decoders_select_only_expected_fields(self):
        d1 = PARITY._d1_rows(
            {
                "success": True,
                "result": [
                    {
                        "results": [
                            {
                                "worker_id": "w",
                                "key": "k",
                                "value": "secret-value",
                                "updated_at": "secret-time",
                                "unrelated": "not selected",
                            }
                        ]
                    }
                ],
            }
        )
        turso = PARITY._turso_rows(
            {
                "results": [
                    {
                        "type": "ok",
                        "response": {
                            "result": {
                                "rows": [
                                    [
                                        *[
                                            {"type": "text", "value": value}
                                            for value in (
                                                "w",
                                                "k",
                                                "secret-value",
                                                "secret-time",
                                            )
                                        ]
                                    ]
                                ]
                            }
                        },
                    }
                ]
            }
        )
        self.assertEqual(d1, [("w", "k", "secret-value", "secret-time")])
        self.assertEqual(turso, d1)
        self.assertEqual(
            PARITY.CHECKPOINT_QUERY,
            "SELECT worker_id, key, value, updated_at FROM checkpoints ORDER BY worker_id, key",
        )

    def test_duplicate_identities_fail_closed(self):
        row = ("worker-a", "cursor", "{}", "t1")
        with self.assertRaisesRegex(ValueError, "duplicate checkpoint identity"):
            PARITY.summarize_rows([row, row], [])

    def test_cli_rejects_extra_arguments_before_secret_or_network_access(self):
        with (
            patch.object(PARITY, "build_report") as build,
            contextlib.redirect_stderr(io.StringIO()),
            self.assertRaises(SystemExit) as error,
        ):
            PARITY.main(["unexpected"])
        self.assertEqual(error.exception.code, 2)
        build.assert_not_called()


if __name__ == "__main__":
    unittest.main()
