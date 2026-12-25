#!/usr/bin/env python3
"""Hermetic tests for hosted_watchdog.py (#15001 missed-run slice).

Oracle: the watchdog judges only the probe's R2 heartbeat record —
never the probe job's status. A heartbeat within the 26h cadence SLO
is ok; an older heartbeat, or no heartbeat at all, is the distinct
probe-missed signal; a heartbeat read that cannot run (or a record
that is unusable or future-dated) is failed and is never read as a
miss. Exactly one open probe-missed alert may exist: a first miss
creates it under the (probe, -) marker key, a continuing miss with
unchanged evidence is a noop, changed last-run evidence updates it,
and a fresh heartbeat resolves it. No network, no rclone, no gh: the
heartbeat fetcher and the alert executor are the seams.

Run: python3 infra/github-backup/tests/test_hosted_watchdog.py
"""

import json
import os
import sys
import unittest
from datetime import datetime, timezone

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "bin"))
import hosted_alerts as ha
import hosted_watchdog as hw

NOW = datetime(2026, 11, 26, 12, 0, 0, tzinfo=timezone.utc)


def heartbeat(run_id="run-9", generated_at="2026-11-26T05:17:00Z"):
    return {
        "probe": "hosted-freshness:v1",
        "version": 1,
        "run_id": run_id,
        "generated_at": generated_at,
        "verdict": "attention",
        "legs": {},
    }


def existing_from(action, number=55):
    return [
        {
            "number": number,
            "title": action["title"],
            "body": action["body"],
            "state": "open",
        }
    ]


class JudgeTests(unittest.TestCase):
    def test_fresh_heartbeat_is_ok(self):
        verdict = hw.judge_heartbeat(heartbeat(), NOW)
        self.assertEqual(verdict["status"], hw.OK)
        self.assertEqual(verdict["last_run_id"], "run-9")
        self.assertLess(verdict["age_hours"], hw.PROBE_SLO_HOURS)

    def test_stale_heartbeat_is_missed(self):
        verdict = hw.judge_heartbeat(
            heartbeat(generated_at="2026-11-24T05:17:00Z"), NOW
        )
        self.assertEqual(verdict["status"], hw.MISSED)
        self.assertGreater(verdict["age_hours"], hw.PROBE_SLO_HOURS)
        self.assertIn("cadence SLO", verdict["detail"])

    def test_missing_heartbeat_is_missed_not_failed(self):
        verdict = hw.judge_heartbeat(None, NOW)
        self.assertEqual(verdict["status"], hw.MISSED)
        self.assertIsNone(verdict["last_run_id"])
        self.assertIn("no probe heartbeat", verdict["detail"])

    def test_future_heartbeat_is_failed_not_missed(self):
        verdict = hw.judge_heartbeat(
            heartbeat(generated_at="2026-11-27T05:17:00Z"), NOW
        )
        self.assertEqual(verdict["status"], hw.FAILED)

    def test_foreign_record_is_failed(self):
        record = heartbeat()
        record["probe"] = "something-else:v9"
        self.assertEqual(hw.judge_heartbeat(record, NOW)["status"], hw.FAILED)

    def test_unusable_timestamp_is_failed(self):
        verdict = hw.judge_heartbeat(heartbeat(generated_at="not-a-time"), NOW)
        self.assertEqual(verdict["status"], hw.FAILED)


