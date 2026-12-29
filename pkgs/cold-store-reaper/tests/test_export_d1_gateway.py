"""Tests for scripts/export-d1-gateway.sh and scripts/d1-cf-dump.py.

Oracle: restore each generated gzip archive into SQLite, require
integrity_check=ok, and verify the fixture rows round-tripped exactly
— including a BLOB with NUL/0xFF bytes, an integer past the JSON
safe-integer limit (9007199254740993), a REAL, quoted text and a NULL.
The fake `cf` executes the exporter's SQL verbatim against a fixture
SQLite database and answers in cf's JSON shapes, so SQLite itself is
the rendering oracle end to end (the exporter only ever reads quote()
literals back). The fake also asserts the database was resolved by
name through `cf d1 list`.
"""

import gzip
import json
import os
import sqlite3
import stat
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
SCRIPT = ROOT / "pkgs/cold-store-reaper/scripts/export-d1-gateway.sh"

FAKE_CF = r"""#!/usr/bin/env python3
import json
import os
import sqlite3
import sys

CAPTURE = os.environ["STUB_CAPTURE_DIR"]
DB_ID = "00000000-1111-4222-8333-444444444444"
FIXTURE = os.path.join(CAPTURE, "fixture.db")


def ensure_fixture():
    if os.path.exists(FIXTURE):
        return
    conn = sqlite3.connect(FIXTURE)
    conn.executescript(
        "CREATE TABLE snapshot_marker (id INTEGER PRIMARY KEY AUTOINCREMENT, store TEXT NOT NULL);"
        "INSERT INTO snapshot_marker (store) VALUES ('fleet-platform');"
        "CREATE TABLE fidelity (id INTEGER PRIMARY KEY, b BLOB, big INTEGER, r REAL, t TEXT, n TEXT);"
        "INSERT INTO fidelity VALUES (1, X'00FF10C3A9', 9007199254740993, 1.5, 'it''s \"x\"', NULL);"
        "CREATE TABLE wr_pk (k TEXT PRIMARY KEY, v TEXT) WITHOUT ROWID;"
        "INSERT INTO wr_pk VALUES ('a', 'first'), ('b', 'second');"
    )
    conn.commit()
    conn.close()


def encode(value):
    # cf's JSON encoding of a raw value (blobs become byte arrays);
    # the exporter only reads quote() literals, which are TEXT.
    if isinstance(value, bytes):
        return list(value)
    return value


def main(argv):
    with open(os.path.join(CAPTURE, "cf.log"), "a") as log:
        log.write(" ".join(argv) + "\n")
    if os.environ.get("FAKE_CF_FAIL"):
        print("fake cf: forced failure", file=sys.stderr)
        return 1
    if argv[:2] == ["d1", "list"]:
        print(json.dumps([{"name": "fleet-platform", "uuid": DB_ID}]))
        return 0
    if argv[:2] in (["d1", "query"], ["d1", "raw"]) and len(argv) == 5 and argv[3] == "--sql":
        if argv[2] != DB_ID:
            print("fake cf: wrong database id", file=sys.stderr)
            return 1
        ensure_fixture()
        conn = sqlite3.connect(f"file:{FIXTURE}?mode=ro", uri=True)
        try:
            cur = conn.execute(argv[4])
            cols = [d[0] for d in cur.description] if cur.description else []
            rows = cur.fetchall()
        except sqlite3.Error as exc:
            print(f"fake cf: {exc}", file=sys.stderr)
            return 1
        finally:
            conn.close()
        if argv[1] == "query":
            results = [
                {cols[i]: encode(value) for i, value in enumerate(row)}
                for row in rows
            ]
            print(json.dumps([{"results": results, "success": True, "meta": {}}]))
        else:
            results = {
                "columns": cols,
                "rows": [[encode(v) for v in row] for row in rows],
            }
            print(json.dumps([{"results": results, "success": True, "meta": {}}]))
        return 0
    print(f"fake cf: unexpected argv: {argv}", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
"""

