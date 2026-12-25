import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import account_connection_campaign_guard as guard


class TestGuard(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(guard.validate(guard.GOOD), [])

    def test_rule_0_auth_preference(self):
        record = dict(guard.GOOD)
        record["auth_preference"] = ["oauth", "api"]
        self.assertTrue(guard.validate(record))

    def test_rule_1_new_mfa_only_if_forced(self):
        record = dict(guard.GOOD)
        record["new_mfa_only_if_forced"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_2_tokens_in_bitwarden_named(self):
        record = dict(guard.GOOD)
        record["tokens_in_bitwarden_named"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_3_token_values_in_record(self):
        record = dict(guard.GOOD)
        record["token_values_in_record"] = True
        self.assertTrue(guard.validate(record))

    def test_rule_4_checklist_complete(self):
        record = dict(guard.GOOD)
        record["checklist_complete"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_5_laptop_repeat_planned(self):
        record = dict(guard.GOOD)
        record["laptop_repeat_planned"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_6_completions_verified(self):
        record = dict(guard.GOOD)
        record["completions_verified"] = False
        self.assertTrue(guard.validate(record))

    def test_rule_7_living_doc(self):
        record = dict(guard.GOOD)
        record["living_doc"] = ""
        self.assertTrue(guard.validate(record))


if __name__ == "__main__":
    unittest.main()
