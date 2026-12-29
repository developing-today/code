import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from ecdsa_nonce_guard import audit_source, check_signature_batch, check_signer_config


class EcdsaNonceGuardTest(unittest.TestCase):
    def test_rfc6979_ok(self):
        self.assertEqual(
            check_signer_config({"nonce_mode": "rfc6979", "rejection_sampling": True}),
            [],
        )

    def test_raw_os_rng_flagged(self):
        findings = check_signer_config(
            {"nonce_mode": "os_rng", "rejection_sampling": True}
        )
        self.assertTrue(any("RFC 6979" in f for f in findings))

    def test_missing_rejection_sampling_flagged(self):
        findings = check_signer_config({"nonce_mode": "rfc6979"})
        self.assertTrue(any("rejection" in f for f in findings))

    def test_hardware_needs_hedged_and_entropy(self):
        findings = check_signer_config(
            {
                "nonce_mode": "rfc6979",
                "rejection_sampling": True,
                "hardware_exposed": True,
            }
        )
        self.assertTrue(any("hedged" in f for f in findings))
        self.assertTrue(any("extra entropy" in f for f in findings))
        self.assertEqual(
            check_signer_config(
                {
                    "nonce_mode": "rfc6979+hedged",
                    "rejection_sampling": True,
                    "hardware_exposed": True,
                    "extra_entropy": "trng-32B",
                }
            ),
            [],
        )

    def test_nonce_reuse_allowed_flagged(self):
        findings = check_signer_config(
            {
                "nonce_mode": "hedged",
                "rejection_sampling": True,
                "nonce_reuse_allowed": True,
            }
        )
        self.assertTrue(any("reuse" in f for f in findings))

    def test_batch_reuse_detected(self):
        self.assertTrue(check_signature_batch([(7, "a"), (7, "b")]))
        self.assertEqual(check_signature_batch([(7, "a"), (8, "b")]), [])

    def test_batch_deterministic_repeat_ok(self):
        self.assertEqual(check_signature_batch([(7, "a"), (7, "a")]), [])

    def test_source_random_nonce(self):
        self.assertTrue(audit_source("nonce = rand::random()"))
        self.assertEqual(
            audit_source("# RFC 6979 HMAC-DRBG derivation\nk = derive_rfc6979(key, h)"),
            [],
        )


if __name__ == "__main__":
    unittest.main()
