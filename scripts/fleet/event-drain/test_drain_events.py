#!/usr/bin/env python3
"""Oracles for the C2 event drain runner (design #9570 §6, slice
C2-S2 #17077). Each test names its oracle:

- test_cursor_stops_at_start_high_water — §6: "the cursor stops at
  the start high water when new rows arrive mid-drain".
- test_failure_mid_drain_keeps_signal_and_cursor — §6/D4.4: "a
  failure mid-drain leaves the signal set and the cursor at the
  last fully handled row".
- test_replay_creates_no_second_task — §6/D5: "a replay creates no
  second task (fake enqueue sees the same dedupe key and returns
  the existing task)".
- test_signal_cleared_only_after_cursor_reaches_high_water — D4.4.
- test_issue_key_matches_coverage_importer — D5's no-twin-tasks
  property against the importer's canonical key form.
- test_log_only_kinds_are_never_drained — D3/§5: "a log-only kind
  never raises a signal" (and is never a drain kind).
- test_thresholds_file_drift_guard — D3: the queued kinds mirror
  the one checked-in thresholds file (skipped when the file is not
  present in this checkout).
- test_observe_mode_writes_nothing — the house observe-only default.
- test_quota_line_says_so_without_prediction — D5: "where C4 has
  no prediction yet, the line says so rather than guessing".

C2-S3 (#17078) oracles — the other queued kinds drain:

- test_each_other_kind_ensures_exactly_one_task_per_item — S3
  acceptance: "a drain over each of pr_open, ci_failure, mention
  and pr_review ensures exactly one task per item (dedupe keys per
  design D5), verified against a fake log" — duplicate events for
  one item create one task; distinct items create distinct tasks.
- test_pr_review_shares_the_pr_task_and_names_the_review — S3/D5:
  pr_open then pr_review for one PR ensure ONE task (the PR's
  task), and the pr_review packet's evidence names the review id.
- test_multi_kind_report_carries_quota_lines — S3/D5: a drain
  report over the other kinds carries the quota current +
  projected lines, with the no-prediction case stated plainly.

Quota-file oracles (#17131 — live-mode quota sourcing):

- test_quota_file_record_reaches_the_report — a `--quota-file`
  record's current + projected values land on the report's quota
  lines in a (fixture-driven) main run, overriding the fixture's
  embedded quota.
- test_quota_record_missing_key_says_so — a record carrying only
  one leg leaves the other leg's plain-spoken line in place.
- test_quota_file_malformed_is_a_usage_error — an unreadable or
  malformed quota file exits 2 with a named error, never a silent
  fall back to the unavailable lines.
- test_report_names_configured_store_endpoint — issue #22556: the next
  read-only event-drain report exposes the configured route identity
  (scheme/host/path) without credential, query, or fragment material.
"""

from __future__ import annotations

import contextlib
import io
import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import MagicMock, patch

sys.path.insert(0, str(Path(__file__).parent))

from drain_events import (  # noqa: E402
    QUEUED_KINDS,
    FixtureStore,
    QuotaError,
    RecordingEnqueuer,
    StoreError,
    dedupe_key_for,
    drain_kind,
    due_kinds,
    format_report,
    load_quota_record,
    main,
    packet_for,
    quota_lines,
    run_drain,
    TursoStore,
)

NOW = "2026-11-30T00:00:00Z"
REPO = "developing-today/code"


