#!/usr/bin/env python3
"""Tests for the conductor-silence heartbeat (code#15123).

Everything runs offline against fixtures: `--fixture` replaces the
conductor-log read, so no live GitHub access and no issue writes are
needed. The acceptance demonstrations from code#15123 are here by
name:

- the conductor's actual 2026-11-24 silence (last cycle
  2026-11-24T04:25Z) fires exactly one tracking issue at the
  meta-review's detection time — the probe would have fired ~31h
  earlier, at the 2h threshold;
- a fresh cycle timestamp stays quiet;
- a silence that already has a tracking issue is updated, not
  duplicated.

Oracle: the verdict is a pure function of (cycle timestamps, now,
threshold) — age arithmetic against the threshold, nothing else.
"""

import contextlib
import io
import itertools
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "check_conductor.py"
sys.path.insert(0, str(HERE))

import check_conductor  # noqa: E402

NOW = "2026-11-25T13:29:00Z"
# The last conductor cycle before the silence in code#15123.
LAST_CYCLE = "2026-11-24T04:25:00Z"


def run_fixture(fixture: dict, now: str = NOW) -> dict:
    with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as fh:
        json.dump(fixture, fh)
        path = fh.name
    cmd = [sys.executable, str(SCRIPT), "--fixture", path, "--now", now]
    out = subprocess.run(cmd, capture_output=True, text=True, check=True).stdout
    return json.loads(out)


