"""Tests for http_allow_405 (lane FW)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "http_allow_405.py"
spec = importlib.util.spec_from_file_location("http_allow_405", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class HttpAllow405Test(unittest.TestCase):
    def test_allow_includes_implied_head_options(self):
        self.assertEqual(mod.allow_header(["POST", "GET"]), "GET, HEAD, POST, OPTIONS")

    def test_405_vs_501(self):
        self.assertEqual(mod.expected_status("DELETE", ["GET"]), 405)
        self.assertEqual(mod.expected_status("BREW", ["GET"]), 501)
        self.assertEqual(mod.expected_status("HEAD", ["GET"]), 200)

    def test_audit_clean(self):
        obs = [
            ("DELETE", 405, "GET, HEAD, OPTIONS"),
            ("OPTIONS", 200, "GET, HEAD, OPTIONS"),
        ]
        self.assertEqual(mod.audit_route(["GET"], obs), [])

    def test_audit_missing_allow(self):
        self.assertTrue(mod.audit_route(["GET"], [("DELETE", 405, None)]))

    def test_audit_allow_drift(self):
        errors = mod.audit_route(
            ["GET", "POST"], [("DELETE", 405, "GET, HEAD, OPTIONS")]
        )
        self.assertTrue(any("drift" in e for e in errors))

    def test_audit_wrong_status(self):
        self.assertTrue(
            mod.audit_route(["GET"], [("DELETE", 501, "GET, HEAD, OPTIONS")])
        )

    def test_parse_allow_duplicates_rejected(self):
        with self.assertRaises(mod.AllowError):
            mod.parse_allow("GET, GET")

    def test_unknown_declared_rejected(self):
        with self.assertRaises(mod.AllowError):
            mod.supported_methods(["BREW"])


if __name__ == "__main__":
    unittest.main()
