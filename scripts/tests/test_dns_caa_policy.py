"""Tests for dns_caa_policy (lane FW)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "dns_caa_policy.py"
spec = importlib.util.spec_from_file_location("dns_caa_policy", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class DnsCaaPolicyTest(unittest.TestCase):
    def test_issue_allows_named_ca_only(self):
        recs = [mod.parse_record(0, "issue", "letsencrypt.org")]
        self.assertTrue(mod.evaluate(recs, "LetsEncrypt.org."))
        self.assertFalse(mod.evaluate(recs, "other.example"))

    def test_deny_all_semicolon(self):
        recs = [mod.parse_record(0, "issue", ";")]
        self.assertFalse(mod.evaluate(recs, "letsencrypt.org"))

    def test_issuewild_overrides_issue_for_wildcard(self):
        recs = [
            mod.parse_record(0, "issue", "a.example"),
            mod.parse_record(0, "issuewild", ";"),
        ]
        self.assertTrue(mod.evaluate(recs, "a.example"))
        self.assertFalse(mod.evaluate(recs, "a.example", wildcard=True))

    def test_wildcard_falls_back_to_issue(self):
        recs = [mod.parse_record(0, "issue", "a.example")]
        self.assertTrue(mod.evaluate(recs, "a.example", wildcard=True))

    def test_unknown_critical_fails_closed(self):
        recs = [
            mod.parse_record(128, "futuretag", "x"),
            mod.parse_record(0, "issue", "a.example"),
        ]
        with self.assertRaises(mod.CaaError):
            mod.evaluate(recs, "a.example")

    def test_unknown_noncritical_ignored(self):
        recs = [
            mod.parse_record(0, "futuretag", "x"),
            mod.parse_record(0, "issue", "a.example"),
        ]
        self.assertTrue(mod.evaluate(recs, "a.example"))

    def test_iodef_requires_mailto_or_https(self):
        with self.assertRaises(mod.CaaError):
            mod.parse_record(0, "iodef", "http://x.example")
        self.assertEqual(
            mod.iodef_targets([mod.parse_record(0, "iodef", "mailto:s@example.com")]),
            ["mailto:s@example.com"],
        )

    def test_tree_climbing_parent_and_cname(self):
        recs = [mod.parse_record(0, "issue", "a.example")]
        zone = {"example.com": recs}
        self.assertEqual(
            mod.find_relevant("www.sub.example.com", zone)[0], "example.com"
        )
        self.assertEqual(
            mod.find_relevant(
                "alias.other.net", zone, {"alias.other.net": "www.example.com"}
            )[0],
            "example.com",
        )
        self.assertIsNone(mod.find_relevant("unrelated.org", zone))

    def test_invalid_flags_and_params(self):
        with self.assertRaises(mod.CaaError):
            mod.parse_record(256, "issue", "a.example")
        with self.assertRaises(mod.CaaError):
            mod.parse_record(0, "issue", "a.example; accounturi")


if __name__ == "__main__":
    unittest.main()
