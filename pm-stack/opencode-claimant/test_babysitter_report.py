#!/usr/bin/env python3
"""Tests for babysitter_report.py (#1234 criterion 3).

Oracle: the fire-log record shapes documented in babysitter.py
(`babysitter` rounds with per-session verdicts and pool summaries) and
nudges.py (`nudges.actions`, where only an applied actuation counts).
Fixtures are hand-built in those shapes; nothing reads a live
server, queue or log.
"""

import contextlib
import importlib.util
import io
import json
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent


def _load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


report = _load("babysitter_report_under_test", HERE / "babysitter_report.py")


def verdict(pool, label, **extra):
    entry = {"pool": pool, "verdict": label, "pool_walled": False}
    entry.update(extra)
    return entry


def fire(at, verdicts, pools=None, actions=None, error=None):
    entry = {
        "timestamp": at,
        "mode": "live",
        "babysitter": {"verdicts": verdicts, "pools": pools or {}},
        "nudges": {"actions": actions or []},
    }
    if error is not None:
        entry["babysitter"] = {"error": error, "verdicts": {}}
    return entry


class TestSummarize(unittest.TestCase):
    def test_distinct_sessions_and_last_verdict_landed(self):
        entries = [
            fire(
                "2026-12-10T00:00:00Z",
                {
                    "s1": verdict("anthropic/claude", "progressing"),
                    "s2": verdict("anthropic/claude", "progressing"),
                },
            ),
            fire(
                "2026-12-10T00:10:00Z",
                {
                    "s1": verdict(
                        "anthropic/claude", "done-unreported", harvest_ready=True
                    ),
                    "s2": verdict("anthropic/claude", "stalled", confirmed=True),
                },
            ),
        ]
        out = report.summarize(entries)
        row = out["pools"]["anthropic/claude"]
        self.assertEqual(row["sessions_run"], 2)
        self.assertEqual(row["landed"], 1)
        self.assertAlmostEqual(row["landed_rate"], 0.5)
        self.assertEqual(row["done_unreported"], 1)
        self.assertEqual(row["stalled_final"], 1)
        self.assertEqual(row["final_verdicts"], {"done-unreported": 1, "stalled": 1})
        self.assertEqual(out["fires"], 2)

    def test_finished_unbound_idle_explains_zero_landed(self):
        # A finished session with nothing bound is `idle`, not a
        # landing: the breakdown must show why landed stays 0.
        entries = [
            fire(
                "2026-12-10T00:00:00Z",
                {"s1": verdict("opencode-route/workhorse", "idle")},
            )
        ]
        row = report.summarize(entries)["pools"]["opencode-route/workhorse"]
        self.assertEqual(row["landed"], 0)
        self.assertEqual(row["final_verdicts"], {"idle": 1})

    def test_landed_requires_harvest_signal(self):
        entries = [
            fire(
                "2026-12-10T00:00:00Z",
                {"s1": verdict("openai/gpt", "done-unreported")},
            )
        ]
        row = report.summarize(entries)["pools"]["openai/gpt"]
        self.assertEqual(row["done_unreported"], 1)
        self.assertEqual(row["landed"], 0)
        self.assertEqual(row["sessions_run"], 1)
        self.assertEqual(row["landed_rate"], 0.0)

    def test_escalations_count_only_applied_actions_with_reasons(self):
        stall = verdict(
            "cursor/sonnet", "stalled", confirmed=True, reason="silent past threshold"
        )
        entries = [
            fire(
                "2026-12-10T00:00:00Z",
                {"s1": stall},
                actions=[
                    {"session_id": "s1", "kind": "escalate", "applied": True},
                    {"session_id": "s1", "kind": "nudge", "applied": True},
                ],
            ),
            fire(
                "2026-12-10T00:10:00Z",
                {"s1": stall},
                actions=[{"session_id": "s1", "kind": "escalate", "applied": False}],
            ),
        ]
        row = report.summarize(entries)["pools"]["cursor/sonnet"]
        self.assertEqual(row["escalations"], 1)
        self.assertEqual(row["escalation_stall_reasons"], {"silent past threshold": 1})
        # Stall escalations are not route transitions: no Frontier
        # entry is claimed from an `escalate` action alone.
        self.assertEqual(row["frontier_escalations"], 0)

    def test_frontier_transition_counted_with_reason(self):
        entries = [
            fire(
                "2026-12-10T00:00:00Z",
                {"s1": verdict("opencode-route/workhorse", "stalled", confirmed=True)},
            ),
            fire(
                "2026-12-10T00:10:00Z",
                {
                    "s1": verdict(
                        "opencode-route/frontier",
                        "progressing",
                        escalation_reason="stall past Workhorse retry budget",
                    )
                },
            ),
        ]
        row = report.summarize(entries)["pools"]["opencode-route/frontier"]
        self.assertEqual(row["frontier_escalations"], 1)
        self.assertEqual(
            row["frontier_escalation_reasons"],
            {"stall past Workhorse retry budget": 1},
        )

    def test_frontier_transition_without_reason_is_named_not_invented(self):
        entries = [
            fire(
                "2026-12-10T00:00:00Z",
                {"s1": verdict("opencode-route/workhorse", "progressing")},
            ),
            fire(
                "2026-12-10T00:10:00Z",
                {"s1": verdict("opencode-route/frontier", "progressing")},
            ),
        ]
        row = report.summarize(entries)["pools"]["opencode-route/frontier"]
        self.assertEqual(row["frontier_escalations"], 1)
        self.assertEqual(row["frontier_escalation_reasons"], {"not-recorded": 1})

    def test_first_seen_frontier_is_not_a_transition(self):
        # A session first observed on Frontier was not escalated by
        # the round; only an observed Workhorse->Frontier move counts.
        entries = [
            fire(
                "2026-12-10T00:00:00Z",
                {"s1": verdict("opencode-route/frontier", "progressing")},
            )
        ]
        row = report.summarize(entries)["pools"]["opencode-route/frontier"]
        self.assertEqual(row["frontier_escalations"], 0)

    def test_burn_and_burn_per_landed(self):
        entries = [
            fire(
                "2026-12-10T00:00:00Z",
                {"s1": verdict("anthropic/claude", "progressing")},
                pools={"anthropic": {"percent": 10.0, "walled": False}},
            ),
            fire(
                "2026-12-11T00:00:00Z",
                {
                    "s1": verdict(
                        "anthropic/claude", "done-unreported", harvest_ready=True
                    )
                },
                pools={"anthropic": {"percent": 30.0, "walled": False}},
            ),
        ]
        out = report.summarize(entries)
        row = out["providers"]["anthropic"]
        self.assertEqual(out["pools"]["anthropic/claude"]["landed"], 1)
        self.assertEqual(row["percent_first"], 10.0)
        self.assertEqual(row["percent_last"], 30.0)
        self.assertEqual(row["burn_percent"], 20.0)
        self.assertEqual(row["burn_per_landed"], 20.0)

    def test_burn_never_negative_and_unnormalized_without_landing(self):
        entries = [
            fire(
                "2026-12-10T00:00:00Z",
                {"s1": verdict("anthropic/claude", "progressing")},
                pools={"anthropic": {"percent": 40.0}},
            ),
            fire(
                "2026-12-11T00:00:00Z",
                {"s1": verdict("anthropic/claude", "progressing")},
                pools={"anthropic": {"percent": 35.0}},
            ),
        ]
        row = report.summarize(entries)["providers"]["anthropic"]
        self.assertEqual(row["burn_percent"], 0)
        self.assertIsNone(row["burn_per_landed"])

    def test_pool_without_sessions_has_null_rate(self):
        entries = [
            fire(
                "2026-12-10T00:00:00Z",
                {},
                pools={"openai": {"percent": 55.0, "walled": True}},
            )
        ]
        out = report.summarize(entries)
        self.assertEqual(out["pools"], {})
        row = out["providers"]["openai"]
        self.assertEqual(row["landed"], 0)
        self.assertEqual(row["walled_fires"], 1)

    def test_window_bounds_fires(self):
        entries = [
            fire(
                "2026-12-01T00:00:00Z",
                {"s1": verdict("anthropic/claude", "progressing")},
            ),
            fire(
                "2026-12-10T00:00:00Z",
                {"s1": verdict("anthropic/claude", "progressing")},
            ),
            fire(
                "2026-12-16T00:00:00Z",
                {"s1": verdict("anthropic/claude", "progressing")},
            ),
        ]
        out = report.summarize(
            entries,
            since_ms=report._iso_ms("2026-12-09T00:00:00Z"),
            until_ms=report._iso_ms("2026-12-16T00:00:00Z"),
        )
        self.assertEqual(out["fires"], 1)
        self.assertEqual(out["out_of_window"], 2)

    def test_unreadable_pool_named_not_guessed(self):
        out = report.summarize(
            [fire("2026-12-10T00:00:00Z", {"s1": verdict(None, "progressing")})]
        )
        self.assertEqual(out["pools"], {})
        self.assertEqual(out["unattributed"], {"s1": "progressing"})

    def test_error_rounds_counted_and_contribute_nothing(self):
        out = report.summarize(
            [
                fire(
                    "2026-12-10T00:00:00Z",
                    {"s1": verdict("anthropic/claude", "progressing")},
                    error="sessions_unreadable",
                )
            ]
        )
        self.assertEqual(out["error_fires"], 1)
        self.assertEqual(out["fires"], 0)
        self.assertEqual(out["pools"], {})


