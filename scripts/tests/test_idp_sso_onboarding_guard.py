import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from idp_sso_onboarding_guard import (
    SERVICE_CLASSES,
    story_coverage,
    validate_rp,
    validate_signing_keys,
)

GOOD = {
    "protocol": "oidc",
    "service_class": "pm-stack",
    "config_only_onboarding": True,
    "redirect_uris": ["https://pm.example/cb"],
    "scopes": ["openid", "groups"],
}


class T(unittest.TestCase):
    def test_good_oidc(self):
        self.assertEqual(validate_rp(GOOD), [])

    def test_vendor_and_one_off(self):
        f = validate_rp({**GOOD, "vendor_idp": True, "one_off_signin": True})
        self.assertIn("vendor-idp-fallback", f)
        self.assertIn("one-off-signin-scheme", f)

    def test_redirect_rules(self):
        f = validate_rp(
            {
                **GOOD,
                "redirect_uris": [
                    "http://x/cb",
                    "https://*.example/cb",
                    "https://x/cb#frag",
                ],
            }
        )
        self.assertIn("redirect-uri-not-https", f)
        self.assertIn("redirect-uri-wildcard", f)
        self.assertIn("redirect-uri-fragment", f)

    def test_saml_acs(self):
        rp = {
            "protocol": "saml",
            "service_class": "fleet-surface",
            "config_only_onboarding": True,
            "acs_url": "http://x/acs",
        }
        self.assertIn("saml-acs-not-https", validate_rp(rp))
        rp["acs_url"] = "https://x/acs"
        self.assertEqual(validate_rp(rp), [])

    def test_scope_allowlist(self):
        f = validate_rp({**GOOD, "scopes": ["openid", "admin:all"]})
        self.assertIn("scope-not-allowlisted:admin:all", f)

    def test_config_only_and_class(self):
        f = validate_rp(
            {**GOOD, "config_only_onboarding": False, "service_class": "random"}
        )
        self.assertIn("onboarding-not-config-only", f)
        self.assertIn("unknown-service-class", f)

    def test_signing_keys(self):
        self.assertEqual(
            validate_signing_keys(
                [
                    {"state": "active", "issuer": "own-pki"},
                    {"state": "rotating-in", "issuer": "own-pki"},
                ]
            ),
            [],
        )
        self.assertIn(
            "signing-key-not-own-pki",
            validate_signing_keys([{"state": "active", "issuer": "vendor"}]),
        )
        self.assertIn(
            "rotation-without-overlap",
            validate_signing_keys([{"state": "rotating-in", "issuer": "own-pki"}]),
        )

    def test_story_coverage(self):
        rps = [{**GOOD, "service_class": c} for c in SERVICE_CLASSES]
        self.assertEqual(story_coverage(rps), [])
        self.assertEqual(len(story_coverage([GOOD])), len(SERVICE_CLASSES) - 1)


if __name__ == "__main__":
    unittest.main()
