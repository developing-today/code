import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from keyless_custody_recovery_guard import validate_recovery, MIN_COOLING_OFF_SECONDS

REQ = {
    "factors": ["recovery-code", "hardware-key"],
    "new_key_challenge_verified": True,
    "new_key_fingerprint": "new",
    "old_key_fingerprint": "old",
    "cooling_off_started_at": 0,
    "old_binding_revoked_on_complete": True,
    "audit_record_names_factors": True,
}
NOW = MIN_COOLING_OFF_SECONDS


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(validate_recovery(REQ, NOW), [])

    def test_single_factor_refused(self):
        self.assertTrue(validate_recovery(dict(REQ, factors=["recovery-code"]), NOW))

    def test_old_key_proof_skips_cooling_off(self):
        self.assertEqual(validate_recovery(dict(REQ, factors=["old-key-proof"]), 0), [])

    def test_cooling_off_not_elapsed(self):
        self.assertTrue(validate_recovery(REQ, 60))

    def test_veto_refused(self):
        self.assertTrue(validate_recovery(dict(REQ, old_key_vetoed=True), NOW))

    def test_email_link_only_refused(self):
        self.assertTrue(validate_recovery(dict(REQ, email_link_only=True), NOW))

    def test_duplicate_factor_refused(self):
        self.assertTrue(
            validate_recovery(
                dict(REQ, factors=["recovery-code", "recovery-code"]), NOW
            )
        )

    def test_old_binding_must_revoke(self):
        self.assertTrue(
            validate_recovery(dict(REQ, old_binding_revoked_on_complete=False), NOW)
        )


if __name__ == "__main__":
    unittest.main()
