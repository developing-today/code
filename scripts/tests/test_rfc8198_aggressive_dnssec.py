import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc8198_aggressive_dnssec.py"
spec = importlib.util.spec_from_file_location("rfc8198_aggressive_dnssec", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class NegativeResponseTest(unittest.TestCase):
    EXISTING = ["example.com", "a.b.example.com", "www.example.com"]

    def test_exists(self):
        self.assertEqual(
            mod.negative_response("www.example.com.", self.EXISTING, "example.com"),
            "exists",
        )

    def test_ent_is_not_nxdomain(self):
        # b.example.com has no records but a.b.example.com exists.
        self.assertEqual(
            mod.negative_response("b.example.com", self.EXISTING, "example.com"), "ent"
        )

    def test_nxdomain(self):
        self.assertEqual(
            mod.negative_response("nope.example.com", self.EXISTING, "example.com"),
            "nxdomain",
        )

    def test_outside_apex_rejected(self):
        with self.assertRaises(ValueError):
            mod.negative_response("other.org", self.EXISTING, "example.com")


class SynthesisTest(unittest.TestCase):
    def test_ttl_capped_by_soa_minimum(self):
        self.assertEqual(mod.cap_negative_ttl(3600, 300), 300)
        self.assertEqual(mod.cap_negative_ttl(60, 300), 60)
        with self.assertRaises(ValueError):
            mod.cap_negative_ttl(-1, 300)

    def test_fallback_on_error_or_unvalidated(self):
        self.assertEqual(
            mod.synthesis_decision(
                validated=True, proof_complete=True, lookup_error=True
            ),
            "fallback",
        )
        self.assertEqual(
            mod.synthesis_decision(validated=False, proof_complete=True), "fallback"
        )
        self.assertEqual(
            mod.synthesis_decision(validated=True, proof_complete=False), "fallback"
        )

    def test_ent_synthesizes_noerror(self):
        self.assertEqual(
            mod.synthesis_decision(
                validated=True, proof_complete=True, classification="ent"
            ),
            "synthesize_ent",
        )
        self.assertEqual(
            mod.synthesis_decision(validated=True, proof_complete=True),
            "synthesize_nxdomain",
        )


if __name__ == "__main__":
    unittest.main()
