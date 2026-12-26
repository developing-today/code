import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import routine_task_architecture_guard as guard


class TestGuard(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(guard.validate(guard.GOOD), [])

    def test_rule_0_merged_job_count(self):
        record = dict(guard.GOOD)
        record["merged_job_count"] = 2
        self.assertTrue(guard.validate(record))

    def test_rule_1_scheduling_basis(self):
        record = dict(guard.GOOD)
        record["scheduling_basis"] = "counter"
        self.assertTrue(guard.validate(record))

    def test_rule_2_todo_allowlists(self):
        record = dict(guard.GOOD)
        record["todo_allowlists"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_3_mcpx_rebuild_trigger(self):
        record = dict(guard.GOOD)
        record["mcpx_rebuild_trigger"] = "every-run"
        self.assertTrue(guard.validate(record))

    def test_rule_4_timeout_seconds(self):
        record = dict(guard.GOOD)
        record["timeout_seconds"] = 900
        self.assertTrue(guard.validate(record))

    def test_rule_5_living_doc(self):
        record = dict(guard.GOOD)
        record["living_doc"] = ""
        self.assertTrue(guard.validate(record))

    def test_rule_6_verified_working(self):
        record = dict(guard.GOOD)
        record["verified_working"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_7_successor_supersedes(self):
        record = dict(guard.GOOD)
        record["successor_supersedes"] = True
        self.assertTrue(guard.validate(record))


if __name__ == "__main__":
    unittest.main()
