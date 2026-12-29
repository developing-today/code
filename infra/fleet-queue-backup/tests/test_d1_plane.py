#!/usr/bin/env python3
"""CF-3 (#14943): the D1 -> D1 backup leg and its restore drill.

Oracle: real SQLite. The fake D1Client below is backed by in-memory
SQLite databases, so the D1 query API's SQL behaviour (sqlite_master
reads, quote() literal rendering, paged row reads) is exercised by
the same engine D1 runs, and the import is a real executescript of
the generated dump. What is faked is only the HTTP transport and the
database registry.

Run: python3 -I tests/test_d1_plane.py
"""

import os
import sqlite3
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "bin"))

import fq_common
import export_d1_to_d1
import restore_drill_d1


class FakeD1:
    """The slice of fq_common.D1Client the CF-3 tools use, over SQLite."""

    def __init__(self):
        import threading

        self.dbs = {}  # uuid -> {"name": str, "conn": sqlite3.Connection}
        self._lock = threading.Lock()
        self._seq = 0

    def _register(self, name):
        self._seq += 1
        uuid = f"fake-{self._seq}"
        self.dbs[uuid] = {
            "name": name,
            "conn": sqlite3.connect(":memory:", check_same_thread=False),
        }
        return {"name": name, "uuid": uuid}

    def find_database(self, name):
        for uuid, db in self.dbs.items():
            if db["name"] == name:
                return {"name": name, "uuid": uuid}
        return None

    def create_database(self, name):
        return self._register(name)

    def delete_database(self, db_id):
        self.dbs.pop(db_id, None)
        return {}

    def query(self, db_id, sql, params=()):
        with self._lock:
            cur = self.dbs[db_id]["conn"].execute(sql, list(params))
            cols = [d[0] for d in cur.description or []]
            return [dict(zip(cols, row)) for row in cur.fetchall()]

    def import_sql(self, db_id, sql_text):
        with self._lock:
            conn = self.dbs[db_id]["conn"]
            conn.executescript(sql_text)
            conn.commit()
        return {"status": "complete"}

    def read_meta(self, db_id):
        rows = self.query(
            db_id,
            f'SELECT value FROM "{fq_common.META_TABLE}" WHERE key = ?',
            ("export",),
        )
        if not rows:
            return None
        import json

        return json.loads(rows[0]["value"])

    def counts(self, db_id, names):
        out = {}
        for name in names:
            rows = self.query(db_id, f'SELECT count(*) AS n FROM "{name}"')
            out[name] = rows[0]["n"]
        return out


def _seed_live_plane(fake):
    db = fake.create_database(fq_common.LIVE_D1_NAME)
    conn = fake.dbs[db["uuid"]]["conn"]
    conn.executescript(
        """
        CREATE TABLE tasks (id INTEGER PRIMARY KEY, kind TEXT, payload TEXT);
        CREATE TABLE task_events (id INTEGER PRIMARY KEY, task_id INTEGER, note TEXT);
        CREATE INDEX idx_events_task ON task_events(task_id);
        INSERT INTO tasks VALUES (1, 'claim', 'it''s a payload'), (2, 'complete', NULL), (3, 'checkpoint', 'x');
        INSERT INTO task_events VALUES (1, 1, 'claimed'), (2, 1, 'done');
        """
    )
    conn.commit()
    return db


