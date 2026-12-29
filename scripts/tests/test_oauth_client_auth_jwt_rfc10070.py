import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from oauth_client_auth_jwt_rfc10070 import (
    build_client_assertion,
    validate_bearer_grant,
    validate_client_auth,
)

ISS = "https://as.example.com"


class T(unittest.TestCase):
    def setUp(self):
        self.header, self.claims = build_client_assertion(
            ISS, "client-1", "jti-1", 1000
        )

    def test_build_shape(self):
        self.assertEqual(self.header["typ"], "client-authentication+jwt")
        self.assertEqual(self.claims["aud"], ISS)
        self.assertEqual(self.claims["iss"], self.claims["sub"])

    def test_valid_token_and_par(self):
        self.assertEqual(
            validate_client_auth(self.header, self.claims, ISS, "client-1", 1010), []
        )
        self.assertEqual(
            validate_client_auth(
                self.header, self.claims, ISS, "client-1", 1010, context="par"
            ),
            [],
        )

    def test_multi_valued_aud_rejected(self):
        bad = dict(self.claims, aud=[ISS, "https://api.example.com"])
        self.assertTrue(validate_client_auth(self.header, bad, ISS, "client-1", 1010))
        bad = dict(self.claims, aud=[ISS])
        self.assertTrue(validate_client_auth(self.header, bad, ISS, "client-1", 1010))

    def test_endpoint_url_aud_rejected(self):
        for url in (ISS + "/token", ISS + "/par", ISS + "/authorize"):
            bad = dict(self.claims, aud=url)
            errors = validate_client_auth(self.header, bad, ISS, "client-1", 1010)
            self.assertTrue(any("endpoint" in e for e in errors), url)

    def test_wrong_issuer_aud_rejected(self):
        bad = dict(self.claims, aud="https://other.example.com")
        self.assertTrue(validate_client_auth(self.header, bad, ISS, "client-1", 1010))

    def test_explicit_typ_required(self):
        for typ in (None, "JWT", "at+jwt"):
            header = dict(self.header, typ=typ)
            self.assertTrue(
                validate_client_auth(header, self.claims, ISS, "client-1", 1010), typ
            )

    def test_alg_none_and_hmac_rejected(self):
        for alg in ("none", "HS256", None):
            header = dict(self.header, alg=alg)
            self.assertTrue(
                validate_client_auth(header, self.claims, ISS, "client-1", 1010), alg
            )

    def test_iss_sub_jti(self):
        self.assertTrue(
            validate_client_auth(
                self.header, dict(self.claims, iss="x"), ISS, "client-1", 1010
            )
        )
        self.assertTrue(
            validate_client_auth(
                self.header, dict(self.claims, sub="x"), ISS, "client-1", 1010
            )
        )
        self.assertTrue(
            validate_client_auth(
                self.header, dict(self.claims, jti=""), ISS, "client-1", 1010
            )
        )

    def test_lifetime_and_expiry(self):
        bad = dict(self.claims, exp=1000 + 3600)
        self.assertTrue(validate_client_auth(self.header, bad, ISS, "client-1", 1010))
        self.assertTrue(
            validate_client_auth(self.header, self.claims, ISS, "client-1", 99999)
        )

    def test_bearer_separate(self):
        # client-auth typ must not be accepted as a bearer grant
        self.assertTrue(validate_bearer_grant(self.header, self.claims, {ISS}, 1010))
        header = {"typ": "JWT", "alg": "RS256"}
        claims = {
            "iss": "https://idp.example.com",
            "aud": ["https://api.example.com"],
            "exp": 2000,
        }
        self.assertEqual(
            validate_bearer_grant(header, claims, {"https://api.example.com"}, 1010), []
        )
        self.assertTrue(
            validate_bearer_grant(header, claims, {"https://nope.example.com"}, 1010)
        )


if __name__ == "__main__":
    unittest.main()