class TestTursoTransport(unittest.TestCase):
    def test_pipeline_uses_curl_config_stdin_for_gateway_read(self):
        # Oracle: live store reads use the same curl transport as the
        # installed detector, keep the bearer value off argv/disk, and
        # decode the libSQL pipeline response without Python urllib.
        token = "fixture-token-not-real"
        response = {
            "results": [
                {
                    "type": "ok",
                    "response": {
                        "type": "execute",
                        "result": {
                            "cols": [{"name": "one"}],
                            "rows": [[{"type": "integer", "value": "1"}]],
                        },
                    },
                },
                {"type": "ok", "response": {"type": "close"}},
            ]
        }
        curl_result = subprocess.CompletedProcess(
            args=["curl"],
            returncode=0,
            stdout=json.dumps(response).encode(),
            stderr=b"",
        )
        urllib_response = MagicMock()
        urllib_response.__enter__.return_value.read.return_value = json.dumps(
            response
        ).encode()
        request = [
            {
                "sql": "SELECT * FROM events WHERE repo = ? AND id > ?",
                "args": [
                    {"type": "text", "value": "developing-today/code"},
                    {"type": "integer", "value": "7"},
                ],
            }
        ]
        with (
            patch("urllib.request.urlopen", return_value=urllib_response) as urlopen,
            patch("subprocess.run", return_value=curl_result) as run,
        ):
            results = TursoStore(
                "https://d1-gateway.example/db/fleet-queue", token
            )._pipeline(request)

        self.assertEqual(results, response["results"])
        urlopen.assert_not_called()
        run.assert_called_once()
        argv = run.call_args.args[0]
        self.assertEqual(argv, ["curl", "--disable", "--globoff", "--config", "-"])
        self.assertNotIn(token, " ".join(argv))
        config = run.call_args.kwargs["input"].decode("utf-8")
        self.assertIn(f'header = "Authorization: Bearer {token}"', config)
        fields = {}
        for line in config.splitlines():
            if " = " in line:
                key, value = line.split(" = ", 1)
                fields[key] = json.loads(value)
        self.assertEqual(
            fields["url"], "https://d1-gateway.example/db/fleet-queue/v2/pipeline"
        )
        self.assertEqual(fields["request"], "POST")
        body = json.loads(fields["data"])
        self.assertEqual(
            body["requests"],
            [{"type": "execute", "stmt": request[0]}, {"type": "close"}],
        )

    def test_unsafe_url_or_token_is_rejected_before_curl(self):
        # Oracle: config delimiters and controls are refused before spawning
        # curl, so untrusted values cannot add headers or requests.
        with patch("subprocess.run") as run:
            with self.assertRaises(StoreError):
                TursoStore('https://gateway.example/"--data=@/tmp/pwn', "token")
            with self.assertRaises(StoreError):
                TursoStore(
                    "https://gateway.example/db/fleet-queue", "token\nheader = bad"
                )
        run.assert_not_called()

    def test_curl_failure_and_invalid_utf8_are_sanitized(self):
        # Oracle: curl and decoding failures become bounded StoreErrors and
        # never echo response diagnostics that could include credential data.
        failed = subprocess.CompletedProcess(
            args=["curl"], returncode=22, stdout=b"", stderr=b"credential-echo"
        )
        with patch("subprocess.run", return_value=failed):
            with self.assertRaises(StoreError) as error:
                TursoStore("https://gateway.example/db/fleet-queue", "token")._pipeline(
                    [{"sql": "SELECT 1"}]
                )
        self.assertNotIn("credential-echo", str(error.exception))

        invalid = subprocess.CompletedProcess(
            args=["curl"], returncode=0, stdout=b"\xff", stderr=b""
        )
        with patch("subprocess.run", return_value=invalid):
            with self.assertRaises(StoreError):
                TursoStore("https://gateway.example/db/fleet-queue", "token")._pipeline(
                    [{"sql": "SELECT 1"}]
                )

    def test_missing_execute_or_close_result_is_rejected(self):
        # Oracle: a write is not reported complete unless each submitted
        # statement has an execute result and the final close is confirmed.
        for response in (
            {"results": []},
            {
                "results": [
                    {"type": "ok", "response": {"type": "execute", "result": {}}},
                    {"type": "ok", "response": {"type": "close"}},
                ]
            },
            {
                "results": [
                    {
                        "type": "ok",
                        "response": {
                            "type": "execute",
                            "result": {"cols": [], "rows": []},
                        },
                    }
                ]
            },
        ):
            completed = subprocess.CompletedProcess(
                args=["curl"],
                returncode=0,
                stdout=json.dumps(response).encode(),
                stderr=b"",
            )
            with patch("subprocess.run", return_value=completed):
                with self.assertRaises(StoreError):
                    TursoStore(
                        "https://gateway.example/db/fleet-queue", "token"
                    )._pipeline(
                        [{"sql": "UPDATE agent_watermarks SET value = '1'", "args": []}]
                    )

    def test_server_error_records_are_bounded_and_sanitized(self):
        # Oracle: even a malformed error envelope or a server diagnostic
        # containing credential-like text becomes a safe StoreError.
        for error in ("credential-echo", {"message": "credential-echo"}):
            response = {"results": [{"type": "error", "error": error}]}
            completed = subprocess.CompletedProcess(
                args=["curl"],
                returncode=0,
                stdout=json.dumps(response).encode(),
                stderr=b"",
            )
            with patch("subprocess.run", return_value=completed):
                with self.assertRaises(StoreError) as caught:
                    TursoStore(
                        "https://gateway.example/db/fleet-queue", "token"
                    )._pipeline([{"sql": "SELECT 1"}])
            self.assertNotIn("credential-echo", str(caught.exception))


