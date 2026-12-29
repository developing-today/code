"""The retired archive is fixed-name/ID-bound and retains legacy metadata."""

import gzip
from pathlib import Path
import sqlite3
import tempfile
import unittest
from unittest.mock import Mock, patch
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "bin"))
import archive_retired_d1_to_file as archive
import fq_common


class ReadOnlySource:
    def __init__(self, db):
        self.db = db

    def execute(self, sql, params=()):
        if not sql.lstrip().upper().startswith("SELECT"):
            raise AssertionError("retired source only accepts reads")
        cur = self.db.execute(sql, params)
        return [c[0] for c in cur.description], cur.fetchall()


class RetiredTests(unittest.TestCase):
    fixture_id = "00000000-0000-0000-0000-000000000001"

    def test_confirmation_mismatch_never_opens_source(self):
        with tempfile.TemporaryDirectory() as work:
            output = Path(work) / "archive"
            d1 = Mock()
            d1.find_database.return_value = {
                "name": "fleet-queue-backup",
                "uuid": "00000000-0000-0000-0000-000000000002",
            }
            with self.assertRaises(RuntimeError):
                archive.export(d1, self.fixture_id, output)
            d1.find_database.assert_called_once_with("fleet-queue-backup")
            d1.query.assert_not_called()
            self.assertFalse(output.exists())

    def test_source_provenance_and_unique_rows_survive(self):
        with tempfile.TemporaryDirectory() as work, sqlite3.connect(":memory:") as db:
            output = Path(work) / "archive"
            db.executescript("""
                CREATE TABLE tasks (id INTEGER PRIMARY KEY);
                CREATE TABLE leases (id INTEGER);
                CREATE TABLE events (id INTEGER);
                CREATE TABLE __turso_internal_seq_tasks (seq INTEGER);
                CREATE TABLE __turso_internal_seq_events (seq INTEGER);
                CREATE TABLE _cf_KV (value TEXT);
                CREATE TABLE _fleet_queue_backup_meta (key TEXT PRIMARY KEY, value TEXT);
                INSERT INTO tasks VALUES (1);
                INSERT INTO __turso_internal_seq_tasks VALUES (99);
                INSERT INTO __turso_internal_seq_events VALUES (100);
                INSERT INTO _fleet_queue_backup_meta VALUES ('export','original provenance');
            """)
            d1 = Mock()
            d1.find_database.return_value = {
                "name": "fleet-queue-backup",
                "uuid": self.fixture_id,
            }
            with patch.object(
                fq_common, "D1SourceClient", return_value=ReadOnlySource(db)
            ) as source:
                record = archive.export(d1, self.fixture_id, output)
            source.assert_called_once_with(d1, self.fixture_id)
            self.assertEqual(record["source"], "fleet-queue-backup")
            self.assertEqual(record["source_database_id"], self.fixture_id)
            self.assertEqual(record["archive_scope"], "retired-d1")
            self.assertEqual(record["tables"]["__turso_internal_seq_tasks"], 1)
            self.assertEqual(record["tables"]["__turso_internal_seq_events"], 1)
            self.assertNotIn("_cf_KV", record["tables"])
            with sqlite3.connect(":memory:") as restored:
                with gzip.open(output / "queue.sql.gz", "rt") as f:
                    restored.executescript(f.read())
                self.assertEqual(
                    restored.execute(
                        "SELECT seq FROM __turso_internal_seq_tasks"
                    ).fetchone(),
                    (99,),
                )
                self.assertEqual(
                    restored.execute(
                        "SELECT value FROM _fleet_queue_backup_meta"
                    ).fetchone(),
                    ("original provenance",),
                )
            self.assertFalse((output / "restore.sqlite3").exists())


if __name__ == "__main__":
    unittest.main()
