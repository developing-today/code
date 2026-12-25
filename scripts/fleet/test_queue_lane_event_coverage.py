"""Tests for aggregate D1-only lane event coverage.

Oracle: exhaustive small-set partitioning; claimed-event, other-event-only,
and no-event classes are disjoint and sum to the D1-only set. Fake reads verify
the report uses SELECT-only queries and omits keys and credentials.
"""

import importlib.util
import io
import itertools
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("queue_lane_event_coverage.py")
SPEC = importlib.util.spec_from_file_location("queue_lane_event_coverage", SCRIPT)
coverage = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(coverage)


class LaneEventCoverageTests(unittest.TestCase):
    def test_classification_partitions_all_small_set_combinations(self):
        universe = {"lane-a", "lane-b", "lane-c"}
        subsets = [
            {value for bit, value in enumerate(sorted(universe)) if mask & (1 << bit)}
            for mask in range(1 << len(universe))
        ]
        for d1, turso, claimed, other in itertools.product(subsets, repeat=4):
            refs = {(lane, "claimed") for lane in claimed} | {
                (lane, "checkpointed") for lane in other
            }
            result = coverage.classify_event_refs(d1, turso, refs)
            delta = d1 - turso
            expected_claimed = delta & claimed
            expected_other = (delta & (claimed | other)) - claimed
            expected_none = delta - claimed - other
            self.assertEqual(result["d1_only"], len(delta))
            self.assertEqual(result["claimed_event_seen"], len(expected_claimed))
            self.assertEqual(result["other_event_only"], len(expected_other))
            self.assertEqual(result["no_lane_event_seen"], len(expected_none))
            self.assertEqual(
                result["d1_only"],
                result["claimed_event_seen"]
                + result["other_event_only"]
                + result["no_lane_event_seen"],
            )

    def test_report_is_aggregate_only_and_uses_select_queries(self):
        calls = []
        d1_values = {"private-d1-only", "private-other-event", "private-shared"}
        turso_values = {"private-shared"}
        event_values = {
            ("private-d1-only", "claimed"),
            ("private-other-event", "checkpointed"),
        }

        def secret_get(name):
            return {
                coverage.parity.base.D1_TOKEN_SECRET: "secret-d1",
                coverage.parity.base.TURSO_TOKEN_SECRET: "secret-turso",
            }[name]

        def read_d1(sql, token, post):
            calls.append((sql, token))
            if sql == coverage.EVENT_LANE_QUERY:
                return [{"lane_id": lane, "kind": kind} for lane, kind in event_values]
            return [{"lane_id": lane} for lane in d1_values]

        def read_turso(sql, token, post):
            calls.append((sql, token))
            return [[lane] for lane in turso_values]

        report = coverage.build_report(
            secret_get=secret_get,
            read_d1=read_d1,
            read_turso=read_turso,
            checked_at="2026-12-13T15:00:00Z",
        )
        rendered = str(report)
        self.assertEqual(
            report["event_coverage"],
            {
                "d1_only": 2,
                "claimed_event_seen": 1,
                "other_event_only": 1,
                "no_lane_event_seen": 0,
            },
        )
        self.assertNotIn("private-", rendered)
        self.assertNotIn("secret-", rendered)
        self.assertEqual(len(calls), 3)
        self.assertTrue(
            all(sql.lstrip().upper().startswith("SELECT ") for sql, _ in calls)
        )
        self.assertTrue(report["read_only"])

    def test_unexpected_arguments_are_rejected_before_io(self):
        calls = []

        def forbidden(*_args):
            calls.append("called")
            raise AssertionError("must not perform I/O")

        err = io.StringIO()
        code = coverage.main(
            ["--copy"],
            secret_get=forbidden,
            read_d1=forbidden,
            read_turso=forbidden,
            stderr=err,
        )
        self.assertEqual(code, 2)
        self.assertIn("usage:", err.getvalue())
        self.assertEqual(calls, [])


if __name__ == "__main__":
    unittest.main()