def issue_event(event_id: int, number: int) -> dict:
    return {
        "id": event_id,
        "kind": "issue_new",
        "detail": {
            "repo": REPO,
            "number": number,
            "title": f"issue {number}",
            "delivery_id": f"d-{event_id}",
        },
        "created_at": NOW,
    }


def base_store(events, extra_watermarks=None) -> FixtureStore:
    watermarks = {"drain:issue_new": "0", "drain-due:issue_new": "2026-11-30T00:00:00Z"}
    watermarks.update(extra_watermarks or {})
    return FixtureStore(events, watermarks)


class TestHighWater(unittest.TestCase):
    def test_cursor_stops_at_start_high_water(self):
        store = base_store([issue_event(1, 101), issue_event(2, 102)])
        enqueuer = RecordingEnqueuer()

        class MidDrainAppend(RecordingEnqueuer):
            def ensure(self, packet):
                outcome = super().ensure(packet)
                # A new row arrives while the drain is running.
                store.append_event(issue_event(3, 103))
                return outcome

        entry = drain_kind(store, MidDrainAppend(), "issue_new", NOW, run=True)
        self.assertEqual(entry["high_water"], 2)
        self.assertEqual(entry["read"], 2)
        self.assertEqual(entry["cursor_after"], 2)
        self.assertEqual(store.get_watermark("drain:issue_new"), "2")
        self.assertFalse(entry["signal_cleared"])
        self.assertEqual(due_kinds(store, ["issue_new"]), ["issue_new"])
        # The mid-drain row was NOT handled this drain.
        self.assertNotIn(f"repo-health:v1:triage:{REPO}:issue:103", enqueuer.calls)


class TestConcurrentDrain(unittest.TestCase):
    def test_gateway_pages_stay_inside_start_high_water(self):
        # Oracle: each page resumes at the previous ID even when the
        # gateway returns short pages and other kinds interleave.
        store = TursoStore("https://gateway.example/db/fleet-queue", "fixture")
        seen = []

        def page(sql, args):
            self.assertIn("LIMIT 100", sql)
            cursor, high = (int(a["value"]) for a in args[1:])
            seen.append((cursor, high))
            return [
                [{"value": i}, {"value": "issue_new"}, {"value": "{}"}, {"value": NOW}]
                for i in [2, 4, 7, 9]
                if cursor < i <= high
            ][:2]

        with patch.object(store, "_rows", side_effect=page):
            rows = list(store.events_between("issue_new", 0, 7))
        self.assertEqual([r["id"] for r in rows], [2, 4, 7])
        self.assertEqual(seen, [(0, 7), (4, 7)])
        with (
            patch.object(store, "_rows", return_value=[]),
            self.assertRaises(StoreError),
        ):
            list(store.events_between("issue_new", 0, 7))

    def test_sql_keeps_new_work_and_prevents_cursor_regression(self):
        # Oracle: an old runner cannot move the cursor back or erase the
        # signal for an event above the high water it processed.
        db = sqlite3.connect(":memory:")
        self.addCleanup(db.close)
        db.executescript("""
            CREATE TABLE agent_watermarks(key TEXT PRIMARY KEY, value TEXT, updated_at TEXT);
            CREATE TABLE events(id INTEGER PRIMARY KEY, kind TEXT);
            INSERT INTO events VALUES (11, 'issue_new'), (12, 'pr_review');
            INSERT INTO agent_watermarks VALUES ('drain-due:issue_new','due','now');
        """)

        class SqlStore(TursoStore):
            def _pipeline(self, stmts):
                (stmt,) = stmts
                args = [a["value"] for a in stmt["args"]]
                rows = db.execute(stmt["sql"], args).fetchall()
                cells = [[{"type": "text", "value": v} for v in r] for r in rows]
                return [{"response": {"result": {"rows": cells}}}]

        store = SqlStore("https://gateway.example/db/fleet-queue", "fixture")
        for cursor in ("9", "10", "9"):
            store.set_watermark("drain:issue_new", cursor, NOW)
        self.assertEqual(store.get_watermark("drain:issue_new"), "10")
        self.assertFalse(store.clear_if_caught_up("issue_new", 10))
        self.assertEqual(store.get_watermark("drain-due:issue_new"), "due")
        store.set_watermark("drain:issue_new", "11", NOW)
        self.assertTrue(store.clear_if_caught_up("issue_new", 11))
        self.assertIsNone(store.get_watermark("drain-due:issue_new"))


