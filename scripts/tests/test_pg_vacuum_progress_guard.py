import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pg_vacuum_progress_guard import (
    DIAGNOSTIC_SQL,
    GuardError,
    evaluate_row,
    evaluate_snapshot,
    lint_runbook,
)

HEALTHY = {
    "pid": 10,
    "phase": "vacuuming heap",
    "index_vacuum_count": 1,
    "dead_tuple_bytes": 100,
    "max_dead_tuple_bytes": 1000,
}


class PgVacuumProgressTests(unittest.TestCase):
    def test_healthy_row_clean(self):
        self.assertEqual(evaluate_row(HEALTHY, activity_pids={10}), [])

    def test_repeated_index_passes_flagged(self):
        findings = evaluate_row(dict(HEALTHY, index_vacuum_count=2))
        self.assertEqual(len(findings), 1)
        self.assertIn("maintenance_work_mem", findings[0])

    def test_dead_tuple_saturation_flagged(self):
        findings = evaluate_row(dict(HEALTHY, dead_tuple_bytes=1000))
        self.assertEqual(len(findings), 1)
        self.assertIn("saturated", findings[0])

    def test_near_saturation_flagged(self):
        findings = evaluate_row(dict(HEALTHY, dead_tuple_bytes=950))
        self.assertEqual(len(findings), 1)
        self.assertIn("90%", findings[0])
        self.assertEqual(evaluate_row(dict(HEALTHY, dead_tuple_bytes=899)), [])

    def test_truncating_heap_lock_stall_flagged(self):
        row = dict(
            HEALTHY,
            phase="truncating heap",
            wait_event_type="Lock",
            wait_event="relation",
        )
        self.assertEqual(len(evaluate_row(row)), 1)
        row = dict(
            HEALTHY,
            phase="truncating heap",
            wait_event_type="IO",
            wait_event="DataFileRead",
        )
        self.assertEqual(evaluate_row(row), [])

    def test_missing_activity_join_flagged(self):
        findings = evaluate_row(HEALTHY, activity_pids={99})
        self.assertEqual(len(findings), 1)
        self.assertIn("pg_stat_activity", findings[0])

    def test_malformed_rows_rejected(self):
        for bad in (
            dict(HEALTHY, pid=0),
            dict(HEALTHY, index_vacuum_count=-1),
            dict(HEALTHY, index_vacuum_count=True),
            {k: v for k, v in HEALTHY.items() if k != "pid"},
        ):
            with self.assertRaises(GuardError, msg=str(bad)):
                evaluate_row(bad)

    def test_snapshot_duplicate_pid_and_runbook_lint(self):
        findings = evaluate_snapshot([HEALTHY, dict(HEALTHY)])
        self.assertEqual(len(findings), 1)
        self.assertIn("duplicate", findings[0])
        self.assertEqual(lint_runbook(DIAGNOSTIC_SQL), [])
        self.assertEqual(len(lint_runbook("vacuum is slow")), 6)


if __name__ == "__main__":
    unittest.main()
