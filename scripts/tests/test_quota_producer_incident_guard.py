import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from quota_producer_incident_guard import classify, should_escalate, next_state


class T(unittest.TestCase):
    def test_missing_object_named(self):
        self.assertEqual(
            classify("subscription_quota object missing"), "quota-object-missing"
        )

    def test_unreachable_named(self):
        self.assertEqual(classify("ECONNREFUSED"), "producer-unreachable")

    def test_auth_named(self):
        self.assertEqual(classify("HTTP 401"), "auth-rejected")

    def test_blank_unknown(self):
        self.assertEqual(classify(""), "unknown")

    def test_escalates_at_threshold(self):
        self.assertTrue(should_escalate(7, True, False))

    def test_no_duplicate_escalation(self):
        self.assertFalse(should_escalate(9, True, True))

    def test_rungs_must_be_spent(self):
        self.assertFalse(should_escalate(9, False, False))

    def test_recovery_closes(self):
        self.assertEqual(next_state("open", True), "closed")


if __name__ == "__main__":
    unittest.main()
