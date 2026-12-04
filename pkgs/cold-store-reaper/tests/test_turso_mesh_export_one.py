#!/usr/bin/env python3
"""Acceptance tests for the class-aware Turso mesh export wrapper.

Oracles:
- Fake-Curl inventory/token/dump logs show the selected class-B database
  alone reaches the token and dump endpoints, and the SQL/SQLite files
  match the export-turso mesh-output contract.
- The closed class-A name set is exhaustive: every member is rejected in
  class-B mode before the fake network is invoked.
- The class-A default still exports a class-A name, while path-safety and
  injected dump failures produce the expected result before any R2 write.
"""

import sqlite3
import subprocess
import unittest
from pathlib import Path

from test_export_turso import MESH_EXPORT_ONE, TestExportTursoArgv


class TestTursoMeshExportOne(unittest.TestCase):
    def setUp(self):
        # Reuse the existing fake curl/API and cold-store fixture. No live
        # Turso endpoint or credential is used by these tests.
        self.fixture = TestExportTursoArgv(
            "test_mesh_export_wrapper_routes_one_database_to_runner_outputs"
        )
        self.fixture.setUp()

    def tearDown(self):
        self.fixture.tearDown()

    def run_wrapper(self, args, extra_env=None):
        env = dict(self.fixture.env)
        if extra_env:
            env.update(extra_env)
        return subprocess.run(
            ["bash", str(MESH_EXPORT_ONE), *args],
            env=env,
            capture_output=True,
            text=True,
            timeout=60,
        )

    def test_class_b_name_writes_only_the_selected_runner_artifacts(self):
        root = self.fixture.capture.parent
        dump_out = root / "class-b.sql"
        sqlite_out = root / "class-b.db"
        env = {
            "STUB_DB_LIST": (
                '{"databases":['
                '{"Name":"general-5","Hostname":"general-5.example.test"},'
                '{"Name":"atlas","Hostname":"atlas.example.test"},'
                '{"Name":"fleet-queue","Hostname":"fleet-queue.example.test"}]}'
            )
        }
        result = self.run_wrapper(
            [
                "--class",
                "b",
                "--db",
                "general-5",
                "--dump",
                str(dump_out),
                "--sqlite",
                str(sqlite_out),
            ],
            extra_env=env,
        )

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("validated mesh artifacts ready", result.stdout)
        self.assertTrue(dump_out.is_file())
        self.assertTrue(sqlite_out.is_file())
        self.assertEqual(dump_out.read_text().splitlines()[-1], "COMMIT;")
        with sqlite3.connect(sqlite_out) as conn:
            self.assertEqual(conn.execute("SELECT count(*) FROM t").fetchone()[0], 1)
        self.assertFalse((self.fixture.capture / "cold-store.log").exists())

        argv_logs = [
            path.read_text()
            for path in sorted(self.fixture.capture.glob("argv-*.log"))
        ]
        self.assertEqual(len(argv_logs), 3)
        self.assertIn("/databases/general-5/auth/tokens", argv_logs[1])
        self.assertIn("dump.test/general-5/dump", argv_logs[2])
        self.assertFalse(any("/databases/atlas/" in log for log in argv_logs))
        self.assertFalse(any("/databases/fleet-queue/" in log for log in argv_logs))

    def test_class_a_default_mode_still_exports_class_a_database(self):
        root = self.fixture.capture.parent
        dump_out = root / "class-a.sql"
        sqlite_out = root / "class-a.db"
        result = self.run_wrapper(
            [
                "--db",
                "fleet-queue",
                "--dump",
                str(dump_out),
                "--sqlite",
                str(sqlite_out),
            ],
            extra_env={
                "STUB_DB_LIST": (
                    '{"databases":[{"Name":"fleet-queue",'
                    '"Hostname":"fleet-queue.example.test"}]}'
                )
            },
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(dump_out.is_file())
        self.assertTrue(sqlite_out.is_file())
        self.assertFalse((self.fixture.capture / "cold-store.log").exists())

    def test_output_overwrite_is_rejected_before_network(self):
        root = self.fixture.capture.parent
        dump_out = root / "already-exists.sql"
        dump_out.write_text("keep", encoding="utf-8")
        sqlite_out = root / "mesh.db"
        result = self.run_wrapper(
            [
                "--class",
                "b",
                "--db",
                "general-5",
                "--dump",
                str(dump_out),
                "--sqlite",
                str(sqlite_out),
            ]
        )
        self.assertEqual(result.returncode, 2)
        self.assertIn("refusing to overwrite", result.stderr)
        self.assertFalse((self.fixture.capture / "count").exists())
        self.assertEqual(dump_out.read_text(encoding="utf-8"), "keep")

    def test_class_b_dump_failure_is_reported_without_live_repository_writes(self):
        root = self.fixture.capture.parent
        dump_out = root / "failed.sql"
        sqlite_out = root / "failed.db"
        source = root / "truncated-dump.sql"
        source.write_text("BEGIN TRANSACTION;\nCREATE TABLE t (x INTEGER);\n")
        result = self.run_wrapper(
            [
                "--class",
                "b",
                "--db",
                "general-5",
                "--dump",
                str(dump_out),
                "--sqlite",
                str(sqlite_out),
            ],
            extra_env={"STUB_DUMP_BODY_FILE": str(source)},
        )
        self.assertEqual(result.returncode, 1)
        self.assertIn("general-5", result.stderr)
        self.assertFalse(dump_out.exists())
        self.assertFalse(sqlite_out.exists())
        self.assertFalse((self.fixture.capture / "cold-store.log").exists())

    def test_every_class_a_name_is_rejected_in_class_b_mode_before_network(self):
        for db in ("atlas", "fleet-platform", "fleet-queue"):
            with self.subTest(database=db):
                result = self.run_wrapper(
                    [
                        "--class",
                        "b",
                        "--db",
                        db,
                        "--dump",
                        "/tmp/unused-mesh.sql",
                        "--sqlite",
                        "/tmp/unused-mesh.db",
                    ]
                )
                self.assertEqual(result.returncode, 2)
                self.assertIn("class-A database", result.stderr)
                self.assertFalse((self.fixture.capture / "count").exists())

    def test_class_flag_contract_rejects_missing_duplicate_and_unknown_args(self):
        bad_args = [
            (["--class"], "--class requires a value"),
            (["--class", "b", "--class", "a"], "--class may be supplied only once"),
            (["--class", "b", "--unexpected"], "unexpected argument: --unexpected"),
        ]
        for args, message in bad_args:
            with self.subTest(args=args):
                result = self.run_wrapper(args)
                self.assertEqual(result.returncode, 2)
                self.assertIn(message, result.stderr)
                self.assertFalse((self.fixture.capture / "count").exists())


if __name__ == "__main__":
    unittest.main()
