#!/usr/bin/env python3
"""Oracle tests for the bge-m3 shadow backfill.

Oracles: struct.pack for the float32 LE blob contract, SQLite itself for
the eligibility anti-join (a rerun must be a no-op), and the shard map
document (29 scan shards, 28 internal + 1 secret) for coverage.
"""

import base64
import sqlite3
import struct
import unittest

import bge_m3_backfill as b


class SqliteDb:
    """Adapt sqlite3 to the Turso execute() row-dict shape."""

    def __init__(self):
        self.conn = sqlite3.connect(":memory:")
        self.conn.execute(
            "CREATE TABLE chunks (id INTEGER PRIMARY KEY,"
            " text TEXT, content_hash TEXT, sensitivity TEXT)"
        )
        self.conn.execute(
            "CREATE TABLE vec_bge_m3_1024_f32 (chunk_id INTEGER"
            " PRIMARY KEY, vec BLOB NOT NULL)"
        )
        self.conn.executemany(
            "INSERT INTO chunks VALUES (?, 'text', ?, ?)",
            [(i, f"h{i}", "personal" if i % 5 else "local-only") for i in range(1, 21)],
        )
        self.conn.commit()

    def execute(self, sql, args=None):
        cur = self.conn.execute(sql, args or [])
        if cur.description is None:
            self.conn.commit()
            return []
        cols = [c[0] for c in cur.description]
        return [dict(zip(cols, row)) for row in cur.fetchall()]


class TestVectorBlob(unittest.TestCase):
    def test_f32_le_length_and_roundtrip(self):
        vec = [0.5] * b.DIMS
        blob = b.f32_le(vec)
        self.assertEqual(len(blob), 4096)
        self.assertEqual(struct.unpack("<2f", blob[:8]), (0.5, 0.5))

    def test_bad_dim_refused(self):
        with self.assertRaises(ValueError):
            b.f32_le([0.0] * (b.DIMS - 1))

    def test_blob_arg_is_base64(self):
        blob = b"".join(struct.pack("<f", i) for i in range(3))
        arg = b.Turso._arg(blob)
        self.assertEqual(arg["type"], "blob")
        self.assertEqual(base64.b64decode(arg["base64"]), blob)


class TestEligibilityAntiJoin(unittest.TestCase):
    def test_only_personal_shareable_are_leased(self):
        db = SqliteDb()
        # ids 1..20; id%5==0 are local-only -> excluded.
        self.assertEqual(b.remaining(db), 16)

    def test_rerun_is_noop(self):
        db = SqliteDb()
        self.assertEqual(b.remaining(db), 16)
        db.execute(
            "INSERT INTO vec_bge_m3_1024_f32 (chunk_id, vec) VALUES"
            " (1, ?), (2, ?), (3, ?), (4, ?)",
            [b"x", b"x", b"x", b"x"],
        )
        self.assertEqual(b.remaining(db), 12)


class TestShardMap(unittest.TestCase):
    def test_29_shards_and_naming(self):
        self.assertEqual(len(b.SHARDS), 29)
        self.assertEqual(len(set(b.SHARDS)), 29)
        self.assertEqual(sum(s.endswith("-main-01") for s in b.SHARDS), 1)
        self.assertTrue(all(s.startswith("atlas-core-") for s in b.SHARDS))

    def test_eligible_sql_is_policy_allowlist(self):
        self.assertEqual(b.ELIGIBLE, "('personal','shareable')")
        for blocked in ("local-only", "secret-bearing", "private", "sensitive"):
            self.assertNotIn(blocked, b.ELIGIBLE)


class TestNeuronBudgetSlice(unittest.TestCase):
    def test_shadow_slice_is_1000(self):
        # Census F: shadow sample slice, not the old 3,000/day.
        self.assertEqual(b.MAX_NEURON_BUDGET, 1000.0)


if __name__ == "__main__":
    unittest.main()
