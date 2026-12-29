import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import interrupted_effect_authority_guard as guard


class TestGuard(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(guard.validate(guard.GOOD), [])

    def test_rule_0_durable_intent(self):
        record = dict(guard.GOOD)
        record["durable_intent"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_1_receipts_readable(self):
        record = dict(guard.GOOD)
        record["receipts_readable"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_2_expected_effect_count(self):
        record = dict(guard.GOOD)
        record["expected_effect_count"] = 2
        self.assertTrue(guard.validate(record))

    def test_rule_3_lost_response_handled(self):
        record = dict(guard.GOOD)
        record["lost_response_handled"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_4_grant_change_handled(self):
        record = dict(guard.GOOD)
        record["grant_change_handled"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_5_no_idempotency_uncertainty(self):
        record = dict(guard.GOOD)
        record["no_idempotency_uncertainty"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_6_inventory_updated(self):
        record = dict(guard.GOOD)
        record["inventory_updated"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_7_retry_contract_unblocked(self):
        record = dict(guard.GOOD)
        record["retry_contract_unblocked"] = False
        self.assertTrue(guard.validate(record))


if __name__ == "__main__":
    unittest.main()
