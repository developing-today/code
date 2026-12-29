"""RFC 9525 TLS identity tests (#26563)."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc9525_tls_identity.py"
spec = importlib.util.spec_from_file_location("rfc9525_tls_identity", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

P = Path("pkgs/x/src/tls.rs")


class DnsTest(unittest.TestCase):
    def test_exact_san_matches_case_and_trailing_dot(self):
        self.assertTrue(mod.verify_identity("Example.COM.", dns_sans=["example.com"]))

    def test_wildcard_single_leftmost_label(self):
        self.assertTrue(
            mod.verify_identity("a.example.com", dns_sans=["*.example.com"])
        )
        self.assertFalse(mod.verify_identity("example.com", dns_sans=["*.example.com"]))
        self.assertFalse(
            mod.verify_identity("a.b.example.com", dns_sans=["*.example.com"])
        )

    def test_partial_wildcard_rejected(self):
        self.assertFalse(
            mod.verify_identity("ab.example.com", dns_sans=["a*.example.com"])
        )

    def test_cn_never_fallback(self):
        self.assertFalse(
            mod.verify_identity(
                "example.com", dns_sans=["other.example"], cn="example.com"
            )
        )
        self.assertFalse(
            mod.verify_identity("example.com", dns_sans=[], cn="example.com")
        )

    def test_ulabel_rejected_alabel_matches(self):
        self.assertFalse(
            mod.verify_identity("bücher.example", dns_sans=["bücher.example"])
        )
        self.assertTrue(
            mod.verify_identity(
                "xn--bcher-kva.example", dns_sans=["xn--bcher-kva.example"]
            )
        )


class IpTest(unittest.TestCase):
    def test_ipv4_san_by_value(self):
        self.assertTrue(mod.verify_identity("192.0.2.1", ip_sans=["192.0.2.1"]))
        self.assertFalse(mod.verify_identity("192.0.2.2", ip_sans=["192.0.2.1"]))

    def test_ipv6_normalized(self):
        self.assertTrue(
            mod.verify_identity(
                "2001:db8::1", ip_sans=["2001:0db8:0000:0000:0000:0000:0000:0001"]
            )
        )

    def test_ip_reference_ignores_dns_san_and_cn(self):
        self.assertFalse(
            mod.verify_identity("192.0.2.1", dns_sans=["192.0.2.1"], cn="192.0.2.1")
        )


class AuditTest(unittest.TestCase):
    def test_cn_fallback_pattern_flagged(self):
        src = "if san.is_none() { verify_hostname(common_name) }"
        errors = mod.audit_source(P, src)
        self.assertEqual(len(errors), 1)
        self.assertIn("#26563", errors[0])

    def test_plain_cn_mention_not_flagged(self):
        self.assertEqual(mod.audit_source(P, "let common_name = cert.subject;"), [])


if __name__ == "__main__":
    unittest.main()