class D1PlaneTests(unittest.TestCase):
    def setUp(self):
        self.fake = FakeD1()
        _seed_live_plane(self.fake)

    def test_export_copies_live_d1_into_backup_d1(self):
        result = export_d1_to_d1.export_with_clients(
            self.fake, fq_common.LIVE_D1_NAME, fq_common.DEFAULT_D1_NAME, create=True
        )
        self.assertEqual(result["counts"], {"tasks": 3, "task_events": 2})
        backup = self.fake.find_database(fq_common.DEFAULT_D1_NAME)
        rows = self.fake.query(backup["uuid"], "SELECT payload FROM tasks WHERE id = 1")
        self.assertEqual(rows[0]["payload"], "it's a payload")

    def test_export_refuses_live_plane_as_its_own_target(self):
        with self.assertRaises(RuntimeError):
            export_d1_to_d1.export_with_clients(
                self.fake, fq_common.LIVE_D1_NAME, fq_common.LIVE_D1_NAME, create=True
            )

    def test_restore_drill_rebuilds_backup_into_scratch(self):
        export_d1_to_d1.export_with_clients(
            self.fake, fq_common.LIVE_D1_NAME, fq_common.DEFAULT_D1_NAME, create=True
        )
        result = restore_drill_d1.drill_with_clients(
            self.fake,
            fq_common.DEFAULT_D1_NAME,
            "fleet-queue-restore-drill",
            create_scratch=True,
            drop_scratch=True,
        )
        self.assertEqual(result["counts"], {"tasks": 3, "task_events": 2})
        self.assertTrue(result["dropped"])
        self.assertIsNone(self.fake.find_database("fleet-queue-restore-drill"))

    def test_protected_target_matrix(self):
        # Oracle: protected data must survive every combination of drill flags.
        live, backup = fq_common.LIVE_D1_NAME, fq_common.DEFAULT_D1_NAME
        export_d1_to_d1.export_with_clients(self.fake, live, backup, True)
        other = self.fake.create_database("other")
        self.fake.import_sql(other["uuid"], "CREATE TABLE keep_me(id INTEGER)")
        for target in (live, backup, "other"):
            for create in (False, True):
                for drop in (False, True):
                    with self.subTest(target=target, create=create, drop=drop):
                        with self.assertRaises(RuntimeError):
                            restore_drill_d1.drill_with_clients(
                                self.fake, backup, target, create, drop
                            )
                        self.assertIsNotNone(self.fake.find_database(target))
        with self.assertRaises(RuntimeError):
            export_d1_to_d1.export_with_clients(self.fake, backup, live, False)
        self.assertEqual(self.fake.counts(other["uuid"], ["keep_me"]), {"keep_me": 0})

    def test_empty_scratch_is_reusable_but_not_owned(self):
        live, backup = fq_common.LIVE_D1_NAME, fq_common.DEFAULT_D1_NAME
        export_d1_to_d1.export_with_clients(self.fake, live, backup, True)
        self.fake.create_database("empty")
        with self.assertRaisesRegex(RuntimeError, "pre-existing"):
            restore_drill_d1.drill_with_clients(self.fake, backup, "empty", True, True)
        result = restore_drill_d1.drill_with_clients(
            self.fake, backup, "empty", False, False
        )
        self.assertEqual(result["rows"], 5)

    def test_equal_counts_do_not_hide_a_racing_export(self):
        # Oracle: a changed generation invalidates count-only verification.
        live, backup = fq_common.LIVE_D1_NAME, fq_common.DEFAULT_D1_NAME
        export_d1_to_d1.export_with_clients(self.fake, live, backup, True)
        read = self.fake.read_meta
        calls = []

        def changed(db):
            meta = read(db)
            if calls:
                meta["exported_at"] = "changed"
            calls.append(db)
            return meta

        self.fake.read_meta = changed
        with self.assertRaisesRegex(RuntimeError, "changed during restore"):
            restore_drill_d1.drill_with_clients(self.fake, backup, "drill", True, False)
        self.assertIsNone(self.fake.find_database("drill"))

    def test_restore_drill_refuses_backup_as_its_own_scratch(self):
        with self.assertRaises(RuntimeError):
            restore_drill_d1.drill_with_clients(
                self.fake,
                fq_common.DEFAULT_D1_NAME,
                fq_common.DEFAULT_D1_NAME,
                create_scratch=True,
                drop_scratch=False,
            )

    def test_export_skips_turso_internal_bookkeeping(self):
        # Turso-internal tables ride along when the plane is seeded
        # from Turso; they are not queue user data and must never
        # enter the dump, the meta record, or the backup copy (#14943).
        live = self.fake.find_database(fq_common.LIVE_D1_NAME)
        conn = self.fake.dbs[live["uuid"]]["conn"]
        conn.execute("CREATE TABLE __turso_internal_seq_tasks (seq INTEGER)")
        conn.execute("INSERT INTO __turso_internal_seq_tasks VALUES (3)")
        conn.commit()
        result = export_d1_to_d1.export_with_clients(
            self.fake, fq_common.LIVE_D1_NAME, fq_common.DEFAULT_D1_NAME, create=True
        )
        self.assertEqual(result["counts"], {"tasks": 3, "task_events": 2})
        backup = self.fake.find_database(fq_common.DEFAULT_D1_NAME)
        rows = self.fake.query(
            backup["uuid"], "SELECT name FROM sqlite_master WHERE type = 'table'"
        )
        names = [row["name"] for row in rows]
        self.assertNotIn("__turso_internal_seq_tasks", names)

    def test_restore_drill_ignores_post_export_internal_tables(self):
        # Live failure signature, #14943 (2026-11-27): the backup gains
        # two one-row __turso_internal_seq_* tables after the export
        # (import side-effect / stale leftover), so a re-read
        # enumerates 34 tables against a 32-table export record while
        # every shared table matches exactly. The drill must verify
        # the faithful copy, not refuse it as smeared.
        export_d1_to_d1.export_with_clients(
            self.fake, fq_common.LIVE_D1_NAME, fq_common.DEFAULT_D1_NAME, create=True
        )
        backup = self.fake.find_database(fq_common.DEFAULT_D1_NAME)
        conn = self.fake.dbs[backup["uuid"]]["conn"]
        for table in (
            "__turso_internal_seq___turso_internal_autoincrement_github_issue_history",
            "__turso_internal_seq___turso_internal_autoincrement_github_label_history",
        ):
            conn.execute(f'CREATE TABLE "{table}" (seq INTEGER)')
            conn.execute(f'INSERT INTO "{table}" VALUES (1)')
        conn.commit()
        result = restore_drill_d1.drill_with_clients(
            self.fake,
            fq_common.DEFAULT_D1_NAME,
            "fleet-queue-restore-drill",
            create_scratch=True,
            drop_scratch=True,
        )
        self.assertEqual(result["counts"], {"tasks": 3, "task_events": 2})
        self.assertTrue(result["dropped"])
        self.assertIsNone(self.fake.find_database("fleet-queue-restore-drill"))

    def test_build_dump_parallel_matches_sequential(self):
        # Oracle: sequential build_dump on the same SQLite database.
        # Parallel workers finishing out of order must emit byte-identical SQL.
        import threading
        import time

        class ThreadSafeSource:
            def __init__(self, conn, workers):
                self._conn = conn
                self._lock = threading.Lock()
                self.page_rows = 2
                self.min_page_rows = 1
                self.parallel_workers = workers

            def execute(self, sql, args=()):
                if self.parallel_workers > 1 and '"tasks"' in sql and "quote(" in sql:
                    time.sleep(0.02)
                with self._lock:
                    cur = self._conn.execute(sql, list(args))
                    cols = [d[0] for d in cur.description or []]
                    return cols, cur.fetchall()

        conn = sqlite3.connect(":memory:", check_same_thread=False)
        conn.executescript(
            """
            CREATE TABLE tasks (id INTEGER PRIMARY KEY, kind TEXT, payload TEXT);
            CREATE TABLE task_events (id INTEGER PRIMARY KEY, task_id INTEGER, note TEXT);
            CREATE TABLE extra_meta (id INTEGER PRIMARY KEY, k TEXT, v TEXT);
            INSERT INTO tasks VALUES (1, 'a', '1'), (2, 'b', '2'), (3, 'c', '3');
            INSERT INTO task_events VALUES (1, 1, 'e1'), (2, 2, 'e2'), (3, 3, 'e3');
            INSERT INTO extra_meta VALUES (1, 'k1', 'v1');
            """
        )
        seq_dump, seq_counts, seq_splits = fq_common.build_dump(
            ThreadSafeSource(conn, workers=1), "2026-12-22T00:00:00Z"
        )
        par_dump, par_counts, par_splits = fq_common.build_dump(
            ThreadSafeSource(conn, workers=4), "2026-12-22T00:00:00Z"
        )
        self.assertEqual(par_dump, seq_dump)
        self.assertEqual(par_counts, seq_counts)
        self.assertEqual(par_splits, seq_splits)

    def test_read_table_quoted_halves_on_truncation_and_json_error(self):
        # Oracle: full row set 1..400 in SQLite order.
        # Simulated proxy truncates responses > 250 rows (IncompleteRead)
        # and sends partial JSON for pages > 100 rows (JSONDecodeError).
        import http.client
        import json
        import re

        conn = sqlite3.connect(":memory:")
        conn.execute("CREATE TABLE items (id INTEGER PRIMARY KEY, val TEXT)")
        conn.executemany(
            "INSERT INTO items VALUES (?, ?)", [(i, f"v-{i}") for i in range(1, 401)]
        )

        class TruncatingSource:
            page_rows = 1000
            min_page_rows = 100

            def __init__(self):
                self.limits_seen = []

            def execute(self, sql, args=()):
                m = re.search(r"LIMIT (\d+)", sql)
                if m:
                    lim = int(m.group(1))
                    if lim > 0:
                        self.limits_seen.append(lim)
                    if lim > 250:
                        raise http.client.IncompleteRead(b"cut", lim)
                    if lim > 100:
                        raise json.JSONDecodeError("truncated", "{", 1)
                cur = conn.execute(sql, list(args))
                cols = [d[0] for d in cur.description or []]
                return cols, cur.fetchall()

        src = TruncatingSource()
        rows = list(fq_common.read_table_quoted(src, "items", 2))
        self.assertEqual([r[0] for r in rows], [str(i) for i in range(1, 401)])
        # Halving steps: 1000 -> 500 -> 250 -> 125 -> 100, then stays at 100.
        self.assertEqual(src.limits_seen[:5], [1000, 500, 250, 125, 100])
        self.assertTrue(all(lim == 100 for lim in src.limits_seen[4:]))

    def test_d1_source_client_env_overrides(self):
        prev_rows = os.environ.get("FQ_D1_PAGE_ROWS")
        prev_workers = os.environ.get("FQ_D1_PARALLEL_WORKERS")
        try:
            os.environ["FQ_D1_PAGE_ROWS"] = "400"
            os.environ["FQ_D1_PARALLEL_WORKERS"] = "3"
            src = fq_common.D1SourceClient(self.fake, "fake-1")
            self.assertEqual(src.page_rows, 400)
            self.assertEqual(src.parallel_workers, 3)
            self.assertEqual(src.min_page_rows, 100)
        finally:
            if prev_rows is None:
                os.environ.pop("FQ_D1_PAGE_ROWS", None)
            else:
                os.environ["FQ_D1_PAGE_ROWS"] = prev_rows
            if prev_workers is None:
                os.environ.pop("FQ_D1_PARALLEL_WORKERS", None)
            else:
                os.environ["FQ_D1_PARALLEL_WORKERS"] = prev_workers

    def test_d1_source_client_defaults_to_single_worker(self):
        prev_workers = os.environ.pop("FQ_D1_PARALLEL_WORKERS", None)
        try:
            src = fq_common.D1SourceClient(self.fake, "fake-1")
            self.assertEqual(src.parallel_workers, 1)
        finally:
            if prev_workers is not None:
                os.environ["FQ_D1_PARALLEL_WORKERS"] = prev_workers

    def test_d1_client_retries_429_overload(self):
        calls = 0
        sleeps = []
        real_http_json = fq_common.http_json
        real_sleep = fq_common.time.sleep

        def fake_http_json(method, url, token, payload=None):
            nonlocal calls
            calls += 1
            if calls < 3:
                raise RuntimeError(
                    f'{method} {url} -> HTTP 429: {{"errors":[{{"code":7429,'
                    f'"message":"D1 DB is overloaded"}}]}}'
                )
            return {"success": True, "result": [{"results": [{"n": 1}]}]}

        fq_common.http_json = fake_http_json
        fq_common.time.sleep = lambda s: sleeps.append(s)
        try:
            client = fq_common.D1Client("tok", "acct")
            result = client.query("db-1", "SELECT 1 AS n")
        finally:
            fq_common.http_json = real_http_json
            fq_common.time.sleep = real_sleep

        self.assertEqual(result, [{"n": 1}])
        self.assertEqual(calls, 3)
        self.assertEqual(sleeps, [1, 2])

    def test_d1_client_does_not_retry_400(self):
        calls = 0
        sleeps = []
        real_http_json = fq_common.http_json
        real_sleep = fq_common.time.sleep

        def fake_http_json(method, url, token, payload=None):
            nonlocal calls
            calls += 1
            raise RuntimeError(f"{method} {url} -> HTTP 400: bad sql")

        fq_common.http_json = fake_http_json
        fq_common.time.sleep = lambda s: sleeps.append(s)
        try:
            client = fq_common.D1Client("tok", "acct")
            with self.assertRaises(RuntimeError):
                client.query("db-1", "BAD SQL")
        finally:
            fq_common.http_json = real_http_json
            fq_common.time.sleep = real_sleep

        self.assertEqual(calls, 1)
        self.assertEqual(sleeps, [])


if __name__ == "__main__":
    unittest.main()
