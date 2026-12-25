import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import pending_questions_ledger_guard as guard


class TestGuard(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(guard.validate(guard.GOOD), [])

    def test_rule_0_ledger_count(self):
        record = dict(guard.GOOD)
        record["ledger_count"] = 2
        self.assertTrue(guard.validate(record))

    def test_rule_1_statuses(self):
        record = dict(guard.GOOD)
        record["statuses"] = ["unknown"]
        self.assertTrue(guard.validate(record))

    def test_rule_2_counts_sum_to_total(self):
        record = dict(guard.GOOD)
        record["counts_sum_to_total"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_3_answered_have_evidence(self):
        record = dict(guard.GOOD)
        record["answered_have_evidence"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_4_asked_in_ledger(self):
        record = dict(guard.GOOD)
        record["asked_in_ledger"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_5_mirror_present(self):
        record = dict(guard.GOOD)
        record["mirror_present"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_6_hourly_job(self):
        record = dict(guard.GOOD)
        record["hourly_job"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_7_consumers_named(self):
        record = dict(guard.GOOD)
        record["consumers_named"] = []
        self.assertTrue(guard.validate(record))


if __name__ == "__main__":
    unittest.main()
