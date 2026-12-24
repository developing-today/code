import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from voice_worker_env_guard import GOOD, findings


class VoiceWorkerEnvGuardTest(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(findings(GOOD), [])

    def test_missing_secret_named(self):
        out = findings({**GOOD, "present": ["VOICE_WORKER_TOKEN"], "verified": False})
        self.assertTrue(any("VOICE_WORKER_ACCOUNT is missing" in f for f in out))

    def test_value_disclosure_flagged(self):
        out = findings({**GOOD, "values_disclosed": True, "verified": False})
        self.assertTrue(any("disclosed" in f for f in out))

    def test_push_event_not_release_certified(self):
        out = findings({**GOOD, "event": "push", "verified": False})
        self.assertTrue(any("release environment" in f for f in out))

    def test_empty_required_flagged(self):
        self.assertTrue(
            findings({**GOOD, "required": [], "present": [], "verified": False})
        )

    def test_invalid_name_flagged(self):
        out = findings(
            {
                **GOOD,
                "required": ["lower-case"],
                "present": ["lower-case"],
                "verified": False,
            }
        )
        self.assertTrue(any("not a valid" in f for f in out))

    def test_duplicate_required_flagged(self):
        out = findings(
            {
                **GOOD,
                "required": ["VOICE_WORKER_TOKEN", "VOICE_WORKER_TOKEN"],
                "present": ["VOICE_WORKER_TOKEN"],
                "verified": False,
            }
        )
        self.assertTrue(any("duplicates" in f for f in out))

    def test_verified_despite_violations_flagged(self):
        out = findings({**GOOD, "present": []})
        self.assertTrue(any("marked verified" in f for f in out))


if __name__ == "__main__":
    unittest.main()
