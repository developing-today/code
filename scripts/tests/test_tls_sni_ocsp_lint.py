import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tls_sni_ocsp_lint import LintError, audit_endpoint, is_literal_ip, validate_sni


class TlsSniOcspTests(unittest.TestCase):
    def test_valid_sni_normalizes(self):
        self.assertEqual(validate_sni("Example.COM."), "example.com")
        self.assertEqual(validate_sni("a-b.c.example"), "a-b.c.example")

    def test_literal_ipv4_rejected(self):
        self.assertTrue(is_literal_ip("192.0.2.1"))
        with self.assertRaises(LintError):
            validate_sni("192.0.2.1")

    def test_literal_ipv6_rejected(self):
        for host in ("2001:db8::1", "[2001:db8::1]", "fe80::1%eth0"):
            self.assertTrue(is_literal_ip(host), host)
            with self.assertRaises(LintError):
                validate_sni(host)

    def test_all_numeric_rejected(self):
        with self.assertRaises(LintError):
            validate_sni("999.1.1.1")

    def test_invalid_labels_rejected(self):
        for host in (
            "-bad.example",
            "bad-.example",
            "bad_name.example",
            "a..example",
            "",
            " padded.example",
        ):
            with self.assertRaises(LintError, msg=host):
                validate_sni(host)

    def test_audit_good_tls13(self):
        cfg = {
            "sni": ["api.example.com"],
            "tls_versions": ["TLSv1.3"],
            "extensions": ["status_request"],
            "ocsp_stapling": True,
        }
        self.assertEqual(audit_endpoint(cfg), [])

    def test_audit_status_request_v2_on_tls13(self):
        cfg = {
            "sni": "api.example.com",
            "tls_versions": ["TLSv1.3"],
            "extensions": ["status_request_v2"],
            "ocsp_stapling": True,
        }
        findings = audit_endpoint(cfg)
        self.assertEqual(len(findings), 2)
        # v2 alone on TLS 1.2 is fine.
        cfg12 = dict(cfg, tls_versions=["TLSv1.2"])
        self.assertEqual(audit_endpoint(cfg12), [])

    def test_audit_both_extensions_and_bad_sni(self):
        cfg = {
            "sni": "192.0.2.1",
            "tls_versions": ["TLSv1.2"],
            "extensions": ["status_request", "status_request_v2"],
        }
        self.assertEqual(len(audit_endpoint(cfg)), 2)


if __name__ == "__main__":
    unittest.main()
