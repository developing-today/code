import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from dns_ddr_policy import evaluate  # noqa: E402

IP = "192.0.2.53"


def record(**kw):
    base = {"priority": 1, "target": "dns.example.net", "alpn": ["dot"],
            "port": 853, "addresses": [IP], "ttl": 3600}
    base.update(kw)
    return base


class TestDDR(unittest.TestCase):
    def test_opportunistic_same_operator_upgrades(self):
        r = evaluate(record(), unencrypted_resolver_ip=IP)
        self.assertEqual((r["decision"], r["mode"]),
                         ("upgrade", "opportunistic"))

    def test_unverified_different_operator_rejected(self):
        r = evaluate(record(addresses=["198.51.100.9"]),
                      unencrypted_resolver_ip=IP)
        self.assertEqual(r["decision"], "reject")

    def test_verified_different_operator_upgrades(self):
        r = evaluate(record(addresses=["198.51.100.9"]),
                     unencrypted_resolver_ip=IP, dnssec_validated=True)
        self.assertEqual((r["decision"], r["mode"]), ("upgrade", "verified"))

    def test_alias_mode_stays(self):
        r = evaluate(record(priority=0), unencrypted_resolver_ip=IP)
        self.assertEqual(r["decision"], "stay")

    def test_doh_needs_dohpath(self):
        r = evaluate(record(alpn=["h2"]), unencrypted_resolver_ip=IP)
        self.assertEqual(r["decision"], "reject")
        r = evaluate(record(alpn=["h2"], dohpath="/dns-query{?dns}"),
                     unencrypted_resolver_ip=IP)
        self.assertEqual(r["decision"], "upgrade")

    def test_no_encrypted_alpn_rejected(self):
        r = evaluate(record(alpn=["h1"]), unencrypted_resolver_ip=IP)
        self.assertEqual(r["decision"], "reject")

    def test_ip_literal_target_rejected(self):
        r = evaluate(record(target=IP), unencrypted_resolver_ip=IP)
        self.assertEqual(r["decision"], "reject")

    def test_absurd_ttl_rejected(self):
        r = evaluate(record(ttl=10**9), unencrypted_resolver_ip=IP)
        self.assertEqual(r["decision"], "reject")


if __name__ == "__main__":
    unittest.main()
