#!/usr/bin/env python3
"""Tests for scripts/paged_dump.py (#19455) against a loopback stand-in
for the libsql pipeline API backed by real SQLite.

Run:  python3 -m unittest discover -s pkgs/cold-store-reaper/tests -v
"""

import importlib.util
import http.client
import io
import os
import sqlite3
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import fake_pipeline

SCRIPT = HERE.parent / "scripts" / "paged_dump.py"
_spec = importlib.util.spec_from_file_location("paged_dump", SCRIPT)
paged_dump = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(paged_dump)

TOKEN = "fake-db-jwt-SECRET"
NO_PROXY = {"NO_PROXY": "127.0.0.1,localhost", "no_proxy": "127.0.0.1,localhost"}

SOURCE_SCHEMA = """
CREATE TABLE plain (id INTEGER PRIMARY KEY, label TEXT, score REAL, payload BLOB, note TEXT);
CREATE TABLE seq (id INTEGER PRIMARY KEY AUTOINCREMENT, v TEXT);
CREATE TABLE keyed (k TEXT PRIMARY KEY, v INTEGER) WITHOUT ROWID;
CREATE TABLE odd ("rowid" TEXT, "we""ird" INTEGER);
CREATE TABLE "space name" (a TEXT);
CREATE INDEX plain_label ON plain(label);
CREATE VIEW plain_view AS SELECT id, label FROM plain;
CREATE TRIGGER seq_touch AFTER INSERT ON seq BEGIN UPDATE plain SET note = 'touched' WHERE id = -1; END;
"""


def build_source(path, rows=12):
    conn = sqlite3.connect(path)
    conn.executescript(SOURCE_SCHEMA)
    for i in range(rows):
        conn.execute(
            "INSERT INTO plain VALUES (?, ?, ?, ?, ?)",
            (
                i * 3 + 1,
                f"it's row {i}\nwith a newline; and 'quotes'",
                i / 7,
                bytes([i, 0, 255]),
                None if i % 2 else "x",
            ),
        )
        conn.execute("INSERT INTO seq (v) VALUES (?)", (f"v{i}",))
        conn.execute("INSERT INTO keyed VALUES (?, ?)", (f"k{i:03d}", i))
        conn.execute("INSERT INTO odd VALUES (?, ?)", (f"r{i}", -(2**62) + i))
    conn.execute("DELETE FROM seq WHERE id = 3")
    conn.execute('INSERT INTO "space name" VALUES (?)', ("",))
    conn.commit()
    conn.close()


def table_contents(path):
    conn = sqlite3.connect(path)
    try:
        names = [
            r[0]
            for r in conn.execute(
                "SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name"
            )
        ]
        out = {}
        for name in names:
            quoted = '"' + name.replace('"', '""') + '"'
            out[name] = sorted(
                conn.execute(f"SELECT * FROM {quoted}").fetchall(), key=repr
            )
        schema = sorted(
            conn.execute("SELECT type, name, tbl_name FROM sqlite_schema").fetchall()
        )
        return out, schema
    finally:
        conn.close()


class PagedDumpTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.source = self.root / "source.db"
        build_source(self.source)
        self.server = fake_pipeline.start({"db1": str(self.source)}, TOKEN)
        self.base = self.server.base + "/db1"
        self.out = self.root / "dump.sql"
        patches = [
            mock.patch.dict(os.environ, NO_PROXY),
            # Small pages so every table spans several of them.
            mock.patch.object(paged_dump, "PAGE_ROWS", 5),
            mock.patch.object(paged_dump, "RETRY_BASE_DELAY_SECONDS", 0),
        ]
        for patch in patches:
            patch.start()
            self.addCleanup(patch.stop)

    def tearDown(self):
        self.server.shutdown()
        self.server.server_close()
        self.tmp.cleanup()

    def run_main(self, *extra, token=TOKEN, base=None):
        stdout, stderr = io.StringIO(), io.StringIO()
        with (
            mock.patch.object(sys, "stdout", stdout),
            mock.patch.object(sys, "stderr", stderr),
        ):
            rc = paged_dump.main(
                ["--base", base or self.base, "--out", str(self.out), *extra],
                stdin=io.StringIO(token + "\n"),
            )
        return rc, stdout.getvalue(), stderr.getvalue()

    def rebuild(self):
        rebuilt = self.root / "rebuilt.db"
        conn = sqlite3.connect(rebuilt)
        try:
            conn.executescript(self.out.read_text())
            self.assertEqual(conn.execute("PRAGMA integrity_check").fetchone()[0], "ok")
        finally:
            conn.close()
        return rebuilt

    def test_dump_rebuilds_every_table_row_and_schema_object(self):
        rc, stdout, stderr = self.run_main()
        self.assertEqual(rc, 0, stderr)
        self.assertIn("wrote 5 table(s)", stdout)
        text = self.out.read_text()
        self.assertTrue(
            text.startswith("PRAGMA foreign_keys=OFF;\nBEGIN TRANSACTION;\n")
        )
        self.assertEqual(text.splitlines()[-1], "COMMIT;")
        rebuilt = self.rebuild()
        self.assertEqual(table_contents(rebuilt), table_contents(self.source))
        conn = sqlite3.connect(rebuilt)
        try:
            # AUTOINCREMENT state carried: the next id continues, not reuses.
            conn.execute("INSERT INTO seq (v) VALUES ('next')")
            self.assertEqual(conn.execute("SELECT max(id) FROM seq").fetchone()[0], 13)
        finally:
            conn.close()

    def test_matches_the_sqlite3_dump_of_the_same_database(self):
        rc, _out, stderr = self.run_main()
        self.assertEqual(rc, 0, stderr)
        reference = self.root / "reference.db"
        src = sqlite3.connect(self.source)
        ref = sqlite3.connect(reference)
        try:
            ref.executescript("\n".join(src.iterdump()))
        finally:
            src.close()
            ref.close()
        self.assertEqual(table_contents(self.rebuild()), table_contents(reference))

    def test_transient_server_errors_are_retried_page_by_page(self):
        self.server.fail = lambda n: 503 if n % 2 else None
        rc, _out, stderr = self.run_main()
        self.assertEqual(rc, 0, stderr)
        self.assertEqual(table_contents(self.rebuild()), table_contents(self.source))

    def test_incomplete_http_response_is_retried_as_a_page_failure(self):
        client = paged_dump.LibsqlHttp(
            self.base, TOKEN, time.monotonic() + 30, sleep=lambda _delay: None
        )
        complete = {
            "results": [
                {
                    "type": "ok",
                    "response": {
                        "type": "execute",
                        "result": {
                            "cols": [{"name": "n"}],
                            "rows": [[{"type": "integer", "value": "42"}]],
                        },
                    },
                }
            ]
        }
        post = mock.Mock(
            side_effect=[http.client.IncompleteRead(b"partial", 16), complete]
        )
        with mock.patch.object(client, "_post", post):
            cols, rows = client.execute("SELECT 42")
        self.assertEqual(cols, ["n"])
        self.assertEqual(rows, [(42,)])
        self.assertEqual(post.call_count, 2)

    def test_page_row_limit_can_be_lowered_for_large_responses(self):
        with mock.patch.dict(os.environ, {"TURSO_PAGED_PAGE_ROWS": "2"}):
            rc, _stdout, stderr = self.run_main()
            self.assertEqual(rc, 0, stderr)
            self.assertEqual(paged_dump.PAGE_ROWS, 2)
        self.assertEqual(table_contents(self.rebuild()), table_contents(self.source))

    def test_incomplete_page_halves_its_row_limit_and_continues(self):
        class TruncatedPage(paged_dump.ExportError):
            pass

        class Client:
            def __init__(self):
                self.limits = []

            def execute(self, sql, args=()):
                if sql.endswith("LIMIT 0"):
                    return ["body"], []
                limit = int(sql.rsplit("LIMIT ", 1)[1].split()[0])
                self.limits.append(limit)
                if "ORDER BY _rowid_" in sql and "WHERE _rowid_" not in sql:
                    if limit == 5:
                        raise TruncatedPage("server closed a large page")
                    return ["_rowid_", "quote(body)"], [
                        (1, "'one'"),
                        (2, "'two'"),
                    ]
                if "WHERE _rowid_ > ?" in sql:
                    return ["_rowid_", "quote(body)"], [(3, "'three'")]
                if "OFFSET" in sql:
                    return ["quote(body)"], [
                        ("'one'",),
                        ("'two'",),
                        ("'three'",),
                    ]
                raise AssertionError(f"unexpected query: {sql}")

        client = Client()
        with mock.patch.object(
            paged_dump, "IncompletePageError", TruncatedPage, create=True
        ):
            rows = list(paged_dump.table_rows(client, "docs"))
        self.assertEqual(rows, [("'one'",), ("'two'",), ("'three'",)])
        self.assertEqual(client.limits, [5, 2, 2])

    def test_vector_shadow_data_is_rebuildable_from_the_base_vectors(self):
        index_sql = "CREATE INDEX vec_idx ON vec (libsql_vector_idx(value))"
        schema = [
            (
                "table",
                "vec",
                "vec",
                "CREATE TABLE vec (id INTEGER PRIMARY KEY, value TEXT)",
            ),
            (
                "table",
                "libsql_vector_meta_shadow",
                "libsql_vector_meta_shadow",
                "CREATE TABLE libsql_vector_meta_shadow (name TEXT PRIMARY KEY, metadata BLOB)",
            ),
            (
                "table",
                "vec_idx_shadow",
                "vec_idx_shadow",
                "CREATE TABLE vec_idx_shadow (index_key INTEGER PRIMARY KEY, data BLOB)",
            ),
            (
                "index",
                "vec_idx_shadow_idx",
                "vec_idx_shadow",
                "CREATE INDEX vec_idx_shadow_idx ON vec_idx_shadow (index_key)",
            ),
            ("index", "vec_idx", "vec", index_sql),
        ]

        class Client:
            tables = {
                "vec": (
                    "CREATE TABLE vec (id INTEGER PRIMARY KEY, value TEXT)",
                    ["id", "value"],
                    [(1, "1", "'one'"), (2, "2", "'two'")],
                ),
                "libsql_vector_meta_shadow": (
                    "CREATE TABLE libsql_vector_meta_shadow (name TEXT PRIMARY KEY, metadata BLOB)",
                    ["name", "metadata"],
                    [(1, "'vec_idx'", "X'01'")],
                ),
                "vec_idx_shadow": (
                    "CREATE TABLE vec_idx_shadow (index_key INTEGER PRIMARY KEY, data BLOB)",
                    ["index_key", "data"],
                    [(1, "1", "X'02'")],
                ),
            }

            def execute(self, sql, args=()):
                if sql.startswith(
                    "SELECT type, name, tbl_name, sql FROM sqlite_schema"
                ):
                    return ["type", "name", "tbl_name", "sql"], schema
                if sql.startswith("SELECT sql FROM sqlite_schema WHERE type = 'table'"):
                    return ["sql"], [(self.tables[args[0]][0],)]
                for name, (_ddl, columns, rows) in self.tables.items():
                    if f'FROM "{name}"' not in sql:
                        continue
                    if "LIMIT 0" in sql:
                        return columns, []
                    return [
                        "_rowid_",
                        *[f"quote({column})" for column in columns],
                    ], rows
                raise AssertionError(f"unexpected query: {sql}")

        dump_out = io.StringIO()
        paged_dump.write_dump(Client(), dump_out)
        dump = dump_out.getvalue()
        self.assertNotIn("vec_idx_shadow", dump)
        self.assertNotIn("libsql_vector_meta_shadow", dump)
        self.assertIn(index_sql, dump)

        filter_path = HERE.parent / "scripts" / "vector_index_dump.py"
        filtered = subprocess.run(
            [sys.executable, str(filter_path)],
            input=dump.encode(),
            capture_output=True,
            check=False,
        )
        self.assertEqual(filtered.returncode, 0, filtered.stderr.decode())
        with tempfile.TemporaryDirectory() as tmp:
            conn = sqlite3.connect(Path(tmp) / "rebuilt.db")
            try:
                conn.executescript(filtered.stdout.decode())
                self.assertEqual(
                    conn.execute("PRAGMA integrity_check").fetchone(), ("ok",)
                )
                self.assertEqual(
                    conn.execute("SELECT id, value FROM vec ORDER BY id").fetchall(),
                    [(1, "one"), (2, "two")],
                )
                self.assertEqual(
                    conn.execute(
                        "SELECT name, sql FROM cold_store_libsql_vector_indexes"
                    ).fetchall(),
                    [("vec_idx", index_sql + ";")],
                )
            finally:
                conn.close()

    def test_invalid_page_row_limit_fails_before_network_or_output(self):
        with (
            mock.patch.dict(os.environ, {"TURSO_PAGED_PAGE_ROWS": "0"}),
            mock.patch.object(sys, "stderr", io.StringIO()) as err,
        ):
            rc = paged_dump.main(
                ["--base", self.base, "--out", str(self.out)],
                stdin=io.StringIO(TOKEN + "\n"),
            )
        self.assertEqual(rc, 2)
        self.assertIn(
            "TURSO_PAGED_PAGE_ROWS must be a positive integer", err.getvalue()
        )
        self.assertEqual(self.server.requests, 0)
        self.assertFalse(self.out.exists())

    def test_a_page_that_keeps_failing_leaves_no_output(self):
        self.server.fail = lambda n: 502 if n > 8 else None
        rc, _out, stderr = self.run_main()
        self.assertEqual(rc, 1)
        self.assertIn("export failed", stderr)
        self.assertFalse(self.out.exists())

    def test_a_refused_token_fails_without_retrying(self):
        rc, _out, stderr = self.run_main(token="wrong-token")
        self.assertEqual(rc, 1)
        self.assertIn("HTTP 401", stderr)
        self.assertEqual(self.server.requests, 1)
        self.assertFalse(self.out.exists())

    def test_the_token_is_never_printed(self):
        self.server.fail = lambda n: 500 if n > 3 else None
        rc, stdout, stderr = self.run_main()
        self.assertEqual(rc, 1)
        self.assertNotIn(TOKEN, stdout + stderr)

    def test_external_content_fts5_table_rebuilds_from_its_content_table(self):
        source = self.root / "fts-source.db"
        conn = sqlite3.connect(source)
        try:
            conn.executescript(
                "CREATE TABLE chunks (id INTEGER PRIMARY KEY, text TEXT NOT NULL);"
                "CREATE VIRTUAL TABLE chunks_fts USING fts5("
                "text, content='chunks', content_rowid='id');"
            )
            conn.executemany(
                "INSERT INTO chunks VALUES (?, ?)",
                [(1, "alpha one"), (2, "beta two"), (3, "alpha three")],
            )
            conn.execute("INSERT INTO chunks_fts(chunks_fts) VALUES ('rebuild')")
            conn.commit()
        except sqlite3.OperationalError as exc:
            conn.close()
            if "no such module: fts5" in str(exc).lower():
                self.skipTest("this sqlite3 build has no fts5")
            raise
        conn.close()

        server = fake_pipeline.start({"fts": str(source)}, TOKEN)
        self.addCleanup(server.shutdown)
        self.addCleanup(server.server_close)
        rc, stdout, stderr = self.run_main(base=server.base + "/fts")
        self.assertEqual(rc, 0, stderr)
        self.assertIn("wrote ", stdout)
        dump = self.out.read_text()
        self.assertIn("CREATE VIRTUAL TABLE chunks_fts", dump)
        self.assertIn("USING fts5", dump)
        self.assertIn(
            'INSERT INTO "chunks_fts"("chunks_fts") VALUES(\'rebuild\');', dump
        )
        self.assertNotIn("CREATE TABLE 'chunks_fts_data'", dump)

        rebuilt = self.rebuild()
        conn = sqlite3.connect(rebuilt)
        try:
            self.assertEqual(
                conn.execute("SELECT id, text FROM chunks ORDER BY id").fetchall(),
                [(1, "alpha one"), (2, "beta two"), (3, "alpha three")],
            )
            self.assertEqual(
                conn.execute(
                    "SELECT rowid FROM chunks_fts WHERE chunks_fts MATCH 'alpha' ORDER BY rowid"
                ).fetchall(),
                [(1,), (3,)],
            )
        finally:
            conn.close()

    def test_refuses_to_overwrite_an_existing_output(self):
        self.out.write_text("keep me")
        rc, _out, stderr = self.run_main()
        self.assertEqual(rc, 2)
        self.assertIn("refusing to overwrite", stderr)
        self.assertEqual(self.out.read_text(), "keep me")
        self.assertEqual(self.server.requests, 0)

    def test_an_empty_token_is_a_usage_error(self):
        rc, _out, stderr = self.run_main(token="")
        self.assertEqual(rc, 2)
        self.assertIn("no database token", stderr)
        self.assertFalse(self.out.exists())


