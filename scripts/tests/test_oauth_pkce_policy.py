import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from oauth_pkce_policy import (
    validate_config,
    redirect_uri_allowed,
    redirect_uri_problems,
)

GOOD = {
    "grant_types": ["authorization_code", "refresh_token"],
    "response_types": ["code"],
    "pkce_required": True,
    "code_challenge_methods": ["S256"],
    "redirect_uris": ["https://app.example.com/oauth/callback"],
}


class OauthPkcePolicy(unittest.TestCase):
    def rules(self, cfg):
        return {f["rule"] for f in validate_config(cfg)}

    def test_good_config_passes(self):
        self.assertEqual(validate_config(GOOD), [])

    def test_pkce_mandatory(self):
        self.assertIn("pkce-required", self.rules(dict(GOOD, pkce_required=False)))

    def test_plain_rejected(self):
        self.assertIn(
            "pkce-s256-only",
            self.rules(dict(GOOD, code_challenge_methods=["S256", "plain"])),
        )

    def test_implicit_and_password_rejected(self):
        rules = self.rules(
            dict(GOOD, grant_types=["authorization_code", "implicit", "password"])
        )
        self.assertIn("rejected-grant", rules)

    def test_implicit_response_type_rejected(self):
        self.assertIn(
            "implicit-response-type",
            self.rules(dict(GOOD, response_types=["code token"])),
        )

    def test_wildcard_redirect_rejected(self):
        self.assertIn(
            "redirect-uri",
            self.rules(dict(GOOD, redirect_uris=["https://*.example.com/cb"])),
        )

    def test_http_non_loopback_rejected_loopback_ok(self):
        self.assertTrue(redirect_uri_problems("http://app.example.com/cb"))
        self.assertEqual(redirect_uri_problems("http://127.0.0.1:8080/cb"), [])

    def test_exact_match_only(self):
        self.assertTrue(
            redirect_uri_allowed(GOOD["redirect_uris"], GOOD["redirect_uris"][0])
        )
        self.assertFalse(
            redirect_uri_allowed(
                GOOD["redirect_uris"], GOOD["redirect_uris"][0] + "?x=1"
            )
        )


if __name__ == "__main__":
    unittest.main()