class ConductorSilenceTests(unittest.TestCase):
    def test_the_15123_silence_fires_exactly_one_tracking_issue(self):
        result = run_fixture({"cycles": [LAST_CYCLE], "tracking": None})
        actions = [a for a in result["actions"] if a["action"] != "none"]
        self.assertEqual(len(actions), 1)
        self.assertEqual(actions[0]["action"], "file")
        ev = result["evaluation"]
        self.assertEqual(ev["status"], "silent")
        self.assertEqual(ev["age_hours"], 33.067)

    def test_silence_would_have_fired_at_threshold_not_at_33h(self):
        # Two hours after the last cycle the probe already verdicts
        # silent; the 33h detection lag in code#15123 is what the
        # threshold exists to remove.
        result = run_fixture(
            {"cycles": [LAST_CYCLE], "tracking": None},
            now="2026-11-24T06:25:01Z",
        )
        self.assertEqual(result["evaluation"]["status"], "silent")

    def test_fresh_cycle_stays_quiet(self):
        result = run_fixture({"cycles": ["2026-11-25T12:45:00Z"], "tracking": None})
        self.assertEqual(result["actions"], [{"action": "none", "issue": None}])
        self.assertEqual(result["evaluation"]["status"], "ok")

    def test_existing_tracking_issue_is_updated_not_duplicated(self):
        result = run_fixture({"cycles": [LAST_CYCLE], "tracking": 15123})
        self.assertEqual(result["actions"], [{"action": "update", "issue": 15123}])

    def test_no_cycles_at_all_fires(self):
        result = run_fixture({"cycles": [], "tracking": None})
        self.assertEqual(result["evaluation"]["status"], "silent")
        self.assertIsNone(result["evaluation"]["last_cycle"])
        self.assertEqual(result["actions"][0]["action"], "file")

    def test_threshold_boundary(self):
        just_under = check_conductor.evaluate(
            [check_conductor.parse_ts("2026-11-25T11:29:01Z")],
            check_conductor.parse_ts(NOW),
            2.0,
        )
        just_over = check_conductor.evaluate(
            [check_conductor.parse_ts("2026-11-25T11:28:59Z")],
            check_conductor.parse_ts(NOW),
            2.0,
        )
        self.assertEqual(just_under["status"], "ok")
        self.assertEqual(just_over["status"], "silent")

    def test_newest_cycle_wins_regardless_of_order(self):
        cycles = [
            check_conductor.parse_ts("2026-11-20T04:25:00Z"),
            check_conductor.parse_ts("2026-11-25T12:45:00Z"),
            check_conductor.parse_ts(LAST_CYCLE),
        ]
        ev = check_conductor.evaluate(cycles, check_conductor.parse_ts(NOW), 2.0)
        self.assertEqual(ev["status"], "ok")
        self.assertEqual(ev["last_cycle"], "2026-11-25T12:45:00+00:00")

    def test_future_timestamps_do_not_mask_silence(self):
        cycles = [
            check_conductor.parse_ts(LAST_CYCLE),
            check_conductor.parse_ts("2027-01-01T00:00:00Z"),
        ]
        ev = check_conductor.evaluate(cycles, check_conductor.parse_ts(NOW), 2.0)
        self.assertEqual(ev["status"], "silent")
        self.assertEqual(ev["last_cycle"], "2026-11-24T04:25:00+00:00")

    def test_cycle_timestamps_parse_from_log_text(self):
        log = (
            "cycle 2026-11-24T03:25Z census 11/30\n"
            "cycle 2026-11-24T04:25Z census 12/30, dispatch 0\n"
            "filed 2026-11-20 for window 2026-11-19 (dates, not cycles)\n"
        )
        cycles = check_conductor.cycle_timestamps(log)
        self.assertEqual(
            cycles,
            [
                check_conductor.parse_ts("2026-11-24T03:25:00Z"),
                check_conductor.parse_ts("2026-11-24T04:25:00Z"),
            ],
        )

    def test_missing_log_file_is_an_error_not_a_verdict(self):
        cmd = [
            sys.executable,
            str(SCRIPT),
            "--log-file",
            str(HERE / "does-not-exist.md"),
            "--now",
            NOW,
        ]
        proc = subprocess.run(cmd, capture_output=True, text=True)
        self.assertEqual(proc.returncode, 1)
        result = json.loads(proc.stdout)
        self.assertEqual(result["evaluation"]["status"], "error")
        self.assertEqual(result["actions"], [{"action": "none", "issue": None}])

    # --- The hosted door source (code#16851 repoint) ---

    def test_door_rows_prefer_finished_at_then_started_at(self):
        rows = [
            {
                "cycle_id": "hosted-20261125124500",
                "driver": "hosted",
                "started_at": "2026-11-25T12:44:50Z",
                "finished_at": "2026-11-25T12:45:00Z",
            },
            {
                "cycle_id": "agent-1",
                "driver": "archer",
                "started_at": "2026-11-25T11:00:00Z",
                "finished_at": None,
            },
            {"cycle_id": "broken", "driver": "hosted"},
            {"cycle_id": "bad-ts", "started_at": "not-a-time"},
        ]
        cycles = check_conductor.cycles_from_door_rows(rows)
        self.assertEqual(
            cycles,
            [
                check_conductor.parse_ts("2026-11-25T12:45:00Z"),
                check_conductor.parse_ts("2026-11-25T11:00:00Z"),
            ],
        )

    def test_door_rows_reject_a_non_list(self):
        with self.assertRaises(ValueError):
            check_conductor.cycles_from_door_rows({"cycles": []})

    def test_door_fetch_identifies_itself_and_parses(self):
        # The door's Cloudflare layer 403s the default urllib user
        # agent; the fetch must send the product UA and the bearer
        # token, bounded by DOOR_TIMEOUT_S (stubbed urlopen, offline).
        captured = {}

        class Resp:
            def __enter__(self):
                return self

            def __exit__(self, *exc):
                return False

            def read(self):
                return json.dumps(
                    {
                        "cycles": [
                            {
                                "cycle_id": "hosted-20261125124500",
                                "driver": "hosted",
                                "started_at": "2026-11-25T12:45:00Z",
                                "finished_at": "2026-11-25T12:45:00Z",
                            }
                        ],
                        "at": "2026-11-25T12:46:00Z",
                    }
                ).encode()

        def fake_urlopen(req, timeout=None):
            captured["ua"] = req.get_header("User-agent")
            captured["auth"] = req.get_header("Authorization")
            captured["timeout"] = timeout
            return Resp()

        orig = check_conductor.urllib.request.urlopen
        check_conductor.urllib.request.urlopen = fake_urlopen
        try:
            rows = check_conductor.fetch_door_cycles("https://example.invalid", "tok")
        finally:
            check_conductor.urllib.request.urlopen = orig
        self.assertEqual(captured["ua"], check_conductor.DOOR_USER_AGENT)
        self.assertEqual(captured["auth"], "Bearer tok")
        self.assertEqual(captured["timeout"], check_conductor.DOOR_TIMEOUT_S)
        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0]["cycle_id"], "hosted-20261125124500")

    def test_door_fixture_silence_fires(self):
        result = run_fixture(
            {
                "door_cycles": [
                    {
                        "cycle_id": "hosted-20261124042500",
                        "driver": "hosted",
                        "started_at": "2026-11-24T04:25:00Z",
                        "finished_at": "2026-11-24T04:25:00Z",
                    }
                ],
                "tracking": None,
            }
        )
        self.assertEqual(result["evaluation"]["status"], "silent")
        self.assertEqual(result["actions"][0]["action"], "file")

    def test_door_fixture_fresh_cycle_stays_quiet(self):
        result = run_fixture(
            {
                "door_cycles": [
                    {
                        "cycle_id": "hosted-20261125124500",
                        "driver": "hosted",
                        "started_at": "2026-11-25T12:45:00Z",
                        "finished_at": "2026-11-25T12:45:00Z",
                    }
                ],
                "tracking": None,
            }
        )
        self.assertEqual(result["evaluation"]["status"], "ok")
        self.assertEqual(result["actions"], [{"action": "none", "issue": None}])

    def test_door_truncated_response_is_an_error_not_a_crash(self):
        # http.client.IncompleteRead (a truncated body through a
        # flaky proxy) is a probe error: error evaluation, exit 1,
        # never a traceback and never a verdict.
        import contextlib
        import http.client
        import io

        def boom(url, token):
            raise http.client.IncompleteRead(b"partial", 100)

        orig = check_conductor.fetch_door_cycles
        check_conductor.fetch_door_cycles = boom
        # Supply the caller token so the stubbed fetch is what fails: on a
        # runner with no token file the probe would otherwise stop earlier,
        # at the token read, and never reach the truncated response.
        prior_token = os.environ.get("FLEET_CONDUCTOR_TOKEN")
        os.environ["FLEET_CONDUCTOR_TOKEN"] = "test-token"
        try:
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                rc = check_conductor.main([])
        finally:
            check_conductor.fetch_door_cycles = orig
            if prior_token is None:
                os.environ.pop("FLEET_CONDUCTOR_TOKEN", None)
            else:
                os.environ["FLEET_CONDUCTOR_TOKEN"] = prior_token
        self.assertEqual(rc, 1)
        result = json.loads(out.getvalue())
        self.assertEqual(result["evaluation"]["status"], "error")
        self.assertIn("IncompleteRead", result["evaluation"]["reason"])
        self.assertEqual(result["actions"], [{"action": "none", "issue": None}])

    def run_door_cmd(
        self, extra_args: list[str], env: dict
    ) -> subprocess.CompletedProcess:
        cmd = [sys.executable, str(SCRIPT), "--now", NOW] + extra_args
        return subprocess.run(cmd, capture_output=True, text=True, env=env)

    def test_door_unreachable_is_an_error_not_a_verdict(self):
        env = dict(os.environ)
        env["FLEET_CONDUCTOR_TOKEN"] = "test-token"
        # Never route the loopback probe through a proxy: the refusal
        # must come from the door address itself.
        env["NO_PROXY"] = "127.0.0.1"
        env["no_proxy"] = "127.0.0.1"
        proc = self.run_door_cmd(["--door-url", "http://127.0.0.1:9"], env)
        self.assertEqual(proc.returncode, 1)
        result = json.loads(proc.stdout)
        self.assertEqual(result["source"]["kind"], "door")
        self.assertEqual(result["evaluation"]["status"], "error")
        self.assertEqual(result["actions"], [{"action": "none", "issue": None}])

    def test_door_missing_token_is_an_error_not_a_verdict(self):
        env = dict(os.environ)
        env.pop("FLEET_CONDUCTOR_TOKEN", None)
        proc = self.run_door_cmd(
            ["--token-file", str(HERE / "does-not-exist.token")], env
        )
        self.assertEqual(proc.returncode, 1)
        result = json.loads(proc.stdout)
        self.assertEqual(result["evaluation"]["status"], "error")
        self.assertEqual(result["actions"], [{"action": "none", "issue": None}])


