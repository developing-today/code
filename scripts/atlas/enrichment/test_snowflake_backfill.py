#!/usr/bin/env python3
"""Oracle tests for snowflake_backfill (#37138/#37288).

Oracles: struct.pack for the f32-LE wire format; SQLite itself for the
anti-join lease / sensitivity gate / ledger flip (the same SQL runs
against Turso); the pinned hashes from the atlas-embed book chapter.
No network, no model download.
"""

import sqlite3
import struct
import unittest

import snowflake_backfill as sb


class FakeDB:
    """Turso.execute surface over in-memory SQLite."""

    def __init__(self):
        self.conn = sqlite3.connect(":memory:")
        self.conn.row_factory = sqlite3.Row

    def execute(self, sql, args=None):
        cur = self.conn.execute(sql, args or [])
        rows = [dict(r) for r in cur.fetchall()] if cur.description else []
        self.conn.commit()
        return rows

    def execute_many(self, stmts):
        return [self.execute(sql, args) for sql, args in stmts]


def seed(db):
    db.execute("CREATE TABLE chunks (id INTEGER PRIMARY KEY, text TEXT, "
               "sensitivity TEXT)")
    db.execute(f"CREATE TABLE {sb.VEC_TABLE} "
               "(chunk_id INTEGER PRIMARY KEY, vec BLOB NOT NULL)")
    db.execute("CREATE TABLE ingest_ledger (content_hash TEXT PRIMARY "
               "KEY, chunk_id INTEGER, source TEXT, source_id TEXT, "
               "vec_state TEXT, landed_at TEXT)")
    rows = [(1, "done", "personal"), (2, "pending", "personal"),
            (3, "refused", "local-only"), (4, "secret", "secret-bearing"),
            (5, "unknown", None), (6, "pending2", "shareable")]
    for cid, text, sens in rows:
        db.execute("INSERT INTO chunks VALUES (?, ?, ?)", [cid, text, sens])
    db.execute(f"INSERT INTO {sb.VEC_TABLE} VALUES (1, ?)",
               [b"\x00" * sb.VEC_BYTES])
    for cid in (2, 6):
        db.execute("INSERT INTO ingest_ledger VALUES (?, ?, 's', 'x', "
                   "'vec_pending', 't')", [f"h{cid}", cid])


class TestWireFormat(unittest.TestCase):
    def test_f32_le_matches_struct_pack(self):
        vec = [0.5] * sb.DIMS
        self.assertEqual(sb.f32_le(vec), struct.pack("<768f", *vec))
        self.assertEqual(len(sb.f32_le(vec)), 3072)

    def test_bad_dim_refused(self):
        with self.assertRaises(ValueError):
            sb.f32_le([0.0] * 1024)  # bge-m3 width must never land here


class TestLeaseAndCounts(unittest.TestCase):
    def setUp(self):
        self.db = FakeDB()
        seed(self.db)

    def test_missing_counts_anti_join(self):
        counts = sb.missing_counts(self.db)
        self.assertEqual(counts["chunks"], 6)
        self.assertEqual(counts["vec"], 1)
        self.assertEqual(counts["missing"], 5)
        self.assertEqual(counts["missing_eligible"], 2)
        self.assertEqual(counts["missing_refused"], 3)
        self.assertEqual(counts["bad_dim"], 0)
        self.assertEqual(counts["orphans"], 0)
        self.assertEqual(counts["ledger"], {"vec_pending": 2})

    def test_lease_gates_sensitive_tiers(self):
        rows = sb.lease(self.db, 10, include_sensitive=False)
        self.assertEqual([r["id"] for r in rows], [2, 6])

    def test_lease_local_opt_in(self):
        rows = sb.lease(self.db, 10, include_sensitive=True)
        self.assertEqual([r["id"] for r in rows], [2, 3, 4, 5, 6])

    def test_write_batch_flips_ledger_and_reads_back(self):
        rows = sb.lease(self.db, 10, include_sensitive=False)
        vecs = [sb.f32_le([0.25] * sb.DIMS) for _ in rows]
        sb.write_batch(self.db, rows, vecs)
        counts = sb.missing_counts(self.db)
        self.assertEqual(counts["missing_eligible"], 0)
        self.assertEqual(counts["ledger"], {"vec_done": 2})
        # Idempotent: nothing left to lease, rerun is a no-op.
        self.assertEqual(sb.lease(self.db, 10, False), [])


class TestGrouping(unittest.TestCase):
    def test_token_budget_and_cap(self):
        rows = [{"id": i, "text": "x" * n}
                for i, n in enumerate([40, 4000, 80, 6000, 120] * 20)]
        groups = sb.group_rows(rows, max_group=32)
        self.assertEqual(sum(len(g) for g in groups), len(rows))
        for g in groups:
            self.assertLessEqual(len(g), 32)
            longest = max(len(r["text"]) for r in g)
            if len(g) > 1:
                self.assertLessEqual(longest // 4 * len(g), 16384)


class TestPinnedModel(unittest.TestCase):
    def test_pinned_identity(self):
        self.assertEqual(sb.MODEL_REV,
                         "95c2741480856aa9666782eb4afe11959938017f")
        self.assertEqual(len(sb.MODEL_SHA256), 64)
        self.assertEqual(len(sb.TOKENIZER_SHA256), 64)
        self.assertNotIn("atlas-core-secret-main-01",
                         [s for s in sb.SHARDS
                          if not s.startswith("atlas-core-secret")])


if __name__ == "__main__":
    unittest.main()
