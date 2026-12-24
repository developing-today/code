import importlib.util
import pathlib
import sys
import unittest

_PATH = pathlib.Path(__file__).resolve().parents[1] / "rfc9711_eat.py"
_spec = importlib.util.spec_from_file_location("rfc9711_eat", _PATH)
mod = importlib.util.module_from_spec(_spec)
sys.modules[_spec.name] = mod
_spec.loader.exec_module(mod)

EVIDENCE = {
    1: "https://attester.example",
    6: 1_700_000_000,
    10: b"0123456789abcdef",
    11: b"\x01" + b"\x02" * 16,
    18: 4,
    30: 2,
}


class ClaimKeyTests(unittest.TestCase):
    def test_valid_evidence_claims_pass(self):
        self.assertEqual(mod.validate_claims(dict(EVIDENCE), mod.EVIDENCE_PROFILE),
                         EVIDENCE)

    def test_non_integer_keys_rejected_including_bool(self):
        for bad_key in ("nonce", 10.0, True, None):
            claims = dict(EVIDENCE)
            claims[bad_key] = b"x"
            with self.assertRaises(mod.EatError, msg=repr(bad_key)):
                mod.validate_claims(claims, mod.EVIDENCE_PROFILE)

    def test_unknown_key_needs_extension_profile(self):
        claims = dict(EVIDENCE)
        claims[9999] = "x"
        with self.assertRaises(mod.EatError):
            mod.validate_claims(claims, mod.EVIDENCE_PROFILE)
        profile = mod.VerifierProfile(name="ext", allow_extension_claims=True)
        mod.validate_claims(claims, profile)

    def test_claim_types_and_ranges(self):
        for mutate in (
            {10: b"short"},            # nonce below 8 octets
            {10: "not-bytes"},
            {18: 9},                   # unregistered dbgstat
            {30: 99},                  # unregistered intuse
            {6: True},                 # bool is not an integer claim
            {4: 1_600_000_000},        # exp before iat
        ):
            claims = dict(EVIDENCE)
            claims.update(mutate)
            with self.assertRaises(mod.EatError, msg=repr(mutate)):
                mod.validate_claims(claims, mod.EVIDENCE_PROFILE)


class ProfileSeparationTests(unittest.TestCase):
    def test_evidence_forbids_measres_results_require_it(self):
        claims = dict(EVIDENCE)
        claims[29] = [["firmware", 1]]
        with self.assertRaises(mod.EatError):
            mod.validate_claims(claims, mod.EVIDENCE_PROFILE)
        results = {1: "https://verifier.example", 29: [["firmware", 1]], 30: 1}
        mod.validate_claims(results, mod.RESULTS_PROFILE)
        with self.assertRaises(mod.EatError):
            mod.validate_claims({30: 1}, mod.RESULTS_PROFILE)

    def test_evidence_requires_nonce_and_intuse_scope(self):
        claims = dict(EVIDENCE)
        del claims[10]
        with self.assertRaises(mod.EatError):
            mod.validate_claims(claims, mod.EVIDENCE_PROFILE)
        results = {29: [["fw", 1]], 30: 3}  # provisioning not a results use
        with self.assertRaises(mod.EatError):
            mod.validate_claims(results, mod.RESULTS_PROFILE)


class EnvelopeOrderingTests(unittest.TestCase):
    def test_signature_verified_before_claims_parsed(self):
        decoded = []

        def decode(payload):
            decoded.append(payload)
            return {"not": "integer keys"}

        with self.assertRaises(mod.SignatureError):
            mod.verify_eat(
                {"payload": b"claims", "signature": b"bad"},
                verify_signature=lambda payload, sig: False,
                decode_claims=decode,
            )
        self.assertEqual(decoded, [])  # claims never touched

    def test_good_signature_then_claim_validation(self):
        claims = mod.verify_eat(
            {"payload": b"claims", "signature": b"sig"},
            verify_signature=lambda payload, sig: sig == b"sig",
            decode_claims=lambda payload: dict(EVIDENCE),
        )
        self.assertEqual(claims[10], EVIDENCE[10])
        with self.assertRaises(mod.EatError):
            mod.verify_eat(
                {"payload": b"claims", "signature": b"sig"},
                verify_signature=lambda payload, sig: True,
                decode_claims=lambda payload: {"iss": "text key"},
            )


if __name__ == "__main__":
    unittest.main()
