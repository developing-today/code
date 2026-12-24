"""Strict Accept / Vary contract tests (#25928)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "http_accept_vary_contract.py"
spec = importlib.util.spec_from_file_location("http_accept_vary_contract", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)

AVAILABLE = ["application/json", "text/html"]


class AcceptVaryContractTest(unittest.TestCase):
    def test_q_value_ordering(self):
        picked, status = mod.negotiate("text/html, application/json;q=0.9", AVAILABLE)
        self.assertEqual((picked, status), ("text/html", 200))

    def test_absent_accept_picks_server_order(self):
        picked, status = mod.negotiate(None, AVAILABLE)
        self.assertEqual((picked, status), ("application/json", 200))

    def test_q_zero_excludes_and_specificity_wins(self):
        # */* allows json, but the exact q=0 for html excludes html
        # even though type/* would allow it.
        picked, _ = mod.negotiate("*/*, text/*;q=0.5, text/html;q=0", AVAILABLE)
        self.assertEqual(picked, "application/json")

    def test_strict_no_match_is_406_not_415(self):
        picked, status = mod.negotiate("image/png", AVAILABLE, strict=True)
        self.assertIsNone(picked)
        self.assertEqual(status, 406)

    def test_non_strict_falls_back(self):
        picked, status = mod.negotiate("image/png", AVAILABLE, strict=False)
        self.assertEqual((picked, status), ("application/json", 200))

    def test_missing_vary_flagged(self):
        findings = mod.validate_response(
            negotiated=True, status=200, headers={}, available=AVAILABLE
        )
        self.assertTrue(any("Vary: Accept" in f for f in findings))
        self.assertEqual(
            mod.validate_response(
                negotiated=True,
                status=200,
                headers={"Vary": "Accept, Origin"},
                available=AVAILABLE,
            ),
            [],
        )

    def test_415_misreport_flagged(self):
        findings = mod.validate_response(
            negotiated=True, status=415, headers={"Vary": "Accept"}, available=AVAILABLE
        )
        self.assertTrue(any("406" in f for f in findings))

    def test_406_must_advertise_available(self):
        findings = mod.validate_response(
            negotiated=True, status=406, headers={"Vary": "Accept"}, available=AVAILABLE
        )
        self.assertTrue(any("advertise" in f for f in findings))
        self.assertEqual(
            mod.validate_response(
                negotiated=True,
                status=406,
                headers={
                    "Vary": "Accept",
                    "X-Available-Representations": "application/json, text/html",
                },
                available=AVAILABLE,
            ),
            [],
        )


if __name__ == "__main__":
    unittest.main()
