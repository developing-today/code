import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from id_e2e_nightly_staleness_guard import GOOD, findings


class IdE2eNightlyStalenessGuardTest(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(findings(GOOD), [])

    def test_stale_without_track_flagged(self):
        out = findings(
            {
                **GOOD,
                "last_success_age_hours": 96,
                "conclusion": "failure",
                "healthy": False,
            }
        )
        self.assertTrue(any("ageing silently" in f for f in out))

    def test_stale_with_track_ok(self):
        out = findings(
            {
                **GOOD,
                "last_success_age_hours": 96,
                "track_open": True,
                "consecutive_failures": 1,
                "latest_run_url": "https://example.invalid/run",
                "conclusion": "failure",
                "healthy": False,
            }
        )
        self.assertEqual(out, [])

    def test_repeated_failures_need_escalation(self):
        out = findings(
            {
                **GOOD,
                "consecutive_failures": 4,
                "latest_run_url": "https://example.invalid/run",
                "conclusion": "failure",
                "healthy": False,
            }
        )
        self.assertTrue(any("escalation" in f for f in out))

    def test_failure_without_run_url_flagged(self):
        out = findings(
            {
                **GOOD,
                "consecutive_failures": 1,
                "conclusion": "failure",
                "healthy": False,
            }
        )
        self.assertTrue(any("run URL" in f for f in out))

    def test_success_claim_with_failures_flagged(self):
        out = findings(
            {
                **GOOD,
                "consecutive_failures": 2,
                "latest_run_url": "https://example.invalid/run",
            }
        )
        self.assertTrue(any("claims success" in f for f in out))

    def test_negative_age_flagged(self):
        self.assertTrue(findings({**GOOD, "last_success_age_hours": -1}))

    def test_healthy_despite_violations_flagged(self):
        out = findings({**GOOD, "last_success_age_hours": 96, "conclusion": "failure"})
        self.assertTrue(any("marked healthy" in f for f in out))


if __name__ == "__main__":
    unittest.main()