class DispatchEvidenceTests(unittest.TestCase):
    """Oracle: bounded completed-row model, independent of heartbeat/identity.

    Invariants: only finished_at <= now is evidence; count is an exact
    nonnegative int (not bool); newest is by completion, not input order;
    driver/notes never establish identity; no history outside the page.
    """

    def row(self, minute=45, dispatched=None, **extra):
        return {
            "cycle_id": f"cycle-{minute}",
            "driver": "hosted",
            "finished_at": f"2026-11-25T12:{minute:02}:00Z",
            "swept": None,
            "dispatched": dispatched,
            "nudged": None,
            **extra,
        }

    def evidence(self, rows):
        return run_fixture({"door_cycles": rows})["dispatch_evidence"]

    def test_fresh_hosted_null_is_healthy_but_unobserved(self):
        result = run_fixture({"door_cycles": [self.row()]})
        self.assertEqual(result["evaluation"]["status"], "ok")
        self.assertEqual(result["actions"], [{"action": "none", "issue": None}])
        evidence = result["dispatch_evidence"]
        self.assertEqual(evidence["status"], "unobserved")
        self.assertEqual(evidence["latest_cycle"]["driver"], "hosted")
        self.assertIsNone(evidence["latest_cycle"]["dispatched"])
        self.assertIsNone(evidence["newest_measured"])
        self.assertEqual(evidence["identity"]["status"], "unavailable")

    def test_zero_positive_and_invalid_counts_follow_exact_integer_oracle(self):
        for value in [0, 2, None, True, False, -1, 1.5, "2", [], {}]:
            with self.subTest(value=value):
                evidence = self.evidence([self.row(dispatched=value)])
                measured = type(value) is int and value >= 0
                self.assertEqual(
                    evidence["status"], "measured" if measured else "unobserved"
                )
                if measured:
                    self.assertEqual(evidence["newest_measured"]["dispatched"], value)
                else:
                    self.assertIsNone(evidence["newest_measured"])
                self.assertEqual(evidence["identity"]["status"], "unavailable")

    def test_permutations_select_newest_completed_and_newest_measured_independently(
        self,
    ):
        rows = [self.row(10, 0), self.row(20, 3, driver="archer"), self.row(45)]
        for ordered in itertools.permutations(rows):
            with self.subTest(order=[r["cycle_id"] for r in ordered]):
                evidence = self.evidence(list(ordered))
                self.assertEqual(evidence["latest_cycle"]["cycle_id"], "cycle-45")
                self.assertEqual(evidence["newest_measured"]["cycle_id"], "cycle-20")
                self.assertEqual(evidence["newest_measured"]["dispatched"], 3)

    def test_future_incomplete_and_malformed_rows_cannot_measure_dispatch(self):
        invalid = [
            None,
            "row",
            {},
            self.row(finished_at=None, started_at="2026-11-25T12:45:00Z", dispatched=8),
            self.row(finished_at="2027-01-01T00:00:00Z", dispatched=8),
            self.row(finished_at="broken", dispatched=8),
            self.row(finished_at=123, dispatched=8),
        ]
        for row in invalid:
            with self.subTest(row=row):
                evidence = self.evidence([row, self.row(10, 0)])
                self.assertEqual(evidence["newest_measured"]["dispatched"], 0)
                self.assertEqual(evidence["latest_cycle"]["cycle_id"], "cycle-10")

    def test_window_bound_and_identity_non_inference(self):
        rows = [
            self.row(notes="enrolled identity; dispatch 99", driver="fleet-conductor")
        ]
        rows += [None] * (check_conductor.DOOR_CYCLES_LIMIT - 1)
        rows += [self.row(20, 99)]
        evidence = self.evidence(rows)
        self.assertEqual(evidence["window"], {"limit": 5, "rows": 5})
        self.assertEqual(evidence["status"], "unobserved")
        self.assertEqual(evidence["identity"]["status"], "unavailable")
        self.assertNotIn("notes", evidence["latest_cycle"])

    def test_now_boundary_and_count_summary_use_completed_row_oracle(self):
        evidence = self.evidence(
            [
                self.row(finished_at=NOW, dispatched=0, swept=4, nudged=True),
            ]
        )
        self.assertEqual(evidence["status"], "measured")
        self.assertEqual(evidence["latest_cycle"]["swept"], 4)
        self.assertIsNone(evidence["latest_cycle"]["nudged"])
        self.assertEqual(evidence["latest_cycle"]["finished_at"], NOW)

    def test_readable_legacy_log_does_not_mine_dispatch_notes(self):
        from unittest.mock import patch

        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / "conductor.md"
            log.write_text(f"cycle {NOW}; dispatched 99; enrolled fleet-conductor")
            with (
                patch.object(check_conductor, "find_tracking_issue", return_value=None),
                contextlib.redirect_stdout(io.StringIO()) as out,
            ):
                rc = check_conductor.main(["--log-file", str(log), "--now", NOW])
        result = json.loads(out.getvalue())
        self.assertEqual(rc, 0)
        self.assertEqual(result["evaluation"]["status"], "ok")
        self.assertEqual(result["dispatch_evidence"]["status"], "unavailable")
        self.assertIsNone(result["dispatch_evidence"]["window"])

    def test_empty_door_is_unobserved_not_unavailable(self):
        evidence = self.evidence([])
        self.assertEqual(evidence["status"], "unobserved")
        self.assertIsNone(evidence["latest_cycle"])
        self.assertEqual(evidence["window"]["rows"], 0)

    def test_legacy_and_read_errors_are_unavailable_not_unobserved(self):
        result = run_fixture({"cycles": [LAST_CYCLE]})
        self.assertEqual(result["dispatch_evidence"]["status"], "unavailable")
        with contextlib.redirect_stdout(io.StringIO()) as out:
            rc = check_conductor.main(
                ["--log-file", str(HERE / "missing.md"), "--now", NOW]
            )
        self.assertEqual(rc, 1)
        self.assertEqual(
            json.loads(out.getvalue())["dispatch_evidence"]["status"], "unavailable"
        )

    def test_real_door_path_and_failure_use_same_evidence_contract(self):
        from unittest.mock import patch

        for fail in [False, True]:
            with self.subTest(fail=fail):
                with (
                    patch.object(check_conductor, "door_token", return_value="test"),
                    patch.object(
                        check_conductor,
                        "fetch_door_cycles",
                        return_value=[self.row(45, 0)],
                        side_effect=OSError("unreadable") if fail else None,
                    ),
                    patch.object(
                        check_conductor, "find_tracking_issue", return_value=None
                    ),
                    contextlib.redirect_stdout(io.StringIO()) as out,
                ):
                    rc = check_conductor.main(["--now", NOW])
                result = json.loads(out.getvalue())
                self.assertEqual(rc, 1 if fail else 0)
                self.assertEqual(
                    result["dispatch_evidence"]["status"],
                    "unavailable" if fail else "measured",
                )
                self.assertEqual(result["actions"], [{"action": "none", "issue": None}])