class TestFailureMidDrain(unittest.TestCase):
    def test_failure_mid_drain_keeps_signal_and_cursor(self):
        store = base_store(
            [issue_event(1, 101), issue_event(2, 102), issue_event(3, 103)]
        )
        failing_key = dedupe_key_for("issue_new", {"repo": REPO, "number": 102})
        enqueuer = RecordingEnqueuer(fail_on_key=failing_key)
        entry = drain_kind(store, enqueuer, "issue_new", NOW, run=True)
        self.assertEqual(entry["failed_at"], 2)
        # Cursor at the last fully handled row (event 1), signal still set.
        self.assertEqual(store.get_watermark("drain:issue_new"), "1")
        self.assertIsNotNone(store.get_watermark("drain-due:issue_new"))
        self.assertFalse(entry["signal_cleared"])
        # A later drain resumes from row 2, not from the start.
        entry2 = drain_kind(store, RecordingEnqueuer(), "issue_new", NOW, run=True)
        self.assertEqual(entry2["cursor_before"], 1)
        self.assertEqual(entry2["read"], 2)
        self.assertTrue(entry2["signal_cleared"])


class TestReplay(unittest.TestCase):
    def test_replay_creates_no_second_task(self):
        store = base_store([issue_event(1, 101)])
        enqueuer = RecordingEnqueuer()
        first = drain_kind(store, enqueuer, "issue_new", NOW, run=True)
        self.assertEqual(first["created"], 1)
        # Replay: rewind the cursor (a second drainer / a resumed
        # drain re-reads the same row) — the fake enqueue must see
        # the same dedupe key and return the existing task.
        store.set_watermark("drain:issue_new", "0", NOW)
        store.set_watermark("drain-due:issue_new", NOW, NOW)
        second = drain_kind(store, enqueuer, "issue_new", NOW, run=True)
        self.assertEqual(second["created"], 0)
        self.assertEqual(second["found"], 1)
        self.assertEqual(len(enqueuer.tasks), 1)


class TestSignalClearing(unittest.TestCase):
    def test_signal_cleared_only_after_cursor_reaches_high_water(self):
        store = base_store([issue_event(1, 101), issue_event(2, 102)])
        entry = drain_kind(store, RecordingEnqueuer(), "issue_new", NOW, run=True)
        self.assertTrue(entry["signal_cleared"])
        self.assertIsNone(store.get_watermark("drain-due:issue_new"))
        self.assertEqual(store.get_watermark("drain:issue_new"), "2")

    def test_due_kinds_reads_signals(self):
        store = base_store([], {"drain-due:mention": NOW})
        self.assertEqual(
            sorted(due_kinds(store, QUEUED_KINDS)), ["issue_new", "mention"]
        )