class PlanTests(unittest.TestCase):
    def missed(self, run_id="run-9"):
        return hw.judge_heartbeat(
            heartbeat(run_id=run_id, generated_at="2026-11-24T05:17:00Z"), NOW
        )

    def test_first_miss_creates_one_marked_alert(self):
        actions = hw.plan_watchdog_actions(self.missed(), [], "wd-1", hw.hf.iso(NOW))
        self.assertEqual(len(actions), 1)
        action = actions[0]
        self.assertEqual(action["action"], "create")
        self.assertEqual((action["leg"], action["repo"]), ("probe", ha.GLOBAL_REPO))
        self.assertIn("probe is missed", action["title"])
        self.assertIn(ha.marker("probe", ha.GLOBAL_REPO), action["body"])
        self.assertIn("run_id: run-9", action["body"])

    def test_continuing_miss_same_evidence_is_noop(self):
        first = hw.plan_watchdog_actions(self.missed(), [], "wd-1", hw.hf.iso(NOW))
        existing = existing_from(first[0])
        again = hw.plan_watchdog_actions(
            self.missed(), existing, "wd-2", hw.hf.iso(NOW)
        )
        self.assertEqual([a["action"] for a in again], ["noop"])

    def test_never_ran_miss_replans_as_noop(self):
        judgement = hw.judge_heartbeat(None, NOW)
        first = hw.plan_watchdog_actions(judgement, [], "wd-1", hw.hf.iso(NOW))
        self.assertEqual([a["action"] for a in first], ["create"])
        existing = existing_from(first[0])
        again = hw.plan_watchdog_actions(judgement, existing, "wd-2", hw.hf.iso(NOW))
        self.assertEqual([a["action"] for a in again], ["noop"])

    def test_miss_with_new_last_run_updates_same_alert(self):
        first = hw.plan_watchdog_actions(
            self.missed(run_id="run-9"), [], "wd-1", hw.hf.iso(NOW)
        )
        existing = existing_from(first[0])
        actions = hw.plan_watchdog_actions(
            self.missed(run_id="run-10"), existing, "wd-2", hw.hf.iso(NOW)
        )
        self.assertEqual([a["action"] for a in actions], ["update"])
        self.assertEqual(actions[0]["issue"], 55)

    def test_fresh_heartbeat_resolves_open_alert(self):
        first = hw.plan_watchdog_actions(self.missed(), [], "wd-1", hw.hf.iso(NOW))
        existing = existing_from(first[0])
        ok = hw.judge_heartbeat(heartbeat(run_id="run-11"), NOW)
        actions = hw.plan_watchdog_actions(ok, existing, "wd-2", hw.hf.iso(NOW))
        self.assertEqual([a["action"] for a in actions], ["resolve"])
        self.assertEqual(actions[0]["issue"], 55)
        self.assertIn("run-11", actions[0]["comment"])

    def test_ok_without_alert_plans_nothing(self):
        ok = hw.judge_heartbeat(heartbeat(), NOW)
        self.assertEqual(hw.plan_watchdog_actions(ok, [], "wd-1", hw.hf.iso(NOW)), [])

    def test_failed_judgement_plans_nothing(self):
        failed = hw.judge_heartbeat(heartbeat(generated_at="2026-11-27T05:17:00Z"), NOW)
        self.assertEqual(
            hw.plan_watchdog_actions(failed, [], "wd-1", hw.hf.iso(NOW)), []
        )


