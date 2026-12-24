import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from score_verifier_oracle_guard import GOOD, findings


class ScoreVerifierOracleGuardTest(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(findings(GOOD), [])

    def test_unknown_score_200_flagged_as_leak(self):
        out = findings({**GOOD, "actual_status": 200, "passed": False})
        self.assertTrue(any("leaks acceptance" in f for f in out))

    def test_drifted_expectation_flagged(self):
        out = findings(
            {**GOOD, "expected_status": 200, "actual_status": 200, "passed": False}
        )
        self.assertTrue(any("drifted" in f for f in out))

    def test_server_error_never_satisfies(self):
        out = findings({**GOOD, "actual_status": 503, "passed": False})
        self.assertTrue(any("server error" in f for f in out))

    def test_unnamed_case_flagged(self):
        self.assertTrue(findings({**GOOD, "case": "whatever"}))

    def test_non_integer_status_flagged(self):
        self.assertTrue(findings({**GOOD, "actual_status": "404"}))

    def test_known_valid_needs_signature(self):
        out = findings(
            {"case": "known-valid", "expected_status": 200, "actual_status": 200}
        )
        self.assertTrue(any("signature" in f for f in out))

    def test_passed_despite_violations_flagged(self):
        out = findings({**GOOD, "actual_status": 200})
        self.assertTrue(any("marked passed" in f for f in out))


if __name__ == "__main__":
    unittest.main()