class TestKeysAndKinds(unittest.TestCase):
    def test_issue_key_matches_coverage_importer(self):
        # The coverage-reconcile importer's canonical issue key
        # (scripts/fleet/queue-reconcile/check_coverage.py).
        self.assertEqual(
            dedupe_key_for("issue_new", {"repo": REPO, "number": 42}),
            "repo-health:v1:triage:developing-today/code:issue:42",
        )
        self.assertEqual(
            dedupe_key_for("pr_open", {"repo": REPO, "number": 7}),
            "repo-health:v1:pr:developing-today/code:pr:7",
        )
        self.assertEqual(
            dedupe_key_for("ci_failure", {"repo": REPO, "run_id": 99}),
            "ci:developing-today/code:99",
        )
        self.assertEqual(dedupe_key_for("mention", {"comment_id": 5}), "mention:5")

    def test_log_only_kinds_are_never_drained(self):
        for kind in ("push", "sub_issues", "workflow_run", "issue_comment"):
            self.assertNotIn(kind, QUEUED_KINDS)
            self.assertIsNone(dedupe_key_for(kind, {"repo": REPO, "number": 1}))


class TestThresholdsDriftGuard(unittest.TestCase):
    def test_thresholds_file_drift_guard(self):
        thresholds = (
            Path(__file__).resolve().parents[3]
            / "pkgs/github-ci/worker/src/thresholds.ts"
        )
        if not thresholds.exists():
            self.skipTest("thresholds.ts not present in this checkout")
        text = thresholds.read_text()
        for kind in QUEUED_KINDS:
            self.assertIn(f"{kind}:", text)


class TestObserveAndReport(unittest.TestCase):
    def test_observe_mode_writes_nothing(self):
        store = base_store([issue_event(1, 101)])
        enqueuer = RecordingEnqueuer()
        report = run_drain(store, enqueuer, NOW, run=False)
        self.assertEqual(enqueuer.calls, [])
        self.assertEqual(store.get_watermark("drain:issue_new"), "0")
        self.assertIsNotNone(store.get_watermark("drain-due:issue_new"))
        self.assertEqual(report["totals"]["read"], 1)

    def test_quota_line_says_so_without_prediction(self):
        lines = quota_lines(None)
        self.assertTrue(any("no C4 prediction" in line for line in lines))
        lines = quota_lines(
            {"current": "41% of weekly pool", "projected": "C4 record 2026-11-30: 63%"}
        )
        self.assertTrue(any("41%" in line for line in lines))
        self.assertTrue(any("63%" in line for line in lines))


def kind_event(event_id: int, kind: str, **detail) -> dict:
    # Detail shapes mirror the Worker's derived rows
    # (pkgs/github-ci/worker/src/derive.ts): every row carries repo
    # + delivery_id; pr_review adds review_id, ci_failure adds
    # run_id/workflow/branch, mention adds comment_id.
    base = {"repo": REPO, "delivery_id": f"d-{event_id}"}
    base.update(detail)
    return {"id": event_id, "kind": kind, "detail": base, "created_at": NOW}


def multi_kind_store(events) -> FixtureStore:
    watermarks = {}
    for kind in QUEUED_KINDS:
        watermarks[f"drain:{kind}"] = "0"
        watermarks[f"drain-due:{kind}"] = NOW
    return FixtureStore(events, watermarks)


