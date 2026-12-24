import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from fetch_allow_policy import (
    evaluate,
    evaluate_redirect_chain,
    is_fresh,
    strip_credentials,
    validate_rule,
)

RULE = {
    "host": "api.example.com",
    "port": 443,
    "schemes": ["https"],
    "methods": ["GET"],
    "path_prefix": "/v1/",
    "max_bytes": 1000,
    "ttl_seconds": 300,
}


class T(unittest.TestCase):
    def test_valid_rule_and_wildcard_refused(self):
        self.assertEqual(validate_rule(RULE), [])
        self.assertTrue(validate_rule(dict(RULE, host="*.example.com")))

    def test_exact_host_path_method(self):
        ok, _, _ = evaluate([RULE], "https://api.example.com/v1/x")
        self.assertTrue(ok)
        for url, method in [
            ("https://evil.example.com/v1/x", "GET"),
            ("https://api.example.com/v2/x", "GET"),
            ("https://api.example.com/v1x", "GET"),
            ("https://api.example.com/v1/x", "POST"),
            ("http://api.example.com/v1/x", "GET"),
        ]:
            ok, reasons, _ = evaluate([RULE], url, method)
            self.assertFalse(ok, url)
            self.assertTrue(reasons)

    def test_ssrf_literals_and_resolved(self):
        ok, r, _ = evaluate([RULE], "https://127.0.0.1/v1/x")
        self.assertFalse(ok)
        ok, r, _ = evaluate(
            [RULE], "https://api.example.com/v1/x", resolved_ips=["169.254.169.254"]
        )
        self.assertFalse(ok)
        self.assertTrue(any("SSRF" in x for x in r))

    def test_userinfo_and_max_bytes(self):
        ok, _, _ = evaluate([RULE], "https://u:p@api.example.com/v1/x")
        self.assertFalse(ok)
        ok, _, _ = evaluate([RULE], "https://api.example.com/v1/x", content_length=1001)
        self.assertFalse(ok)

    def test_credentials_stripped(self):
        safe = strip_credentials(
            {"Authorization": "x", "Cookie": "y", "X-Api-Key": "z", "Accept": "a"}
        )
        self.assertEqual(safe, {"Accept": "a"})

    def test_redirect_chain_revalidates_each_hop(self):
        ok, _, _ = evaluate_redirect_chain(
            [RULE], ["https://api.example.com/v1/a", "https://api.example.com/v1/b"]
        )
        self.assertTrue(ok)
        ok, _, _ = evaluate_redirect_chain(
            [RULE],
            [
                "https://api.example.com/v1/a",
                "https://169.254.169.254/latest/meta-data",
            ],
        )
        self.assertFalse(ok)
        ok, _, _ = evaluate_redirect_chain([RULE], ["https://api.example.com/v1/a"] * 7)
        self.assertFalse(ok)

    def test_freshness_ttl(self):
        self.assertTrue(is_fresh(RULE, 0))
        self.assertTrue(is_fresh(RULE, 300))
        self.assertFalse(is_fresh(RULE, 301))
        self.assertFalse(is_fresh(RULE, -1))


if __name__ == "__main__":
    unittest.main()
