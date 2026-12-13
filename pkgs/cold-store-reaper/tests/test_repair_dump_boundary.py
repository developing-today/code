#!/usr/bin/env python3
"""Regression coverage for #24338: candidate recognition boundary.

Invariant: the repair filter treats an ``INSERT INTO
sqlite_schema(...)`` line as a repair candidate only when the line
begins at a real top-level statement boundary. The same line inside
a previous statement's multiline TEXT literal is that statement's
data and must pass through byte-identical -- even when the line
after it resembles a top-level statement (the shape that used to
corrupt the stored TEXT: ``content='chunks'`` became
``content=''chunks''``).

Oracle: byte identity for the embedded-literal dumps, plus an
SQLite rebuild oracle -- source and filtered dumps load into fresh
databases whose user-visible rows and schema are identical. The
genuine mis-escaped schema repair at a real boundary is the
positive control: it must still be repaired.

Usage: python3 -m unittest tests.test_repair_dump_boundary
"""

import importlib.util
import io
import sqlite3
import sys
import unittest
from pathlib import Path

REPAIR = Path(__file__).resolve().parent.parent / "scripts" / "repair_dump.py"

# The issue's reproduction, verbatim: a double-quoted multiline
# TEXT value whose interior line begins with the schema-insert
# prefix and ends in `');`, followed by a top-level-looking line.
ISSUE_DUMP = (
    b"BEGIN TRANSACTION;\n"
    b"CREATE TABLE notes (id INTEGER, text TEXT);\n"
    b'INSERT INTO notes VALUES(1, "before\n'
    b"INSERT INTO sqlite_schema(type,name,tbl_name,rootpage,sql)"
    b' VALUES(""table"",""t"",""t"",0,\'CREATE VIRTUAL TABLE t'
    b" USING fts5(x, content='chunks')');\n"
    b"CREATE TABLE sample (x INTEGER);\n"
    b'after");\n'
    b"COMMIT;\n"
)

# The same shape with a single-quoted (standard dump) literal: as
# a real dump emits it, every quote of the embedded line is doubled
# inside the outer literal.
_INNER_LINE = (
    "INSERT INTO sqlite_schema(type,name,tbl_name,rootpage,sql)"
    " VALUES('table','t','t',0,'CREATE VIRTUAL TABLE t"
    " USING fts5(x, content='chunks')');"
)
_OUTER_TEXT = "before\n" + _INNER_LINE + "\nCREATE TABLE sample (x INTEGER);\nafter"
SINGLE_QUOTED_DUMP = (
    "BEGIN TRANSACTION;\n"
    "CREATE TABLE notes (id INTEGER, text TEXT);\n"
    "INSERT INTO notes VALUES(1, '" + _OUTER_TEXT.replace("'", "''") + "');\n"
    "COMMIT;\n"
).encode()

BROKEN = (
    b"INSERT INTO sqlite_schema(type,name,tbl_name,rootpage,sql)"
    b" VALUES('table','fts','fts',0,'CREATE VIRTUAL TABLE fts"
    b" USING fts5(text, content='chunks')');\n"
)
ESCAPED = BROKEN.replace(b"content='chunks'", b"content=''chunks''")


def load_module():
    spec = importlib.util.spec_from_file_location("repair_dump_under_test", REPAIR)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def run_filter(mod, data):
    old_stdin, old_stdout = sys.stdin, sys.stdout
    out = io.BytesIO()
    sys.stdin = type("FakeStd", (), {"buffer": io.BytesIO(data)})()
    sys.stdout = type("FakeStd", (), {"buffer": out})()
    try:
        mod.main()
    finally:
        sys.stdin, sys.stdout = old_stdin, old_stdout
    return out.getvalue()


def rebuild_rows(dump):
    con = sqlite3.connect(":memory:")
    try:
        con.executescript(dump.decode())
        notes = con.execute("SELECT id, text FROM notes ORDER BY id").fetchall()
        schema = con.execute(
            "SELECT type, name, sql FROM sqlite_schema ORDER BY name"
        ).fetchall()
        return notes, schema
    finally:
        con.close()


class TestRepairDumpBoundary(unittest.TestCase):
    def test_issue_dump_passes_byte_identical(self):
        mod = load_module()
        self.assertEqual(run_filter(mod, ISSUE_DUMP), ISSUE_DUMP)

    def test_single_quoted_literal_passes_byte_identical(self):
        mod = load_module()
        self.assertEqual(run_filter(mod, SINGLE_QUOTED_DUMP), SINGLE_QUOTED_DUMP)

    def test_sqlite_rebuild_oracle_identical(self):
        mod = load_module()
        for dump in (ISSUE_DUMP, SINGLE_QUOTED_DUMP):
            with self.subTest(dump=dump[:40]):
                self.assertEqual(
                    rebuild_rows(run_filter(mod, dump)), rebuild_rows(dump)
                )

    def test_genuine_schema_repair_still_repaired_after_literal(self):
        mod = load_module()
        data = ISSUE_DUMP + BROKEN
        self.assertEqual(run_filter(mod, data), ISSUE_DUMP + ESCAPED)


if __name__ == "__main__":
    unittest.main()
