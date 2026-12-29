import sys, pathlib, unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from jwt_rfc7518_verifier_policy import *

KEYS = [
    {"kid": "rsa-1", "kty": "RSA", "alg": "RS256", "key_bits": 3072},
    {"kid": "ec-1", "kty": "EC", "alg": "ES384", "curve": "P-384"},
]


class T(unittest.TestCase):
    def test_valid_key_set(self):
        self.assertEqual(validate_key_set(KEYS), [])

    def test_alg_none_rejected(self):
        self.assertTrue(
            validate_key({"kid": "x", "kty": "oct", "alg": "none", "key_bits": 256})
        )
        self.assertTrue(check_token_header({"alg": "none", "kid": "rsa-1"}, KEYS))

    def test_hmac_minimum_key_size(self):
        self.assertTrue(
            validate_key({"kid": "h", "kty": "oct", "alg": "HS256", "key_bits": 255})
        )
        self.assertEqual(
            validate_key({"kid": "h", "kty": "oct", "alg": "HS256", "key_bits": 256}),
            [],
        )
        # HS512 needs a 512-bit secret (RFC 7518 Section 3.2).
        self.assertTrue(
            validate_key({"kid": "h", "kty": "oct", "alg": "HS512", "key_bits": 256})
        )

    def test_rsa_minimum_modulus(self):
        self.assertTrue(
            validate_key({"kid": "r", "kty": "RSA", "alg": "PS256", "key_bits": 1024})
        )
        self.assertEqual(
            validate_key({"kid": "r", "kty": "RSA", "alg": "PS256", "key_bits": 2048}),
            [],
        )

    def test_ec_curve_must_match_alg(self):
        self.assertTrue(
            validate_key({"kid": "e", "kty": "EC", "alg": "ES256", "curve": "P-384"})
        )
        self.assertEqual(
            validate_key({"kid": "e", "kty": "EC", "alg": "ES512", "curve": "P-521"}),
            [],
        )

    def test_kty_alg_family_confusion(self):
        errors = validate_key(
            {"kid": "r", "kty": "oct", "alg": "RS256", "key_bits": 4096}
        )
        self.assertTrue(any("confusion" in e for e in errors))

    def test_one_alg_per_kid(self):
        dup = KEYS + [{"kid": "rsa-1", "kty": "oct", "alg": "HS256", "key_bits": 256}]
        errors = validate_key_set(dup)
        self.assertTrue(any("one alg per kid" in e for e in errors))

    def test_unpinned_key_rejected(self):
        self.assertTrue(validate_key({"kid": "r", "kty": "RSA", "key_bits": 2048}))
        self.assertTrue(validate_key_set([]))

    def test_token_header_pinning(self):
        self.assertEqual(
            check_token_header({"alg": "ES384", "kid": "ec-1", "typ": "JWT"}, KEYS), []
        )
        self.assertTrue(check_token_header({"alg": "HS256", "kid": "rsa-1"}, KEYS))
        self.assertTrue(check_token_header({"alg": "RS256", "kid": "unknown"}, KEYS))
        self.assertTrue(check_token_header({"alg": "RS256"}, KEYS))


if __name__ == "__main__":
    unittest.main()
