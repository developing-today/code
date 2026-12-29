import sys, os, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from x509_rfc9295_lint import lint, self_check


class T(unittest.TestCase):
    def test_self(self):
        self.assertTrue(self_check())

    def test_x25519_ok(self):
        self.assertEqual(
            lint({"algorithm": "X25519", "key_usage": ["keyAgreement"]}), []
        )

    def test_x448_encipherment_forbidden(self):
        self.assertTrue(
            lint(
                {
                    "algorithm": "1.3.101.111",
                    "key_usage": ["keyAgreement", "dataEncipherment"],
                }
            )
        )

    def test_x25519_needs_agreement(self):
        self.assertTrue(lint({"algorithm": "X25519", "key_usage": []}))

    def test_ed_end_entity_ok(self):
        self.assertEqual(
            lint({"algorithm": "Ed448", "key_usage": ["digitalSignature"]}), []
        )

    def test_ed_end_entity_ca_bits(self):
        self.assertTrue(
            lint(
                {
                    "algorithm": "Ed25519",
                    "key_usage": ["digitalSignature", "keyCertSign"],
                }
            )
        )

    def test_ed_agreement_forbidden(self):
        self.assertTrue(
            lint(
                {
                    "algorithm": "Ed25519",
                    "key_usage": ["digitalSignature", "keyAgreement"],
                }
            )
        )

    def test_other_alg_ignored_and_missing_ku(self):
        self.assertEqual(lint({"algorithm": "RSA", "key_usage": None}), [])
        self.assertTrue(lint({"algorithm": "Ed25519", "key_usage": None}))


if __name__ == "__main__":
    unittest.main()
