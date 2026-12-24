"""RFC 9276 NSEC3 tests (#27150). Oracle: RFC 9276 sections 3.1-3.2."""
import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc9276_nsec3.py"
spec = importlib.util.spec_from_file_location("rfc9276_nsec3", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class ZoneParamsTest(unittest.TestCase):
    def test_compliant_form(self):
        self.assertEqual(mod.check_zone_params(0, "-"), [])
        self.assertEqual(mod.check_zone_params(0, "", opt_out=True,
                                               delegation_heavy=True), [])

    def test_iterations_and_salt_flagged(self):
        findings = mod.check_zone_params(10, "AABBCCDD")
        self.assertEqual(len(findings), 2)
        self.assertIn("iterations=10", findings[0])
        self.assertIn("salt", findings[1])

    def test_opt_out_small_zone_warned(self):
        findings = mod.check_zone_params(0, "-", opt_out=True)
        self.assertEqual(len(findings), 1)
        self.assertIn("Opt-Out", findings[0])

    def test_negative_rejected(self):
        with self.assertRaises(ValueError):
            mod.check_zone_params(-1)


class ResolverTest(unittest.TestCase):
    def test_threshold_alignment(self):
        self.assertEqual(mod.check_resolver_thresholds(0, 0), [])
        self.assertEqual(mod.check_resolver_thresholds(None, 0), [])
        self.assertEqual(len(mod.check_resolver_thresholds(0, 150)), 1)

    def test_classification_and_ede(self):
        ok = mod.classify_resolver_response(0, insecure_above=0, servfail_above=0)
        self.assertEqual(ok["disposition"], "validate")
        self.assertIsNone(ok["ede"])
        insecure = mod.classify_resolver_response(5, insecure_above=0)
        self.assertEqual(insecure["disposition"], "insecure")
        self.assertEqual(insecure["ede"], 27)
        servfail = mod.classify_resolver_response(
            5, insecure_above=0, servfail_above=0)
        self.assertEqual(servfail["disposition"], "servfail")
        self.assertEqual(servfail["ede"], 27)

    def test_insecure_requires_rrsig_validation(self):
        result = mod.classify_resolver_response(
            5, insecure_above=0, rrsig_validated=False)
        self.assertEqual(len(result["findings"]), 1)
        self.assertIn("RRSIG", result["findings"][0])
