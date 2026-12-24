import base64
import os
import sys
import unittest

sys.path.insert(
    0, os.path.join(os.path.dirname(__file__), "..")
)

import http_basic_auth_strict as basic


class ChallengeTest(unittest.TestCase):
    def test_challenge_advertises_utf8(self):
        challenge = basic.build_challenge("fleet")
        self.assertIn('charset="UTF-8"', challenge)
        self.assertEqual(basic.parse_challenge(challenge)["realm"], "fleet")

    def test_challenge_without_charset_rejected(self):
        with self.assertRaises(ValueError):
            basic.parse_challenge('Basic realm="fleet"')
        with self.assertRaises(ValueError):
            basic.parse_challenge('Basic realm="fleet", charset="ISO-8859-1"')

    def test_realm_injection_rejected(self):
        for realm in ('a"b', "a\r\nInjected: x", ""):
            with self.assertRaises(ValueError):
                basic.build_challenge(realm)


class CredentialsTest(unittest.TestCase):
    def test_round_trip_with_colons_in_password(self):
        value = basic.encode_credentials("drewry", "p:a:ss")
        self.assertEqual(
            basic.parse_authorization(value), ("drewry", "p:a:ss")
        )

    def test_user_id_colon_and_controls_rejected(self):
        for user in ("a:b", "a\nb", ""):
            with self.assertRaises(ValueError):
                basic.encode_credentials(user, "pw")
        with self.assertRaises(ValueError):
            basic.encode_credentials("user", "p\x01w")

    def test_cleartext_transport_refused(self):
        value = basic.encode_credentials("user", "pw")
        with self.assertRaises(ValueError):
            basic.parse_authorization(value, transport="http")
        self.assertEqual(
            basic.parse_authorization(
                value, transport="http-loopback", allow_loopback_http=True
            ),
            ("user", "pw"),
        )

    def test_noncanonical_and_invalid_base64_rejected(self):
        with self.assertRaises(ValueError):
            basic.parse_authorization("Basic !!!")
        raw = base64.b64encode(b"user:pw").decode("ascii")
        with self.assertRaises(ValueError):
            basic.parse_authorization("Basic " + raw.rstrip("="))

    def test_non_utf8_and_separatorless_payloads_rejected(self):
        latin = base64.b64encode("user:p\xe4ss".encode("latin-1")).decode()
        with self.assertRaises(ValueError):
            basic.parse_authorization("Basic " + latin)
        noseparator = base64.b64encode(b"justauser").decode()
        with self.assertRaises(ValueError):
            basic.parse_authorization("Basic " + noseparator)


if __name__ == "__main__":
    unittest.main()