class TestReadingAndCli(unittest.TestCase):
    def _write_log(self, entries, malformed=()):
        handle = tempfile.NamedTemporaryFile(
            "w", suffix=".jsonl", delete=False, encoding="utf-8"
        )
        with handle as f:
            for entry in entries:
                f.write(json.dumps(entry) + "\n")
            for line in malformed:
                f.write(line + "\n")
        self.addCleanup(lambda: Path(handle.name).unlink(missing_ok=True))
        return handle.name

    def _run_main(self, argv):
        stdout = io.StringIO()
        with contextlib.redirect_stdout(stdout):
            code = report.main(argv)
        return code, stdout.getvalue()

    def test_malformed_lines_counted_never_verdicted(self):
        path = self._write_log(
            [
                fire(
                    "2026-12-10T00:00:00Z",
                    {"s1": verdict("anthropic/claude", "progressing")},
                )
            ],
            malformed=("not json", "[1, 2]"),
        )
        with open(path, encoding="utf-8") as source:
            entries, malformed = report.read_entries([source])
        self.assertEqual(len(entries), 1)
        self.assertEqual(malformed, 2)
        code, text = self._run_main([path])
        self.assertEqual(code, 0)
        self.assertIn("2 skipped line(s)", text)
        self.assertIn("anthropic/claude: sessions 1, landed 0 (0.00)", text)

    def test_json_format_rows(self):
        path = self._write_log(
            [
                fire(
                    "2026-12-10T00:00:00Z",
                    {
                        "s1": verdict(
                            "openai/gpt", "done-unreported", harvest_ready=True
                        )
                    },
                )
            ]
        )
        code, text = self._run_main(["--format", "json", path])
        self.assertEqual(code, 0)
        data = json.loads(text)
        self.assertEqual(data["format"], "babysitter-report:v1")
        self.assertEqual(data["pools"]["openai/gpt"]["landed"], 1)

    def test_walled_fires_counted_once_per_pool_per_fire(self):
        entries = [
            fire(
                "2026-12-10T00:00:00Z",
                {
                    "s1": verdict("openai/gpt", "walled", pool_walled=True),
                    "s2": verdict("openai/gpt", "idle", pool_walled=True),
                },
                pools={"openai": {"percent": 90.0, "walled": True}},
            ),
            fire(
                "2026-12-10T00:10:00Z",
                {"s1": verdict("openai/gpt", "walled", pool_walled=True)},
                pools={"openai": {"percent": 88.0, "walled": False}},
            ),
        ]
        row = report.summarize(entries)["providers"]["openai"]
        # Wall state is a provider-level quota measurement from the
        # round's summary, so a walled fire counts once no matter how
        # many sessions it silenced.
        self.assertEqual(row["walled_fires"], 1)

    def test_stdin_dash_input(self):
        log = json.dumps(
            fire(
                "2026-12-10T00:00:00Z",
                {
                    "s1": verdict(
                        "anthropic/claude", "done-unreported", harvest_ready=True
                    )
                },
            )
        )
        original = sys.stdin
        sys.stdin = io.StringIO(log + "\n")
        self.addCleanup(lambda: setattr(sys, "stdin", original))
        code, text = self._run_main(["-"])
        self.assertEqual(code, 0)
        self.assertIn("anthropic/claude: sessions 1, landed 1 (1.00)", text)

    def test_usage_errors_exit_2_before_reading(self):
        for argv in (
            [],
            ["--format"],
            ["--format", "yaml", "log.jsonl"],
            ["--since", "nope", "log.jsonl"],
            ["log.jsonl", "extra", "--bogus"],
        ):
            code, _ = self._run_main(argv)
            self.assertEqual(code, 2, argv)

    def test_unreadable_file_exit_2(self):
        code, _ = self._run_main(["/nonexistent/fires.jsonl"])
        self.assertEqual(code, 2)


if __name__ == "__main__":
    unittest.main()