class ArgumentBoundaryTests(unittest.TestCase):
    """#23851: nan/inf/non-positive thresholds and malformed
    fixtures are usage errors, never an ok verdict."""

    def run_main(self, argv):
        with (
            contextlib.redirect_stdout(io.StringIO()) as out,
            contextlib.redirect_stderr(io.StringIO()),
        ):
            try:
                return check_conductor.main(argv), out.getvalue()
            except SystemExit as err:
                return err.code, out.getvalue()

    def fixture_path(self, payload):
        fh = tempfile.NamedTemporaryFile("w", suffix=".json", delete=False)
        fh.write(payload if isinstance(payload, str) else json.dumps(payload))
        fh.close()
        return fh.name

    def test_nonfinite_or_nonpositive_threshold_is_usage_error(self):
        path = self.fixture_path({"cycles": [LAST_CYCLE], "tracking": None})
        for bad in ("nan", "inf", "-inf", "0", "-5"):
            code, _ = self.run_main(
                ["--fixture", path, "--now", NOW, "--threshold-hours", bad]
            )
            self.assertEqual(code, 2, bad)

    def test_malformed_fixture_and_empty_values_are_usage_errors(self):
        for payload in ("[]", "{", '{"cycles": "soon"}', '{"cycles": [42]}'):
            code, _ = self.run_main(
                ["--fixture", self.fixture_path(payload), "--now", NOW]
            )
            self.assertEqual(code, 2, payload)
        path = self.fixture_path({"cycles": [LAST_CYCLE]})
        for argv in (
            ["--fixture", path, "--now", ""],
            ["--fixture", "", "--now", NOW],
            ["--log-file", "", "--now", NOW],
            ["--door-url", "", "--now", NOW],
        ):
            code, _ = self.run_main(argv)
            self.assertEqual(code, 2, argv)


if __name__ == "__main__":
    unittest.main()
