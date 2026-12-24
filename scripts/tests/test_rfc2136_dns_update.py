"""RFC 2136 DNS UPDATE tests (#27466)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc2136_dns_update.py"
spec = importlib.util.spec_from_file_location("rfc2136_dns_update", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)
P, U = mod.Prereq, mod.Update


def zone():
    z = mod.Zone("example.com")
    assert (
        z.apply(
            [],
            [
                U("add", "www.example.com", "A", "192.0.2.1"),
                U("add", "a.b.example.com", "A", "192.0.2.2"),
            ],
        )
        == "NOERROR"
    )
    return z


class DnsUpdateTest(unittest.TestCase):
    def test_prereq_pass_applies(self):
        z = zone()
        self.assertEqual(
            z.apply(
                [P("yxrrset", "www.example.com", "A")],
                [U("add", "www.example.com", "A", "192.0.2.9")],
            ),
            "NOERROR",
        )
        self.assertIn("192.0.2.9", z.rrsets["www.example.com."]["A"])

    def test_failed_prereq_rolls_back_atomically(self):
        z = zone()
        before = {k: {t: set(v) for t, v in d.items()} for k, d in z.rrsets.items()}
        self.assertEqual(
            z.apply(
                [P("nxdomain", "www.example.com")],
                [U("add", "new.example.com", "A", "192.0.2.3")],
            ),
            "YXDOMAIN",
        )
        self.assertEqual(z.rrsets, before)

    def test_value_dependent_yxrrset(self):
        z = zone()
        self.assertEqual(
            z.apply(
                [P("yxrrset", "www.example.com", "A", frozenset({"192.0.2.1"}))], []
            ),
            "NOERROR",
        )
        self.assertEqual(
            z.apply(
                [P("yxrrset", "www.example.com", "A", frozenset({"192.0.2.7"}))], []
            ),
            "NXRRSET",
        )

    def test_empty_nonterminal_asymmetry(self):
        z = zone()  # b.example.com exists only as an empty nonterminal
        self.assertEqual(z.apply([P("yxdomain", "b.example.com")], []), "NOERROR")
        self.assertEqual(z.apply([P("nxdomain", "b.example.com")], []), "YXDOMAIN")
        self.assertEqual(z.apply([P("nxrrset", "b.example.com", "A")], []), "NOERROR")
        self.assertEqual(z.apply([P("yxrrset", "b.example.com", "A")], []), "NXRRSET")

    def test_apex_soa_ns_delete_protected(self):
        z = zone()
        for upd in (
            U("delete_rrset", "example.com", "SOA"),
            U("delete_rrset", "example.com", "NS"),
            U("delete_all", "example.com"),
        ):
            self.assertEqual(z.apply([], [upd]), "REFUSED")
        self.assertIn("SOA", z.rrsets["example.com."])

    def test_nonapex_delete_and_case_insensitive_names(self):
        z = zone()
        self.assertEqual(
            z.apply([], [U("delete_rrset", "WWW.Example.COM", "a")]), "NOERROR"
        )
        self.assertNotIn("www.example.com.", z.rrsets)


if __name__ == "__main__":
    unittest.main()