COLD_STORE = r"""#!/usr/bin/env bash
set -eu
[[ "$1" == put-backup && "$2" == d1 ]]
mkdir -p "${STUB_CAPTURE_DIR:?}/archives"
cp "$3" "${STUB_CAPTURE_DIR}/archives/$(basename "$3")"
basename "$3" >> "${STUB_CAPTURE_DIR}/cold-store.log"
"""


class TestExportD1Gateway(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        root = Path(self.tmp.name)
        self.capture = root / "capture"
        self.capture.mkdir()
        self.bin = root / "bin"
        self.bin.mkdir()
        self.cf = self.bin / "cf"
        self.cf.write_text(FAKE_CF)
        self.cf.chmod(self.cf.stat().st_mode | stat.S_IEXEC)
        self.cold_store = self.bin / "cold-store"
        self.cold_store.write_text(COLD_STORE)
        self.cold_store.chmod(self.cold_store.stat().st_mode | stat.S_IEXEC)
        self.env = {
            **os.environ,
            "PATH": f"{self.bin}:{os.environ.get('PATH', '')}",
            "CF_BIN": str(self.cf),
            "COLD_STORE_BIN": str(self.cold_store),
            "STUB_CAPTURE_DIR": str(self.capture),
        }

    def tearDown(self):
        self.tmp.cleanup()

    def run_script(self, env=None, args=()):
        return subprocess.run(
            ["bash", str(SCRIPT), *args],
            env=env or self.env,
            capture_output=True,
            text=True,
            timeout=120,
        )

    def test_gateway_database_is_uploaded_as_a_restorable_d1_archive(self):
        result = self.run_script()
        self.assertEqual(result.returncode, 0, result.stderr + result.stdout)
        cf_log = (self.capture / "cf.log").read_text().splitlines()
        self.assertEqual(cf_log[0], "d1 list")
        self.assertTrue(any(line.startswith("d1 query ") for line in cf_log))
        self.assertEqual(
            len((self.capture / "cold-store.log").read_text().splitlines()), 1
        )
        archives = sorted((self.capture / "archives").glob("*.db.gz"))
        self.assertEqual(len(archives), 1)
        archive = archives[0]
        self.assertEqual(
            archive.read_bytes()[4:8],
            b"\x00\x00\x00\x00",
            f"{archive.name}: gzip header mtime must be zeroed (gzip -n)",
        )
        with gzip.open(archive, "rb") as stream:
            image = stream.read()
        restored = self.capture / f"{archive.stem}.db"
        restored.write_bytes(image)
        conn = sqlite3.connect(f"file:{restored}?mode=ro", uri=True)
        try:
            self.assertEqual(
                conn.execute("PRAGMA integrity_check;").fetchone()[0], "ok"
            )
            self.assertEqual(
                conn.execute("SELECT store FROM snapshot_marker;").fetchall(),
                [("fleet-platform",)],
            )
            # The fidelity oracle: every value class quote() exists for.
            row = conn.execute(
                "SELECT b, big, r, t, n FROM fidelity WHERE id = 1;"
            ).fetchone()
            self.assertEqual(row[0], bytes.fromhex("00FF10C3A9"))
            self.assertEqual(row[1], 9007199254740993)
            self.assertEqual(row[2], 1.5)
            self.assertEqual(row[3], "it's \"x\"")
            self.assertIsNone(row[4])
            # WITHOUT ROWID tables take the OFFSET path and still land.
            self.assertEqual(
                conn.execute("SELECT k, v FROM wr_pk ORDER BY k;").fetchall(),
                [("a", "first"), ("b", "second")],
            )
        finally:
            conn.close()

    def test_failed_export_does_not_upload_a_backup(self):
        env = {**self.env, "FAKE_CF_FAIL": "1"}
        result = self.run_script(env=env)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("fleet-platform", result.stderr)
        self.assertTrue((self.capture / "cf.log").exists())
        self.assertFalse((self.capture / "archives").exists())

    def test_arguments_are_rejected_before_any_export_or_upload(self):
        result = self.run_script(args=("--unexpected",))
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("usage: takes no arguments", result.stderr)
        self.assertFalse((self.capture / "cf.log").exists())
        self.assertFalse((self.capture / "cold-store.log").exists())


if __name__ == "__main__":
    unittest.main()
