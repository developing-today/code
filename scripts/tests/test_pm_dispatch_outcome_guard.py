import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pm_dispatch_outcome_guard import classify


class PmDispatchOutcomeGuardTest(unittest.TestCase):
    def test_immediate_success_ok(self):
        self.assertEqual(classify([201]), ("ok", []))

    def test_gateway_retries_upstream_blocked(self):
        self.assertEqual(classify([502, 502, 502])[0], "upstream-blocked")

    def test_401_after_502_is_token_expiry_not_repo_defect(self):
        verdict, notes = classify([502, 502, 401])
        self.assertEqual(verdict, "upstream-blocked")
        self.assertIn("token expired", notes[0])

    def test_transport_failure_upstream_blocked(self):
        self.assertEqual(classify([0, 0])[0], "upstream-blocked")

    def test_plain_4xx_is_request_defect(self):
        self.assertEqual(classify([422])[0], "request-defect")

    def test_attempt_bound_enforced(self):
        self.assertEqual(classify([502, 502, 502, 502])[0], "contract-violation")

    def test_retried_success_needs_idempotency_key(self):
        self.assertEqual(classify([502, 201])[0], "contract-violation")
        self.assertEqual(classify([502, 201], idempotency_key="k1")[0], "ok")

    def test_empty_attempts_violation(self):
        self.assertEqual(classify([])[0], "contract-violation")


if __name__ == "__main__":
    unittest.main()
