"""Oracles for audit.py (#37138, lane 8/8).

- coverage oracle: stamped/eligible %, empty eligible set is 100%.
- stale oracle: superseded (task_version, schema_hash) is stale;
  unknown tasks are reported, never judged stale.
- token oracle: per-shard token map wins, fallback otherwise.
- violation oracle (fake DB): a record stamped on a local-only
  chunk counts as a violation; eligible stamps do not.
"""

import unittest
from datetime import datetime, timezone

import audit
import enrich


class CoverageOracle(unittest.TestCase):
    def test_coverage_pct(self):
        self.assertEqual(audit.coverage_pct(600, 533758), 0.1124)
        self.assertEqual(audit.coverage_pct(0, 0), 100.0)
        self.assertEqual(audit.coverage_pct(10, 10), 100.0)


class StaleOracle(unittest.TestCase):
    def test_stale_version(self):
        stamps = {enrich.TASK: (enrich.TASK_VERSION, enrich.SCHEMA_HASH)}
        self.assertFalse(
            audit.is_stale(enrich.TASK, enrich.TASK_VERSION, enrich.SCHEMA_HASH, stamps)
        )
        self.assertTrue(
            audit.is_stale(
                enrich.TASK, enrich.TASK_VERSION + 1, enrich.SCHEMA_HASH, stamps
            )
        )
        self.assertTrue(
            audit.is_stale(enrich.TASK, enrich.TASK_VERSION, "deadbeef", stamps)
        )
        self.assertFalse(audit.is_stale("other_task", 1, "x", stamps))


class TokenOracle(unittest.TestCase):
    def test_token_for(self):
        mapping = '{"shard-a": "tok-a"}'
        self.assertEqual(audit.token_for("shard-a", mapping, "fb"), "tok-a")
        self.assertEqual(audit.token_for("shard-b", mapping, "fb"), "fb")
        self.assertEqual(audit.token_for("shard-a", "not json", "fb"), "fb")
        self.assertEqual(audit.token_for("shard-a", "", "fb"), "fb")


class FakeDB:
    """Minimal Turso stand-in answering audit_shard's queries."""

    def execute(self, sql, args=None):
        s = " ".join(sql.split())
        if "GROUP BY sensitivity" in s:
            return [
                {"sensitivity": "personal", "n": 90},
                {"sensitivity": "local-only", "n": 10},
            ]
        if "sqlite_master" in s:
            return [{"name": "enrichment_records"}]
        if "GROUP BY task, task_version" in s:
            return [
                {
                    "task": "summary",
                    "task_version": 1,
                    "schema_hash": "x",
                    "model_id": "m",
                    "n": 5,
                    "hashes": 5,
                    "oldest": "2027-01-02T00:00:00+00:00",
                    "newest": "2027-01-02T01:00:00+00:00",
                }
            ]
        if "COUNT(DISTINCT e.content_hash)" in s:
            return [{"n": 4}]
        if "LEFT JOIN chunks" in s:
            return [{"n": 1}]  # one violation
        if "NOT EXISTS" in s:
            return [{"n": 0}]
        if "created_at <" in s:
            return [{"n": 0}]
        raise AssertionError(s)


class ViolationOracle(unittest.TestCase):
    def test_audit_shard_counts(self):
        report = audit.audit_shard(
            FakeDB(), "fake", 30, datetime(2027, 1, 2, tzinfo=timezone.utc)
        )
        self.assertEqual(report["chunks_total"], 100)
        self.assertEqual(report["eligible"], 90)
        self.assertEqual(report["ineligible"], 10)
        self.assertEqual(report["violations"], 1)
        task = report["tasks"]["summary"]
        self.assertEqual(task["stamped_eligible"], 4)
        self.assertEqual(task["unstamped_eligible"], 86)
        self.assertEqual(task["coverage_pct"], audit.coverage_pct(4, 90))


if __name__ == "__main__":
    unittest.main()
