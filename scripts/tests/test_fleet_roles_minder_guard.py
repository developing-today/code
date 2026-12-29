import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import fleet_roles_minder_guard as guard


class TestGuard(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(guard.validate(guard.GOOD), [])

    def test_rule_0_minder_count(self):
        record = dict(guard.GOOD)
        record["minder_count"] = 2
        self.assertTrue(guard.validate(record))

    def test_rule_1_minder_kicks(self):
        record = dict(guard.GOOD)
        record["minder_kicks"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_2_catcher_interval_hours(self):
        record = dict(guard.GOOD)
        record["catcher_interval_hours"] = 4
        self.assertTrue(guard.validate(record))

    def test_rule_3_catcher_window_hours(self):
        record = dict(guard.GOOD)
        record["catcher_window_hours"] = 1
        self.assertTrue(guard.validate(record))

    def test_rule_4_blocked_claim_validator(self):
        record = dict(guard.GOOD)
        record["blocked_claim_validator"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_5_advocate_versions(self):
        record = dict(guard.GOOD)
        record["advocate_versions"] = ["muse"]
        self.assertTrue(guard.validate(record))

    def test_rule_6_absorbed_crons_deleted_after_clean_run(self):
        record = dict(guard.GOOD)
        record["absorbed_crons_deleted_after_clean_run"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_7_living_doc(self):
        record = dict(guard.GOOD)
        record["living_doc"] = ""
        self.assertTrue(guard.validate(record))


if __name__ == "__main__":
    unittest.main()
