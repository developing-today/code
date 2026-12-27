"""Oracle: restored SQLite contents, not upload success."""

import gzip
import json
from pathlib import Path
import sqlite3
import tempfile
import unittest
from types import SimpleNamespace
from unittest.mock import patch
import hashlib
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "bin"))
import export_queue_snapshot_to_file as action
import fq_common


class SQLiteSource:
    def __init__(self, db):
        self.db = db

    def execute(self, sql, params=()):
        cur = self.db.execute(sql, params)
        return [c[0] for c in cur.description], cur.fetchall()


class SnapshotTests(unittest.TestCase):
    def test_restores_real_sqlite_and_keeps_data_out_of_manifest(self):
        with tempfile.TemporaryDirectory() as work, sqlite3.connect(":memory:") as db:
            db.executescript("""
                CREATE TABLE tasks (id INTEGER PRIMARY KEY, note TEXT);
                CREATE TABLE leases (task_id INTEGER REFERENCES tasks(id));
                CREATE TABLE events (task_id INTEGER REFERENCES tasks(id));
                INSERT INTO tasks VALUES (1, 'example private payload');
                INSERT INTO leases VALUES (1);
                INSERT INTO events VALUES (1);
            """)
            output = Path(work)
            record = action.snapshot(SQLiteSource(db), output, "2026-12-27T11:30:00Z")
            manifest = (output / "verified.json").read_text()
            self.assertEqual(json.loads(manifest), record)
            self.assertNotIn("example private payload", manifest)
            self.assertEqual(record["tables"], {"tasks": 1, "leases": 1, "events": 1})
            self.assertEqual(
                record["sha256"],
                hashlib.sha256((output / "queue.sql.gz").read_bytes()).hexdigest(),
            )
            self.assertFalse((output / "restore.sqlite3").exists())
            self.assertIn(
                "example private payload",
                gzip.open(output / "queue.sql.gz", "rt").read(),
            )

    def test_mismatched_restore_never_gets_commit_manifest(self):
        with tempfile.TemporaryDirectory() as work:
            output = Path(work)
            wrong = "CREATE TABLE tasks (id INTEGER); CREATE TABLE leases (id INTEGER); CREATE TABLE events (id INTEGER);"
            with patch.object(
                fq_common,
                "build_dump",
                return_value=(wrong, {"tasks": 1, "leases": 0, "events": 0}, []),
            ):
                with self.assertRaises(Exception):
                    action.snapshot(SimpleNamespace(), output, "2026-12-27T11:30:00Z")
            self.assertFalse((output / "verified.json").exists())


if __name__ == "__main__":
    unittest.main()
