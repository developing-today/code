"""Tests for aggregate lane-origin classification.

Oracle: exhaustive small-set partitioning; the disjoint origin classes must
sum to the D1-only set. A fake read path also checks SELECT-only queries and
that reports do not disclose keys or credentials.
"""

import importlib.util
import io
import itertools
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("queue_lane_origin.py")
SPEC = importlib.util.spec_from_file_location("queue_lane_origin", SCRIPT)
origin = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(origin)


class LaneOriginTests(unittest.TestCase):
    def test_classification_partitions_all_small_set_combinations(self):
        universe = {"lane-a", "lane-b", "lane-c"}
        subsets = [
            {value for bit, value in enumerate(sorted(universe)) if mask & (1 << bit)}
            for mask in range(1 << len(universe))
        ]
        for d1, turso, seeds, claimed in itertools.product(subsets, repeat=4):
            report = origin.classify_delta(d1, turso, seeds, claimed)
            delta = d1 - turso
            seed = delta & seeds
            claim = (delta - seed) & claimed
            no_claim = delta - seed - claim
            self.assertEqual(report["d1_only"], len(delta))
            self.assertEqual(report["migration_seed"], len(seed))
            self.assertEqual(report["claimed_event_seen"], len(claim))
            self.assertEqual(report["no_claim_event_seen"], len(no_claim))
            self.assertEqual(
                report["d1_only"],
                report["migration_seed"]
                + report["claimed_event_seen"]
                + report["no_claim_event_seen"],
            )

    def test_migration_seed_parser_reads_only_inserted_lane_keys(self):
        with tempfile.TemporaryDirectory() as temp_dir:
            path = Path(temp_dir) / "migration.sql"
            path.write_text(
                "insert into agent.lanes (lane_id, worker_id, queue, surface, source_ref) values\n"
                "  ('seed-a', 'worker-a', 'queue', 'surface', 'ref'),\n"
                "  ('seed-b', 'worker-b', 'queue', 'surface', 'ref');\n",
                encoding="utf-8",
            )
            self.assertEqual(origin.migration_seed_ids(path), {"seed-a", "seed-b"})

    def test_report_is_aggregate_only_and_uses_select_queries(self):
        calls = []
        d1_values = {"private-d1-only", "private-shared"}
        turso_values = {"private-shared"}
        event_values = {"private-d1-only"}

        def secret_get(name):
            return {
                origin.parity.base.D1_TOKEN_SECRET: "secret-d1",
                origin.parity.base.TURSO_TOKEN_SECRET: "secret-turso",
            }[name]

        def read_d1(sql, token, post):
            calls.append((sql, token))
            values = event_values if sql == origin.CLAIM_EVENT_QUERY else d1_values
            return [{"lane_id": value} for value in values]

        def read_turso(sql, token, post):
            calls.append((sql, token))
            return [[value] for value in turso_values]

        report = origin.build_report(
            secret_get=secret_get,
            read_d1=read_d1,
            read_turso=read_turso,
            checked_at="2026-12-13T14:00:00Z",
        )
        rendered = str(report)
        self.assertEqual(
            report["classification"],
            {
                "d1_only": 1,
                "migration_seed": 0,
                "claimed_event_seen": 1,
                "no_claim_event_seen": 0,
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
        code = origin.main(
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
