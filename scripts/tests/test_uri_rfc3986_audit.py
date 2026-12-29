"""Tests for uri_rfc3986_audit (lane GL)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "uri_rfc3986_audit.py"
spec = importlib.util.spec_from_file_location("uri_rfc3986_audit", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class UriRfc3986AuditTest(unittest.TestCase):
    def test_encoded_slash_stays_data(self):
        p = mod.parse_uri("https://example.com/a%2Fb/c")
        self.assertEqual(mod.path_segments(p.path), ["", "a%2Fb", "c"])
        self.assertEqual(mod.decode_segment("a%2Fb"), "a/b")

    def test_encoded_at_stays_in_userinfo(self):
        p = mod.parse_uri("https://user%40corp@example.com/")
        self.assertEqual(p.authority, "user%40corp@example.com")

    def test_empty_vs_absent_authority(self):
        self.assertEqual(mod.parse_uri("file:///etc/hosts").authority, "")
        self.assertIsNone(mod.parse_uri("file:/etc/hosts").authority)
        self.assertIsNone(mod.parse_uri("mailto:a@example.com").authority)

    def test_ipv6_literal_and_port(self):
        p = mod.parse_uri("http://[2001:db8::1]:8080/x")
        self.assertEqual(p.authority, "[2001:db8::1]:8080")
        with self.assertRaises(mod.UriError):
            mod.parse_uri("http://[2001:db8:::1]/")
        with self.assertRaises(mod.UriError):
            mod.parse_uri("http://[2001:db8::1]:99999/")

    def test_invalid_percent_and_controls_refused(self):
        with self.assertRaises(mod.UriError):
            mod.parse_uri("https://example.com/%2")
        with self.assertRaises(mod.UriError):
            mod.parse_uri("https://example.com/a b")

    def test_remove_dot_segments(self):
        self.assertEqual(mod.remove_dot_segments("/a/b/c/./../../g"), "/a/g")
        self.assertEqual(mod.remove_dot_segments("mid/content=5/../6"), "mid/6")

    def test_traversal_bounded_at_root(self):
        self.assertEqual(mod.remove_dot_segments("/../../etc/passwd"), "/etc/passwd")
        self.assertEqual(mod.remove_dot_segments("/a/../../../b"), "/b")

    def test_query_fragment_split_before_decode(self):
        p = mod.parse_uri("https://example.com/p%3Fq?x=%23y#z%3Fw")
        self.assertEqual((p.path, p.query, p.fragment), ("/p%3Fq", "x=%23y", "z%3Fw"))


if __name__ == "__main__":
    unittest.main()
