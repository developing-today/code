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
- TestOtherKindsDrain (slice C2-S3 #17078) — the #17078 acceptance
  oracles: a drain over each of pr_open / ci_failure / mention /
  pr_review ensures exactly one task per item against the fake
  enqueue log; a pr_review ensure finds the task pr_open created;
  the pr_review packet names the review; a multi-kind drain report
  carries the quota current + projected lines.
"""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

from drain_events import (  # noqa: E402
    QUEUED_KINDS,
    FixtureStore,
    RecordingEnqueuer,
    dedupe_key_for,
    drain_kind,
    due_kinds,
    format_report,
    packet_for,
    quota_lines,
    run_drain,
)

NOW = "2026-11-30T00:00:00Z"
REPO = "developing-today/code"


def issue_event(event_id: int, number: int) -> dict:
    return {
        "id": event_id,
        "kind": "issue_new",
        "detail": {"repo": REPO, "number": number, "title": f"issue {number}", "delivery_id": f"d-{event_id}"},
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
        # The mid-drain row was NOT handled this drain.
        self.assertNotIn(f"repo-health:v1:triage:{REPO}:issue:103", enqueuer.calls)


class TestFailureMidDrain(unittest.TestCase):
    def test_failure_mid_drain_keeps_signal_and_cursor(self):
        store = base_store([issue_event(1, 101), issue_event(2, 102), issue_event(3, 103)])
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
        self.assertEqual(sorted(due_kinds(store, QUEUED_KINDS)), ["issue_new", "mention"])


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
        lines = quota_lines({"current": "41% of weekly pool", "projected": "C4 record 2026-11-30: 63%"})
        self.assertTrue(any("41%" in line for line in lines))
        self.assertTrue(any("63%" in line for line in lines))


def kind_event(event_id: int, kind: str, **detail) -> dict:
    base = {"repo": REPO, "delivery_id": f"d-{event_id}"}
    base.update(detail)
    return {"id": event_id, "kind": kind, "detail": base, "created_at": NOW}


def kind_store(events, kind: str) -> FixtureStore:
    return FixtureStore(events, {f"drain:{kind}": "0", f"drain-due:{kind}": NOW})


class TestOtherKindsDrain(unittest.TestCase):
    """C2-S3 (#17078) acceptance oracle: "a drain over each of
    pr_open, ci_failure, mention and pr_review ensures exactly one
    task per item (dedupe keys per design D5), verified against a
    fake log" — the RecordingEnqueuer is the fake; a second event
    for the same item, and a replay after a cursor rewind, must
    both find the existing task rather than create a twin."""

    CASES = {
        "pr_open": ({"number": 7, "title": "pr 7"}, {"number": 7, "title": "pr 7"}),
        "ci_failure": ({"run_id": 99, "workflow": "CI", "branch": "main"}, {"run_id": 99, "workflow": "CI", "branch": "main"}),
        "mention": ({"number": 42, "comment_id": 5}, {"number": 42, "comment_id": 5}),
        "pr_review": ({"number": 7, "review_id": 555}, {"number": 7, "review_id": 556}),
    }

    def test_each_kind_ensures_exactly_one_task_per_item(self):
        for kind, (first, second) in self.CASES.items():
            with self.subTest(kind=kind):
                store = kind_store(
                    [kind_event(1, kind, **first), kind_event(2, kind, **second)], kind
                )
                enqueuer = RecordingEnqueuer()
                entry = drain_kind(store, enqueuer, kind, NOW, run=True)
                # Two events, one item: one task created, one found.
                self.assertEqual(entry["created"], 1)
                self.assertEqual(entry["found"], 1)
                self.assertEqual(len(enqueuer.tasks), 1)
                self.assertTrue(entry["signal_cleared"])
                # Replay after a cursor rewind still creates nothing.
                store.set_watermark(f"drain:{kind}", "0", NOW)
                store.set_watermark(f"drain-due:{kind}", NOW, NOW)
                replay = drain_kind(store, enqueuer, kind, NOW, run=True)
                self.assertEqual(replay["created"], 0)
                self.assertEqual(replay["found"], 2)
                self.assertEqual(len(enqueuer.tasks), 1)

    def test_pr_review_finds_the_pr_open_task(self):
        # #17078: pr_review ensures "the PR's task sees the review" —
        # the review's ensure lands on the very task pr_open created
        # (same dedupe key), never a second task for the PR.
        store = FixtureStore(
            [
                kind_event(1, "pr_open", number=7, title="pr 7"),
                kind_event(2, "pr_review", number=7, review_id=555),
            ],
            {
                "drain:pr_open": "0",
                "drain-due:pr_open": NOW,
                "drain:pr_review": "0",
                "drain-due:pr_review": NOW,
            },
        )
        enqueuer = RecordingEnqueuer()
        opened = drain_kind(store, enqueuer, "pr_open", NOW, run=True)
        reviewed = drain_kind(store, enqueuer, "pr_review", NOW, run=True)
        self.assertEqual(opened["created"], 1)
        self.assertEqual(reviewed["created"], 0)
        self.assertEqual(reviewed["found"], 1)
        self.assertEqual(len(enqueuer.tasks), 1)
        self.assertEqual(
            reviewed["tasks"][0]["task"], opened["tasks"][0]["task"]
        )

    def test_pr_review_packet_names_the_review(self):
        packet = packet_for("pr_review", {"repo": REPO, "number": 7, "review_id": 555}, NOW)
        self.assertEqual(packet["payload"]["review"], {"review_id": 555, "state": "changes_requested"})
        self.assertIn("/pull/7", packet["payload"]["issue"]["url"])
        self.assertTrue(any("555" in line for line in packet["payload"]["evidence"]))

    def test_multi_kind_report_carries_quota_lines(self):
        # #17078 acceptance: "drain reports include the quota current
        # + projected lines ... with the no-prediction case stated
        # plainly" — checked on a full multi-kind drain report.
        store = FixtureStore(
            [kind_event(1, "mention", number=42, comment_id=5)],
            {"drain:mention": "0", "drain-due:mention": NOW},
        )
        report = run_drain(
            store,
            RecordingEnqueuer(),
            NOW,
            run=True,
            quota={"current": "41% of weekly pool"},
        )
        text = format_report(report)
        self.assertIn("mention: read 1", text)
        self.assertIn("quota current: 41% of weekly pool", text)
        self.assertIn("quota projected: no C4 prediction available yet", text)


if __name__ == "__main__":
    unittest.main()
