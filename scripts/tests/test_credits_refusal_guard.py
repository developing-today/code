import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from credits_refusal_guard import classify, owner_action_required  # noqa: E402


class TestCreditsRefusalGuard(unittest.TestCase):
    def test_real_answer_ok(self):
        self.assertEqual(classify("Here is the answer.", 42, "succeeded"), [])

    def test_credits_refusal_false_success(self):
        got = classify("⚠ Your AI credits balance is too low to continue.",
                       0, "succeeded")
        self.assertEqual(got, ["credits-refusal", "false-success"])
        self.assertTrue(owner_action_required(got))

    def test_credits_refusal_failed_outcome_not_false_success(self):
        self.assertEqual(classify("insufficient credits", 0, "failed"),
                         ["credits-refusal"])

    def test_auth_refusal_distinct_from_credits(self):
        got = classify("Unauthorized: invalid API key", 0, "failed")
        self.assertEqual(got, ["auth-refusal"])
        self.assertTrue(owner_action_required(got))

    def test_empty_generation(self):
        self.assertEqual(classify("", 0, "succeeded"), ["empty-generation"])
        self.assertEqual(classify(None, 0, "failed"), ["empty-generation"])

    def test_unmetered_output(self):
        self.assertEqual(classify("Some prose.", 0, "succeeded"),
                         ["unmetered-output"])

    def test_refusal_with_tokens_still_refusal(self):
        got = classify("Your credits balance is too low.", 5, "succeeded")
        self.assertIn("credits-refusal", got)

    def test_no_owner_action_for_healthy(self):
        self.assertFalse(owner_action_required([]))


if __name__ == "__main__":
    unittest.main()
