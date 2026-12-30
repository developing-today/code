"""Tests for the read-only placement_sessions D1/Turso key snapshot.

Oracle: exact handle-set intersection/differences, plus common-row scalar
mismatch counts, must match the reference fixture. Output must contain only
aggregate identities, never raw handles or session records.
"""

import importlib.util
import io
import itertools
import json
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("placement_sessions_parity.py")
SPEC = importlib.util.spec_from_file_location("placement_sessions_parity", SCRIPT)
parity = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(parity)


class CompareSessionsTests(unittest.TestCase):
    def test_key_sets_and_common_fields_match_reference_fixture(self):
        d1 = [
            {
                "handle": "fp-secret-a",
                "created_at": "2026-12-11T20:00:00Z",
                "state": "queued",
                "surface": "actions",
                "run_id": 123,
            },
            {
                "handle": "fp-secret-b",
                "created_at": "2026-12-12T09:00:00Z",
                "state": "done",
                "surface": "actions",
                "run_id": 124,
            },
            {
                "handle": "fp-secret-c",
                "created_at": "2026-12-12T10:00:00Z",
                "state": "queued",
                "surface": "laptop",
                "run_id": None,
            },
        ]
        turso = [
            ["fp-secret-a", "2026-12-11T20:00:00Z", "queued", "actions", "123"],
            ["fp-secret-b", "2026-12-12T09:00:00Z", "failed", "actions", "124"],
            ["fp-secret-old", "2026-11-01T00:00:00Z", "done", "actions", "900"],
        ]

        report = parity.compare_sessions(d1, turso)

        self.assertEqual(
            report,
            {
                "table": "placement_sessions",
                "d1_count": 3,
                "turso_count": 3,
                "common_handles": 2,
                "d1_only_handles": 1,
                "turso_only_handles": 1,
                "common_field_mismatches": {
                    "created_at": 0,
                    "state": 1,
                    "surface": 0,
                    "run_id": 0,
                },
                "one_sided_created_at": {
                    "d1_only": {"by_day": {"2026-12-12": 1}, "invalid": 0},
                    "turso_only": {"by_day": {"2026-11-01": 1}, "invalid": 0},
                },
            },
        )
        rendered = json.dumps(report)
        for secret_handle in (
            "fp-secret-a",
            "fp-secret-b",
            "fp-secret-c",
            "fp-secret-old",
        ):
            self.assertNotIn(secret_handle, rendered)

    def test_small_key_unions_match_set_algebra_oracle(self):
        keys = ("a", "b", "c")
        subsets = [
            {keys[index] for index in range(len(keys)) if mask & (1 << index)}
            for mask in range(1 << len(keys))
        ]
        for d1_keys, turso_keys in itertools.product(subsets, repeat=2):
            with self.subTest(d1=d1_keys, turso=turso_keys):
                d1 = [
                    {"handle": key, "created_at": "2026-12-12T00:00:00Z"}
                    for key in d1_keys
                ]
                turso = [
                    [key, "2026-12-12T00:00:00Z", None, None, None]
                    for key in turso_keys
                ]
                report = parity.compare_sessions(d1, turso)
                self.assertEqual(report["d1_count"], len(d1_keys))
                self.assertEqual(report["turso_count"], len(turso_keys))
                self.assertEqual(report["common_handles"], len(d1_keys & turso_keys))
                self.assertEqual(report["d1_only_handles"], len(d1_keys - turso_keys))
                self.assertEqual(
                    report["turso_only_handles"], len(turso_keys - d1_keys)
                )

    def test_build_report_uses_read_only_key_queries_and_emits_aggregates(self):
        secrets = {
            parity.D1_TOKEN_SECRET: "d1-fixture-token",
            parity.TURSO_TOKEN_SECRET: "turso-fixture-token",
        }
        reads = []

        def d1_read(sql, token, _post):
            reads.append(("d1", sql, token))
            return [
                {"handle": "d1-private-handle", "created_at": "2026-12-12T00:00:00Z"}
            ]

        def turso_read(sql, token, _post):
            reads.append(("turso", sql, token))
            return [["turso-private-handle", "2026-12-11T00:00:00Z", None, None, None]]

        report = parity.build_report(
            secret_get=secrets.__getitem__,
            d1_read=d1_read,
            turso_read=turso_read,
            checked_at="2026-12-13T00:00:00Z",
        )
        self.assertEqual(
            reads,
            [
                ("d1", parity.QUERY, "d1-fixture-token"),
                ("turso", parity.QUERY, "turso-fixture-token"),
            ],
        )
        self.assertTrue(parity.QUERY.startswith("SELECT "))
        rendered = json.dumps(report)
        self.assertNotIn("d1-private-handle", rendered)
        self.assertNotIn("turso-private-handle", rendered)
        self.assertNotIn("fixture-token", rendered)
        self.assertEqual(report["comparison"]["d1_only_handles"], 1)
        self.assertEqual(report["comparison"]["turso_only_handles"], 1)

    def test_snapshot_receipt_matches_count_and_privacy_oracles(self):
        receipt = (
            Path(__file__).resolve().parents[2]
            / "doc/evidence/2026-12-13_fleet-queue-placement-sessions-key-snapshot.json"
        )
        report = json.loads(receipt.read_text())
        comparison = report["comparison"]

        self.assertEqual(report["schema"], "fleet-placement-sessions-parity/v1")
        self.assertTrue(report["read_only"])
        self.assertEqual(
            comparison["d1_count"],
            comparison["common_handles"] + comparison["d1_only_handles"],
        )
        self.assertEqual(
            comparison["turso_count"],
            comparison["common_handles"] + comparison["turso_only_handles"],
        )
        for side in ("d1_only", "turso_only"):
            buckets = comparison["one_sided_created_at"][side]
            self.assertEqual(
                sum(buckets["by_day"].values()) + buckets["invalid"],
                comparison[f"{side}_handles"],
            )
        rendered = json.dumps(report)
        self.assertNotIn('"handle":', rendered)
        self.assertNotIn("fp-", rendered)
        self.assertNotIn("token", rendered.lower())

    def test_duplicate_or_malformed_handles_fail_closed(self):
        with self.assertRaises(parity.ParityError):
            parity.compare_sessions(
                [
                    {"handle": "duplicate", "created_at": "2026-12-12T00:00:00Z"},
                    {"handle": "duplicate", "created_at": "2026-12-12T00:00:00Z"},
                ],
                [],
            )
        with self.assertRaises(parity.ParityError):
            parity.compare_sessions(
                [{"handle": "", "created_at": "2026-12-12T00:00:00Z"}],
                [],
            )

    def test_cli_rejects_unexpected_arguments_before_io(self):
        calls = []

        def forbidden(*_args, **_kwargs):
            calls.append(True)
            raise AssertionError("I/O must not run for invalid arguments")

        err = io.StringIO()
        code = parity.main(
            ["--force"],
            secret_get=forbidden,
            d1_read=forbidden,
            turso_read=forbidden,
            stderr=err,
        )
        self.assertEqual(code, 2)
        self.assertIn("usage:", err.getvalue())
        self.assertEqual(calls, [])


if __name__ == "__main__":
    unittest.main()