class TestOtherKindsDrain(unittest.TestCase):
    """C2-S3 acceptance, against a fake log: a drain over each of
    pr_open, ci_failure, mention and pr_review ensures exactly one
    task per item."""

    def test_each_other_kind_ensures_exactly_one_task_per_item(self):
        events = [
            # Two events for PR 7 (opened + reopened): one item.
            kind_event(1, "pr_open", action="opened", number=7, title="pr seven"),
            kind_event(2, "pr_open", action="reopened", number=7, title="pr seven"),
            kind_event(3, "pr_open", action="opened", number=8, title="pr eight"),
            # Two events for run 99, one for run 100.
            kind_event(
                4,
                "ci_failure",
                action="completed",
                run_id=99,
                workflow="id",
                branch="main",
            ),
            kind_event(
                5,
                "ci_failure",
                action="completed",
                run_id=99,
                workflow="id",
                branch="main",
            ),
            kind_event(
                6,
                "ci_failure",
                action="completed",
                run_id=100,
                workflow="id",
                branch="main",
            ),
            # The same comment named twice (two deliveries), plus a second comment.
            kind_event(7, "mention", action="created", number=7, comment_id=555),
            kind_event(8, "mention", action="created", number=7, comment_id=555),
            kind_event(9, "mention", action="created", number=7, comment_id=556),
            # A changes-requested review on PR 9 (no pr_open row: the
            # review event itself must ensure the PR's task).
            kind_event(10, "pr_review", action="submitted", number=9, review_id=777),
            kind_event(11, "pr_review", action="submitted", number=9, review_id=778),
        ]
        store = multi_kind_store(events)
        enqueuer = RecordingEnqueuer()
        report = run_drain(store, enqueuer, NOW, run=True)
        # Exactly one task per item: PR7, PR8, run99, run100,
        # comment555, comment556, PR9 = 7 tasks.
        self.assertEqual(len(enqueuer.tasks), 7)
        self.assertEqual(report["totals"]["created"], 7)
        self.assertEqual(report["totals"]["found"], 4)
        for kind in ("pr_open", "ci_failure", "mention", "pr_review"):
            entry = next(e for e in report["kinds"] if e["kind"] == kind)
            self.assertTrue(entry["signal_cleared"], kind)
        # A replay of the same fake log creates no second task.
        for kind in QUEUED_KINDS:
            store.set_watermark(f"drain:{kind}", "0", NOW)
            store.set_watermark(f"drain-due:{kind}", NOW, NOW)
        replay = run_drain(store, enqueuer, NOW, run=True)
        self.assertEqual(replay["totals"]["created"], 0)
        self.assertEqual(len(enqueuer.tasks), 7)

    def test_pr_review_shares_the_pr_task_and_names_the_review(self):
        events = [
            kind_event(1, "pr_open", action="opened", number=7, title="pr seven"),
            kind_event(2, "pr_review", action="submitted", number=7, review_id=777),
        ]
        store = multi_kind_store(events)
        enqueuer = RecordingEnqueuer()
        run_drain(store, enqueuer, NOW, run=True)
        # One task minds PR 7 across both kinds (shared dedupe key).
        self.assertEqual(len(enqueuer.tasks), 1)
        self.assertIn(f"repo-health:v1:pr:{REPO}:pr:7", enqueuer.tasks)
        # The pr_review packet names the review it ensures for.
        packet = packet_for(
            "pr_review", {"repo": REPO, "number": 7, "review_id": 777}, NOW
        )
        self.assertIsNotNone(packet)
        self.assertTrue(any("777" in line for line in packet["payload"]["evidence"]))
        self.assertIn("changes requested", packet["payload"]["problem"])

    def test_multi_kind_report_carries_quota_lines(self):
        events = [
            kind_event(
                1,
                "ci_failure",
                action="completed",
                run_id=99,
                workflow="id",
                branch="main",
            )
        ]
        store = multi_kind_store(events)
        report = run_drain(
            store,
            RecordingEnqueuer(),
            NOW,
            run=True,
            quota={
                "current": "41% of weekly pool",
                "projected": "C4 record 2026-11-30: 63%",
            },
        )
        text = format_report(report)
        self.assertIn("quota current: 41% of weekly pool", text)
        self.assertIn("quota projected: C4 record 2026-11-30: 63%", text)
        # And with no C4 prediction supplied, the line says so.
        report2 = run_drain(
            multi_kind_store(events), RecordingEnqueuer(), NOW, run=True
        )
        self.assertIn("no C4 prediction available yet", format_report(report2))

    def test_report_names_configured_store_endpoint_without_credentials(self):
        # Oracle: the report exposes the validated D1 gateway route needed for
        # #22556's next live invocation check, but never the separate token.
        token = "fixture-only-event-drain-token"
        store = TursoStore(
            "https://d1-gateway.example/db/fleet-queue",
            token,
        )
        report = run_drain(store, RecordingEnqueuer(), NOW, run=False, kinds=[])
        text = format_report(report)
        self.assertIn(
            "store endpoint: https://d1-gateway.example/db/fleet-queue",
            text,
        )
        self.assertNotIn(token, text)

        # Oracle: nonstandard paths are not echoed even if a URL carries a
        # path segment that looks like a credential.
        private_path_store = TursoStore(
            "https://queue.example/customer-secret/opaque-value", token
        )
        private_path_report = run_drain(
            private_path_store, RecordingEnqueuer(), NOW, run=False, kinds=[]
        )
        private_path_text = format_report(private_path_report)
        self.assertIn(
            "store endpoint: https://queue.example/<redacted-path>", private_path_text
        )
        self.assertNotIn("customer-secret", private_path_text)
        self.assertNotIn("opaque-value", private_path_text)

        # Oracle: query parameters are rejected by the existing URL boundary,
        # so report serialization cannot reveal URL-carried credentials.
        with self.assertRaisesRegex(StoreError, "invalid turso URL"):
            TursoStore(
                "https://d1-gateway.example/db/fleet-queue?token=fixture-secret",
                token,
            )