class FetchTests(unittest.TestCase):
    """The heartbeat read must not read rclone's startup NOTICE as a miss.

    rclone prints `NOTICE: Config file "...rclone.conf" not found - using
    defaults` on every invocation (this workflow configures rclone purely
    from the environment). Matching "not found" anywhere in stderr
    therefore turned a read that failed for any other reason — Forbidden,
    a timeout — into "no heartbeat exists", i.e. a probe-missed alert
    claiming the probe never ran (#31547). Only a missing object is a
    miss; every other read failure is FAILED and proves nothing.
    """

    def fake_run(self, stderr="", stdout="{}"):
        def _run(argv, timeout=None):
            if stderr:
                raise RuntimeError(f"{' '.join(argv[:3])} failed: {stderr}")
            return stdout

        return _run

    def test_object_not_found_is_missing(self):
        hw._run = self.fake_run(
            stderr="ERROR : github-backup/hosted-freshness/heartbeat.json: "
            "object not found"
        )
        self.assertIsNone(hw.fetch_heartbeat("supabase-backups"))

    def test_config_notice_alone_is_not_a_miss(self):
        hw._run = self.fake_run(
            stderr="ESOCKETTIMEDOUT: connection timed out",
            stdout="",
        )
        with self.assertRaises(RuntimeError):
            hw.fetch_heartbeat("supabase-backups")

    def test_notice_plus_forbidden_is_not_a_miss(self):
        stderr = (
            "2026/12/25 06:17:50 NOTICE: Config file "
            '"/home/runner/.config/rclone/rclone.conf" not found - using defaults\n'
            "ERROR : github-backup/hosted-freshness/heartbeat.json: "
            "Forbidden: 403"
        )
        hw._run = self.fake_run(stderr=stderr)
        with self.assertRaises(RuntimeError):
            hw.fetch_heartbeat("supabase-backups")

    def test_notice_plus_object_not_found_is_missing(self):
        stderr = (
            'NOTICE: Config file "/home/runner/.config/rclone/rclone.conf" '
            "not found - using defaults\n"
            "ERROR : github-backup/hosted-freshness/heartbeat.json: "
            "object not found"
        )
        hw._run = self.fake_run(stderr=stderr)
        self.assertIsNone(hw.fetch_heartbeat("supabase-backups"))

    def test_missing_pointer_falls_back_to_newest_immutable_run_record(self):
        calls = []
        saved = heartbeat(run_id="51585486678")

        def _run(argv, timeout=None):
            calls.append(argv)
            if argv[1] == "cat" and argv[2].endswith(hw.HEARTBEAT_KEY):
                raise RuntimeError("rclone cat failed: object not found")
            if argv[1] == "lsjson":
                return '[{"Name":"51585486678-1.json"},{"Name":"51524987599-1.json"},{"Name":"51585486678-2.json"}]'
            if argv[1] == "cat" and argv[2].endswith("runs/51585486678-2.json"):
                return json.dumps(saved)
            raise AssertionError(f"unexpected rclone command: {argv}")

        hw._run = _run
        self.assertEqual(hw.fetch_heartbeat("supabase-backups"), saved)
        self.assertEqual(
            calls[-1][2],
            "r2bak:supabase-backups/" + hw.RUNS_PREFIX + "/51585486678-2.json",
        )

    def test_missing_pointer_and_forbidden_history_list_is_failed(self):
        def _run(argv, timeout=None):
            if argv[1] == "cat":
                raise RuntimeError("rclone cat failed: object not found")
            raise RuntimeError("rclone lsjson failed: Forbidden: 403")

        hw._run = _run
        with self.assertRaisesRegex(RuntimeError, "Forbidden"):
            hw.fetch_heartbeat("supabase-backups")


class WorkflowTests(unittest.TestCase):
    def test_probe_publishes_immutable_run_before_current_pointer(self):
        root = os.path.abspath(os.path.join(os.path.dirname(__file__), "../../.."))
        with open(
            os.path.join(root, ".github/workflows/github-backup-hosted-freshness.yml"),
            encoding="utf-8",
        ) as workflow_file:
            workflow = workflow_file.read()
        archived = '"r2bak:supabase-backups/github-backup/hosted-freshness/runs/${{ github.run_id }}-${{ github.run_attempt }}.json"'
        pointer = (
            '"r2bak:supabase-backups/github-backup/hosted-freshness/heartbeat.json"'
        )
        self.assertIn(archived, workflow)
        self.assertIn(pointer, workflow)
        self.assertLess(workflow.index(archived), workflow.index(pointer))


class RunTests(unittest.TestCase):
    def test_read_failure_is_failed_and_alerts_nothing(self):
        def boom():
            raise RuntimeError("rclone cat failed: connection reset")

        readout, exit_code = hw.run(
            NOW, "wd-1", boom, [], False, "developing-today/code"
        )
        self.assertEqual(readout["status"], hw.FAILED)
        self.assertEqual(readout["actions"], [])
        self.assertEqual(exit_code, 1)
        self.assertIn("could not run", readout["detail"])

    def test_ok_run_exits_zero(self):
        readout, exit_code = hw.run(
            NOW, "wd-1", lambda: heartbeat(), [], False, "developing-today/code"
        )
        self.assertEqual(readout["status"], hw.OK)
        self.assertEqual(exit_code, 0)

    def test_missed_run_exits_one_and_plans_create(self):
        readout, exit_code = hw.run(
            NOW, "wd-1", lambda: None, [], False, "developing-today/code"
        )
        self.assertEqual(readout["status"], hw.MISSED)
        self.assertEqual([a["action"] for a in readout["actions"]], ["create"])
        self.assertEqual(exit_code, 1)


if __name__ == "__main__":
    unittest.main()
