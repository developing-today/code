"""Tests for the read-only D1/Turso lane identity comparator.

Oracle: exhaustive set arithmetic over every pair of subsets of a small
universe; overlap and one-sided counts must partition each input set, while
reports must expose aggregate counts only and issue only SELECT queries.
"""

import importlib.util
import io
import itertools
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("queue_lane_parity.py")
SPEC = importlib.util.spec_from_file_location("queue_lane_parity", SCRIPT)
parity = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(parity)


class LaneIdentityTests(unittest.TestCase):
    def test_set_counts_match_exhaustive_small_set_oracle(self):
        universe = {"lane-a", "lane-b", "lane-c"}
        subsets = [
            {value for bit, value in enumerate(sorted(universe)) if mask & (1 << bit)}
            for mask in range(1 << len(universe))
        ]
        for d1, turso in itertools.product(subsets, repeat=2):
            with self.subTest(d1=d1, turso=turso):
                report = parity.compare_lane_ids(d1, turso)
                shared = d1 & turso
                self.assertEqual(report["d1_count"], len(d1))
                self.assertEqual(report["turso_count"], len(turso))
                self.assertEqual(report["overlap"], len(shared))
                self.assertEqual(report["d1_only"], len(d1 - turso))
                self.assertEqual(report["turso_only"], len(turso - d1))
                self.assertEqual(
                    report["d1_count"], report["overlap"] + report["d1_only"]
                )
                self.assertEqual(
                    report["turso_count"], report["overlap"] + report["turso_only"]
                )

    def test_report_queries_only_lane_keys_and_emits_aggregates(self):
        d1_calls = []
        turso_calls = []
        lane_values = {"private-lane-a", "private-lane-b"}

        def secret_get(name):
            return {
                parity.base.D1_TOKEN_SECRET: "secret-d1",
                parity.base.TURSO_TOKEN_SECRET: "secret-turso",
            }[name]

        def read_d1(sql, token, post):
            d1_calls.append((sql, token))
            return [{"lane_id": value} for value in lane_values]

        def read_turso(sql, token, post):
            turso_calls.append((sql, token))
            return [[value] for value in ("private-lane-b", "private-lane-c")]

        report = parity.build_report(
            secret_get=secret_get,
            read_d1=read_d1,
            read_turso=read_turso,
            checked_at="2026-12-13T12:00:00Z",
        )
        self.assertEqual(
            report["lane_ids"],
            {
                "d1_count": 2,
                "turso_count": 2,
                "overlap": 1,
                "d1_only": 1,
                "turso_only": 1,
            },
        )
        self.assertTrue(report["read_only"])
        self.assertEqual(report["checked_at"], "2026-12-13T12:00:00Z")
        self.assertNotIn("private-lane-a", str(report))
        self.assertNotIn("private-lane-c", str(report))
        self.assertNotIn("secret-d1", str(report))
        self.assertNotIn("secret-turso", str(report))
        self.assertEqual(len(d1_calls), 1)
        self.assertEqual(len(turso_calls), 1)
        for calls in (d1_calls, turso_calls):
            self.assertEqual(calls[0][0], parity.LANE_QUERY)
            self.assertTrue(calls[0][0].lstrip().upper().startswith("SELECT "))
        self.assertEqual(d1_calls[0][1], "secret-d1")
        self.assertEqual(turso_calls[0][1], "secret-turso")

    def test_unexpected_arguments_are_rejected_before_credentials_or_queries(self):
        calls = []

        def forbidden(*_args):
            calls.append("called")
            raise AssertionError("must not perform I/O")

        err = io.StringIO()
        code = parity.main(["--copy"], secret_get=forbidden, stderr=err)
        self.assertEqual(code, 2)
        self.assertIn("usage:", err.getvalue())
        self.assertEqual(calls, [])


if __name__ == "__main__":
    unittest.main()
