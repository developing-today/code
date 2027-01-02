"""Oracle tests for the Atlas dedup loop (#37138).

Hand-built chunk triples with known exact/near/distinct outcomes,
a fake store keyed by SQL shape, and the sensitivity rule: a
local-only chunk must never be leased, scored, or stamped hosted.
"""

import unittest

import dedup_loop as dl

NEAR_A = " ".join(f"w{i}" for i in range(60))
NEAR_B = " ".join(f"w{i}" for i in range(59)) + " changed"
DISTINCT = " ".join(f"other{i}" for i in range(60))


def chunk(cid, text, sensitivity="personal", content_hash=None):
    return {
        "id": cid,
        "content_hash": content_hash or f"h{cid}",
        "text": text,
        "sensitivity": sensitivity,
    }


class FakeDB:
    """In-memory store: chunks + state/decisions/runs insert logs."""

    def __init__(self, chunks):
        self.chunks = chunks
        self.stamped = set()
        self.decisions = {}
        self.runs = []
        self.sql_seen = []

    def execute(self, sql, args=None):
        args = args or []
        self.sql_seen.append(sql)
        if sql.startswith("CREATE TABLE"):
            return []
        if "GROUP BY sensitivity" in sql:
            out = {}
            for c in self.chunks:
                out[c["sensitivity"]] = out.get(c["sensitivity"], 0) + 1
            return [{"sensitivity": k, "n": v} for k, v in out.items()]
        if "FROM atlas_dedup_state" in sql and "COUNT" in sql:
            return [{"n": len(self.stamped)}]
        if "FROM atlas_dedup_decisions" in sql and "COUNT" in sql:
            out = {}
            for d in self.decisions.values():
                out[d] = out.get(d, 0) + 1
            return [{"decision": k, "n": v} for k, v in out.items()]
        if "NOT EXISTS" in sql:  # lease
            cursor, _ver, limit = args
            rows = [
                c
                for c in sorted(self.chunks, key=lambda c: c["id"])
                if c["sensitivity"] in ("shareable", "personal")
                and c["id"] > cursor
                and c["id"] not in self.stamped
            ]
            return rows[:limit]
        if "id < ?" in sql:  # context
            before, limit = args
            rows = [
                c
                for c in sorted(self.chunks, key=lambda c: -c["id"])
                if c["sensitivity"] in ("shareable", "personal") and c["id"] < before
            ]
            return rows[:limit]
        if "INSERT OR IGNORE INTO atlas_dedup_decisions" in sql:
            inserted = []
            width = len(dl.DECISION_COLS)
            for i in range(0, len(args), width):
                row = args[i : i + width]
                key = (row[0], row[1], row[2])
                if key not in self.decisions:
                    self.decisions[key] = row[3]
                    inserted.append({"duplicate_id": row[2]})
            return inserted
        if "INSERT OR IGNORE INTO atlas_dedup_state" in sql:
            inserted = []
            width = len(dl.STATE_COLS)
            for i in range(0, len(args), width):
                cid = args[i + 1]
                if cid not in self.stamped:
                    self.stamped.add(cid)
                    inserted.append({"chunk_id": cid})
            return inserted
        if "INSERT OR IGNORE INTO atlas_dedup_runs" in sql:
            self.runs.append(args)
            return []
        raise AssertionError(f"unexpected SQL: {sql[:120]}")


class DedupLoopTests(unittest.TestCase):
    def setUp(self):
        self.db = FakeDB(
            [
                chunk(1, NEAR_A),
                chunk(2, NEAR_A, content_hash="h1"),  # exact dup of 1
                chunk(3, NEAR_B),  # near dup
                chunk(4, DISTINCT),
                chunk(5, NEAR_A, sensitivity="local-only"),  # never hosted
                chunk(6, "", sensitivity="personal"),  # empty: stamp only
                chunk(7, NEAR_A, sensitivity="secret"),  # never hosted
            ]
        )

    def test_run_scores_stamps_and_excludes_secret_tiers(self):
        report = dl.run_batch(self.db, max_chunks=100, context=0, dry_run=False)
        self.assertEqual(report["scanned"], 5)  # ids 1,2,3,4,6
        self.assertEqual(report["skipped_empty"], 1)
        self.assertEqual(report["exact_dups"], 1)
        self.assertEqual(report["near_dups"], 1)
        self.assertEqual(report["stamped"], 5)
        self.assertEqual(report["remaining"], 0)
        self.assertEqual(report["cost_usd"], 0.0)
        self.assertNotIn(5, self.db.stamped)
        self.assertNotIn(7, self.db.stamped)
        for _ver, canonical, duplicate in self.db.decisions:
            self.assertNotIn(5, (canonical, duplicate))
            self.assertNotIn(7, (canonical, duplicate))

    def test_rerun_is_idempotent_and_resumes(self):
        dl.run_batch(self.db, max_chunks=2, context=0, dry_run=False)
        second = dl.run_batch(self.db, max_chunks=100, context=5, dry_run=False)
        # Context (ids 1-2) catches the near-dup across the boundary.
        self.assertEqual(second["scanned"], 3)
        self.assertEqual(second["remaining"], 0)
        third = dl.run_batch(self.db, max_chunks=100, context=5, dry_run=False)
        self.assertEqual(third["scanned"], 0)
        self.assertEqual(third["new_decisions"], 0)

    def test_lease_sql_never_selects_secret_tiers(self):
        dl.run_batch(self.db, max_chunks=100, context=5, dry_run=False)
        lease_sql = [s for s in self.db.sql_seen if "NOT EXISTS (SELECT" in s]
        self.assertTrue(lease_sql)
        for sql in lease_sql:
            self.assertIn("shareable", sql)
            self.assertIn("personal", sql)
            self.assertNotIn("local-only", sql)
            self.assertNotIn("'secret'", sql)

    def test_filter_decisions_drops_context_only_pairs(self):
        decisions = [
            {"canonical_id": 1, "duplicate_id": 2},
            {"canonical_id": 1, "duplicate_id": 9},
        ]
        self.assertEqual(
            dl.filter_decisions(decisions, {9}),
            [{"canonical_id": 1, "duplicate_id": 9}],
        )

    def test_build_insert_shape(self):
        sql, args = dl.build_insert("t", ["a", "b"], [[1, 2], [3, 4]], "a")
        self.assertEqual(
            sql, "INSERT OR IGNORE INTO t (a,b) VALUES (?,?),(?,?) RETURNING a"
        )
        self.assertEqual(args, [1, 2, 3, 4])

    def test_caps_validated(self):
        with self.assertRaises(SystemExit):
            dl.main(["run", "--max-chunks", "100001"])
        with self.assertRaises(SystemExit):
            dl.main(["run", "--context", "20001"])


if __name__ == "__main__":
    unittest.main()
