#!/usr/bin/env python3
"""Oracle: synthetic canonical store + locations config with known gaps.

Pins the 2027-01-02 failure shape: a configured source whose root is
missing must be a loud gap (exit 1), never a silent zero.
"""

import json
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / "ingest_source_audit.py"
NOW = "2027-01-02T09:00:00Z"


class IngestSourceAuditTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory(prefix="atlas-audit-fixture-")
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.db = self.root / "atlas.db"
        con = sqlite3.connect(self.db)
        con.executescript(
            "CREATE TABLE sessions(id TEXT PRIMARY KEY, client TEXT, title TEXT,"
            " created_at TEXT, source_path TEXT);"
            "CREATE TABLE messages(id TEXT PRIMARY KEY, session_id TEXT, seq INTEGER,"
            " role TEXT, ts TEXT, text TEXT, content_hash TEXT);"
            "CREATE TABLE chunks(id INTEGER PRIMARY KEY, message_id TEXT,"
            " chunk_idx INTEGER, text TEXT, content_hash TEXT UNIQUE);"
        )
        con.executemany(
            "INSERT INTO sessions VALUES (?,?,?,?,?)",
            [
                ("opencode:1", "opencode", None, "2027-01-02T08:00:00Z", "x"),
                ("codex:1", "codex", None, "2026-12-20T08:00:00Z", "x"),
                ("muse:1", "muse", None, "2026-11-01T08:00:00Z", "x"),
            ],
        )
        con.execute(
            "INSERT INTO messages VALUES ('m1','opencode:1',0,'user',NULL,'hi','h')"
        )
        con.execute("INSERT INTO chunks VALUES (1,'m1',0,'hi','h')")
        con.commit()
        con.close()
        for name in ("opencode", "codex", "claude-code"):
            (self.root / name).mkdir()

    def run_audit(self, roots, expected_code):
        config = self.root / "locations.json"
        config.write_text(json.dumps({"laptop": roots}))
        result = subprocess.run(
            [
                sys.executable,
                str(SCRIPT),
                "--db",
                str(self.db),
                "--config",
                str(config),
                "--machine",
                "laptop",
                "--max-age-days",
                "7",
                "--now",
                NOW,
            ],
            capture_output=True,
            text=True,
            timeout=60,
            check=False,
        )
        self.assertNotIn(str(self.root), result.stdout + result.stderr)
        self.assertEqual(
            result.returncode, expected_code, result.stdout + result.stderr
        )
        return json.loads(result.stdout)

    def test_missing_root_and_stale_and_empty_are_gaps(self):
        report = self.run_audit(
            {
                "opencode": str(self.root / "opencode"),
                "codex": str(self.root / "codex"),
                "claude-code": str(self.root / "claude-code"),
                "copilot": str(self.root / "absent"),
            },
            expected_code=1,
        )
        status = {s["client"]: s["status"] for s in report["sources"]}
        self.assertEqual(status["opencode"], "ok")
        self.assertEqual(status["codex"], "stale")
        self.assertEqual(status["claude-code"], "no_sessions")
        self.assertEqual(status["copilot"], "missing_root")
        self.assertEqual(report["gaps"], 3)
        self.assertEqual(report["totals"], {"sessions": 3, "messages": 1, "chunks": 1})
        self.assertEqual(
            [u["client"] for u in report["unconfigured_clients"]], ["muse"]
        )

    def test_all_fresh_exits_zero(self):
        report = self.run_audit(
            {"opencode": str(self.root / "opencode")}, expected_code=0
        )
        self.assertEqual(report["gaps"], 0)

    def test_unknown_machine_is_invalid_input(self):
        config = self.root / "locations.json"
        config.write_text(json.dumps({"laptop": {"opencode": str(self.root)}}))
        result = subprocess.run(
            [
                sys.executable,
                str(SCRIPT),
                "--db",
                str(self.db),
                "--config",
                str(config),
                "--machine",
                "nope",
            ],
            capture_output=True,
            text=True,
            timeout=60,
            check=False,
        )
        self.assertEqual(result.returncode, 2)


if __name__ == "__main__":
    unittest.main()
