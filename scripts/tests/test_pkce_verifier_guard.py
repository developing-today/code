import sys, pathlib, unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from pkce_verifier_guard import *


class T(unittest.TestCase):
    def test_generate_256_bit_form(self):
        v = generate_verifier(lambda n: bytes(range(n)))
        self.assertEqual(len(v), 43)
        self.assertEqual(validate_verifier(v), [])

    def test_short_verifier_rejected(self):
        self.assertTrue(validate_verifier("abc123"))

    def test_padded_verifier_rejected(self):
        v = generate_verifier(lambda n: b"\x00" * n)
        self.assertTrue(validate_verifier(v + "="))

    def test_challenge_is_s256_digest(self):
        v = generate_verifier(lambda n: bytes(range(n)))
        challenge = challenge_for(v)
        self.assertEqual(len(challenge), 43)
        self.assertNotEqual(challenge, v)

    def test_plain_downgrade_refused(self):
        v = generate_verifier(lambda n: bytes(range(n)))
        findings = validate_authorize_params(
            {"code_challenge": v, "code_challenge_method": "plain"}
        )
        self.assertTrue(any("S256 only" in f for f in findings))

    def test_missing_method_is_plain_default_refused(self):
        v = generate_verifier(lambda n: bytes(range(n)))
        findings = validate_authorize_params({"code_challenge": challenge_for(v)})
        self.assertTrue(any("defaults to plain" in f for f in findings))

    def test_public_client_requires_challenge(self):
        self.assertTrue(validate_authorize_params({}, public_client=True))
        self.assertEqual(validate_authorize_params({}, public_client=False), [])

    def test_telemetry_leakage_flagged(self):
        v = generate_verifier(lambda n: bytes(range(n)))
        self.assertTrue(audit_telemetry([{"code_verifier": v}], v))
        self.assertTrue(audit_telemetry([{"url": f"/cb?x={v}"}], v))
        self.assertEqual(audit_telemetry([{"event": "login"}], v), [])


if __name__ == "__main__":
    unittest.main()
