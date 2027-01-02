#!/usr/bin/env python3
"""Oracle tests for the messages(session_id) index migration.

Oracle: SQLite itself. Before the DDL the session lookup plan must
SCAN; after it must SEARCH USING INDEX idx_messages_session_id, and
re-applying must be a no-op (IF NOT EXISTS / check-first).
"""

import sqlite3
import unittest

from messages_session_index import (
    DDL,
    INDEX_NAME,
    apply_index,
    index_present,
    plan_detail,
    plan_uses_index,
)


class SqliteDb:
    """Adapt sqlite3 to the Turso execute() row-dict shape."""

    def __init__(self):
        self.conn = sqlite3.connect(":memory:")
        self.conn.execute(
            "CREATE TABLE messages (id TEXT PRIMARY KEY, session_id TEXT,"
            " role TEXT, text TEXT)"
        )
        self.conn.executemany(
            "INSERT INTO messages VALUES (?, ?, 'user', 'x')",
            [(f"m{i}", f"s{i % 50}") for i in range(5000)],
        )

    def execute(self, sql, args=None):
        cur = self.conn.execute(sql, args or [])
        if cur.description is None:
            return []
        cols = [c[0] for c in cur.description]
        return [dict(zip(cols, row)) for row in cur.fetchall()]


class TestMessagesSessionIndex(unittest.TestCase):
    def test_plan_scan_then_search(self):
        db = SqliteDb()
        self.assertFalse(index_present(db))
        before = plan_detail(db, "s7")
        self.assertIn("SCAN", before)
        self.assertFalse(plan_uses_index(before))
        self.assertEqual(apply_index(db), "created (attempt 1)")
        self.assertTrue(index_present(db))
        after = plan_detail(db, "s7")
        self.assertTrue(plan_uses_index(after), after)

    def test_idempotent(self):
        db = SqliteDb()
        apply_index(db)
        apply_index(db)  # IF NOT EXISTS: no error, still one index
        rows = db.execute(
            "SELECT name FROM sqlite_master WHERE type='index' AND name=?",
            [INDEX_NAME],
        )
        self.assertEqual(len(rows), 1)

    def test_ddl_shape(self):
        self.assertEqual(
            DDL,
            "CREATE INDEX IF NOT EXISTS idx_messages_session_id"
            " ON messages (session_id)",
        )


if __name__ == "__main__":
    unittest.main()