class TestQuotaFile(unittest.TestCase):
    """#17131: live-mode quota lines source from a quota record
    file (--quota-file / EVENT_DRAIN_QUOTA_FILE)."""

    def _write(self, text: str) -> str:
        tmp = tempfile.NamedTemporaryFile("w", suffix=".json", delete=False)
        tmp.write(text)
        tmp.close()
        self.addCleanup(Path(tmp.name).unlink, missing_ok=True)
        return tmp.name

    def test_quota_file_record_reaches_the_report(self):
        fixture_path = self._write(
            json.dumps(
                {
                    "events": [],
                    "watermarks": {},
                    "quota": {
                        "current": "fixture current",
                        "projected": "fixture projected",
                    },
                }
            )
        )
        quota_path = self._write(
            json.dumps(
                {
                    "current": "41% of weekly pool",
                    "projected": "C4 record 2026-11-30: 63%",
                }
            )
        )
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            rc = main(
                ["--fixture", fixture_path, "--quota-file", quota_path, "--now", NOW]
            )
        self.assertEqual(rc, 0)
        text = out.getvalue()
        # The named record wins over the fixture's embedded quota.
        self.assertIn("quota current: 41% of weekly pool", text)
        self.assertIn("quota projected: C4 record 2026-11-30: 63%", text)
        self.assertNotIn("fixture current", text)

    def test_quota_record_missing_key_says_so(self):
        record = load_quota_record(
            self._write(json.dumps({"current": "41% of weekly pool"}))
        )
        lines = quota_lines(record)
        self.assertTrue(any("41%" in line for line in lines))
        self.assertTrue(any("no C4 prediction" in line for line in lines))

    def test_quota_file_malformed_is_a_usage_error(self):
        bad_path = self._write("{not json")
        with self.assertRaises(QuotaError):
            load_quota_record(bad_path)
        with self.assertRaises(QuotaError):
            load_quota_record(self._write(json.dumps(["not", "an", "object"])))
        fixture_path = self._write(json.dumps({"events": [], "watermarks": {}}))
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            rc = main(
                ["--fixture", fixture_path, "--quota-file", bad_path, "--now", NOW]
            )
        self.assertEqual(rc, 2)
        self.assertIn("quota file malformed", err.getvalue())
        # An unreadable (missing) quota file is likewise exit 2.
        with contextlib.redirect_stderr(err):
            rc = main(
                [
                    "--fixture",
                    fixture_path,
                    "--quota-file",
                    "/nonexistent/quota.json",
                    "--now",
                    NOW,
                ]
            )
        self.assertEqual(rc, 2)


