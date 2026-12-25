"""Oracle: the latest three consecutive, complete ten-minute fetches."""

import json
import sqlite3
import os
import unittest
from unittest.mock import patch

import queue_cutover_check as check


class TimerEvidence(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(":memory:")
        self.addCleanup(self.db.close)
        self.db.row_factory = sqlite3.Row
        self.db.executescript("""
            CREATE TABLE events(id INTEGER PRIMARY KEY, worker_id, kind, created_at, detail);
            CREATE TABLE agent_watermarks(key, updated_at);
            CREATE TABLE agent_repo_snapshots(repo, head_sha, fetched_at, fetch_source);
            INSERT INTO agent_watermarks VALUES ('fetcher:last_run',datetime('now','-1 minute'));
        """)
        self.details = {
            "at": self.read(check.WATERMARK)[0]["stamp"],
            "repos": {r: {"write_ok": True, "head_sha": "a" * 40} for r in check.REPOS},
            "systemd_invocation": True,
            "watermark_current": True,
        }
        for minutes in (31, 21, 11, 1):
            self.db.execute(
                """
                INSERT INTO events(worker_id,kind,created_at,detail)
                VALUES ('fleet-fetcher','snapshot_refresh',datetime(?,?),?)
            """,
                (
                    self.details["at"],
                    f"-{minutes - 1} minutes",
                    json.dumps(self.details),
                ),
            )
        for repo in check.REPOS:
            self.db.execute(
                "INSERT INTO agent_repo_snapshots VALUES (?,?,?,'fetcher')",
                (repo, "a" * 40, self.details["at"]),
            )

    def read(self, sql):
        return [dict(row) for row in self.db.execute(sql)]

    def series(self):
        return check.evidence(self.read)["recent_timer_series"]

    def test_oracle_complete_series_and_newer_webhook(self):
        self.assertTrue(self.series())
        self.db.execute("UPDATE agent_repo_snapshots SET head_sha=?", ("b" * 40,))
        self.assertFalse(self.series())
        self.db.execute(
            "UPDATE agent_repo_snapshots SET fetch_source='webhook', fetched_at=datetime()"
        )
        self.assertTrue(self.series())

    def test_oracle_older_success_cannot_hide_bad_middle_tick(self):
        for field in ("systemd_invocation", "watermark_current", "repos"):
            bad = dict(self.details, **{field: {} if field == "repos" else False})
            self.db.execute("UPDATE events SET detail=? WHERE id=3", (json.dumps(bad),))
            self.assertFalse(self.series(), field)

    def test_oracle_malformed_detail_is_failed_tick_not_crash(self):
        # #30093: malformed/non-object detail JSON must fail the
        # series by name, not raise out of evidence().
        for bad in (
            "not json",
            "[]",
            '"text"',
            '{"repos": []}',
            '{"repos": {"developing-today/code": "x"}}',
        ):
            self.db.execute("UPDATE events SET detail=? WHERE id=3", (bad,))
            self.assertFalse(self.series(), bad)

    def test_oracle_missed_tick_and_recent_legacy_writes(self):
        self.assertEqual(self.read(check.LEGACY)[0]["count(*)"], 4)
        self.db.execute("DELETE FROM events WHERE id=3")
        self.assertFalse(self.series())

    def test_oracle_unknown_argument_precedes_io(self):
        with (
            patch.object(check.parity, "_read_d1") as call,
            self.assertRaises(SystemExit) as err,
        ):
            check.main(["d1", "unexpected"])
        self.assertEqual(err.exception.code, 2)
        call.assert_not_called()


class MissingCredential(unittest.TestCase):
    def test_missing_credential_names_the_secret(self):
        # #30093: the failure must name which credential is absent.
        with patch.dict(os.environ, {}, clear=True):
            with self.assertRaises(SystemExit) as err:
                check.main(["legacy"])
        self.assertIn("CLOUDFLARE_API_TOKEN", str(err.exception))
        self.assertIn("TURSO_FLEET_QUEUE_RW_TOKEN", str(err.exception))
        with patch.dict(os.environ, {"CLOUDFLARE_API_TOKEN": "x"}, clear=True):
            with self.assertRaises(SystemExit) as err:
                check.main(["legacy"])
        self.assertIn("TURSO_FLEET_QUEUE_RW_TOKEN", str(err.exception))
        self.assertNotIn("CLOUDFLARE_API_TOKEN,", str(err.exception))


class FailureSummary(unittest.TestCase):
    def test_names_failed_checks_and_age(self):
        # #30093: the d1 exit must say which sub-checks failed.
        report = {
            "events": 3,
            "latest_age_seconds": 586674,
            "cadence": False,
            "systemd": False,
            "writes": False,
            "watermarks": False,
            "heads": True,
            "recent_timer_series": False,
        }
        summary = check.failure_summary(report)
        self.assertIn("cadence, systemd, writes, watermarks", summary)
        self.assertNotIn("heads", summary.split("failed checks:")[1].split("(")[0])
        self.assertIn("586674s old", summary)
        self.assertIn("events=3", summary)

    def test_no_events_report(self):
        summary = check.failure_summary({"recent_timer_series": False, "events": 0})
        self.assertIn("cadence, systemd, writes, watermarks, heads", summary)
        self.assertIn("no refresh events", summary)
