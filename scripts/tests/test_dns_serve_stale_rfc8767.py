import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from dns_serve_stale_rfc8767 import DEFAULTS, audit_paths, decide, validate_config


class T(unittest.TestCase):
    def test_defaults_valid(self):
        self.assertEqual(validate_config({}), [])
        self.assertEqual(DEFAULTS["max_stale_s"], 86400)
        self.assertEqual(DEFAULTS["failure_recheck_s"], 30)

    def test_client_timeout_bounds(self):
        self.assertTrue(validate_config({"client_timeout_ms": 10}))
        self.assertTrue(validate_config({"client_timeout_ms": 60000}))
        self.assertEqual(validate_config({"client_timeout_ms": 1000}), [])

    def test_recheck_bounds(self):
        self.assertTrue(validate_config({"failure_recheck_s": 0}))
        self.assertTrue(validate_config({"failure_recheck_s": 3600}))

    def test_max_stale_cap(self):
        self.assertTrue(validate_config({"max_stale_s": 30 * 86400}))
        self.assertTrue(validate_config({"max_stale_s": 10}))

    def test_reply_ttl_bounds(self):
        self.assertTrue(validate_config({"stale_reply_ttl_s": 3600}))
        self.assertTrue(validate_config({"stale_reply_ttl_s": 0}))

    def test_ttl_reset_banned(self):
        self.assertTrue(validate_config({"reset_ttl_on_serve": True}))

    def test_decide_serve_within_bounds(self):
        serve, ttl, _ = decide(3600, True)
        self.assertTrue(serve)
        self.assertEqual(ttl, 30)

    def test_decide_reply_ttl_capped_by_remaining(self):
        serve, ttl, _ = decide(86400 - 10, True)
        self.assertTrue(serve)
        self.assertEqual(ttl, 10)

    def test_decide_too_old(self):
        self.assertFalse(decide(90000, True)[0])

    def test_decide_no_failure_no_stale(self):
        self.assertFalse(decide(3600, False)[0])

    def test_acme_ca_bypass(self):
        for purpose in ("acme", "ca-validation", "domain-validation"):
            self.assertFalse(decide(60, True, purpose=purpose)[0], purpose)

    def test_audit_paths(self):
        findings = audit_paths(
            [
                {
                    "name": "le-http01",
                    "purpose": "acme",
                    "uses_serve_stale_cache": True,
                },
                {"name": "app", "purpose": "general", "uses_serve_stale_cache": True},
                {
                    "name": "ca",
                    "purpose": "ca-validation",
                    "uses_serve_stale_cache": False,
                },
            ]
        )
        self.assertEqual(list(findings), ["le-http01"])


if __name__ == "__main__":
    unittest.main()
