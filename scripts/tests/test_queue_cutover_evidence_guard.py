import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from queue_cutover_evidence_guard import GOOD, findings


class QueueCutoverEvidenceGuardTest(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(findings(GOOD), [])

    def test_stale_evidence_flagged(self):
        out = findings(
            {**GOOD, "evidence_age_seconds": 586674, "conclusion": "failure"}
        )
        self.assertTrue(any("stale evidence" in f for f in out))

    def test_missing_secret_named(self):
        out = findings({**GOOD, "secret_present": False, "conclusion": "failure"})
        self.assertTrue(any("TURSO_FLEET_QUEUE_RW_TOKEN" in f for f in out))

    def test_unknown_leg_flagged(self):
        self.assertTrue(findings({**GOOD, "leg": "mystery", "conclusion": "failure"}))

    def test_negative_age_flagged(self):
        self.assertTrue(
            findings({**GOOD, "evidence_age_seconds": -5, "conclusion": "failure"})
        )

    def test_non_positive_bound_flagged(self):
        self.assertTrue(
            findings({**GOOD, "max_age_seconds": 0, "conclusion": "failure"})
        )

    def test_success_despite_stale_flagged(self):
        out = findings({**GOOD, "evidence_age_seconds": 586674})
        self.assertTrue(any("concluded success" in f for f in out))

    def test_legacy_leg_fresh_passes(self):
        self.assertEqual(findings({**GOOD, "leg": "legacy"}), [])


if __name__ == "__main__":
    unittest.main()
