import hashlib
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import rfc8737_acme_tls_alpn as acme  # noqa: E402

KEY_AUTH = "token-value.thumbprint-value"
NOW = 1_700_000_000


def good_cert():
    return {
        "san_dns": ["example.com"],
        "extensions": [
            {
                "oid": acme.ACME_IDENTIFIER_OID,
                "critical": True,
                "value": acme.expected_extension_value(KEY_AUTH),
            }
        ],
        "not_before": NOW - 60,
        "not_after": NOW + 3600,
    }


def observation(**over):
    obs = {
        "offered_alpn": ["acme-tls/1"],
        "negotiated_alpn": "acme-tls/1",
        "cert": good_cert(),
        "identifier": "example.com",
        "key_authorization": KEY_AUTH,
        "now": NOW,
        "app_data_bytes": 0,
        "closed_after_handshake": True,
    }
    obs.update(over)
    return obs


class AcmeTlsAlpnTest(unittest.TestCase):
    def test_der_octet_string_roundtrip(self):
        for payload in (b"", b"\x00" * 32, b"x" * 200):
            encoded = acme.der_octet_string(payload)
            self.assertEqual(acme.parse_der_octet_string(encoded), payload)
        self.assertEqual(acme.der_octet_string(b"\x00" * 32)[:2], b"\x04\x20")

    def test_der_rejects_noncanonical(self):
        for bad in (
            b"\x04\x80\x00\x00",  # indefinite
            b"\x04\x81\x20" + b"\x00" * 32,  # long form, short len
            b"\x04\x20" + b"\x00" * 31,  # truncated
            b"\x04\x01\x00extra",  # trailing
            b"\x05\x00",
        ):  # wrong tag
            with self.assertRaises(ValueError, msg=bad.hex()):
                acme.parse_der_octet_string(bad)

    def test_extension_value_is_sha256_of_key_authorization(self):
        value = acme.expected_extension_value(KEY_AUTH)
        self.assertEqual(
            acme.parse_der_octet_string(value),
            hashlib.sha256(KEY_AUTH.encode()).digest(),
        )

    def test_good_cert_and_support(self):
        self.assertEqual(
            acme.validate_challenge_cert(
                good_cert(),
                identifier="EXAMPLE.com",
                key_authorization=KEY_AUTH,
                now=NOW,
            ),
            [],
        )
        self.assertEqual(
            acme.check_support(observation()), {"supported": True, "failures": []}
        )

    def test_cert_failures(self):
        cert = good_cert()
        cert["extensions"][0]["critical"] = False
        self.assertIn(
            "acme_extension_not_critical",
            acme.validate_challenge_cert(
                cert, identifier="example.com", key_authorization=KEY_AUTH, now=NOW
            ),
        )
        cert = good_cert()
        cert["san_dns"] = ["other.example"]
        self.assertIn(
            "san_missing_identifier",
            acme.validate_challenge_cert(
                cert, identifier="example.com", key_authorization=KEY_AUTH, now=NOW
            ),
        )
        self.assertIn(
            "acme_extension_digest_mismatch",
            acme.validate_challenge_cert(
                good_cert(),
                identifier="example.com",
                key_authorization="wrong",
                now=NOW,
            ),
        )
        self.assertIn(
            "cert_not_currently_valid",
            acme.validate_challenge_cert(
                good_cert(),
                identifier="example.com",
                key_authorization=KEY_AUTH,
                now=NOW + 99999,
            ),
        )

    def test_handshake_failures(self):
        result = acme.check_support(
            observation(
                offered_alpn=["acme-tls/1", "h2"],
                negotiated_alpn="h2",
                app_data_bytes=12,
                closed_after_handshake=False,
            )
        )
        self.assertFalse(result["supported"])
        for code in (
            "validator_must_offer_only_acme_tls_1",
            "acme_tls_1_not_negotiated",
            "application_data_sent",
            "not_closed_after_handshake",
        ):
            self.assertIn(code, result["failures"])
        self.assertIn(
            "no_certificate", acme.check_support(observation(cert=None))["failures"]
        )


if __name__ == "__main__":
    unittest.main()
