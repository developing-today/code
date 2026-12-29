"""Oracles: D1 gateway Hrana contract, monotone SQLite upserts and exit status."""

import contextlib
import importlib.util
import io
import json
from pathlib import Path
import sqlite3
import unittest
from unittest.mock import patch


SPEC = importlib.util.spec_from_file_location(
    "fleet_fetch", Path(__file__).resolve().parents[1] / "fleet-fetch.py"
)
fetch = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(fetch)
SNAP = {
    "open_pr_count": 1,
    "open_issue_count": 2,
    "head_sha": "abc",
    "default_branch": "main",
    "open_prs": [],
    "open_issues": [],
    "ci_summary": [],
    "_upstream_sha": "example",
}


class FleetFetchD1Test(unittest.TestCase):
    def test_fixed_gateway_checks_all_results_including_close(self):
        execute = {"type": "ok", "response": {"type": "execute", "result": {}}}
        close = {"type": "ok", "response": {"type": "close"}}
        with (
            patch.object(fetch, "queue_token", return_value="test"),
            patch("urllib.request.build_opener") as build,
        ):
            client = build.return_value.open
            for reply in (
                {},
                {"results": [execute]},
                {"results": [{"type": "error"}, close]},
                {"results": [None, close]},
                {"results": [execute, execute]},
                {"results": [execute, close]},
            ):
                client.return_value.__enter__.return_value.read.return_value = (
                    json.dumps(reply).encode()
                )
                if reply.get("results") == [execute, close]:
                    self.assertEqual(fetch.write_sql(["SELECT 1"]), [{}])
                else:
                    with self.assertRaises(RuntimeError):
                        fetch.write_sql(["SELECT 1"])
            req = client.call_args.args[0]
            self.assertEqual(
                req.full_url,
                "https://d1-gateway.developing-today.workers.dev/db/fleet-queue/v2/pipeline",
            )
            self.assertEqual(req.get_header("User-agent"), "fleet-d1-client/1")
            self.assertIsNone(
                build.call_args.args[0].redirect_request(
                    req, None, 302, "", {}, "https://example.org"
                )
            )

    def test_out_of_order_snapshot_and_webhook(self):
        db = sqlite3.connect(":memory:")
        self.addCleanup(db.close)
        db.executescript(
            "CREATE TABLE agent_repo_snapshots(repo TEXT PRIMARY KEY, head_sha,"
            " default_branch, open_prs, open_issues, open_pr_count, open_issue_count,"
            " ci_summary, fetched_at, fetch_source);"
            "CREATE TABLE agent_watermarks(key TEXT PRIMARY KEY, value, updated_at);"
        )

        def save(time, sha):
            for sql in fetch.snapshot_statements(
                "repo", dict(SNAP, head_sha=sha), time
            ):
                db.execute(sql)

        current = "2026-12-23T08:00:30.000001+00:00"
        save(current, "current")
        save("2026-12-23T08:00:01Z", "late")
        self.assertEqual(
            db.execute("SELECT head_sha FROM agent_repo_snapshots").fetchone(),
            ("current",),
        )
        self.assertEqual(
            db.execute("SELECT updated_at FROM agent_watermarks").fetchone(), (current,)
        )
        db.execute(
            "UPDATE agent_repo_snapshots SET fetch_source='webhook',"
            " head_sha='push', fetched_at='2026-12-23T08:01:00.000Z', open_pr_count=0"
        )
        save("2026-12-23T08:00:40Z", "late")
        self.assertEqual(
            db.execute(
                "SELECT head_sha, fetched_at, fetch_source, open_pr_count"
                " FROM agent_repo_snapshots"
            ).fetchone(),
            ("push", "2026-12-23T08:01:00.000Z", "webhook", 1),
        )

    def test_refresh_event_distinguishes_current_stale_and_failed_watermarks(self):
        started = "2026-12-24T02:03:00.123456+00:00"
        for reply, current in (
            ({"rows": [[{"type": "text", "value": started}]]}, True),
            ({"rows": [[{"type": "text", "value": "later"}]]}, False),
            ({"rows": []}, False),
            (RuntimeError("write failed"), False),
        ):
            final = reply if isinstance(reply, Exception) else [{}, reply]
            with (
                self.subTest(reply=reply),
                patch.object(fetch, "REPOS", ["repo"]),
                patch.object(fetch, "now_iso", return_value=started),
                patch.object(fetch, "fetch_repo", return_value=(SNAP, [])),
                patch.object(fetch, "write_sql", side_effect=[None, final]) as write,
                patch.object(fetch, "turso_events_append") as emit,
                patch.dict(fetch.os.environ, {"INVOCATION_ID": "fixture"}),
                patch.object(fetch.os, "makedirs"),
                patch("builtins.open"),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                self.assertEqual(fetch.main([]), 0 if current else 1)
                self.assertIn("SELECT updated_at", write.call_args.args[0][1])
                detail = emit.call_args.args[1]
                self.assertIs(detail["watermark_current"], current)
                self.assertTrue(detail["systemd_invocation"])

    def test_failed_persistence_does_not_claim_success_in_watermark(self):
        output = io.StringIO()
        with (
            patch.object(fetch, "REPOS", ["unwritten"]),
            patch.object(fetch, "fetch_repo", return_value=(SNAP, [])),
            patch.object(fetch, "now_iso", return_value="now"),
            patch.object(
                fetch,
                "write_sql",
                side_effect=[
                    RuntimeError(),
                    [{}, {"rows": [[{"type": "text", "value": "now"}]]}],
                ],
            ) as sql,
            patch.object(fetch, "turso_events_append"),
            patch.object(fetch.os, "makedirs"),
            patch("builtins.open"),
            contextlib.redirect_stdout(output),
        ):
            self.assertEqual(fetch.main([]), 1)
        report = sql.call_args.args[0][0]
        self.assertIn('"repos_ok": []', report)
        self.assertIn('"repos_failed": ["unwritten"]', report)
        self.assertIn("events_sink=d1-gateway/fleet-queue", output.getvalue())
        self.assertIn("db_write=FAIL", output.getvalue())


if __name__ == "__main__":
    unittest.main()
