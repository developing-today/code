import json
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import rfc9449_dpop as dpop  # noqa: E402

JWK = {
    "kty": "EC",
    "crv": "P-256",
    "x": "f83OJ3D2xF1Bg8vub9tLe1gHMzV76e8Tus9uPHvRVEU",
    "y": "x_FEzRu9m36HLN_tue659LNpXW6pCyStikYjKIWI5a0",
}


def proof(header=None, claims=None):
    h = {"typ": "dpop+jwt", "alg": "ES256", "jwk": JWK}
    h.update(header or {})
    c = {"jti": "abc-1", "htm": "POST", "htu": "https://example.com/token", "iat": 1000}
    c.update(claims or {})
    enc = lambda o: dpop.b64url_encode(json.dumps(o).encode())  # noqa: E731
    return f"{enc(h)}.{enc(c)}.{dpop.b64url_encode(b'sig')}"


class DpopTest(unittest.TestCase):
    def test_valid_proof_and_htu_stripping(self):
        claims = dpop.validate_proof(
            proof(),
            method="post",
            url="https://EXAMPLE.com:443/token?x=1#frag",
            now=1100,
        )
        self.assertEqual(claims["jti"], "abc-1")

    def test_header_checks(self):
        for header, code in (
            ({"typ": "jwt"}, "bad_typ"),
            ({"alg": "none"}, "bad_alg"),
            ({"alg": "HS256"}, "bad_alg"),
            ({"jwk": {**JWK, "d": "secret"}}, "private_jwk"),
        ):
            with self.assertRaises(dpop.DpopError) as ctx:
                dpop.validate_proof(
                    proof(header), method="POST", url="https://example.com/token"
                )
            self.assertEqual(ctx.exception.code, code)

    def test_htm_htu_mismatch_and_unstripped(self):
        with self.assertRaises(dpop.DpopError) as ctx:
            dpop.validate_proof(proof(), method="GET", url="https://example.com/token")
        self.assertEqual(ctx.exception.code, "htm_mismatch")
        with self.assertRaises(dpop.DpopError) as ctx:
            dpop.validate_proof(
                proof(claims={"htu": "https://example.com/token?x=1"}),
                method="POST",
                url="https://example.com/token",
            )
        self.assertEqual(ctx.exception.code, "htu_not_stripped")

    def test_ath_binding(self):
        token = "access-token-value"
        ok = proof(claims={"ath": dpop.ath_for_token(token)})
        dpop.validate_proof(
            ok, method="POST", url="https://example.com/token", access_token=token
        )
        with self.assertRaises(dpop.DpopError) as ctx:
            dpop.validate_proof(
                ok, method="POST", url="https://example.com/token", access_token="other"
            )
        self.assertEqual(ctx.exception.code, "ath_mismatch")

    def test_jkt_thumbprint_binding(self):
        jkt = dpop.jwk_thumbprint(JWK)
        dpop.validate_proof(
            proof(), method="POST", url="https://example.com/token", expected_jkt=jkt
        )
        with self.assertRaises(dpop.DpopError) as ctx:
            dpop.validate_proof(
                proof(),
                method="POST",
                url="https://example.com/token",
                expected_jkt="nope",
            )
        self.assertEqual(ctx.exception.code, "jkt_mismatch")
        rsa = {
            "kty": "RSA",
            "n": "sXchDaQebHnPiGvyDOAT4saGEUetSyo9MKLOoWFsueri",
            "e": "AQAB",
        }
        self.assertEqual(len(dpop.jwk_thumbprint(rsa)), 43)

    def test_replay_and_staleness_and_nonce(self):
        seen = set()
        p = proof(claims={"nonce": "n-1"})
        dpop.validate_proof(
            p,
            method="POST",
            url="https://example.com/token",
            nonce="n-1",
            now=1000,
            seen_jti=seen,
        )
        with self.assertRaises(dpop.DpopError) as ctx:
            dpop.validate_proof(
                p,
                method="POST",
                url="https://example.com/token",
                nonce="n-1",
                now=1000,
                seen_jti=seen,
            )
        self.assertEqual(ctx.exception.code, "replayed_jti")
        with self.assertRaises(dpop.DpopError) as ctx:
            dpop.validate_proof(
                proof(), method="POST", url="https://example.com/token", now=99999
            )
        self.assertEqual(ctx.exception.code, "stale_iat")

    def test_nonce_challenge_retry(self):
        self.assertEqual(
            dpop.nonce_retry_decision(
                401,
                {
                    "WWW-Authenticate": 'DPoP error="use_dpop_nonce"',
                    "DPoP-Nonce": "fresh",
                },
            ),
            "fresh",
        )
        self.assertEqual(
            dpop.nonce_retry_decision(
                400, {"error": "use_dpop_nonce", "DPoP-Nonce": "fresh2"}
            ),
            "fresh2",
        )
        self.assertIsNone(
            dpop.nonce_retry_decision(
                401,
                {
                    "WWW-Authenticate": 'DPoP error="invalid_dpop_proof"',
                    "DPoP-Nonce": "fresh",
                },
            )
        )
        self.assertIsNone(dpop.nonce_retry_decision(200, {"DPoP-Nonce": "fresh"}))


if __name__ == "__main__":
    unittest.main()