class SchemaRefusalTests(unittest.TestCase):
    """A schema stock sqlite3 cannot rebuild is refused, not half-written."""

    class Client:
        def __init__(self, schema):
            self.schema = schema

        def execute(self, sql, args=()):
            return ["type", "name", "tbl_name", "sql"], self.schema

    def test_virtual_table_is_refused(self):
        client = self.Client(
            [
                (
                    "table",
                    "docs",
                    "docs",
                    "CREATE VIRTUAL TABLE docs USING fts5(body, content='')",
                )
            ]
        )
        with self.assertRaises(paged_dump.Unsupported):
            paged_dump.read_schema(client)

    def test_libsql_vector_index_statement_is_retained_for_later_filtering(self):
        rows = [
            ("table", "emb", "emb", "CREATE TABLE emb (v F32_BLOB(3))"),
            (
                "index",
                "emb_idx",
                "emb",
                "CREATE INDEX emb_idx ON emb (libsql_vector_idx(v))",
            ),
        ]
        self.assertEqual(paged_dump.read_schema(self.Client(rows)), rows)

    def test_plain_schema_passes(self):
        client = self.Client([("table", "t", "t", "CREATE TABLE t (x)")])
        self.assertEqual(len(paged_dump.read_schema(client)), 1)

    def test_main_exits_3_and_writes_nothing_for_a_virtual_table(self):
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / "fts.db"
            conn = sqlite3.connect(source)
            try:
                conn.execute("CREATE VIRTUAL TABLE docs USING fts5(body, content='')")
            except sqlite3.OperationalError:
                conn.close()
                self.skipTest("this sqlite3 build has no fts5")
            conn.commit()
            conn.close()
            server = fake_pipeline.start({"fts": str(source)}, TOKEN)
            try:
                out = Path(tmp) / "dump.sql"
                with (
                    mock.patch.dict(os.environ, NO_PROXY),
                    mock.patch.object(sys, "stderr", io.StringIO()) as err,
                ):
                    rc = paged_dump.main(
                        ["--base", server.base + "/fts", "--out", str(out)],
                        stdin=io.StringIO(TOKEN + "\n"),
                    )
                self.assertEqual(rc, 3)
                self.assertIn("needs the /dump path", err.getvalue())
                self.assertFalse(out.exists())
            finally:
                server.shutdown()
                server.server_close()


if __name__ == "__main__":
    unittest.main()
