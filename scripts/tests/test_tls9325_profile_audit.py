import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tls9325_profile_audit import audit_profile


def good(**over):
    profile = {
        "versions": ["TLS1.3", "TLS1.2"],
        "ciphers": ["TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256"],
        "ticket_key_age_hours": 12,
        "ticket_lifetime_hours": 12,
        "prefer_server_ciphers": True,
    }
    profile.update(over)
    return profile


class Tls9325Tests(unittest.TestCase):
    def test_good_profile_passes(self):
        self.assertEqual(audit_profile(good()), [])

    def test_tls10_forbidden(self):
        self.assertIn(
            "forbidden-version", audit_profile(good(versions=["TLS1.3", "TLS1.0"]))
        )

    def test_dtls10_forbidden_and_no_tls13(self):
        codes = audit_profile(good(versions=["DTLS1.0", "DTLS1.2"]))
        self.assertIn("forbidden-version", codes)
        self.assertIn("no-tls13", codes)

    def test_rc4_and_null_forbidden(self):
        codes = audit_profile(
            good(
                ciphers=[
                    "TLS_ECDHE_RSA_WITH_RC4_128_SHA",
                    "TLS_ECDHE_RSA_WITH_NULL_SHA",
                ]
            )
        )
        self.assertEqual(len([c for c in codes if c.startswith("forbidden-cipher")]), 2)

    def test_static_rsa_flagged(self):
        codes = audit_profile(good(ciphers=["TLS_RSA_WITH_AES_128_GCM_SHA256"]))
        self.assertTrue(any(c.startswith("static-rsa") for c in codes))

    def test_weak_bits_flagged(self):
        codes = audit_profile(good(ciphers=["TLS_ECDHE_RSA_WITH_AES_64_GCM_SHA256"]))
        self.assertTrue(any(c.startswith("weak-cipher") for c in codes))

    def test_ticket_bounds(self):
        codes = audit_profile(
            good(ticket_key_age_hours=24 * 8, ticket_lifetime_hours=48)
        )
        self.assertIn("ticket-key-too-old", codes)
        self.assertIn("ticket-lifetime-too-long", codes)

    def test_client_preference_and_empty_versions(self):
        self.assertIn(
            "client-cipher-preference", audit_profile(good(prefer_server_ciphers=False))
        )
        self.assertIn("no-versions", audit_profile(good(versions=[])))


if __name__ == "__main__":
    unittest.main()
