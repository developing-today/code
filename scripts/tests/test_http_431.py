"""HTTP 431 header-budget alignment tests (#25937)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "http_431.py"
spec = importlib.util.spec_from_file_location("http_431", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)

B = mod.HopBudget


class Http431Test(unittest.TestCase):
    def test_within_budget_passes(self):
        self.assertIsNone(
            mod.check_headers({"host": "x.test"}, B("origin", 8192, 4096))
        )

    def test_oversized_single_header_431_no_store(self):
        resp = mod.check_headers({"cookie": "s" * 5000}, B("origin", 8192, 4096))
        self.assertEqual(resp["status"], 431)
        self.assertEqual(resp["headers"]["Cache-Control"], "no-store")
        self.assertEqual(resp["oversized_field"], "cookie")

    def test_value_never_echoed(self):
        secret = "s" * 5000
        resp = mod.check_headers({"authorization": secret}, B("edge", 8192, 4096))
        self.assertNotIn(secret, resp["body"])
        self.assertIn("authorization", resp["body"])

    def test_total_budget_names_largest_field(self):
        headers = {"a": "x" * 100, "b": "y" * 200}
        resp = mod.check_headers(headers, B("origin", 250, 250))
        self.assertEqual(resp["oversized_field"], "b")

    def test_aligned_chain_has_no_violations(self):
        chain = [
            B("edge", 8192, 4096),
            B("proxy", 8192, 4096),
            B("origin", 16384, 8192),
        ]
        self.assertEqual(mod.validate_chain(chain), [])

    def test_misaligned_chain_flagged(self):
        chain = [B("edge", 32768, 16384), B("origin", 8192, 4096)]
        problems = mod.validate_chain(chain)
        self.assertEqual(len(problems), 2)
        self.assertIn("edge", problems[0])

    def test_invalid_budget_rejected(self):
        with self.assertRaises(ValueError):
            B("origin", 100, 200)


if __name__ == "__main__":
    unittest.main()