class TestMalformedInputsFailClosed(unittest.TestCase):
    """#23869: malformed fixtures crashed with tracebacks; garbage or
    future --now stamps, duplicate kinds/options, and newline quota
    values were accepted into the report."""

    def _write(self, obj) -> str:
        tmp = tempfile.NamedTemporaryFile("w", suffix=".json", delete=False)
        tmp.write(obj if isinstance(obj, str) else json.dumps(obj))
        tmp.close()
        self.addCleanup(Path(tmp.name).unlink, missing_ok=True)
        return tmp.name

    def _main(self, argv):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            rc = main(argv)
        return rc, out.getvalue(), err.getvalue()

    def test_malformed_fixtures_are_usage_errors(self):
        for fixture in (
            [1, 2],
            {"events": "x", "watermarks": {}},
            {"events": [{"kind": "issue_new"}], "watermarks": {}},
            {"events": [{"id": "abc", "kind": "issue_new"}], "watermarks": {}},
            {"events": [{"id": -5, "kind": "issue_new"}], "watermarks": {}},
            {"events": [], "watermarks": {"drain:issue_new": 3}},
        ):
            rc, out, err = self._main(["--fixture", self._write(fixture), "--now", NOW])
            self.assertEqual(rc, 2, fixture)
            self.assertEqual(out, "", fixture)
            self.assertIn("fixture malformed", err)

    def test_garbage_and_future_now_are_usage_errors(self):
        fixture = self._write({"events": [], "watermarks": {}})
        for now in ("garbage", "2999-01-01T00:00:00Z", "2026-11-30T00:00:00"):
            rc, out, _ = self._main(["--fixture", fixture, "--now", now])
            self.assertEqual(rc, 2, now)
            self.assertEqual(out, "", now)

    def test_duplicate_kind_and_all_kinds_conflict(self):
        fixture = self._write({"events": [], "watermarks": {}})
        for argv in (
            ["--fixture", fixture, "--kind", "issue_new", "--kind", "issue_new"],
            ["--fixture", fixture, "--all-kinds", "--kind", "issue_new"],
            ["--fixture", ""],
        ):
            rc, out, _ = self._main(argv + ["--now", NOW])
            self.assertEqual(rc, 2, argv)
            self.assertEqual(out, "", argv)

    def test_newline_quota_value_is_refused_and_zero_prints(self):
        with self.assertRaises(QuotaError):
            load_quota_record(self._write({"current": "x\ntotals: forged"}))
        lines = quota_lines({"current": 0, "projected": 0})
        self.assertIn("quota current: 0", lines)
        self.assertIn("quota projected: 0", lines)


class DetectorRetryTests(unittest.TestCase):
    def test_unchanged_signals_retry_after_cooldown(self):
        # Oracle: one wake per set and cooldown. Neither dry runs nor
        # inconclusive polls consume the next retry or clear a pending set.
        detector = Path(__file__).parent / "detector/event-drain-detect.sh"
        with tempfile.TemporaryDirectory() as tmp:
            runtime = Path(tmp) / "runtime"
            runtime.write_text(
                'curl() { printf "%s" "$REPLY_JSON"; }\n'
                "log() { :; }\nsilent() { echo silent; }\nwake() { echo wake; }\n"
            )
            state = Path(tmp) / "hooks/state/event-drain-due-kinds"

            def poll(kind, dry="0"):
                rows = (
                    [[{"type": "text", "value": "drain-due:" + kind}]] if kind else []
                )
                reply = {"results": [{"response": {"result": {"rows": rows}}}]}
                env = dict(
                    os.environ,
                    HOME=tmp,
                    HATCH_HOOK_RUNTIME=str(runtime),
                    TURSO_QUEUE_URL="https://fixture.invalid",
                    TURSO_QUEUE_TOKEN="fixture",
                    HATCH_HOOK_DRY_RUN=dry,
                    REPLY_JSON=json.dumps(reply),
                )
                return subprocess.check_output(
                    ["bash", str(detector)], env=env, text=True
                ).strip()

            self.assertEqual(poll("pr_open"), "wake")
            self.assertEqual(poll("pr_open"), "silent")
            os.utime(state, (1, 1))
            self.assertEqual(poll("unknown"), "silent")
            self.assertEqual(poll("pr_open", "1"), "wake")
            self.assertEqual(state.stat().st_mtime, 1)
            self.assertEqual(poll("pr_open"), "wake")
            self.assertEqual(poll("pr_open"), "silent")
            self.assertEqual(poll("mention"), "wake")
            self.assertEqual(poll(""), "silent")
            self.assertEqual(poll("mention"), "wake")


if __name__ == "__main__":
    unittest.main()
