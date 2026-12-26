import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from oauth_introspection_guard import audit_source, check_introspection


class OauthIntrospectionGuardTest(unittest.TestCase):
    def test_active_bounded_cache_ok(self):
        self.assertEqual(
            check_introspection(
                {"active": True, "exp": 2000, "scope": "read"},
                now=1000,
                cache_ttl_seconds=60,
            ),
            [],
        )

    def test_uniform_inactive_ok(self):
        self.assertEqual(check_introspection({"active": False}, now=1000), [])

    def test_string_true_rejected(self):
        findings = check_introspection({"active": "true"}, now=1000)
        self.assertTrue(any("boolean" in f for f in findings))

    def test_inactive_metadata_leak_flagged(self):
        findings = check_introspection({"active": False, "sub": "user-1"}, now=1000)
        self.assertTrue(any("uniform" in f for f in findings))

    def test_cache_ttl_must_be_below_exp(self):
        findings = check_introspection(
            {"active": True, "exp": 1060}, now=1000, cache_ttl_seconds=60
        )
        self.assertTrue(any("strictly below" in f for f in findings))

    def test_cache_ttl_capped(self):
        findings = check_introspection(
            {"active": True, "exp": 99999},
            now=1000,
            cache_ttl_seconds=300,
            cache_cap_seconds=300,
        )
        self.assertTrue(findings)

    def test_expired_active_flagged(self):
        findings = check_introspection({"active": True, "exp": 900}, now=1000)
        self.assertTrue(any("expired" in f for f in findings))

    def test_source_truthiness_and_unbounded_cache(self):
        self.assertTrue(audit_source('if resp["active"]: use(resp["scope"])'))
        self.assertTrue(audit_source("cache[token] = resp"))
        self.assertEqual(
            audit_source('if resp["active"] is True: use(resp["scope"])'), []
        )


if __name__ == "__main__":
    unittest.main()
